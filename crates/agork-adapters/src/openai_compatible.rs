//! Adaptador nativo para endpoints OpenAI-compatible (`/v1`).
//!
//! Suporta múltiplos provedores independentes (cada um com sua própria Base URL
//! e API key no cofre do sistema): Google AI Studio, NVIDIA NIM, Z.ai,
//! Cloudflare Workers AI, OpenRouter, Groq e Cerebras.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use agork_core::diff_patch::build_file_edit;
use agork_core::domain::{PermissionMode, Tool};
use agork_core::harness::system_instructions;
use agork_core::runner::{
    AgentEvent, AgentRunner, NewThreadRequest, RunError, RunOutcome, RunRequest, SubagentDelegate,
    SubagentSpec, SubagentTaskRequest, SudoApprover, ThreadManager, ToolCallStatus, Usage,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use zeroize::Zeroizing;

use crate::tool_sanitize::{
    format_sanitized_input, redact_common_secrets, sanitize_tool_output, truncate_summary,
};

/// URL padrão (Google AI Studio).
pub const DEFAULT_BASE_URL: &str = "https://generativelanguage.googleapis.com/v1beta/openai";
pub const DEFAULT_PROVIDER: &str = "google-ai-studio";

const CONFIG_FILE_NAME: &str = "openai-compatible.json";
const SECRET_ACCOUNT_BASE: &str = "openai-compatible";
const MAX_TOOL_ROUNDS: usize = 32;
const MAX_TOOL_OUTPUT_CHARS: usize = 12_000;

/// Provedores OpenAI-compatible diretos com seus endpoints padrão.
pub const KNOWN_PROVIDERS: &[(&str, &str)] = &[
    (
        "google-ai-studio",
        "https://generativelanguage.googleapis.com/v1beta/openai",
    ),
    ("nvidia", "https://integrate.api.nvidia.com/v1"),
    ("zai", "https://api.z.ai/api/paas/v4"),
    (
        "cloudflare",
        "https://api.cloudflare.com/client/v4/accounts/{account_id}/ai/v1",
    ),
    ("openrouter", "https://openrouter.ai/api/v1"),
    ("freeai", "https://www.freeai.com/api/v1"),
    ("groq", "https://api.groq.com/openai/v1"),
    ("cerebras", "https://api.cerebras.ai/v1"),
    ("muse-spark", "https://api.llama.com/compat/v1"),
    (
        "aws-bedrock",
        "https://bedrock-runtime.us-east-1.amazonaws.com/openai/v1",
    ),
    // Gateway de modelos do agork-server (#116). A URL real é gravada ao conectar a conta.
    ("agork-cloud", "https://agork-server.invalid/v1"),
];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredConfig {
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    providers: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenAiCompatibleConfig {
    pub provider: String,
    pub base_url: String,
}

fn config_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)?;
    Some(home.join(".agork").join(CONFIG_FILE_NAME))
}

pub fn normalize_provider(raw: Option<&str>) -> String {
    let candidate = raw.unwrap_or(DEFAULT_PROVIDER).trim().to_lowercase();
    if KNOWN_PROVIDERS.iter().any(|(id, _)| *id == candidate) {
        candidate
    } else {
        DEFAULT_PROVIDER.to_string()
    }
}

pub fn default_base_url_for(provider: &str) -> &'static str {
    KNOWN_PROVIDERS
        .iter()
        .find(|(id, _)| *id == provider)
        .map(|(_, url)| *url)
        .unwrap_or(DEFAULT_BASE_URL)
}

/// Normaliza a base URL removendo barras finais extras.
pub fn normalize_base_url(raw: &str, provider: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        default_base_url_for(provider).to_string()
    } else {
        trimmed.to_string()
    }
}

fn read_stored_config() -> StoredConfig {
    if let Some(path) = config_path() {
        if let Ok(text) = fs::read_to_string(path) {
            if let Ok(cfg) = serde_json::from_str::<StoredConfig>(&text) {
                return cfg;
            }
        }
    }
    StoredConfig::default()
}

/// Lê a configuração de um provedor específico (cada provedor usa apenas sua própria URL direta).
pub fn load_config(provider: Option<&str>) -> OpenAiCompatibleConfig {
    let provider = normalize_provider(provider);
    let stored = read_stored_config();
    let saved = stored
        .providers
        .get(&provider)
        .filter(|u| {
            let lower = u.to_lowercase();
            !lower.contains("freellm")
                && !lower.contains("127.0.0.1:31415")
                && !lower.contains("localhost:31415")
        })
        .cloned();
    let base_url = saved
        .as_deref()
        .map(|u| normalize_base_url(u, &provider))
        .unwrap_or_else(|| default_base_url_for(&provider).to_string());
    OpenAiCompatibleConfig { provider, base_url }
}

/// Salva a base URL de um provedor em `~/.agork/openai-compatible.json`.
pub fn save_config(
    provider: Option<&str>,
    base_url: &str,
) -> Result<OpenAiCompatibleConfig, String> {
    let provider = normalize_provider(provider);
    let normalized = normalize_base_url(base_url, &provider);
    let mut stored = read_stored_config();
    stored
        .providers
        .insert(provider.clone(), normalized.clone());
    if provider == DEFAULT_PROVIDER {
        stored.base_url = Some(normalized.clone());
    }
    let path = config_path().ok_or_else(|| "HOME não definido".to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(&stored).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())?;
    Ok(OpenAiCompatibleConfig {
        provider,
        base_url: normalized,
    })
}

fn secret_account_for(provider: &str) -> String {
    format!("{SECRET_ACCOUNT_BASE}:{provider}")
}

/// Lê a API key de um provedor no cofre do sistema (com fallback para env / chave openrouter).
pub fn load_api_key(provider: Option<&str>) -> Option<String> {
    let provider = normalize_provider(provider);
    if provider == DEFAULT_PROVIDER {
        if let Ok(key) = std::env::var("AGORK_OPENAI_API_KEY") {
            let trimmed = key.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    let account = secret_account_for(&provider);
    if let Some(key) = agork_store::get_api_key(&account)
        .ok()
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
    {
        return Some(key);
    }
    if provider == "openrouter" {
        return agork_store::get_api_key("openrouter")
            .ok()
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty());
    }
    None
}

/// Salva ou remove a API key de um provedor no cofre do sistema.
pub fn save_api_key(provider: Option<&str>, api_key: Option<&str>) -> Result<(), String> {
    let provider = normalize_provider(provider);
    let account = secret_account_for(&provider);
    match api_key.map(str::trim).filter(|k| !k.is_empty()) {
        Some(key) => agork_store::set_api_key(&account, key).map_err(|e| e.to_string()),
        None => agork_store::delete_api_key(&account).map_err(|e| e.to_string()),
    }
}

/// Extrai `(provider_id, actual_model)` a partir do ID salvo no agente.
pub fn resolve_provider_and_model(raw_model: &str) -> (String, String) {
    let trimmed = raw_model.trim();
    for (id, _) in KNOWN_PROVIDERS {
        let prefix = format!("{id}/");
        if let Some(rest) = trimmed.strip_prefix(&prefix) {
            if !rest.is_empty() {
                // Modelos da própria NVIDIA NIM têm o formato `nvidia/<modelo>` (sempre org/modelo).
                // Se `rest` não contém `/`, o `nvidia/` faz parte do ID real do modelo na API.
                let actual = if *id == "nvidia" && !rest.contains('/') {
                    trimmed.to_string()
                } else {
                    rest.to_string()
                };
                return ((*id).to_string(), actual);
            }
        }
    }
    (DEFAULT_PROVIDER.to_string(), trimmed.to_string())
}

fn fallback_models_for(provider: &str) -> &'static [&'static str] {
    match provider {
        "google-ai-studio" => &[
            "gemini-2.5-pro",
            "gemini-2.5-flash",
            "gemini-2.5-flash-lite",
            "gemini-2.0-flash",
        ],
        "nvidia" => &[
            "meta/llama-3.3-70b-instruct",
            "deepseek-ai/deepseek-r1",
            "qwen/qwen2.5-coder-32b-instruct",
            "nvidia/llama-3.1-nemotron-70b-instruct",
        ],
        "zai" => &["glm-4.5", "glm-4.5-air", "glm-4-plus", "glm-4-air"],
        "cloudflare" => &[
            "@cf/meta/llama-3.3-70b-instruct-fp8-fast",
            "@cf/qwen/qwen2.5-coder-32b-instruct",
            "@cf/deepseek-ai/deepseek-r1-distill-qwen-32b",
            "@cf/openai/gpt-oss-120b",
        ],
        "openrouter" => &[
            "anthropic/claude-sonnet-4",
            "openai/gpt-4.1",
            "google/gemini-2.5-flash",
            "deepseek/deepseek-r1:free",
        ],
        "freeai" => &["auto/coding:free", "auto/reasoning:free", "auto/fast:free"],
        "groq" => &[
            "llama-3.3-70b-versatile",
            "llama-3.1-8b-instant",
            "qwen/qwen3-32b",
            "openai/gpt-oss-120b",
        ],
        "cerebras" => &["llama-3.3-70b", "qwen-3-32b", "llama3.1-8b"],
        "muse-spark" => &[
            "muse-spark",
            "Llama-4-Maverick-17B-128E-Instruct-FP8",
            "Llama-4-Scout-17B-16E-Instruct-FP8",
        ],
        "aws-bedrock" => &[
            "amazon.nova-pro-v1:0",
            "amazon.nova-lite-v1:0",
            "amazon.nova-micro-v1:0",
            "amazon.nova-premier-v1:0",
        ],
        _ => &[],
    }
}

fn format_model_id(provider: &str, model_id: &str) -> String {
    let clean = model_id.trim().trim_start_matches("models/");
    format!("{provider}/{clean}")
}

/// Lista dinamicamente os modelos disponíveis via `GET {base_url}/models`.
pub fn list_models(base_url: &str, api_key: Option<&str>) -> Result<Vec<String>, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;
    let url = format!("{}/models", base_url.trim().trim_end_matches('/'));
    let mut req = client.get(&url);
    if let Some(key) = api_key.map(str::trim).filter(|k| !k.is_empty()) {
        req = req.bearer_auth(key);
    }
    let resp = req
        .send()
        .map_err(|e| format!("falha ao conectar em {url}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GET {url} retornou HTTP {}", resp.status()));
    }
    let body: Value = resp.json().map_err(|e| e.to_string())?;
    let mut models: Vec<String> = body
        .get("data")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("id").and_then(Value::as_str))
                .map(|id| id.trim().to_string())
                .filter(|id| !id.is_empty())
                .collect()
        })
        .unwrap_or_default();
    models.sort();
    models.dedup();
    Ok(models)
}

/// Lista modelos de um provedor específico (com prefixo `<provider>/` e fallback curado).
pub fn list_models_for_provider(provider: Option<&str>) -> Vec<String> {
    let provider = normalize_provider(provider);
    let cfg = load_config(Some(&provider));
    let key = load_api_key(Some(&provider));
    let fetched = if cfg.base_url.contains("{account_id}") {
        Vec::new()
    } else {
        list_models(&cfg.base_url, key.as_deref()).unwrap_or_default()
    };
    let source: Vec<String> = if fetched.is_empty() {
        fallback_models_for(&provider)
            .iter()
            .map(|m| (*m).to_string())
            .collect()
    } else {
        fetched
    };
    let mut out: Vec<String> = source
        .into_iter()
        .map(|m| format_model_id(&provider, &m))
        .collect();
    out.sort();
    out.dedup();
    out
}

const MAX_HTTP_RETRIES: usize = 5;

fn sleep_cancellable(duration: Duration, cancel: &AtomicBool) -> bool {
    let step = Duration::from_millis(100);
    let mut elapsed = Duration::ZERO;
    while elapsed < duration {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        let remaining = duration.saturating_sub(elapsed);
        let chunk = remaining.min(step);
        std::thread::sleep(chunk);
        elapsed += chunk;
    }
    !cancel.load(Ordering::Relaxed)
}

fn is_retryable_status(status: u16) -> bool {
    matches!(status, 408 | 429 | 502 | 503 | 504 | 520..=524)
}

fn send_with_retry(
    client: &reqwest::blocking::Client,
    endpoint: &str,
    api_key: Option<&str>,
    payload: &Value,
    cancel: &AtomicBool,
    on_event: &mut dyn FnMut(AgentEvent),
) -> Result<reqwest::blocking::Response, RunError> {
    let total_attempts = MAX_HTTP_RETRIES + 1;
    for attempt in 1..=total_attempts {
        if cancel.load(Ordering::Relaxed) {
            return Err(RunError::Cancelled);
        }
        let mut http_req = client.post(endpoint).json(payload);
        if let Some(key) = api_key {
            http_req = http_req.bearer_auth(key);
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(http_req.send());
        });
        let send_result = loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(RunError::Cancelled);
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(res) => break res,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(RunError::Failed {
                        code: None,
                        stderr: format!(
                            "erro ao chamar {endpoint}: conexão encerrada inesperadamente"
                        ),
                    });
                }
            }
        };
        match send_result {
            Ok(resp) => {
                let code = resp.status().as_u16();
                if is_retryable_status(code) && attempt < total_attempts {
                    let backoff = Duration::from_secs((1_u64 << (attempt - 1)).min(15));
                    on_event(AgentEvent::ToolUse {
                        name: "retry".to_string(),
                        summary: format!(
                            "HTTP {code}; tentando novamente ({}/{total_attempts})…",
                            attempt + 1
                        ),
                    });
                    if !sleep_cancellable(backoff, cancel) {
                        return Err(RunError::Cancelled);
                    }
                    continue;
                }
                return Ok(resp);
            }
            Err(e) => {
                if attempt < total_attempts {
                    let backoff = Duration::from_secs((1_u64 << (attempt - 1)).min(15));
                    on_event(AgentEvent::ToolUse {
                        name: "retry".to_string(),
                        summary: format!(
                            "conexão interrompida; tentando novamente ({}/{total_attempts})…",
                            attempt + 1
                        ),
                    });
                    if !sleep_cancellable(backoff, cancel) {
                        return Err(RunError::Cancelled);
                    }
                    continue;
                }
                return Err(RunError::Failed {
                    code: None,
                    stderr: format!("erro ao chamar {endpoint}: {e}"),
                });
            }
        }
    }
    unreachable!("loop always returns on the final attempt")
}

#[derive(Debug, Default)]
pub struct OpenAiCompatibleRunner {
    subagent_delegate: Option<Arc<dyn SubagentDelegate>>,
    sudo_approver: Option<Arc<dyn SudoApprover>>,
    thread_manager: Option<Arc<dyn ThreadManager>>,
}

impl OpenAiCompatibleRunner {
    pub fn with_subagent_delegate(delegate: Arc<dyn SubagentDelegate>) -> Self {
        Self {
            subagent_delegate: Some(delegate),
            sudo_approver: None,
            thread_manager: None,
        }
    }

    /// Habilita `sudo` no `run_command` (apenas chat; o aprovador pede permissão e senha).
    pub fn with_sudo_approver(mut self, approver: Arc<dyn SudoApprover>) -> Self {
        self.sudo_approver = Some(approver);
        self
    }

    /// Habilita as ferramentas `create_thread`, `list_threads` e `read_thread` (#180).
    pub fn with_thread_manager(mut self, manager: Arc<dyn ThreadManager>) -> Self {
        self.thread_manager = Some(manager);
        self
    }
}

fn thread_manager_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "type": "function",
            "function": {
                "name": "create_thread",
                "description": "Cria uma nova thread independente no projeto para uma tarefa específica e retorna imediatamente sem bloquear esta execução. Use `list_threads` antes para evitar duplicatas.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "title": {
                            "type": "string",
                            "description": "Título curto (3 a 80 caracteres) começando com verbo."
                        },
                        "task": {
                            "type": "string",
                            "description": "Descrição completa e autocontida da tarefa (a nova thread não vê esta conversa)."
                        },
                        "agent": {
                            "type": "string",
                            "description": "Nome ou id do agente executor (opcional; padrão: o mesmo agente)."
                        },
                        "acceptance": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "Critérios de aceite que precisam ser verdade ao final."
                        },
                        "files": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "Caminhos relevantes dentro do projeto."
                        },
                        "isolate": {
                            "type": "boolean",
                            "description": "Se deve usar worktree Git própria."
                        },
                        "resume_when_done": {
                            "type": "boolean",
                            "description": "Se deve retomar esta thread de origem quando todas as threads desta execução terminarem (padrão: false)."
                        }
                    },
                    "required": ["title", "task"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "list_threads",
                "description": "Lista as threads abertas do projeto atual com título, estado e agente, para evitar criar tarefas duplicadas.",
                "parameters": {
                    "type": "object",
                    "properties": {}
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "read_thread",
                "description": "Lê o estado, a última entrega e os arquivos alterados de uma thread criada por esta origem.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "thread_id": {
                            "type": "string",
                            "description": "ID da thread criada por esta origem."
                        }
                    },
                    "required": ["thread_id"]
                }
            }
        }),
    ]
}

fn subagent_tool_definition(subagents: &[SubagentSpec]) -> Value {
    let lista = subagents
        .iter()
        .map(|s| {
            let papel = s.role.lines().next().unwrap_or("").trim();
            if papel.is_empty() {
                format!("@{} (id: {})", s.name, s.id)
            } else {
                format!("@{} (id: {}): {}", s.name, s.id, truncate(papel, 120))
            }
        })
        .collect::<Vec<_>>()
        .join("; ");
    json!({
        "type": "function",
        "function": {
            "name": "delegate_to_subagent",
            "description": format!(
                "Delega uma subtarefa para um subagente disponível e retorna o resultado da entrega para você revisar ou continuar. Subagentes disponíveis: {lista}."
            ),
            "parameters": {
                "type": "object",
                "properties": {
                    "agent": {
                        "type": "string",
                        "description": "Nome exato ou id do subagente disponível (ex.: Backend, Frontend)."
                    },
                    "task": {
                        "type": "string",
                        "description": "Descrição clara e objetiva da subtarefa que o subagente deve executar."
                    },
                    "context": {
                        "type": "string",
                        "description": "Contexto adicional opcional (arquivos relevantes, decisões, critérios de aceite)."
                    }
                },
                "required": ["agent", "task"]
            }
        }
    })
}

fn subagent_parallel_tool_definition(subagents: &[SubagentSpec]) -> Value {
    let lista = subagents
        .iter()
        .map(|s| format!("@{} (id: {})", s.name, s.id))
        .collect::<Vec<_>>()
        .join(", ");
    json!({
        "type": "function",
        "function": {
            "name": "delegate_parallel",
            "description": format!(
                "Executa múltiplas subtarefas independentes em paralelo (até 3 simultâneas) nos subagentes diretos disponíveis ({lista}) e retorna o resultado consolidado de cada um."
            ),
            "parameters": {
                "type": "object",
                "properties": {
                    "tasks": {
                        "type": "array",
                        "description": "Lista de subtarefas independentes para executar em paralelo.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "agent": { "type": "string", "description": "Nome exato ou id do subagente disponível." },
                                "task": { "type": "string", "description": "Descrição clara da subtarefa." },
                                "context": { "type": "string", "description": "Contexto adicional opcional." },
                                "isolate": { "type": "boolean", "description": "Se true (recomendado quando múltiplos subagentes editam código em paralelo), executa em uma git worktree isolada." }
                            },
                            "required": ["agent", "task"]
                        }
                    }
                },
                "required": ["tasks"]
            }
        }
    })
}

fn subagent_tool_definitions(subagents: &[SubagentSpec]) -> Vec<Value> {
    let mut tools = Vec::new();
    if !subagents.is_empty() {
        tools.push(subagent_tool_definition(subagents));
        if subagents.len() > 1 {
            tools.push(subagent_parallel_tool_definition(subagents));
            tools.push(subagent_worktree_tool_definition());
        }
    }
    tools
}

fn subagent_worktree_tool_definition() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "manage_subagent_worktree",
            "description": "Aplica no workspace principal ou descarta uma git worktree isolada criada por um subagente em `delegate_parallel(isolate: true)`.",
            "parameters": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["apply", "discard"],
                        "description": "`apply` aplica o diff da worktree no workspace principal e remove a worktree; `discard` remove a worktree sem aplicar."
                    },
                    "worktree_path": {
                        "type": "string",
                        "description": "Caminho exato da worktree isolada retornado pelo subagente (ex.: /tmp/agork-wt-1)."
                    }
                },
                "required": ["action", "worktree_path"]
            }
        }
    })
}

impl AgentRunner for OpenAiCompatibleRunner {
    fn tool(&self) -> Tool {
        Tool::OpenAiCompatible
    }

    fn run(
        &self,
        request: &RunRequest,
        on_event: &mut dyn FnMut(AgentEvent),
    ) -> Result<RunOutcome, RunError> {
        let (provider, actual_model) = resolve_provider_and_model(&request.model);
        let cfg = load_config(Some(&provider));
        let api_key = load_api_key(Some(&provider));
        let client = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(30))
            .timeout(Duration::from_secs(600))
            .tcp_keepalive(Duration::from_secs(30))
            .pool_idle_timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| RunError::Protocol(e.to_string()))?;

        let endpoint = format!(
            "{}/chat/completions",
            normalize_base_url(&cfg.base_url, &provider)
        );
        let mut messages: Vec<Value> = vec![
            json!({
                "role": "system",
                "content": system_instructions(request),
            }),
            json!({
                "role": "user",
                "content": request.prompt,
            }),
        ];

        let mut mcp_pool = crate::mcp_client::McpSessionPool::connect(
            &request.mcp_servers,
            &request.working_dir,
            &request.env_vars,
            &mut |summary| {
                on_event(AgentEvent::ToolUse {
                    name: "mcp".to_string(),
                    summary,
                });
            },
        );
        let available_subagents = self
            .subagent_delegate
            .as_ref()
            .map(|d| d.subagents_for(&request.role))
            .unwrap_or_default();
        let mut use_tools = true;
        let mut use_stream_options = true;
        let mut total_usage = Usage::default();
        let mut final_text = String::new();

        for _ in 0..MAX_TOOL_ROUNDS {
            if request.cancel.load(Ordering::Relaxed) {
                return Err(RunError::Cancelled);
            }

            let mut payload = json!({
                "model": actual_model,
                "messages": messages,
                "stream": true,
            });
            if use_stream_options {
                payload["stream_options"] = json!({ "include_usage": true });
            }
            if use_tools {
                let mut all_tools = tool_definitions(request.permission)
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                all_tools.extend(mcp_pool.openai_tool_definitions());
                all_tools.extend(subagent_tool_definitions(&available_subagents));
                if self.thread_manager.is_some() {
                    all_tools.extend(thread_manager_tool_definitions());
                }
                payload["tools"] = Value::Array(all_tools);
                payload["tool_choice"] = json!("auto");
            }

            let resp = send_with_retry(
                &client,
                &endpoint,
                api_key.as_deref(),
                &payload,
                &request.cancel,
                on_event,
            )?;
            let status = resp.status();

            if !status.is_success() {
                let text_body = resp.text().unwrap_or_default();
                if use_stream_options && matches!(status.as_u16(), 400 | 422) {
                    use_stream_options = false;
                    continue;
                }
                if use_tools && matches!(status.as_u16(), 400 | 422 | 500 | 502 | 503) {
                    use_tools = false;
                    continue;
                }
                if status.as_u16() == 429 {
                    on_event(AgentEvent::Limit {
                        message: format!(
                            "Limite de taxa (HTTP 429): {}",
                            truncate(&text_body, 240)
                        ),
                    });
                }
                return Err(RunError::Failed {
                    code: Some(status.as_u16() as i32),
                    stderr: truncate(&text_body, 600),
                });
            }

            let is_sse = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|ct| ct.to_ascii_lowercase().contains("text/event-stream"));

            let (content, reasoning, tool_calls, message, turn_usage, streamed) = if is_sse {
                let turn = read_sse_stream_cancellable(resp, &request.cancel, on_event)?;
                let msg = build_assistant_message(&turn.content, &turn.tool_calls);
                (
                    turn.content,
                    turn.reasoning,
                    turn.tool_calls,
                    msg,
                    turn.usage,
                    true,
                )
            } else {
                let text_body = resp.text().unwrap_or_default();
                let parsed: Value = serde_json::from_str(&text_body)
                    .map_err(|e| RunError::Protocol(format!("JSON inválido: {e}")))?;
                let usage = parse_usage(&parsed);
                let message = parsed
                    .pointer("/choices/0/message")
                    .cloned()
                    .ok_or_else(|| {
                        RunError::Protocol("resposta sem choices[0].message".to_string())
                    })?;
                let content = extract_message_text(&message);
                let tool_calls = message
                    .get("tool_calls")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                (content, String::new(), tool_calls, message, usage, false)
            };

            if let Some(usage) = turn_usage {
                // Consumo soma todas as chamadas da resposta; ocupação da janela usa apenas a última (#140).
                total_usage.input_tokens =
                    total_usage.input_tokens.saturating_add(usage.input_tokens);
                total_usage.output_tokens = total_usage
                    .output_tokens
                    .saturating_add(usage.output_tokens);
                on_event(AgentEvent::Usage(total_usage));
                on_event(AgentEvent::ContextWindow {
                    used_tokens: usage.input_tokens.saturating_add(usage.output_tokens),
                    limit_tokens: None,
                });
            }

            if tool_calls.is_empty() {
                if !content.is_empty() {
                    final_text = content.clone();
                    if !streamed {
                        on_event(AgentEvent::Text(content));
                    }
                } else if !reasoning.trim().is_empty() {
                    let trimmed = reasoning.trim().to_string();
                    final_text = trimmed.clone();
                    on_event(AgentEvent::TextDelta(trimmed));
                }
                break;
            }

            if streamed && !content.is_empty() {
                on_event(AgentEvent::TextDelta("\n".to_string()));
            }

            messages.push(message);

            for call in tool_calls {
                if request.cancel.load(Ordering::Relaxed) {
                    return Err(RunError::Cancelled);
                }
                let call_id = call
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("call_0")
                    .to_string();
                let name = call
                    .pointer("/function/name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let args_str = call
                    .pointer("/function/arguments")
                    .and_then(Value::as_str)
                    .unwrap_or("{}");
                let args: Value = serde_json::from_str(args_str).unwrap_or_else(|_| json!({}));

                let tool_input = format_tool_input(&name, &args);
                // A captura só ocorre para caminhos validados dentro do workspace.
                let edit_before = if matches!(name.as_str(), "edit_file" | "write_file") {
                    args.get("path").and_then(Value::as_str).and_then(|rel| {
                        let path = resolve_inside(&request.working_dir, rel).ok()?;
                        let before = match fs::read_to_string(&path) {
                            Ok(text) => Some(text),
                            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                            Err(_) => return None,
                        };
                        Some((rel.to_owned(), path, before))
                    })
                } else {
                    None
                };
                let initial_summary = args
                    .get("command")
                    .or_else(|| args.get("path"))
                    .or_else(|| args.get("agent"))
                    .and_then(Value::as_str)
                    .map(|s| s.lines().next().unwrap_or(s).trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_default();

                on_event(AgentEvent::ToolActivity {
                    call_id: call_id.clone(),
                    name: name.clone(),
                    summary: truncate_summary(&redact_common_secrets(&initial_summary)),
                    status: ToolCallStatus::Running,
                    input: tool_input.clone(),
                    output: None,
                    edits: Vec::new(),
                });

                let mut tool_status = ToolCallStatus::Completed;
                let (summary, output) = if name == "delegate_to_subagent" {
                    let agent_ref = args
                        .get("agent")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    let task = args
                        .get("task")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    let extra_context = args
                        .get("context")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    if let Some(delegate) = &self.subagent_delegate {
                        match delegate.delegate(&request.role, agent_ref, task, extra_context) {
                            Ok(result) => (format!("@{agent_ref}"), result),
                            Err(RunError::Cancelled) => return Err(RunError::Cancelled),
                            Err(err) => {
                                tool_status = ToolCallStatus::Failed;
                                (
                                    format!("@{agent_ref}"),
                                    format!("Falha ao delegar para {agent_ref}: {err}"),
                                )
                            }
                        }
                    } else {
                        tool_status = ToolCallStatus::Failed;
                        (
                            format!("@{agent_ref}"),
                            "Delegação de subagentes não está habilitada nesta execução."
                                .to_string(),
                        )
                    }
                } else if name == "delegate_parallel" {
                    let raw_tasks = args
                        .get("tasks")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    let parsed_tasks: Vec<SubagentTaskRequest> = raw_tasks
                        .iter()
                        .filter_map(|item| {
                            let agent_ref = item.get("agent")?.as_str()?.trim().to_string();
                            let task = item.get("task")?.as_str()?.trim().to_string();
                            if agent_ref.is_empty() || task.is_empty() {
                                return None;
                            }
                            let context = item
                                .get("context")
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(ToOwned::to_owned);
                            let isolate = item
                                .get("isolate")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                            Some(SubagentTaskRequest {
                                agent_ref,
                                task,
                                context,
                                isolate,
                            })
                        })
                        .collect();
                    if parsed_tasks.is_empty() {
                        tool_status = ToolCallStatus::Failed;
                        (
                            "0 subagentes".to_string(),
                            "Nenhuma subtarefa válida informada em `tasks`.".to_string(),
                        )
                    } else if let Some(delegate) = &self.subagent_delegate {
                        let summary_label =
                            format!("{} subagentes em paralelo", parsed_tasks.len());
                        match delegate.delegate_parallel(&request.role, &parsed_tasks) {
                            Ok(results) => {
                                let any_failed = results.iter().any(|r| r.status != "completed");
                                if any_failed {
                                    tool_status = ToolCallStatus::Failed;
                                }
                                let consolidated = results
                                    .iter()
                                    .map(|r| {
                                        format!(
                                            "### @{} [{}]\nTarefa: {}\n\n{}",
                                            r.agent_ref, r.status, r.task, r.output
                                        )
                                    })
                                    .collect::<Vec<_>>()
                                    .join("\n\n---\n\n");
                                (summary_label, consolidated)
                            }
                            Err(RunError::Cancelled) => return Err(RunError::Cancelled),
                            Err(err) => {
                                tool_status = ToolCallStatus::Failed;
                                (summary_label, format!("Falha na delegação paralela: {err}"))
                            }
                        }
                    } else {
                        tool_status = ToolCallStatus::Failed;
                        (
                            "subagentes".to_string(),
                            "Delegação de subagentes não está habilitada nesta execução."
                                .to_string(),
                        )
                    }
                } else if name == "manage_subagent_worktree" {
                    let action = args
                        .get("action")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    let wt_path = args
                        .get("worktree_path")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    if let Some(delegate) = &self.subagent_delegate {
                        match delegate.manage_worktree(action, wt_path) {
                            Ok(msg) => (format!("{action} worktree"), msg),
                            Err(err) => {
                                tool_status = ToolCallStatus::Failed;
                                (
                                    format!("{action} worktree"),
                                    format!("Falha ao gerenciar worktree: {err}"),
                                )
                            }
                        }
                    } else {
                        tool_status = ToolCallStatus::Failed;
                        (
                            format!("{action} worktree"),
                            "Gerenciamento de worktree indisponível nesta execução.".to_string(),
                        )
                    }
                } else if name == "create_thread" {
                    let title = args
                        .get("title")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let task = args
                        .get("task")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let agent = args
                        .get("agent")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned);
                    let acceptance = args
                        .get("acceptance")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(ToOwned::to_owned)
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    let files = args
                        .get("files")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(ToOwned::to_owned)
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    let isolate = args.get("isolate").and_then(Value::as_bool);
                    let resume_when_done = args
                        .get("resume_when_done")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    if let Some(manager) = &self.thread_manager {
                        let req = NewThreadRequest {
                            title: title.clone(),
                            task,
                            agent,
                            acceptance,
                            files,
                            isolate,
                            resume_when_done,
                            call_id: Some(call_id.clone()),
                        };
                        match manager.create(req) {
                            Ok(created) => {
                                let json_out = serde_json::to_string(&created).unwrap_or_default();
                                (created.title.clone(), json_out)
                            }
                            Err(err) => {
                                tool_status = ToolCallStatus::Failed;
                                (title, format!("Não foi possível criar a thread: {err}"))
                            }
                        }
                    } else {
                        tool_status = ToolCallStatus::Failed;
                        (
                            title,
                            "Criação de threads por agentes não está habilitada nesta execução."
                                .to_string(),
                        )
                    }
                } else if name == "list_threads" {
                    if let Some(manager) = &self.thread_manager {
                        match manager.list() {
                            Ok(items) => {
                                let json_out = serde_json::to_string(&items).unwrap_or_default();
                                (format!("{} thread(s)", items.len()), json_out)
                            }
                            Err(err) => {
                                tool_status = ToolCallStatus::Failed;
                                (
                                    "list_threads".to_string(),
                                    format!("Falha ao listar threads: {err}"),
                                )
                            }
                        }
                    } else {
                        tool_status = ToolCallStatus::Failed;
                        (
                            "list_threads".to_string(),
                            "Consulta de threads não está habilitada nesta execução.".to_string(),
                        )
                    }
                } else if name == "read_thread" {
                    let target_id = args
                        .get("thread_id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    if let Some(manager) = &self.thread_manager {
                        match manager.read(target_id) {
                            Ok(report) => {
                                let json_out = serde_json::to_string(&report).unwrap_or_default();
                                (report.title.clone(), json_out)
                            }
                            Err(err) => {
                                tool_status = ToolCallStatus::Failed;
                                (target_id.to_string(), format!("Falha ao ler thread: {err}"))
                            }
                        }
                    } else {
                        tool_status = ToolCallStatus::Failed;
                        (
                            target_id.to_string(),
                            "Leitura de threads não está habilitada nesta execução.".to_string(),
                        )
                    }
                } else if mcp_pool.is_mcp_tool(&name) {
                    mcp_pool.call_tool(&name, &args)
                } else {
                    execute_tool(
                        &name,
                        &args,
                        &request.working_dir,
                        request.permission,
                        self.sudo_approver.as_deref(),
                    )
                };
                let edits = if output.starts_with("ok:") {
                    edit_before
                        .and_then(|(rel, path, before)| {
                            let after = fs::read_to_string(path).ok()?;
                            build_file_edit(&rel, before.as_deref(), Some(&after))
                        })
                        .into_iter()
                        .collect()
                } else {
                    if matches!(name.as_str(), "edit_file" | "write_file") {
                        tool_status = ToolCallStatus::Failed;
                    }
                    Vec::new()
                };
                let truncated_output = truncate(&output, MAX_TOOL_OUTPUT_CHARS);
                on_event(AgentEvent::ToolActivity {
                    call_id: call_id.clone(),
                    name: name.clone(),
                    summary: truncate_summary(&redact_common_secrets(&summary)),
                    status: tool_status,
                    input: tool_input,
                    output: Some(sanitize_tool_output(
                        &if crate::tool_sanitize::input_is_env(Some(&args)) {
                            crate::tool_sanitize::mask_env_output(&output)
                        } else {
                            output.clone()
                        },
                    )),
                    edits: edits
                        .into_iter()
                        .map(crate::tool_sanitize::sanitize_file_edit)
                        .collect(),
                });

                messages.push(json!({
                    "role": "tool",
                    "tool_call_id": call_id,
                    "content": truncated_output,
                }));
            }
        }

        // Se o modelo esgotou todas as rodadas chamando ferramentas sem produzir uma resposta final,
        // fazemos uma última chamada sem ferramentas para sintetizar o resultado para o usuário.
        if final_text.is_empty() && !request.cancel.load(Ordering::Relaxed) {
            messages.push(json!({
                "role": "user",
                "content": "Você atingiu o limite de chamadas de ferramenta desta execução. Com base nas informações já coletadas acima, responda ao usuário de forma clara e objetiva, indicando o que foi feito e o que eventualmente ficou pendente.",
            }));
            let mut payload = json!({
                "model": actual_model,
                "messages": messages,
                "stream": true,
            });
            if use_stream_options {
                payload["stream_options"] = json!({ "include_usage": true });
            }
            let mut http_req = client.post(&endpoint).json(&payload);
            if let Some(ref key) = api_key {
                http_req = http_req.bearer_auth(key);
            }
            if let Ok(resp) = http_req.send() {
                if resp.status().is_success() {
                    let is_sse = resp
                        .headers()
                        .get(reqwest::header::CONTENT_TYPE)
                        .and_then(|v| v.to_str().ok())
                        .is_some_and(|ct| ct.to_ascii_lowercase().contains("text/event-stream"));
                    if is_sse {
                        if let Ok(turn) =
                            read_sse_stream(BufReader::new(resp), &request.cancel, on_event)
                        {
                            if let Some(usage) = turn.usage {
                                total_usage.input_tokens =
                                    total_usage.input_tokens.saturating_add(usage.input_tokens);
                                total_usage.output_tokens = total_usage
                                    .output_tokens
                                    .saturating_add(usage.output_tokens);
                                on_event(AgentEvent::Usage(total_usage));
                                on_event(AgentEvent::ContextWindow {
                                    used_tokens: usage
                                        .input_tokens
                                        .saturating_add(usage.output_tokens),
                                    limit_tokens: None,
                                });
                            }
                            if !turn.content.is_empty() {
                                final_text = turn.content;
                            } else if !turn.reasoning.trim().is_empty() {
                                let trimmed = turn.reasoning.trim().to_string();
                                final_text = trimmed.clone();
                                on_event(AgentEvent::TextDelta(trimmed));
                            }
                        }
                    } else if let Ok(text_body) = resp.text() {
                        if let Ok(parsed) = serde_json::from_str::<Value>(&text_body) {
                            if let Some(usage) = parse_usage(&parsed) {
                                total_usage.input_tokens =
                                    total_usage.input_tokens.saturating_add(usage.input_tokens);
                                total_usage.output_tokens = total_usage
                                    .output_tokens
                                    .saturating_add(usage.output_tokens);
                                on_event(AgentEvent::Usage(total_usage));
                                on_event(AgentEvent::ContextWindow {
                                    used_tokens: usage
                                        .input_tokens
                                        .saturating_add(usage.output_tokens),
                                    limit_tokens: None,
                                });
                            }
                            if let Some(msg) = parsed.pointer("/choices/0/message") {
                                let text = extract_message_text(msg);
                                if !text.is_empty() {
                                    final_text = text.clone();
                                    on_event(AgentEvent::Text(text));
                                }
                            }
                        }
                    }
                }
            }
        }

        Ok(RunOutcome {
            session_id: request.session_id.clone(),
            final_text,
            usage: total_usage,
        })
    }
}

fn tool_definitions(permission: PermissionMode) -> Value {
    let mut defs = vec![
        json!({
            "type": "function",
            "function": {
                "name": "list_dir",
                "description": "Lista arquivos e pastas dentro do workspace.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Caminho relativo opcional." }
                    }
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "read_file",
                "description": "Lê um arquivo do workspace (opcionalmente filtrado por intervalo de linhas start_line..end_line).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "start_line": { "type": "integer", "description": "Linha inicial (1-based, opcional)." },
                        "end_line": { "type": "integer", "description": "Linha final inclusiva (1-based, opcional)." }
                    },
                    "required": ["path"]
                }
            }
        }),
    ];

    if permission != PermissionMode::Plan {
        defs.push(json!({
            "type": "function",
            "function": {
                "name": "edit_file",
                "description": "Edita um arquivo existente substituindo exatamente o trecho 'target' por 'replacement'.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "target": { "type": "string", "description": "Trecho exato atual a ser substituído." },
                        "replacement": { "type": "string", "description": "Novo conteúdo para substituir o target." }
                    },
                    "required": ["path", "target", "replacement"]
                }
            }
        }));
        defs.push(json!({
            "type": "function",
            "function": {
                "name": "write_file",
                "description": "Cria ou sobrescreve um arquivo no workspace.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "content": { "type": "string" }
                    },
                    "required": ["path", "content"]
                }
            }
        }));
        defs.push(json!({
            "type": "function",
            "function": {
                "name": "run_command",
                "description": "Executa um comando shell na raiz do workspace.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": { "type": "string" }
                    },
                    "required": ["command"]
                }
            }
        }));
    }

    defs.push(json!({
        "type": "function",
        "function": {
            "name": "search_code",
            "description": "Busca símbolos, funções, tipos ou trechos de texto nos arquivos do workspace (retorna arquivo:linha:conteúdo).",
            "parameters": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Termo ou expressão regular a buscar." },
                    "path": { "type": "string", "description": "Subdiretório opcional relativo ao workspace." }
                },
                "required": ["query"]
            }
        }
    }));

    Value::Array(defs)
}

fn resolve_inside(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let mut out = root.to_path_buf();
    for comp in Path::new(relative.trim()).components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(part) => out.push(part),
            _ => return Err(format!("caminho fora do workspace: {relative}")),
        }
    }
    Ok(out)
}

/// `true` se algum token do comando é o executável `sudo`.
fn command_uses_sudo(cmd: &str) -> bool {
    cmd.split(|c: char| c.is_whitespace() || ";&|()`${}<>\"'".contains(c))
        .any(|t| t == "sudo" || t.ends_with("/sudo"))
}

fn sudo_password_rejected(stderr: &str) -> bool {
    stderr.contains("incorrect password") || stderr.contains("Sorry, try again")
}

/// Canal privado da senha: diretório 0700 com um FIFO e um helper `SUDO_ASKPASS` que apenas lê
/// o FIFO. A senha não vai para o ambiente nem para o stdin do comando; só é servida enquanto o
/// comando aprovado roda, e o canal é destruído ao final.
#[cfg(unix)]
struct AskpassChannel {
    dir: PathBuf,
    fifo: PathBuf,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(unix)]
impl AskpassChannel {
    fn create(password: &str) -> std::io::Result<Self> {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let base = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .unwrap_or_else(std::env::temp_dir);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let dir = base.join(format!(
            "agork-askpass-{}-{}-{nanos}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
        let fifo = dir.join("pw");
        let helper = dir.join("askpass.sh");
        let setup = (|| -> std::io::Result<()> {
            let st = Command::new("mkfifo")
                .arg("-m")
                .arg("600")
                .arg(&fifo)
                .status()?;
            if !st.success() {
                return Err(std::io::Error::other("mkfifo falhou"));
            }
            std::fs::write(
                &helper,
                format!("#!/bin/sh\nexec cat '{}'\n", fifo.display()),
            )?;
            std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700))
        })();
        if let Err(e) = setup {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
        }
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let line = Zeroizing::new(format!("{password}\n"));
        let (stop_t, fifo_t) = (stop.clone(), fifo.clone());
        let thread = std::thread::spawn(move || {
            use std::io::Write;
            // `open` para escrita bloqueia até o helper abrir o FIFO para leitura.
            while !stop_t.load(Ordering::SeqCst) {
                let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(&fifo_t) else {
                    break;
                };
                if stop_t.load(Ordering::SeqCst) {
                    break;
                }
                let _ = f.write_all(line.as_bytes());
            }
        });
        Ok(Self {
            dir,
            fifo,
            stop,
            thread: Some(thread),
        })
    }

    fn askpass_path(&self) -> PathBuf {
        self.dir.join("askpass.sh")
    }
}

#[cfg(unix)]
impl Drop for AskpassChannel {
    fn drop(&mut self) {
        use std::os::unix::fs::OpenOptionsExt;
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        // Abre o FIFO para leitura (não bloqueante) e libera o escritor parado no `open`.
        let _ = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(0o4000)
            .open(&self.fifo);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Executa `sh -lc`. Com senha, `sudo` vira `sudo -A` e a senha é lida via `SUDO_ASKPASS`
/// (FIFO privado), deixando o stdin do comando livre.
fn run_shell(
    cmd: &str,
    working_dir: &Path,
    password: Option<&str>,
) -> std::io::Result<std::process::Output> {
    let Some(pw) = password else {
        return Command::new("sh")
            .arg("-lc")
            .arg(cmd)
            .current_dir(working_dir)
            .output();
    };
    #[cfg(unix)]
    {
        let channel = AskpassChannel::create(pw)?;
        let script = format!("sudo() {{ command sudo -A \"$@\"; }}\n{cmd}");
        Command::new("sh")
            .arg("-lc")
            .arg(script)
            .env("SUDO_ASKPASS", channel.askpass_path())
            .current_dir(working_dir)
            .output()
    }
    #[cfg(not(unix))]
    {
        let _ = pw;
        Err(std::io::Error::other("sudo só é suportado no Linux"))
    }
}

fn execute_tool(
    name: &str,
    args: &Value,
    working_dir: &Path,
    permission: PermissionMode,
    sudo: Option<&dyn SudoApprover>,
) -> (String, String) {
    match name {
        "search_code" => {
            let query = args
                .get("query")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let rel = args.get("path").and_then(Value::as_str).unwrap_or(".");
            let summary = format!("buscar '{query}' em {rel}");
            if query.is_empty() {
                return (
                    summary,
                    "erro: informe 'query' para buscar no código".to_string(),
                );
            }
            let target = match resolve_inside(working_dir, rel) {
                Ok(p) => p,
                Err(e) => return (summary, format!("erro: {e}")),
            };
            let rg_out = Command::new("rg")
                .args(["--line-number", "--no-heading", "--max-count", "8", query])
                .arg(&target)
                .output();
            let out = match rg_out {
                Ok(o) => Ok(o),
                Err(_) => Command::new("grep")
                    .args(["-rn", query])
                    .arg(&target)
                    .output(),
            };
            let output = match out {
                Ok(o) => {
                    let stdout = String::from_utf8_lossy(&o.stdout);
                    let lines: Vec<&str> = stdout.lines().take(60).collect();
                    if lines.is_empty() {
                        "(nenhuma ocorrência encontrada)".to_string()
                    } else {
                        lines.join("\n")
                    }
                }
                Err(e) => format!("erro ao executar busca: {e}"),
            };
            (summary, output)
        }
        "list_dir" => {
            let rel = args.get("path").and_then(Value::as_str).unwrap_or(".");
            let summary = format!("listar {rel}");
            let output = match resolve_inside(working_dir, rel) {
                Ok(dir) => match fs::read_dir(&dir) {
                    Ok(entries) => {
                        let mut names: Vec<String> = entries
                            .filter_map(Result::ok)
                            .map(|e| {
                                let suffix = if e.path().is_dir() { "/" } else { "" };
                                format!("{}{suffix}", e.file_name().to_string_lossy())
                            })
                            .collect();
                        names.sort();
                        names.join("\n")
                    }
                    Err(e) => format!("erro: {e}"),
                },
                Err(e) => e,
            };
            (summary, output)
        }
        "read_file" => {
            let rel = args.get("path").and_then(Value::as_str).unwrap_or("");
            let start_line = args
                .get("start_line")
                .and_then(Value::as_u64)
                .map(|n| n as usize);
            let end_line = args
                .get("end_line")
                .and_then(Value::as_u64)
                .map(|n| n as usize);
            let summary = match (start_line, end_line) {
                (Some(s), Some(e)) => format!("ler {rel} (L{s}-L{e})"),
                (Some(s), None) => format!("ler {rel} (a partir de L{s})"),
                _ => format!("ler {rel}"),
            };
            let output = match resolve_inside(working_dir, rel) {
                Ok(path) => match fs::read_to_string(&path) {
                    Ok(content) => {
                        if start_line.is_some() || end_line.is_some() {
                            let all_lines: Vec<&str> = content.lines().collect();
                            let total = all_lines.len();
                            let s = start_line.unwrap_or(1).max(1);
                            let e = end_line.unwrap_or(total).min(total);
                            if s > total || s > e {
                                format!("intervalo inválido (arquivo tem {total} linhas)")
                            } else {
                                let body: String = all_lines[s - 1..e]
                                    .iter()
                                    .enumerate()
                                    .map(|(i, line)| format!("{}: {}", s + i, line))
                                    .collect::<Vec<_>>()
                                    .join("\n");
                                format!("Mostrando linhas {s}-{e} de {total}\n{body}")
                            }
                        } else {
                            content
                        }
                    }
                    Err(e) => format!("erro: {e}"),
                },
                Err(e) => e,
            };
            (summary, output)
        }
        "edit_file" => {
            let rel = args.get("path").and_then(Value::as_str).unwrap_or("");
            let target = args.get("target").and_then(Value::as_str).unwrap_or("");
            let replacement = args
                .get("replacement")
                .and_then(Value::as_str)
                .unwrap_or("");
            let summary = format!("editar {rel}");
            if permission == PermissionMode::Plan {
                return (summary, "bloqueado no modo Plan".to_string());
            }
            if target.is_empty() {
                return (summary, "erro: 'target' não pode ser vazio".to_string());
            }
            let output = match resolve_inside(working_dir, rel) {
                Ok(path) => match fs::read_to_string(&path) {
                    Ok(content) => {
                        let count = content.matches(target).count();
                        if count == 0 {
                            format!("erro: trecho 'target' não encontrado em {rel}")
                        } else {
                            let updated = content.replace(target, replacement);
                            match fs::write(&path, &updated) {
                                Ok(()) => {
                                    format!("ok: {count} substituição(ões) aplicada(s) em {rel}")
                                }
                                Err(e) => format!("erro ao gravar {rel}: {e}"),
                            }
                        }
                    }
                    Err(e) => format!("erro ao ler {rel}: {e}"),
                },
                Err(e) => e,
            };
            (summary, output)
        }
        "write_file" => {
            let rel = args.get("path").and_then(Value::as_str).unwrap_or("");
            let content = args.get("content").and_then(Value::as_str).unwrap_or("");
            let summary = format!("escrever {rel}");
            if permission == PermissionMode::Plan {
                return (summary, "bloqueado no modo Plan".to_string());
            }
            let output = match resolve_inside(working_dir, rel) {
                Ok(path) => {
                    if let Some(parent) = path.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    match fs::write(&path, content) {
                        Ok(()) => format!("ok: {} bytes gravados em {rel}", content.len()),
                        Err(e) => format!("erro: {e}"),
                    }
                }
                Err(e) => e,
            };
            (summary, output)
        }
        "run_command" => {
            let cmd = args.get("command").and_then(Value::as_str).unwrap_or("");
            let summary = truncate(cmd, 80);
            if permission == PermissionMode::Plan {
                return (summary, "bloqueado no modo Plan".to_string());
            }
            let mut password: Option<Zeroizing<String>> = None;
            if command_uses_sudo(cmd) {
                if !cfg!(target_os = "linux") {
                    return (summary, "sudo só é suportado no Linux".to_string());
                }
                let Some(approver) = sudo else {
                    return (
                        summary,
                        "sudo só é permitido no modo chat, com aprovação do usuário".to_string(),
                    );
                };
                match approver.request_password(cmd) {
                    Some(p) => password = Some(Zeroizing::new(p)),
                    None => return (summary, "sudo negado pelo usuário".to_string()),
                }
            }
            let output = match run_shell(cmd, working_dir, password.as_deref().map(String::as_str))
            {
                Ok(out) => {
                    let mut stdout = String::from_utf8_lossy(&out.stdout).into_owned();
                    let mut stderr = String::from_utf8_lossy(&out.stderr).into_owned();
                    if let Some(pw) = password.as_deref().filter(|p| !p.is_empty()) {
                        stdout = stdout.replace(pw.as_str(), "***");
                        stderr = stderr.replace(pw.as_str(), "***");
                        if let Some(approver) = sudo {
                            if sudo_password_rejected(&stderr) {
                                approver.invalidate();
                            }
                        }
                    }
                    format!(
                        "exit={}\n{}{}",
                        out.status.code().unwrap_or(-1),
                        stdout,
                        if stderr.is_empty() {
                            String::new()
                        } else {
                            format!("\nstderr:\n{stderr}")
                        }
                    )
                }
                Err(e) => format!("erro: {e}"),
            };
            (summary, output)
        }
        other => (
            other.to_string(),
            format!("ferramenta desconhecida: {other}"),
        ),
    }
}

fn extract_message_text(message: &Value) -> String {
    if let Some(s) = message.get("content").and_then(Value::as_str) {
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Some(parts) = message.get("content").and_then(Value::as_array) {
        let joined: String = parts
            .iter()
            .filter_map(|part| {
                part.get("text")
                    .and_then(Value::as_str)
                    .or_else(|| part.get("content").and_then(Value::as_str))
            })
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if !joined.is_empty() {
            return joined;
        }
    }
    if let Some(reasoning) = message
        .get("reasoning_content")
        .or_else(|| message.get("reasoning"))
        .and_then(Value::as_str)
    {
        let trimmed = reasoning.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    String::new()
}

fn parse_usage(parsed: &Value) -> Option<Usage> {
    let usage = parsed.get("usage")?;
    let input_tokens = usage
        .get("prompt_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let output_tokens = usage
        .get("completion_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if input_tokens == 0 && output_tokens == 0 {
        None
    } else {
        Some(Usage {
            input_tokens,
            output_tokens,
        })
    }
}

#[derive(Default)]
struct AccumulatedToolCall {
    id: String,
    name: String,
    arguments: String,
}

struct StreamedTurn {
    content: String,
    reasoning: String,
    tool_calls: Vec<Value>,
    usage: Option<Usage>,
}

fn extract_delta_content(delta: &Value) -> String {
    if let Some(s) = delta.get("content").and_then(Value::as_str) {
        return s.to_owned();
    }
    if let Some(parts) = delta.get("content").and_then(Value::as_array) {
        return parts
            .iter()
            .filter_map(|part| {
                part.get("text")
                    .and_then(Value::as_str)
                    .or_else(|| part.get("content").and_then(Value::as_str))
            })
            .collect::<String>();
    }
    String::new()
}

fn read_sse_stream_cancellable(
    resp: reqwest::blocking::Response,
    cancel: &AtomicBool,
    on_event: &mut dyn FnMut(AgentEvent),
) -> Result<StreamedTurn, RunError> {
    let (tx, rx) = std::sync::mpsc::channel::<Result<Option<String>, String>>();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(resp);
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) => {
                    let _ = tx.send(Ok(None));
                    break;
                }
                Ok(_) => {
                    if tx.send(Ok(Some(line))).is_err() {
                        break;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Err(e.to_string()));
                    break;
                }
            }
        }
    });

    let mut content = String::new();
    let mut reasoning = String::new();
    let mut tool_calls_map: BTreeMap<usize, AccumulatedToolCall> = BTreeMap::new();
    let mut usage: Option<Usage> = None;

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(RunError::Cancelled);
        }
        let line = match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Ok(Some(line))) => line,
            Ok(Ok(None)) => break,
            Ok(Err(e)) => {
                return Err(RunError::Failed {
                    code: None,
                    stderr: format!("erro ao ler stream SSE: {e}"),
                });
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(':') {
            continue;
        }
        let Some(raw_data) = trimmed.strip_prefix("data:") else {
            continue;
        };
        let data = raw_data.trim();
        if data == "[DONE]" {
            break;
        }
        let Ok(chunk) = serde_json::from_str::<Value>(data) else {
            continue;
        };
        if let Some(u) = parse_usage(&chunk) {
            usage = Some(u);
        }
        let Some(delta) = chunk.pointer("/choices/0/delta") else {
            continue;
        };
        let text = extract_delta_content(delta);
        if !text.is_empty() {
            content.push_str(&text);
            on_event(AgentEvent::TextDelta(text));
        }
        if let Some(r) = delta
            .get("reasoning_content")
            .or_else(|| delta.get("reasoning"))
            .and_then(Value::as_str)
        {
            if !r.is_empty() {
                reasoning.push_str(r);
            }
        }
        if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
            for call in calls {
                let idx = call.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let entry = tool_calls_map.entry(idx).or_default();
                if let Some(id) = call.get("id").and_then(Value::as_str) {
                    if !id.is_empty() {
                        entry.id = id.to_owned();
                    }
                }
                if let Some(func) = call.get("function") {
                    if let Some(name) = func.get("name").and_then(Value::as_str) {
                        if !name.is_empty() {
                            entry.name = name.to_owned();
                        }
                    }
                    if let Some(args) = func.get("arguments").and_then(Value::as_str) {
                        entry.arguments.push_str(args);
                    }
                }
            }
        }
    }

    let tool_calls = tool_calls_map
        .into_values()
        .filter(|c| !c.name.is_empty())
        .enumerate()
        .map(|(i, c)| {
            let id = if c.id.is_empty() {
                format!("call_{i}")
            } else {
                c.id
            };
            json!({
                "id": id,
                "type": "function",
                "function": {
                    "name": c.name,
                    "arguments": c.arguments,
                }
            })
        })
        .collect();

    Ok(StreamedTurn {
        content,
        reasoning,
        tool_calls,
        usage,
    })
}

fn read_sse_stream<R: BufRead>(
    mut reader: R,
    cancel: &AtomicBool,
    on_event: &mut dyn FnMut(AgentEvent),
) -> Result<StreamedTurn, RunError> {
    let mut content = String::new();
    let mut reasoning = String::new();
    let mut tool_calls_map: BTreeMap<usize, AccumulatedToolCall> = BTreeMap::new();
    let mut usage: Option<Usage> = None;
    let mut line = String::new();

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(RunError::Cancelled);
        }
        line.clear();
        let bytes = reader.read_line(&mut line).map_err(|e| RunError::Failed {
            code: None,
            stderr: format!("erro ao ler stream SSE: {e}"),
        })?;
        if bytes == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(':') {
            continue;
        }
        let Some(raw_data) = trimmed.strip_prefix("data:") else {
            continue;
        };
        let data = raw_data.trim();
        if data == "[DONE]" {
            break;
        }
        let Ok(chunk) = serde_json::from_str::<Value>(data) else {
            continue;
        };
        if let Some(u) = parse_usage(&chunk) {
            usage = Some(u);
        }
        let Some(delta) = chunk.pointer("/choices/0/delta") else {
            continue;
        };
        let text = extract_delta_content(delta);
        if !text.is_empty() {
            content.push_str(&text);
            on_event(AgentEvent::TextDelta(text));
        }
        if let Some(r) = delta
            .get("reasoning_content")
            .or_else(|| delta.get("reasoning"))
            .and_then(Value::as_str)
        {
            if !r.is_empty() {
                reasoning.push_str(r);
            }
        }
        if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
            for call in calls {
                let idx = call.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let entry = tool_calls_map.entry(idx).or_default();
                if let Some(id) = call.get("id").and_then(Value::as_str) {
                    if !id.is_empty() {
                        entry.id = id.to_owned();
                    }
                }
                if let Some(name) = call.pointer("/function/name").and_then(Value::as_str) {
                    if !name.is_empty() {
                        entry.name.push_str(name);
                    }
                }
                if let Some(args) = call.pointer("/function/arguments").and_then(Value::as_str) {
                    if !args.is_empty() {
                        entry.arguments.push_str(args);
                    }
                }
            }
        }
    }

    let tool_calls = tool_calls_map
        .into_iter()
        .map(|(idx, tc)| {
            let id = if tc.id.is_empty() {
                format!("call_{idx}")
            } else {
                tc.id
            };
            json!({
                "id": id,
                "type": "function",
                "function": {
                    "name": tc.name,
                    "arguments": tc.arguments,
                }
            })
        })
        .collect();

    Ok(StreamedTurn {
        content,
        reasoning,
        tool_calls,
        usage,
    })
}

fn build_assistant_message(content: &str, tool_calls: &[Value]) -> Value {
    let mut msg = json!({
        "role": "assistant",
        "content": if content.is_empty() { Value::Null } else { Value::String(content.to_owned()) },
    });
    if !tool_calls.is_empty() {
        msg["tool_calls"] = Value::Array(tool_calls.to_vec());
    }
    msg
}

fn format_tool_input(_name: &str, args: &Value) -> Option<String> {
    format_sanitized_input(Some(args))
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let head: String = s.chars().take(max_chars).collect();
        format!("{head}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ferramentas_de_delegacao_refletem_agentes_disponiveis() {
        let agents = vec![
            SubagentSpec {
                id: "a".into(),
                name: "A".into(),
                role: "Backend".into(),
            },
            SubagentSpec {
                id: "b".into(),
                name: "B".into(),
                role: "Frontend".into(),
            },
        ];
        assert!(subagent_tool_definitions(&[]).is_empty());
        assert_eq!(subagent_tool_definitions(&agents[..1]).len(), 1);
        let tools = subagent_tool_definitions(&agents);
        let names: Vec<_> = tools
            .iter()
            .filter_map(|tool| tool.pointer("/function/name").and_then(Value::as_str))
            .collect();
        assert_eq!(
            names,
            [
                "delegate_to_subagent",
                "delegate_parallel",
                "manage_subagent_worktree"
            ]
        );
    }

    #[test]
    fn normaliza_base_url_padrao_e_custom() {
        assert_eq!(normalize_base_url("", DEFAULT_PROVIDER), DEFAULT_BASE_URL);
        assert_eq!(
            normalize_base_url("http://localhost:3001/v1/", DEFAULT_PROVIDER),
            "http://localhost:3001/v1"
        );
        assert_eq!(
            normalize_base_url("", "google-ai-studio"),
            "https://generativelanguage.googleapis.com/v1beta/openai"
        );
    }

    #[test]
    fn resolve_provider_e_modelo_por_prefixo() {
        assert_eq!(
            resolve_provider_and_model("google-ai-studio/gemini-2.5-flash"),
            (
                "google-ai-studio".to_string(),
                "gemini-2.5-flash".to_string()
            )
        );
        assert_eq!(
            resolve_provider_and_model("nvidia/meta/llama-3.3-70b-instruct"),
            (
                "nvidia".to_string(),
                "meta/llama-3.3-70b-instruct".to_string()
            )
        );
        assert_eq!(
            resolve_provider_and_model("zai/glm-4.5"),
            ("zai".to_string(), "glm-4.5".to_string())
        );
        assert_eq!(
            resolve_provider_and_model("cloudflare/@cf/meta/llama-3.3-70b-instruct-fp8-fast"),
            (
                "cloudflare".to_string(),
                "@cf/meta/llama-3.3-70b-instruct-fp8-fast".to_string()
            )
        );
        assert_eq!(
            resolve_provider_and_model("openrouter/anthropic/claude-sonnet-4"),
            (
                "openrouter".to_string(),
                "anthropic/claude-sonnet-4".to_string()
            )
        );
        assert_eq!(
            resolve_provider_and_model("gemini-2.5-flash"),
            (
                "google-ai-studio".to_string(),
                "gemini-2.5-flash".to_string()
            )
        );
    }

    #[test]
    fn resolve_inside_recusa_escape_do_workspace() {
        let root = Path::new("/tmp/workspace");
        assert!(resolve_inside(root, "../segredo.txt").is_err());
        assert!(resolve_inside(root, "/etc/passwd").is_err());
        assert_eq!(
            resolve_inside(root, "src/main.rs").unwrap(),
            PathBuf::from("/tmp/workspace/src/main.rs")
        );
    }

    #[test]
    fn plan_mode_expoe_apenas_tools_de_leitura() {
        let plan_tools = tool_definitions(PermissionMode::Plan);
        assert_eq!(plan_tools.as_array().unwrap().len(), 3);

        let edit_tools = tool_definitions(PermissionMode::AcceptEdits);
        assert_eq!(edit_tools.as_array().unwrap().len(), 6);
    }

    #[test]
    fn sse_stream_emite_text_deltas_e_acumula_texto_e_usage() {
        let sse = concat!(
            ": keep-alive\n\n",
            "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"Olá\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\" mundo\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"!\"}}],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":3}}\n\n",
            "data: [DONE]\n\n"
        );
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();
        let turn = read_sse_stream(std::io::Cursor::new(sse), &cancel, &mut |ev| {
            events.push(ev);
        })
        .unwrap();

        assert_eq!(turn.content, "Olá mundo!");
        assert!(turn.tool_calls.is_empty());
        assert_eq!(
            turn.usage,
            Some(Usage {
                input_tokens: 10,
                output_tokens: 3,
            })
        );
        assert_eq!(
            events,
            vec![
                AgentEvent::TextDelta("Olá".to_string()),
                AgentEvent::TextDelta(" mundo".to_string()),
                AgentEvent::TextDelta("!".to_string()),
            ]
        );
    }

    #[test]
    fn sse_stream_remonta_tool_calls_fragmentados() {
        let sse = concat!(
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_abc\",\"type\":\"function\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"README.md\\\"}\"}}]}}]}\n\n",
            "data: [DONE]\n\n"
        );
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();
        let turn = read_sse_stream(std::io::Cursor::new(sse), &cancel, &mut |ev| {
            events.push(ev);
        })
        .unwrap();

        assert!(turn.content.is_empty());
        assert!(events.is_empty());
        assert_eq!(turn.tool_calls.len(), 1);
        assert_eq!(turn.tool_calls[0]["id"], "call_abc");
        assert_eq!(turn.tool_calls[0]["function"]["name"], "read_file");
        assert_eq!(
            turn.tool_calls[0]["function"]["arguments"],
            "{\"path\":\"README.md\"}"
        );
    }

    #[test]
    fn sse_stream_respeita_cancelamento() {
        let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"oi\"}}]}\n\n";
        let cancel = AtomicBool::new(true);
        let mut events = Vec::new();
        let res = read_sse_stream(std::io::Cursor::new(sse), &cancel, &mut |ev| {
            events.push(ev);
        });
        assert!(matches!(res, Err(RunError::Cancelled)));
        assert!(events.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn askpass_serve_senha_sem_env_nem_stdin() {
        let dir = std::env::temp_dir().join(format!("agork-askpass-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Executa o helper duas vezes e verifica que a senha não aparece no ambiente.
        let cmd = "$SUDO_ASKPASS; $SUDO_ASKPASS; env | grep -c segredo123 || true";
        let out = run_shell(cmd, &dir, Some("segredo123")).unwrap();
        let so = String::from_utf8_lossy(&out.stdout);
        // O escritor pode entregar a linha mais de uma vez a um mesmo leitor; basta servir ao menos 2.
        assert!(so.matches("segredo123").count() >= 2, "{so}");
        assert!(so.trim_end().ends_with('0'), "{so}");
        let _ = std::fs::remove_dir_all(&dir);
        // Canal destruído ao fim.
        let restos = std::fs::read_dir(std::env::temp_dir())
            .unwrap()
            .flatten()
            .any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(&format!("agork-askpass-{}-", std::process::id()))
            });
        assert!(!restos);
    }

    #[test]
    fn detecta_sudo_no_comando() {
        assert!(command_uses_sudo("sudo apt update"));
        assert!(command_uses_sudo("ls && sudo rm x"));
        assert!(command_uses_sudo("echo a|/usr/bin/sudo -n true"));
        assert!(!command_uses_sudo("echo pseudo sudoku"));
        assert!(!command_uses_sudo("ls -la"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn sudo_bloqueado_sem_aprovador_e_no_plan() {
        let dir = std::env::temp_dir();
        let args = json!({ "command": "sudo true" });
        let (_, out) = execute_tool("run_command", &args, &dir, PermissionMode::Auto, None);
        assert!(out.contains("modo chat"));
        let (_, out) = execute_tool("run_command", &args, &dir, PermissionMode::Plan, None);
        assert!(out.contains("Plan"));
    }

    #[cfg(target_os = "linux")]
    #[derive(Debug)]
    struct Negador;
    #[cfg(target_os = "linux")]
    impl SudoApprover for Negador {
        fn request_password(&self, _: &str) -> Option<String> {
            None
        }
        fn invalidate(&self) {}
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn sudo_negado_pelo_usuario() {
        let dir = std::env::temp_dir();
        let args = json!({ "command": "sudo true" });
        let (_, out) = execute_tool(
            "run_command",
            &args,
            &dir,
            PermissionMode::Auto,
            Some(&Negador),
        );
        assert!(out.contains("negado"));
    }

    #[test]
    fn detecta_senha_rejeitada() {
        assert!(sudo_password_rejected("sudo: 1 incorrect password attempt"));
        assert!(!sudo_password_rejected("ok"));
    }

    #[test]
    fn provedores_muse_spark_e_aws_bedrock_registrados() {
        assert_eq!(
            default_base_url_for("muse-spark"),
            "https://api.llama.com/compat/v1"
        );
        assert_eq!(
            default_base_url_for("aws-bedrock"),
            "https://bedrock-runtime.us-east-1.amazonaws.com/openai/v1"
        );
        assert!(fallback_models_for("muse-spark").contains(&"muse-spark"));
        let bedrock = fallback_models_for("aws-bedrock");
        assert!(bedrock.contains(&"amazon.nova-pro-v1:0"));
        assert!(bedrock.contains(&"amazon.nova-lite-v1:0"));
        assert!(bedrock.contains(&"amazon.nova-micro-v1:0"));
    }
}
