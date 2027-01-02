//! Execução de workflows pela interface. O workflow roda numa thread separada, para a janela não
//! travar. Progresso e aprovações saem pelo evento `run-event`; a decisão do usuário volta por
//! canal e destrava a thread (ver `ChannelGate`).

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;

use agork_adapters::antigravity::AntigravityRunner;
use agork_adapters::claude::ClaudeCodeRunner;
use agork_adapters::codex::CodexRunner;
use agork_adapters::openai_compatible::OpenAiCompatibleRunner;
use agork_adapters::opencode::OpenCodeRunner;
use agork_core::engine::{
    run_workflow, ApprovalDecision, ApprovalGate, EngineError, EngineEvent, RunState, WorkflowRun,
};
use agork_core::runner::{
    RunError, RunRequest, SubagentDelegate, SubagentSpec, SubagentTaskRequest, SubagentTaskResult,
};
use agork_core::{Agent, AgentEvent, AgentRunner, McpServerConfig, NodeId, Tool, Workflow};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::erro::{erro_das_pendencias, ErroApp};
use crate::state::AppState;

#[path = "run_snapshots.rs"]
pub(crate) mod run_snapshots;

/// Evento com progresso, aprovação pendente e fim da execução.
pub const EVENTO_EXECUCAO: &str = "run-event";

/// Payload de `run-event`. Ex.: `{ "kind": "log", "text": "..." }`.
///
/// `log` é só texto do modelo, que não se traduz. Mensagens do próprio Agork vão em `notice` e
/// `done` com código, como os erros dos comandos, e o frontend traduz.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum RunEvent {
    Log {
        text: String,
    },
    /// Pedaço do texto do modelo enquanto ele é gerado; o frontend junta sem quebra de linha.
    TextDelta {
        text: String,
    },
    NodeStarted {
        #[serde(rename = "nodeId")]
        node_id: String,
        #[serde(rename = "agentId")]
        agent_id: Option<String>,
    },
    NodeFinished {
        #[serde(rename = "nodeId")]
        node_id: String,
    },
    Agent {
        id: String,
        name: String,
        avatar: String,
        model: String,
        tool: Option<Tool>,
        role: String,
    },
    ToolUse {
        #[serde(rename = "callId", skip_serializing_if = "Option::is_none")]
        call_id: Option<String>,
        name: String,
        summary: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        status: Option<&'static str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        input: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        output: Option<String>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        edits: Vec<agork_core::FileEdit>,
    },
    Usage {
        #[serde(rename = "inputTokens")]
        input_tokens: u64,
        #[serde(rename = "outputTokens")]
        output_tokens: u64,
        tool: Tool,
        mode: &'static str,
    },
    #[serde(rename = "context-window")]
    ContextWindow {
        #[serde(rename = "usedTokens")]
        used_tokens: u64,
        #[serde(rename = "limitTokens")]
        limit_tokens: Option<u64>,
    },
    Approval {
        plan: String,
        #[serde(rename = "approvalId")]
        approval_id: String,
        #[serde(rename = "nodeId")]
        node_id: String,
        #[serde(rename = "stepApproval")]
        step_approval: bool,
    },
    TasksAwaitingRelease {
        #[serde(rename = "approvalId")]
        approval_id: String,
    },
    TaskUpdate {
        #[serde(rename = "batchId")]
        batch_id: String,
        #[serde(rename = "threadId")]
        thread_id: String,
        #[serde(rename = "taskId")]
        task_id: String,
        title: String,
        description: String,
        context: String,
        #[serde(rename = "agentId")]
        agent_id: String,
        #[serde(rename = "agentName")]
        agent_name: String,
        status: String,
        progress: u8,
        #[serde(rename = "closingLog")]
        closing_log: Option<String>,
    },
    /// Status individual de um subagente delegado pelo agente pai.
    SubagentStatus {
        #[serde(rename = "subagentRunId")]
        subagent_run_id: String,
        #[serde(rename = "parentAgentId")]
        parent_agent_id: String,
        #[serde(rename = "agentId")]
        agent_id: String,
        #[serde(rename = "agentName")]
        agent_name: String,
        task: String,
        status: String,
    },
    /// Aviso do Agork durante a execução (ex.: plano aguardando aprovação).
    Notice {
        code: String,
        params: BTreeMap<String, String>,
        message: String,
    },
    /// Fim da execução. `text` é o resumo em português, reserva do frontend.
    Done {
        status: StatusFinal,
        error: Option<ErroApp>,
        warnings: Vec<String>,
        text: String,
        changes: Vec<FileChange>,
    },
}

struct PendingDelta {
    text: String,
    node_id: Option<String>,
    last_flush: std::time::Instant,
}

/// Metadados aditivos presentes em todo evento emitido para uma execução.
#[derive(Clone)]
struct EventContext {
    run_id: String,
    thread_id: String,
    sequence: Arc<AtomicU64>,
    node_id: Arc<std::sync::Mutex<Option<String>>>,
    pending_delta: Arc<std::sync::Mutex<PendingDelta>>,
}

impl EventContext {
    fn emitir_agora(&self, app: &AppHandle, evento: RunEvent, node: Option<String>) {
        if crate::artifact_run::receber_evento(app, &self.run_id, &evento) {
            return;
        }
        let sequence = self.sequence.fetch_add(1, Ordering::Relaxed);
        if let Some(payload) = envelopar(evento, &self.run_id, &self.thread_id, sequence, node) {
            let _ = app.emit(EVENTO_EXECUCAO, payload);
        }
    }

    fn flush_deltas(&self, app: &AppHandle) {
        let to_emit = self.pending_delta.lock().ok().and_then(|mut pending| {
            if pending.text.is_empty() {
                return None;
            }
            let text = std::mem::take(&mut pending.text);
            let node = pending.node_id.clone();
            pending.last_flush = std::time::Instant::now();
            Some((text, node))
        });
        if let Some((text, node)) = to_emit {
            self.emitir_agora(app, RunEvent::TextDelta { text }, node);
        }
    }

    fn emitir(&self, app: &AppHandle, evento: RunEvent, node_id: Option<&str>) {
        let node = node_id
            .map(str::to_owned)
            .or_else(|| self.node_id.lock().ok().and_then(|active| active.clone()));
        if let RunEvent::TextDelta { text } = evento {
            if text.is_empty() {
                return;
            }
            let mut to_emit: Vec<(String, Option<String>)> = Vec::new();
            if let Ok(mut pending) = self.pending_delta.lock() {
                if !pending.text.is_empty() && pending.node_id != node {
                    let prev_text = std::mem::take(&mut pending.text);
                    let prev_node = pending.node_id.clone();
                    to_emit.push((prev_text, prev_node));
                    pending.last_flush = std::time::Instant::now();
                }
                pending.node_id = node;
                pending.text.push_str(&text);
                if pending.last_flush.elapsed() >= std::time::Duration::from_millis(32)
                    || pending.text.len() >= 1024
                {
                    let ready_text = std::mem::take(&mut pending.text);
                    let ready_node = pending.node_id.clone();
                    pending.last_flush = std::time::Instant::now();
                    to_emit.push((ready_text, ready_node));
                }
            }
            for (chunk, chunk_node) in to_emit {
                self.emitir_agora(app, RunEvent::TextDelta { text: chunk }, chunk_node);
            }
            return;
        }
        self.flush_deltas(app);
        self.emitir_agora(app, evento, node);
    }
}

fn envelopar(
    evento: RunEvent,
    run_id: &str,
    thread_id: &str,
    sequence: u64,
    node_id: Option<String>,
) -> Option<serde_json::Value> {
    let mut payload = serde_json::to_value(evento).ok()?;
    let fields = payload.as_object_mut()?;
    fields.insert("schemaVersion".into(), 1.into());
    fields.insert("runId".into(), run_id.into());
    fields.insert("threadId".into(), thread_id.into());
    fields.insert("sequence".into(), sequence.into());
    if crate::quality_fix::is_fix_run(run_id) {
        fields.insert("qualityFix".into(), true.into());
    }
    if let Some(node) = node_id {
        fields.insert("nodeId".into(), node.into());
    }
    Some(payload)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_root: Option<String>,
    pub original: Option<String>,
    pub updated: Option<String>,
    pub additions: usize,
    pub deletions: usize,
    #[serde(default)]
    pub redacted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum StatusFinal {
    Completed,
    Cancelled,
    Failed,
}

impl RunEvent {
    fn aviso(code: &str, message: impl Into<String>, params: &[(&str, &str)]) -> RunEvent {
        RunEvent::Notice {
            code: code.to_string(),
            params: params
                .iter()
                .map(|(nome, valor)| (nome.to_string(), valor.to_string()))
                .collect(),
            message: message.into(),
        }
    }
}

/// Lado do comando de uma execução em andamento. Guardado em `AppState::run`.
pub struct RunSession {
    decisoes: mpsc::Sender<ApprovalDecision>,
    cancelar_flag: Arc<AtomicBool>,
    /// Flags individuais de cancelamento por subagente em execução.
    subagent_cancels: Arc<std::sync::Mutex<HashMap<String, Arc<AtomicBool>>>>,
    /// `true` enquanto a thread espera a decisão sobre um plano.
    esperando: Arc<AtomicBool>,
    pending_approval_id: Arc<std::sync::Mutex<Option<String>>>,
}

pub(crate) fn cancelar_execucao_por_id(runs: &HashMap<String, RunSession>, id: &str) {
    if let Some(session) = runs.get(id) {
        session.cancelar();
    }
}

pub struct RunConfig {
    pub pedido: String,
    pub workflow: Workflow,
    pub agentes: Vec<Agent>,
    pub pasta_de_trabalho: PathBuf,
    pub worktree_root: Option<PathBuf>,
    pub thread_id: String,
    pub run_id: String,
    pub mcp_servers: Vec<McpServerConfig>,
    pub resolved_env: crate::vault_env::ResolvedRunEnvironment,
    pub remover_pasta_de_trabalho: bool,
}

impl RunSession {
    /// Responde à aprovação pendente. Erro se nenhum plano estiver aguardando.
    pub fn decidir(&self, approval_id: &str, decisao: ApprovalDecision) -> Result<(), ErroApp> {
        let mut pendente = self
            .pending_approval_id
            .lock()
            .map_err(|_| ErroApp::new("run.approval_expired", "a aprovação expirou"))?;
        if pendente.as_deref() != Some(approval_id) {
            return Err(ErroApp::new(
                "run.approval_expired",
                "a aprovação expirou ou já foi respondida",
            ));
        }
        if !self.esperando.swap(false, Ordering::SeqCst) {
            return Err(ErroApp::new(
                "run.no_pending_approval",
                "não há plano aguardando aprovação",
            ));
        }
        *pendente = None;
        self.decisoes
            .send(decisao)
            .map_err(|_| ErroApp::new("run.finished", "a execução já terminou"))
    }

    /// Pede o cancelamento. Se o plano estiver aguardando, reprova para destravar a thread.
    pub fn cancelar(&self) {
        self.cancelar_flag.store(true, Ordering::SeqCst);
        if let Ok(cancels) = self.subagent_cancels.lock() {
            for flag in cancels.values() {
                flag.store(true, Ordering::SeqCst);
            }
        }
        if self.esperando.swap(false, Ordering::SeqCst) {
            if let Ok(mut pending) = self.pending_approval_id.lock() {
                *pending = None;
            }
            let _ = self.decisoes.send(ApprovalDecision::Rejected {
                feedback: "cancelado".into(),
            });
        }
    }

    /// Cancela apenas um subagente específico sem interromper a execução principal.
    pub fn cancelar_subagente(&self, subagent_run_id: &str) -> bool {
        if let Ok(cancels) = self.subagent_cancels.lock() {
            if let Some(flag) = cancels.get(subagent_run_id) {
                flag.store(true, Ordering::SeqCst);
                return true;
            }
        }
        false
    }
}

/// Gate de aprovação: envia o plano ao frontend e bloqueia a thread até a decisão chegar.
/// Se o canal for fechado sem decisão, reprova com uma mensagem clara.
struct ChannelGate {
    app: AppHandle,
    decisoes: mpsc::Receiver<ApprovalDecision>,
    esperando: Arc<AtomicBool>,
    agent_node_ids: std::collections::HashSet<String>,
    event_context: EventContext,
    pending_approval_id: Arc<std::sync::Mutex<Option<String>>>,
}

impl ApprovalGate for ChannelGate {
    fn ask(&mut self, node: &NodeId, plan: &str) -> ApprovalDecision {
        let approval_id = uuid::Uuid::new_v4().to_string();
        if let Ok(mut pending) = self.pending_approval_id.lock() {
            *pending = Some(approval_id.clone());
        }
        self.esperando.store(true, Ordering::SeqCst);
        if node.0 == "task-release" {
            self.event_context.emitir(
                &self.app,
                RunEvent::TasksAwaitingRelease { approval_id },
                Some(&node.0),
            );
        } else {
            self.event_context.emitir(
                &self.app,
                RunEvent::Approval {
                    plan: plan.to_string(),
                    approval_id,
                    node_id: node.0.clone(),
                    step_approval: self.agent_node_ids.contains(&node.0),
                },
                Some(&node.0),
            );
        }
        match self.decisoes.recv() {
            Ok(decision) => decision,
            Err(_) => {
                self.esperando.store(false, Ordering::SeqCst);
                if let Ok(mut pending) = self.pending_approval_id.lock() {
                    *pending = None;
                }
                ApprovalDecision::Rejected {
                    feedback: "sem resposta da interface".into(),
                }
            }
        }
    }
}

const MAX_SUBAGENT_DEPTH: usize = 3;
const MAX_PARALLEL_SUBAGENTS: usize = 3;

static SUBAGENT_RUN_COUNTER: AtomicU64 = AtomicU64::new(1);

fn criar_worktree_subagente(
    root: &std::path::Path,
    temp: &std::path::Path,
) -> Result<PathBuf, String> {
    let path = temp.join(format!("agork-wt-{}", uuid::Uuid::new_v4()));
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["worktree", "add", "--detach"])
        .arg(&path)
        .arg("HEAD")
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(path)
}

struct AgorkSubagentDelegate {
    app: AppHandle,
    agentes: Vec<Agent>,
    parent_map: HashMap<String, String>,
    chat_delegation: bool,
    ancestors: Vec<String>,
    working_dir: PathBuf,
    mcp_servers: Vec<McpServerConfig>,
    resolved_env: crate::vault_env::ResolvedRunEnvironment,
    cancel: Arc<AtomicBool>,
    subagent_cancels: Arc<std::sync::Mutex<HashMap<String, Arc<AtomicBool>>>>,
    event_context: EventContext,
    depth: usize,
}

fn delegation_candidate(
    parent: &str,
    child: &str,
    parent_map: &HashMap<String, String>,
    chat: bool,
    ancestors: &[String],
) -> bool {
    parent != child
        && !ancestors.iter().any(|ancestor| ancestor == child)
        && (chat || parent_map.get(child).is_some_and(|id| id == parent))
}

fn subagent_environment_allowed(raw: Option<&str>, active: Option<&str>) -> bool {
    let Some(raw) = raw.filter(|value| !value.trim().is_empty()) else {
        return true;
    };
    let Ok(allowed) = serde_json::from_str::<Vec<String>>(raw) else {
        return false;
    };
    allowed.is_empty() || active.is_some_and(|id| allowed.iter().any(|allowed_id| allowed_id == id))
}

impl std::fmt::Debug for AgorkSubagentDelegate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgorkSubagentDelegate")
            .field("depth", &self.depth)
            .field("agents", &self.agentes.len())
            .finish()
    }
}

impl AgorkSubagentDelegate {
    fn is_candidate(&self, parent: &Agent, child: &Agent) -> bool {
        child.is_complete()
            && delegation_candidate(
                &parent.id.0,
                &child.id.0,
                &self.parent_map,
                self.chat_delegation,
                &self.ancestors,
            )
    }

    fn resolve_parent(&self, parent_role_or_name: &str) -> Option<&Agent> {
        let extracted_name = parent_role_or_name
            .strip_prefix("Seu nome é ")
            .and_then(|rest| rest.split('.').next())
            .map(str::trim)
            .unwrap_or_else(|| parent_role_or_name.trim());
        self.agentes.iter().find(|a| {
            a.id.0.eq_ignore_ascii_case(extracted_name)
                || a.name.eq_ignore_ascii_case(extracted_name)
        })
    }

    fn is_subagent_allowed(&self, parent: &Agent, child: &Agent) -> bool {
        let state = self.app.state::<AppState>();
        let Ok(store) = state.store.lock() else {
            return false;
        };
        let Ok(allowed_envs) = store.setting(&format!("agent.allowed_envs.{}", child.id.0)) else {
            return false;
        };
        if !subagent_environment_allowed(
            allowed_envs.as_deref(),
            self.resolved_env
                .env_vars
                .get("AGORK_ENV_ID")
                .map(String::as_str),
        ) {
            return false;
        }
        let Ok(raw_rules) = store.setting(&format!("agent.permissions.{}", parent.id.0)) else {
            return false;
        };
        let Some(raw) = raw_rules.filter(|s| !s.trim().is_empty()) else {
            return true;
        };
        let rules: Vec<String> = serde_json::from_str::<Vec<String>>(&raw).unwrap_or_else(|_| {
            raw.split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        });
        if rules.is_empty() {
            return true;
        }
        rules.iter().any(|rule| {
            let r = rule.trim().to_ascii_lowercase();
            r == "subagent(*)"
                || r == format!("subagent({})", child.name.to_ascii_lowercase())
                || r == format!("subagent({})", child.id.0.to_ascii_lowercase())
        })
    }

    fn run_in_isolated_worktree(
        &self,
        parent_role_or_name: &str,
        item: &SubagentTaskRequest,
    ) -> Result<String, RunError> {
        let wt_path = criar_worktree_subagente(&self.working_dir, &std::env::temp_dir()).map_err(
            |reason| {
                // Nunca executa na pasta principal sem isolamento quando a worktree falha (#90).
                RunError::Failed {
                    code: None,
                    stderr: format!(
                        "Não foi possível criar worktree isolada para o subagente '{}': {}",
                        item.agent_ref,
                        if reason.is_empty() {
                            "erro desconhecido ao criar worktree Git".to_string()
                        } else {
                            reason
                        }
                    ),
                }
            },
        )?;

        let initial_head = std::process::Command::new("git")
            .arg("-C")
            .arg(&wt_path)
            .args(["rev-parse", "HEAD"])
            .output()
            .map_err(|error| RunError::Failed {
                code: None,
                stderr: format!("Worktree preservada em `{}`. {error}", wt_path.display()),
            })?;
        if !initial_head.status.success() {
            return Err(RunError::Failed {
                code: initial_head.status.code(),
                stderr: format!(
                    "Worktree preservada em `{}`. Não foi possível consultar HEAD.",
                    wt_path.display()
                ),
            });
        }

        let isolated = AgorkSubagentDelegate {
            app: self.app.clone(),
            agentes: self.agentes.clone(),
            parent_map: self.parent_map.clone(),
            chat_delegation: self.chat_delegation,
            ancestors: self.ancestors.clone(),
            working_dir: wt_path.clone(),
            mcp_servers: self.mcp_servers.clone(),
            resolved_env: self.resolved_env.clone(),
            cancel: Arc::clone(&self.cancel),
            subagent_cancels: Arc::clone(&self.subagent_cancels),
            event_context: self.event_context.clone(),
            depth: self.depth,
        };

        let result = isolated.delegate_internal(
            parent_role_or_name,
            &item.agent_ref,
            &item.task,
            item.context.as_deref(),
            false,
        );

        let status_out = std::process::Command::new("git")
            .arg("-C")
            .arg(&wt_path)
            .args([
                "status",
                "--porcelain",
                "--untracked-files=all",
                "--ignored",
            ])
            .output()
            .map_err(|error| RunError::Failed {
                code: None,
                stderr: format!(
                    "Worktree preservada em `{}`. Falha ao consultar status: {error}",
                    wt_path.display()
                ),
            })?;
        if !status_out.status.success() {
            return Err(RunError::Failed {
                code: status_out.status.code(),
                stderr: format!(
                    "Worktree preservada em `{}`. Falha ao consultar status: {}",
                    wt_path.display(),
                    String::from_utf8_lossy(&status_out.stderr)
                ),
            });
        }
        let status_out = String::from_utf8_lossy(&status_out.stdout)
            .trim()
            .to_owned();

        let current_head = std::process::Command::new("git")
            .arg("-C")
            .arg(&wt_path)
            .args(["rev-parse", "HEAD"])
            .output();
        let same_head = current_head
            .as_ref()
            .is_ok_and(|output| output.status.success() && output.stdout == initial_head.stdout);
        if status_out.is_empty() && same_head {
            let removed = std::process::Command::new("git")
                .arg("-C")
                .arg(&self.working_dir)
                .args(["worktree", "remove"])
                .arg(&wt_path)
                .output();
            if !removed.as_ref().is_ok_and(|output| output.status.success()) {
                return Err(RunError::Failed {
                    code: None,
                    stderr: format!(
                        "Não foi possível remover a worktree preservada em `{}`.",
                        wt_path.display()
                    ),
                });
            }
            return result;
        }

        let diff_stat = std::process::Command::new("git")
            .arg("-C")
            .arg(&wt_path)
            .args(["diff", "--stat"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();

        result.map(|output| {
            format!(
                "{output}\n\n[Worktree isolada preservada em `{}`]\nArquivos alterados:\n{}\n{}",
                wt_path.display(),
                status_out,
                diff_stat
            )
        })
    }
    fn delegate_internal(
        &self,
        parent_role_or_name: &str,
        agent_ref: &str,
        task: &str,
        context: Option<&str>,
        emit_agent_switch: bool,
    ) -> Result<String, RunError> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(RunError::Cancelled);
        }
        if self.depth >= MAX_SUBAGENT_DEPTH {
            return Err(RunError::Protocol(
                "limite máximo de profundidade de subagentes atingido".to_string(),
            ));
        }
        let Some(parent) = self.resolve_parent(parent_role_or_name) else {
            return Err(RunError::Protocol(
                "não foi possível identificar o agente pai para delegação".to_string(),
            ));
        };
        let normalized = agent_ref.trim().trim_start_matches('@');
        let children: Vec<&Agent> = self
            .agentes
            .iter()
            .filter(|child| {
                self.is_candidate(parent, child) && self.is_subagent_allowed(parent, child)
            })
            .collect();
        let Some(target) = children.iter().copied().find(|child| {
            child.id.0.eq_ignore_ascii_case(normalized)
                || child.name.eq_ignore_ascii_case(normalized)
        }) else {
            let disponiveis = children
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            return Err(RunError::Protocol(format!(
                "subagente '{agent_ref}' não encontrado entre os filhos diretos ({disponiveis})"
            )));
        };
        let Some(tool) = target.tool else {
            return Err(RunError::Protocol(format!(
                "subagente '{}' não possui ferramenta configurada",
                target.name
            )));
        };

        if emit_agent_switch {
            let avatar = self
                .app
                .state::<AppState>()
                .store
                .lock()
                .ok()
                .and_then(|store| {
                    store
                        .setting(&format!("agent.avatar.{}", target.id.0))
                        .ok()
                        .flatten()
                })
                .unwrap_or_default();
            self.event_context.emitir(
                &self.app,
                RunEvent::Agent {
                    id: target.id.0.clone(),
                    name: target.name.clone(),
                    avatar,
                    model: target.model.clone(),
                    tool: target.tool,
                    role: target
                        .role
                        .split("\n\nSiga estas instruções de skill")
                        .next()
                        .unwrap_or(&target.role)
                        .trim()
                        .to_string(),
                },
                None,
            );
        }

        let subagent_run_id = format!(
            "sub-{}-{}",
            target.id.0,
            SUBAGENT_RUN_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let sub_cancel = Arc::new(AtomicBool::new(self.cancel.load(Ordering::Relaxed)));
        if let Ok(mut map) = self.subagent_cancels.lock() {
            map.insert(subagent_run_id.clone(), Arc::clone(&sub_cancel));
        }
        self.event_context.emitir(
            &self.app,
            RunEvent::SubagentStatus {
                subagent_run_id: subagent_run_id.clone(),
                parent_agent_id: parent.id.0.clone(),
                agent_id: target.id.0.clone(),
                agent_name: target.name.clone(),
                task: task.to_string(),
                status: "running".to_string(),
            },
            None,
        );

        let prompt = match context {
            Some(ctx) => format!(
                "Delegação de @{}:\n\n## Tarefa\n{}\n\n## Contexto\n{}",
                parent.name, task, ctx
            ),
            None => format!("Delegação de @{}:\n\n## Tarefa\n{}", parent.name, task),
        };
        let request = RunRequest {
            tool,
            model: target.model.clone(),
            effort: target.effort,
            role: format!(
                "Seu nome é {}. Seu papel é: {}",
                target.name.trim(),
                target.role.trim()
            ),
            skills: target.skills.clone(),
            permission: target.permission,
            prompt,
            working_dir: self.working_dir.clone(),
            session_id: None,
            mcp_servers: self.mcp_servers.clone(),
            env_vars: self.resolved_env.env_vars.clone(),
            environment_context: self.resolved_env.environment_context.clone(),
            allow_local_disk_search: agork_core::load_project_settings(&self.working_dir)
                .allow_local_disk_search,
            cancel: Arc::clone(&sub_cancel),
        };

        let next_delegate: Arc<dyn SubagentDelegate> = Arc::new(AgorkSubagentDelegate {
            app: self.app.clone(),
            agentes: self.agentes.clone(),
            parent_map: self.parent_map.clone(),
            chat_delegation: self.chat_delegation,
            ancestors: {
                let mut ancestors = self.ancestors.clone();
                ancestors.push(parent.id.0.clone());
                ancestors
            },
            working_dir: self.working_dir.clone(),
            mcp_servers: self.mcp_servers.clone(),
            resolved_env: self.resolved_env.clone(),
            cancel: Arc::clone(&sub_cancel),
            subagent_cancels: Arc::clone(&self.subagent_cancels),
            event_context: self.event_context.clone(),
            depth: self.depth + 1,
        });
        let runners = adaptadores(&self.resolved_env, Some(next_delegate), None);
        let Some(runner) = runners.get(&tool) else {
            if let Ok(mut map) = self.subagent_cancels.lock() {
                map.remove(&subagent_run_id);
            }
            self.event_context.emitir(
                &self.app,
                RunEvent::SubagentStatus {
                    subagent_run_id,
                    parent_agent_id: parent.id.0.clone(),
                    agent_id: target.id.0.clone(),
                    agent_name: target.name.clone(),
                    task: task.to_string(),
                    status: "failed".to_string(),
                },
                None,
            );
            return Err(RunError::Protocol(format!(
                "adaptador indisponível para a ferramenta de '{}'",
                target.name
            )));
        };

        let run_result = runner.run(&request, &mut |evento| match evento {
            AgentEvent::ToolUse { name, summary } => self.event_context.emitir(
                &self.app,
                RunEvent::ToolUse {
                    call_id: None,
                    name,
                    summary,
                    status: None,
                    input: None,
                    output: None,
                    edits: Vec::new(),
                },
                None,
            ),
            AgentEvent::ToolActivity {
                call_id,
                name,
                summary,
                status,
                input,
                output,
                edits,
            } => self.event_context.emitir(
                &self.app,
                RunEvent::ToolUse {
                    call_id: Some(call_id),
                    name,
                    summary,
                    status: Some(status.as_str()),
                    input,
                    output,
                    edits,
                },
                None,
            ),
            AgentEvent::TextDelta(text) => {
                self.event_context
                    .emitir(&self.app, RunEvent::TextDelta { text }, None)
            }
            AgentEvent::Text(text) => {
                self.event_context
                    .emitir(&self.app, RunEvent::Log { text }, None)
            }
            AgentEvent::ContextWindow {
                used_tokens,
                limit_tokens,
            } => self.event_context.emitir(
                &self.app,
                RunEvent::ContextWindow {
                    used_tokens,
                    limit_tokens,
                },
                None,
            ),
            AgentEvent::Usage(uso) => self.event_context.emitir(
                &self.app,
                RunEvent::Usage {
                    input_tokens: uso.input_tokens,
                    output_tokens: uso.output_tokens,
                    tool,
                    mode: if tool == Tool::OpenCode {
                        "delta"
                    } else {
                        "snapshot"
                    },
                },
                None,
            ),
            _ => {}
        });

        if let Ok(mut map) = self.subagent_cancels.lock() {
            map.remove(&subagent_run_id);
        }
        let final_status = match &run_result {
            Ok(_) => "completed",
            Err(RunError::Cancelled) => "cancelled",
            Err(_) => "failed",
        };
        self.event_context.emitir(
            &self.app,
            RunEvent::SubagentStatus {
                subagent_run_id,
                parent_agent_id: parent.id.0.clone(),
                agent_id: target.id.0.clone(),
                agent_name: target.name.clone(),
                task: task.to_string(),
                status: final_status.to_string(),
            },
            None,
        );

        let outcome = match run_result {
            Ok(outcome) => outcome,
            Err(RunError::Cancelled) => {
                if self.cancel.load(Ordering::Relaxed) {
                    return Err(RunError::Cancelled);
                }
                return Err(RunError::Protocol(format!(
                    "subagente '{}' foi interrompido pelo usuário",
                    target.name
                )));
            }
            Err(err) => return Err(err),
        };

        if emit_agent_switch {
            // Restaura a identidade do agente pai no chat para a continuação após o retorno da tool.
            let parent_avatar = self
                .app
                .state::<AppState>()
                .store
                .lock()
                .ok()
                .and_then(|store| {
                    store
                        .setting(&format!("agent.avatar.{}", parent.id.0))
                        .ok()
                        .flatten()
                })
                .unwrap_or_default();
            self.event_context.emitir(
                &self.app,
                RunEvent::Agent {
                    id: parent.id.0.clone(),
                    name: parent.name.clone(),
                    avatar: parent_avatar,
                    model: parent.model.clone(),
                    tool: parent.tool,
                    role: parent
                        .role
                        .split("\n\nSiga estas instruções de skill")
                        .next()
                        .unwrap_or(&parent.role)
                        .trim()
                        .to_string(),
                },
                None,
            );
        }

        Ok(outcome.final_text)
    }
}

impl SubagentDelegate for AgorkSubagentDelegate {
    fn subagents_for(&self, parent_role_or_name: &str) -> Vec<SubagentSpec> {
        if self.depth >= MAX_SUBAGENT_DEPTH {
            return Vec::new();
        }
        let Some(parent) = self.resolve_parent(parent_role_or_name) else {
            return Vec::new();
        };
        self.agentes
            .iter()
            .filter(|child| {
                self.is_candidate(parent, child) && self.is_subagent_allowed(parent, child)
            })
            .map(|child| SubagentSpec {
                id: child.id.0.clone(),
                name: child.name.clone(),
                role: child
                    .role
                    .split("\n\nSiga estas instruções de skill")
                    .next()
                    .unwrap_or(&child.role)
                    .trim()
                    .to_string(),
            })
            .collect()
    }

    fn delegate(
        &self,
        parent_role_or_name: &str,
        agent_ref: &str,
        task: &str,
        context: Option<&str>,
    ) -> Result<String, RunError> {
        self.delegate_internal(parent_role_or_name, agent_ref, task, context, true)
    }

    fn delegate_parallel(
        &self,
        parent_role_or_name: &str,
        tasks: &[SubagentTaskRequest],
    ) -> Result<Vec<SubagentTaskResult>, RunError> {
        let mut results = Vec::with_capacity(tasks.len());
        for chunk in tasks.chunks(MAX_PARALLEL_SUBAGENTS) {
            if self.cancel.load(Ordering::Relaxed) {
                return Err(RunError::Cancelled);
            }
            let chunk_results: Vec<Result<SubagentTaskResult, RunError>> = thread::scope(|scope| {
                let handles: Vec<_> = chunk
                    .iter()
                    .map(|item| {
                        scope.spawn(move || {
                            let res = if item.isolate {
                                self.run_in_isolated_worktree(parent_role_or_name, item)
                            } else {
                                self.delegate_internal(
                                    parent_role_or_name,
                                    &item.agent_ref,
                                    &item.task,
                                    item.context.as_deref(),
                                    false,
                                )
                            };
                            match res {
                                Ok(output) => Ok(SubagentTaskResult {
                                    agent_ref: item.agent_ref.clone(),
                                    task: item.task.clone(),
                                    status: "completed".to_string(),
                                    output,
                                }),
                                Err(RunError::Cancelled) => Err(RunError::Cancelled),
                                Err(err) => Ok(SubagentTaskResult {
                                    agent_ref: item.agent_ref.clone(),
                                    task: item.task.clone(),
                                    status: "failed".to_string(),
                                    output: err.to_string(),
                                }),
                            }
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| {
                        h.join().unwrap_or_else(|_| {
                            Err(RunError::Protocol(
                                "thread do subagente encerrou inesperadamente".to_string(),
                            ))
                        })
                    })
                    .collect()
            });
            for res in chunk_results {
                results.push(res?);
            }
        }
        Ok(results)
    }

    fn manage_worktree(&self, action: &str, worktree_path: &str) -> Result<String, RunError> {
        let wt = PathBuf::from(worktree_path);
        let temp_dir = std::env::temp_dir();
        let file_name = wt.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !wt.starts_with(&temp_dir) || !file_name.starts_with("agork-wt-") {
            return Err(RunError::Protocol(format!(
                "caminho de worktree inválido ou fora do escopo permitido: {worktree_path}"
            )));
        }
        if !wt.exists() {
            return Err(RunError::Protocol(format!(
                "worktree não encontrada: {worktree_path}"
            )));
        }

        match action {
            "discard" => {
                let out = std::process::Command::new("git")
                    .arg("-C")
                    .arg(&self.working_dir)
                    .args(["worktree", "remove", "--force"])
                    .arg(&wt)
                    .output()
                    .map_err(|e| RunError::Protocol(format!("falha ao executar git: {e}")))?;
                if !out.status.success() {
                    return Err(RunError::Protocol(format!(
                        "falha ao remover worktree: {}",
                        String::from_utf8_lossy(&out.stderr).trim()
                    )));
                }
                Ok(format!("Worktree `{worktree_path}` descartada e removida."))
            }
            "apply" => {
                // Copia arquivos untracked novos da worktree para o workspace principal.
                let untracked = std::process::Command::new("git")
                    .arg("-C")
                    .arg(&wt)
                    .args(["ls-files", "--others", "--exclude-standard"])
                    .output()
                    .ok()
                    .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
                    .unwrap_or_default();
                let mut copied = 0usize;
                for rel in untracked.lines().map(str::trim).filter(|l| !l.is_empty()) {
                    let src = wt.join(rel);
                    let dst = self.working_dir.join(rel);
                    if let Some(parent_dir) = dst.parent() {
                        let _ = fs::create_dir_all(parent_dir);
                    }
                    if fs::copy(&src, &dst).is_ok() {
                        copied += 1;
                    }
                }

                // Gera e aplica o diff dos arquivos rastreados.
                let diff = std::process::Command::new("git")
                    .arg("-C")
                    .arg(&wt)
                    .args(["diff", "HEAD"])
                    .output()
                    .map_err(|e| RunError::Protocol(format!("falha ao gerar diff: {e}")))?;
                if !diff.stdout.is_empty() {
                    let mut child = std::process::Command::new("git")
                        .arg("-C")
                        .arg(&self.working_dir)
                        .args(["apply", "--3way", "-"])
                        .stdin(std::process::Stdio::piped())
                        .stdout(std::process::Stdio::piped())
                        .stderr(std::process::Stdio::piped())
                        .spawn()
                        .map_err(|e| {
                            RunError::Protocol(format!("falha ao iniciar git apply: {e}"))
                        })?;
                    if let Some(mut stdin) = child.stdin.take() {
                        use std::io::Write;
                        let _ = stdin.write_all(&diff.stdout);
                    }
                    let apply_out = child.wait_with_output().map_err(|e| {
                        RunError::Protocol(format!("falha ao aguardar git apply: {e}"))
                    })?;
                    if !apply_out.status.success() {
                        return Err(RunError::Protocol(format!(
                            "conflito ao aplicar patch da worktree (worktree preservada em `{worktree_path}`): {}",
                            String::from_utf8_lossy(&apply_out.stderr).trim()
                        )));
                    }
                }

                let _ = std::process::Command::new("git")
                    .arg("-C")
                    .arg(&self.working_dir)
                    .args(["worktree", "remove", "--force"])
                    .arg(&wt)
                    .output();
                Ok(format!(
                    "Alterações da worktree `{worktree_path}` aplicadas no workspace principal ({copied} arquivo(s) novo(s) copiado(s)) e worktree removida."
                ))
            }
            _ => Err(RunError::Protocol(format!(
                "ação inválida para manage_subagent_worktree: '{action}' (use 'apply' ou 'discard')"
            ))),
        }
    }
}

/// Adaptadores disponíveis. DeepSeek ainda aguarda a integração de provedor prevista no plano.
fn adaptadores(
    resolved_env: &crate::vault_env::ResolvedRunEnvironment,
    subagent_delegate: Option<Arc<dyn SubagentDelegate>>,
    sudo_approver: Option<Arc<dyn agork_core::runner::SudoApprover>>,
) -> HashMap<Tool, Arc<dyn AgentRunner>> {
    let mut mapa: HashMap<Tool, Arc<dyn AgentRunner>> = HashMap::new();
    mapa.insert(
        Tool::ClaudeCode,
        Arc::from(crate::vault_env::EnvironmentRunner::wrap(
            Box::new(ClaudeCodeRunner),
            resolved_env,
        )),
    );
    mapa.insert(
        Tool::Codex,
        Arc::from(crate::vault_env::EnvironmentRunner::wrap(
            Box::new(CodexRunner),
            resolved_env,
        )),
    );
    mapa.insert(
        Tool::Antigravity,
        Arc::from(crate::vault_env::EnvironmentRunner::wrap(
            Box::new(AntigravityRunner),
            resolved_env,
        )),
    );
    mapa.insert(
        Tool::OpenCode,
        Arc::from(crate::vault_env::EnvironmentRunner::wrap(
            Box::new(OpenCodeRunner),
            resolved_env,
        )),
    );
    let mut openai_runner = match subagent_delegate {
        Some(delegate) => OpenAiCompatibleRunner::with_subagent_delegate(delegate),
        None => OpenAiCompatibleRunner::default(),
    };
    if let Some(approver) = sudo_approver {
        openai_runner = openai_runner.with_sudo_approver(approver);
    }
    mapa.insert(
        Tool::OpenAiCompatible,
        Arc::from(crate::vault_env::EnvironmentRunner::wrap(
            Box::new(openai_runner),
            resolved_env,
        )),
    );
    mapa
}

/// Inicia a execução numa thread e devolve o lado do comando.
///
/// Quem chama deve segurar o lock de `AppState::run` até guardar a sessão devolvida: assim a
/// thread, ao terminar, só limpa o estado depois que a sessão foi registrada.
pub fn iniciar(app: AppHandle, config: RunConfig) -> RunSession {
    let RunConfig {
        pedido,
        workflow,
        agentes,
        pasta_de_trabalho,
        worktree_root,
        thread_id,
        run_id,
        mcp_servers,
        resolved_env,
        remover_pasta_de_trabalho,
    } = config;
    let (decisoes_tx, decisoes_rx) = mpsc::channel::<ApprovalDecision>();
    let cancelar_flag = Arc::new(AtomicBool::new(false));
    let subagent_cancels = Arc::new(std::sync::Mutex::new(HashMap::new()));
    let esperando = Arc::new(AtomicBool::new(false));
    let pending_approval_id = Arc::new(std::sync::Mutex::new(None));

    let sessao = RunSession {
        decisoes: decisoes_tx,
        cancelar_flag: cancelar_flag.clone(),
        subagent_cancels: subagent_cancels.clone(),
        esperando: esperando.clone(),
        pending_approval_id: pending_approval_id.clone(),
    };

    thread::spawn(move || {
        let thread_id = thread_id;
        let event_context = EventContext {
            run_id: run_id.clone(),
            thread_id: thread_id.clone(),
            sequence: Arc::new(AtomicU64::new(0)),
            node_id: Arc::new(std::sync::Mutex::new(None)),
            pending_delta: Arc::new(std::sync::Mutex::new(PendingDelta {
                text: String::new(),
                node_id: None,
                last_flush: std::time::Instant::now()
                    .checked_sub(std::time::Duration::from_millis(64))
                    .unwrap_or_else(std::time::Instant::now),
            })),
        };
        let started_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
        let mut registro = agork_store::RunRecord {
            id: run_id.clone(),
            workflow_id: workflow.id.clone(),
            workflow_name: workflow.name.clone(),
            project_root: pasta_de_trabalho.display().to_string(),
            request_text: pedido.clone(),
            status: "running".into(),
            steps: 0,
            sessions: HashMap::new(),
            warnings: Vec::new(),
            error: None,
            started_at,
            finished_at: None,
        };
        if salvar_registro_run(&app, &registro).is_err() {
            if let Ok(mut runs) = app.state::<AppState>().runs.lock() {
                runs.remove(&event_context.run_id);
            }
            event_context.emitir(
                &app,
                RunEvent::Done {
                    status: StatusFinal::Failed,
                    error: Some(ErroApp::new(
                        "run.persistence_failed",
                        "não foi possível registrar a execução no histórico local",
                    )),
                    warnings: Vec::new(),
                    text: "Execução não iniciada: falha ao gravar o estado no histórico local"
                        .into(),
                    changes: Vec::new(),
                },
                None,
            );
            crate::artifact_run::encerrar(
                &app,
                &event_context.run_id,
                StatusFinal::Failed,
                &[],
                None,
                "",
            );
            crate::quality_fix::notify_fix_finished(
                &event_context.run_id,
                StatusFinal::Failed,
                &[],
                0,
                0,
                Some("Falha ao registrar a execução.".into()),
                "",
            );
            return;
        }
        // Execuções na mesma árvore aguardam a anterior terminar. Assim, cada captura parte
        // do estado deixado pela execução precedente, inclusive alterações já existentes.
        let _workspace =
            match run_snapshots::WorkspaceLease::acquire(&pasta_de_trabalho, &cancelar_flag) {
                Ok(Some(lease)) => lease,
                result => {
                    let error = result
                        .err()
                        .map(|message| ErroApp::new("run.workspace_failed", message));
                    let cancelled = error.is_none();
                    let erro_artifact = error.clone();
                    registro.status = if cancelled { "cancelled" } else { "failed" }.into();
                    registro.finished_at = Some(started_at);
                    let _ = salvar_registro_run(&app, &registro);
                    if let Ok(mut runs) = app.state::<AppState>().runs.lock() {
                        runs.remove(&event_context.run_id);
                    }
                    event_context.emitir(
                        &app,
                        RunEvent::Done {
                            status: if cancelled {
                                StatusFinal::Cancelled
                            } else {
                                StatusFinal::Failed
                            },
                            error,
                            warnings: Vec::new(),
                            text: String::new(),
                            changes: Vec::new(),
                        },
                        None,
                    );
                    crate::artifact_run::encerrar(
                        &app,
                        &event_context.run_id,
                        if cancelled {
                            StatusFinal::Cancelled
                        } else {
                            StatusFinal::Failed
                        },
                        &[],
                        erro_artifact,
                        "",
                    );
                    crate::quality_fix::notify_fix_finished(
                        &event_context.run_id,
                        if cancelled {
                            StatusFinal::Cancelled
                        } else {
                            StatusFinal::Failed
                        },
                        &[],
                        0,
                        0,
                        None,
                        "",
                    );
                    return;
                }
            };
        let before = run_snapshots::capture(&pasta_de_trabalho);
        let todos_agentes: Vec<Agent> = app
            .state::<AppState>()
            .store
            .lock()
            .ok()
            .and_then(|store| store.list_agents().ok())
            .filter(|list| !list.is_empty())
            .unwrap_or_else(|| agentes.clone());
        let parent_map: HashMap<String, String> = app
            .state::<AppState>()
            .store
            .lock()
            .ok()
            .map(|store| {
                todos_agentes
                    .iter()
                    .filter_map(|a| {
                        store
                            .setting(&format!("agent.parent.{}", a.id.0))
                            .ok()
                            .flatten()
                            .filter(|v| !v.trim().is_empty())
                            .map(|pid| (a.id.0.clone(), pid))
                    })
                    .collect()
            })
            .unwrap_or_default();
        // Passa todos os agentes disponíveis ao delegador sem colocá-los no workflow (#91).
        let subagent_delegate: Arc<dyn SubagentDelegate> = Arc::new(AgorkSubagentDelegate {
            app: app.clone(),
            agentes: todos_agentes,
            parent_map,
            chat_delegation: workflow.nodes.iter().any(|node| node.id.0 == "chat-agent"),
            ancestors: Vec::new(),
            working_dir: pasta_de_trabalho.clone(),
            mcp_servers: mcp_servers.clone(),
            resolved_env: resolved_env.clone(),
            cancel: Arc::clone(&cancelar_flag),
            subagent_cancels: Arc::clone(&subagent_cancels),
            event_context: event_context.clone(),
            depth: 0,
        });
        // `sudo` só no chat e no Linux; workflows e subagentes seguem bloqueados.
        let sudo_approver: Option<Arc<dyn agork_core::runner::SudoApprover>> =
            (cfg!(target_os = "linux") && workflow.nodes.iter().any(|no| no.id.0 == "chat-agent"))
                .then(|| {
                    Arc::new(crate::sudo_prompt::TauriSudoApprover { app: app.clone() })
                        as Arc<dyn agork_core::runner::SudoApprover>
                });
        let mapa = adaptadores(&resolved_env, Some(subagent_delegate), sudo_approver);
        let agent_node_ids = workflow
            .nodes
            .iter()
            .filter(|no| matches!(no.kind, agork_core::NodeKind::Agent { .. }))
            .map(|no| no.id.0.clone())
            .collect();
        let mut gate = ChannelGate {
            app: app.clone(),
            decisoes: decisoes_rx,
            esperando,
            agent_node_ids,
            event_context: event_context.clone(),
            pending_approval_id,
        };
        let mut uso_execucao = agork_cloud::UsageAccumulator::default();
        let mut resposta = UltimaResposta::default();
        let mut ao_evento = |evento: EngineEvent| {
            resposta.registrar(&evento);
            match &evento {
                EngineEvent::TaskUpdated {
                    batch_id,
                    task_id,
                    title,
                    description,
                    context,
                    agent_id,
                    agent_name,
                    status,
                    progress,
                    closing_log,
                } => event_context.emitir(
                    &app,
                    RunEvent::TaskUpdate {
                        batch_id: batch_id.clone(),
                        thread_id: thread_id.clone(),
                        task_id: task_id.clone(),
                        title: title.clone(),
                        description: description.clone(),
                        context: context.clone(),
                        agent_id: agent_id.clone(),
                        agent_name: agent_name.clone(),
                        status: status.clone(),
                        progress: *progress,
                        closing_log: closing_log.clone(),
                    },
                    None,
                ),
                EngineEvent::NodeStarted(id) => {
                    let agent = workflow
                        .nodes
                        .iter()
                        .find(|no| &no.id == id)
                        .and_then(|no| match &no.kind {
                            agork_core::NodeKind::Agent {
                                agent: agent_id, ..
                            } => agentes.iter().find(|a| &a.id == agent_id),
                            agork_core::NodeKind::HumanApproval => None,
                        })
                        .or_else(|| agente_do_no(id, &agentes));
                    if let Ok(mut active) = event_context.node_id.lock() {
                        *active = Some(id.0.clone());
                    }
                    event_context.emitir(
                        &app,
                        RunEvent::NodeStarted {
                            node_id: id.0.clone(),
                            agent_id: agent.map(|agent| agent.id.0.clone()),
                        },
                        Some(&id.0),
                    );
                    if let Some(agent) = agent {
                        let avatar = app
                            .state::<AppState>()
                            .store
                            .lock()
                            .ok()
                            .and_then(|store| {
                                store
                                    .setting(&format!("agent.avatar.{}", agent.id.0))
                                    .ok()
                                    .flatten()
                            })
                            .unwrap_or_default();
                        event_context.emitir(
                            &app,
                            RunEvent::Agent {
                                id: agent.id.0.clone(),
                                name: agent.name.clone(),
                                avatar,
                                model: agent.model.clone(),
                                tool: agent.tool,
                                role: agent
                                    .role
                                    .split("\n\nSiga estas instruções de skill")
                                    .next()
                                    .unwrap_or(&agent.role)
                                    .trim()
                                    .to_string(),
                            },
                            Some(&id.0),
                        );
                    }
                }
                EngineEvent::NodeFinished(id) => {
                    registro.steps = registro.steps.saturating_add(1);
                    let _ = salvar_registro_run(&app, &registro);
                    event_context.emitir(
                        &app,
                        RunEvent::NodeFinished {
                            node_id: id.0.clone(),
                        },
                        Some(&id.0),
                    );
                    if let Ok(mut active) = event_context.node_id.lock() {
                        if active.as_deref() == Some(id.0.as_str()) {
                            *active = None;
                        }
                    }
                }
                EngineEvent::WaitingTasksRelease => {}
                _ => {}
            }
            match &evento {
                EngineEvent::Agent(AgentEvent::ToolUse { name, summary }) => event_context.emitir(
                    &app,
                    RunEvent::ToolUse {
                        call_id: None,
                        name: name.clone(),
                        summary: summary.clone(),
                        status: None,
                        input: None,
                        output: None,
                        edits: Vec::new(),
                    },
                    None,
                ),
                EngineEvent::Agent(AgentEvent::ToolActivity {
                    call_id,
                    name,
                    summary,
                    status,
                    input,
                    output,
                    edits,
                }) => event_context.emitir(
                    &app,
                    RunEvent::ToolUse {
                        call_id: Some(call_id.clone()),
                        name: name.clone(),
                        summary: summary.clone(),
                        status: Some(status.as_str()),
                        input: input.clone(),
                        output: output.clone(),
                        edits: edits.clone(),
                    },
                    None,
                ),
                EngineEvent::Agent(AgentEvent::TextDelta(text)) => {
                    event_context.emitir(&app, RunEvent::TextDelta { text: text.clone() }, None)
                }
                EngineEvent::Agent(AgentEvent::ContextWindow {
                    used_tokens,
                    limit_tokens,
                }) => event_context.emitir(
                    &app,
                    RunEvent::ContextWindow {
                        used_tokens: *used_tokens,
                        limit_tokens: *limit_tokens,
                    },
                    None,
                ),
                EngineEvent::Usage { tool, usage: uso } => {
                    // Apenas contadores numéricos são guardados para o envio ao agork-server (#117).
                    uso_execucao.record(
                        tool.as_str(),
                        uso.input_tokens,
                        uso.output_tokens,
                        *tool == Tool::OpenCode,
                    );
                    event_context.emitir(
                        &app,
                        RunEvent::Usage {
                            input_tokens: uso.input_tokens,
                            output_tokens: uso.output_tokens,
                            tool: *tool,
                            mode: if *tool == Tool::OpenCode {
                                "delta"
                            } else {
                                "snapshot"
                            },
                        },
                        None,
                    )
                }
                _ => {
                    if let Some(evento) = evento_do_historico(&evento) {
                        event_context.emitir(&app, evento, None);
                    }
                }
            }
        };
        let resultado = run_workflow(
            &workflow,
            &agentes,
            &pedido,
            &pasta_de_trabalho,
            &mcp_servers,
            &mapa,
            &mut gate,
            cancelar_flag,
            &mut ao_evento,
        );
        let totais_de_uso: Vec<(String, String, u64, u64)> = uso_execucao
            .totals()
            .into_iter()
            .map(|(tool, entrada, saida)| {
                let modelo = agentes
                    .iter()
                    .find(|a| a.tool.is_some_and(|t| t.as_str() == tool))
                    .map(|a| a.model.clone())
                    .unwrap_or_default();
                (tool, modelo, entrada, saida)
            })
            .collect();
        let fix_input = totais_de_uso.iter().map(|(_, _, input, _)| *input).sum();
        let fix_output = totais_de_uso.iter().map(|(_, _, _, output)| *output).sum();
        crate::cloud::enviar_uso_da_execucao(
            app.clone(),
            event_context.run_id.clone(),
            totais_de_uso,
        );
        registro.status = match &resultado.outcome {
            RunState::Completed => "completed".into(),
            RunState::Cancelled => "cancelled".into(),
            RunState::Failed(_) => "failed".into(),
        };
        registro.steps = resultado.steps;
        registro.sessions = resultado
            .sessions
            .iter()
            .map(|(k, v)| (k.0.clone(), v.clone()))
            .collect();
        registro.warnings = resultado.warnings.clone();
        registro.error = match &resultado.outcome {
            RunState::Failed(err) => Some(err.to_string()),
            _ => None,
        };
        registro.finished_at = Some(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0)),
        );
        let falha_persistencia_final = salvar_registro_run(&app, &registro).is_err();
        let mut fim = evento_de_fim(&resultado, &agentes);
        if let RunEvent::Done {
            changes, warnings, ..
        } = &mut fim
        {
            match before.and_then(run_snapshots::finish) {
                Ok((antes, depois)) => {
                    *changes = comparar_arquivos(antes, depois);
                    for change in changes.iter_mut() {
                        proteger_alteracao_sensivel(change, &resolved_env.secret_values);
                    }
                    if let Some(root) = &worktree_root {
                        for change in changes {
                            change.workspace_root = Some(root.to_string_lossy().into_owned());
                        }
                    }
                }
                Err(error) => warnings.push(format!(
                    "Não foi possível registrar as alterações desta execução: {error}"
                )),
            }
            if falha_persistencia_final {
                warnings.push(
                    "O resultado terminou, mas não foi possível salvá-lo no histórico local."
                        .into(),
                );
            }
        }

        // Conversas diretas guardam imagens geradas no workspace persistente do agente.

        if remover_pasta_de_trabalho {
            let _ = fs::remove_dir_all(&pasta_de_trabalho);
        }

        // Limpa a sessão antes de avisar o fim, para que um novo pedido já seja aceito.
        if let Ok(mut runs) = app.state::<AppState>().runs.lock() {
            runs.remove(&event_context.run_id);
        }
        let fix_result = match &fim {
            RunEvent::Done {
                status,
                changes,
                error,
                ..
            } => Some((*status, changes.clone(), error.clone())),
            _ => None,
        };
        event_context.emitir(&app, fim, None);
        if let Some((status, changes, error)) = fix_result {
            crate::artifact_run::encerrar(
                &app,
                &event_context.run_id,
                status,
                &changes,
                error.clone(),
                resposta.texto(),
            );
            crate::quality_fix::notify_fix_finished(
                &event_context.run_id,
                status,
                &changes,
                fix_input,
                fix_output,
                error.map(|erro| erro.to_string()),
                resposta.texto(),
            );
        }
    });

    sessao
}

fn salvar_registro_run(app: &AppHandle, registro: &agork_store::RunRecord) -> Result<(), ()> {
    let state = app.state::<AppState>();
    let store = state.store.lock().map_err(|_| ())?;
    store.save_run(registro).map_err(|_| ())
}

fn comparar_arquivos(
    before: BTreeMap<String, String>,
    after: BTreeMap<String, String>,
) -> Vec<FileChange> {
    let paths: std::collections::BTreeSet<_> = before.keys().chain(after.keys()).cloned().collect();
    paths
        .into_iter()
        .filter_map(|path| {
            let original = before.get(&path).cloned();
            let updated = after.get(&path).cloned();
            if original == updated {
                return None;
            }
            let (additions, deletions) = agork_core::diff_patch::count_line_changes(
                original.as_deref().unwrap_or_default(),
                updated.as_deref().unwrap_or_default(),
            );
            Some(FileChange {
                path,
                workspace_root: None,
                original,
                updated,
                additions,
                deletions,
                redacted: false,
            })
        })
        .collect()
}

fn proteger_alteracao_sensivel(change: &mut FileChange, secrets: &[String]) {
    let name = change
        .path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let env = name == ".env" || name.starts_with(".env.");
    for text in [&mut change.original, &mut change.updated]
        .into_iter()
        .flatten()
    {
        let mut clean = text.clone();
        if env {
            clean = clean
                .lines()
                .filter_map(|line| {
                    let (key, _) = line.trim_start().split_once('=')?;
                    let key = key.strip_prefix("export ").unwrap_or(key).trim();
                    (!key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
                        .then(|| format!("{key}=***"))
                })
                .collect::<Vec<_>>()
                .join("\n");
            change.redacted = true;
        } else {
            for secret in secrets.iter().filter(|s| !s.is_empty()) {
                clean = clean.replace(secret, "***");
            }
            clean = agork_adapters::tool_sanitize::redact_common_secrets(&clean);
            change.redacted |= clean != *text;
        }
        *text = clean;
    }
}

/// Agente de um nó do workflow montado pela interface: `agente-<n>` no fluxo sequencial,
/// `chat-agent` na conversa com um agente.
fn agente_do_no<'a>(id: &NodeId, agentes: &'a [Agent]) -> Option<&'a Agent> {
    id.0.strip_prefix("agente-")
        .and_then(|valor| valor.parse::<usize>().ok())
        .and_then(|indice| agentes.get(indice))
        .or_else(|| {
            matches!(
                id.0.as_str(),
                "agente-executor" | "agente-tarefas" | "agente-fechamento" | "chat-agent"
            )
            .then(|| agentes.first())
            .flatten()
        })
}

/// Linha do histórico, ou `None` quando o evento não precisa aparecer.
fn evento_do_historico(evento: &EngineEvent) -> Option<RunEvent> {
    match evento {
        EngineEvent::WaitingApproval(_) => Some(RunEvent::aviso(
            "run.waiting_approval",
            "Plano aguardando sua aprovação",
            &[],
        )),
        EngineEvent::Agent(AgentEvent::Text(texto)) => Some(RunEvent::Log {
            text: texto.clone(),
        }),
        // Limite e erro vêm da ferramenta, no idioma dela; só a moldura é do Agork.
        EngineEvent::Agent(AgentEvent::Limit { message }) => Some(RunEvent::aviso(
            "run.agent_limit",
            format!("⚠ {message}"),
            &[("message", message)],
        )),
        EngineEvent::Agent(AgentEvent::Error(erro)) => Some(RunEvent::aviso(
            "run.agent_error",
            format!("✖ {erro}"),
            &[("message", erro)],
        )),
        EngineEvent::NodeStarted(_)
        | EngineEvent::Usage { .. }
        | EngineEvent::WaitingTasksRelease
        | EngineEvent::Agent(_)
        | EngineEvent::TaskUpdated { .. }
        | EngineEvent::NodeFinished(_)
        | EngineEvent::Finished
        | EngineEvent::Cancelled
        | EngineEvent::Failed(_) => None,
    }
}

/// Evento de fim, com o motivo da falha em código.
/// O que o agente escreveu depois da última ferramenta: a explicação final da execução.
#[derive(Default)]
struct UltimaResposta {
    completo: String,
    parcial: String,
    nova: bool,
}

impl UltimaResposta {
    fn registrar(&mut self, evento: &EngineEvent) {
        let (texto, completo) = match evento {
            EngineEvent::Agent(AgentEvent::Text(texto)) => (texto, true),
            EngineEvent::Agent(AgentEvent::TextDelta(texto)) => (texto, false),
            EngineEvent::Agent(AgentEvent::ToolUse { .. } | AgentEvent::ToolActivity { .. }) => {
                self.nova = true;
                return;
            }
            _ => return,
        };
        if std::mem::take(&mut self.nova) {
            self.completo.clear();
            self.parcial.clear();
        }
        if completo {
            if !self.completo.is_empty() {
                self.completo.push('\n');
            }
            self.completo.push_str(texto);
        } else {
            self.parcial.push_str(texto);
        }
    }

    fn texto(&self) -> &str {
        if self.completo.trim().is_empty() {
            &self.parcial
        } else {
            &self.completo
        }
    }
}

fn evento_de_fim(resultado: &WorkflowRun, agentes: &[Agent]) -> RunEvent {
    let (status, error, base) = match &resultado.outcome {
        RunState::Completed => (
            StatusFinal::Completed,
            None,
            "Execução concluída".to_string(),
        ),
        RunState::Cancelled => (
            StatusFinal::Cancelled,
            None,
            "Execução cancelada".to_string(),
        ),
        RunState::Failed(erro) => (
            StatusFinal::Failed,
            Some(erro_da_execucao(erro, agentes)),
            format!("Execução falhou: {erro}"),
        ),
    };
    let text = if resultado.warnings.is_empty() {
        base
    } else {
        format!("{base} (avisos: {})", resultado.warnings.join("; "))
    };
    RunEvent::Done {
        status,
        error,
        warnings: resultado.warnings.clone(),
        text,
        changes: Vec::new(),
    }
}

/// Motivo da falha da execução em código. Nós aparecem pelo nome do agente quando possível.
fn erro_da_execucao(erro: &EngineError, agentes: &[Agent]) -> ErroApp {
    let mensagem = erro.to_string();
    let nome_do_no = |id: &NodeId| {
        agente_do_no(id, agentes).map_or_else(|| id.0.clone(), |agente| agente.name.clone())
    };
    match erro {
        EngineError::Invalid(pendencias) => erro_das_pendencias(pendencias, agentes),
        EngineError::NoStartNode => ErroApp::new("engine.no_start_node", mensagem),
        EngineError::RunnerMissing(tool) => {
            ErroApp::new("engine.runner_missing", mensagem).param("tool", tool)
        }
        EngineError::Run { node, error } => ErroApp::new("engine.agent_failed", mensagem)
            .param("name", nome_do_no(node))
            .causa(ErroApp::from(error)),
        // No fluxo sequencial, o laço com limite é a volta da reprovação do plano.
        EngineError::LimitReached {
            from, max_loops, ..
        } if from.0 == "aprovacao" => {
            ErroApp::new("engine.plan_rejected_limit", mensagem).param("max", max_loops)
        }
        EngineError::LimitReached {
            from,
            to,
            max_loops,
        } => ErroApp::new("engine.loop_limit", mensagem)
            .param("from", nome_do_no(from))
            .param("to", nome_do_no(to))
            .param("max", max_loops),
        EngineError::TooManySteps { limit } => {
            ErroApp::new("engine.too_many_steps", mensagem).param("limit", limit)
        }
        EngineError::AmbiguousEdge { from } => {
            ErroApp::new("engine.ambiguous_edge", mensagem).param("node", nome_do_no(from))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversa_oferece_agentes_sem_alterar_relacoes_do_workflow() {
        let parents = HashMap::from([("filho".to_string(), "pai".to_string())]);
        assert!(delegation_candidate("pai", "livre", &parents, true, &[]));
        assert!(!delegation_candidate("pai", "livre", &parents, false, &[]));
        assert!(delegation_candidate("pai", "filho", &parents, false, &[]));
        assert!(!delegation_candidate("pai", "pai", &parents, true, &[]));
        assert!(!delegation_candidate(
            "filho",
            "pai",
            &parents,
            true,
            &["pai".into()]
        ));
        assert!(subagent_environment_allowed(
            Some(r#"["dev"]"#),
            Some("dev")
        ));
        assert!(!subagent_environment_allowed(
            Some(r#"["prod"]"#),
            Some("dev")
        ));
        assert!(!subagent_environment_allowed(Some(r#"["prod"]"#), None));
        assert!(!subagent_environment_allowed(Some("inválido"), Some("dev")));
        assert!(subagent_environment_allowed(None, None));
    }

    #[test]
    fn conta_edicoes_distantes_sem_incluir_linhas_iguais() {
        let old: Vec<_> = (0..200).map(|i| format!("linha {i}")).collect();
        let mut new = old.clone();
        new[4] = "nova 4".into();
        new[189] = "nova 189".into();
        let changes = comparar_arquivos(
            [("a.rs".into(), old.join("\n"))].into(),
            [("a.rs".into(), new.join("\n"))].into(),
        );
        assert_eq!((changes[0].additions, changes[0].deletions), (2, 2));
    }

    #[test]
    fn historico_oculta_valores_env_e_segredos_conhecidos() {
        let mut change = FileChange {
            path: ".env".into(),
            workspace_root: None,
            original: Some("TOKEN=valor-antigo\n# comentario secreto".into()),
            updated: Some("TOKEN=valor-novo".into()),
            additions: 1,
            deletions: 1,
            redacted: false,
        };
        proteger_alteracao_sensivel(&mut change, &[]);
        assert!(change.redacted);
        assert_eq!(change.original.as_deref(), Some("TOKEN=***"));
        assert_eq!(change.updated.as_deref(), Some("TOKEN=***"));
        change.path = "config.txt".into();
        change.updated = Some("valor privado aqui".into());
        change.redacted = false;
        proteger_alteracao_sensivel(&mut change, &["valor privado".into()]);
        assert!(change.redacted);
        assert_eq!(change.updated.as_deref(), Some("*** aqui"));
    }
    use agork_core::RunError;

    fn resultado(outcome: RunState, warnings: Vec<String>) -> WorkflowRun {
        WorkflowRun {
            outcome,
            sessions: HashMap::new(),
            steps: 0,
            warnings,
        }
    }

    #[test]
    fn envelope_preserva_evento_e_acrescenta_correlacao_versionada() {
        let payload = envelopar(
            RunEvent::TextDelta { text: "abc".into() },
            "run-1",
            "thread-1",
            7,
            Some("node-2".into()),
        )
        .expect("serializa envelope");

        assert_eq!(payload["kind"], "text-delta");
        assert_eq!(payload["text"], "abc");
        assert_eq!(payload["schemaVersion"], 1);
        assert_eq!(payload["runId"], "run-1");
        assert_eq!(payload["threadId"], "thread-1");
        assert_eq!(payload["sequence"], 7);
        assert_eq!(payload["nodeId"], "node-2");
    }

    #[test]
    fn worktrees_de_subagentes_sao_unicas_e_falhas_nao_usam_raiz() {
        let temp = std::env::temp_dir().join(format!("agork-wt-test-{}", uuid::Uuid::new_v4()));
        let repo = temp.join("repo");
        std::fs::create_dir_all(&repo).expect("cria pasta temporária");
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .env("GIT_AUTHOR_NAME", "Test")
                .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
                .env("GIT_COMMITTER_NAME", "Test")
                .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
                .args(args)
                .output()
                .expect("git")
        };
        assert!(git(&["init"]).status.success());
        let tree = git(&["write-tree"]);
        assert!(tree.status.success());
        let tree = String::from_utf8(tree.stdout).expect("árvore");
        let commit = git(&["commit-tree", tree.trim(), "-m", "fixture"]);
        assert!(commit.status.success());
        let commit = String::from_utf8(commit.stdout).expect("commit");
        assert!(git(&["update-ref", "HEAD", commit.trim()]).status.success());
        let first = criar_worktree_subagente(&repo, &temp).expect("primeira");
        let second = criar_worktree_subagente(&repo, &temp).expect("segunda");
        assert_ne!(first, second);
        assert_ne!(first, repo);
        assert_eq!(
            run_snapshots::registered_worktree(&repo, &first).expect("registrada"),
            first.canonicalize().expect("canônica")
        );
        assert!(run_snapshots::registered_worktree(&repo, &temp).is_err());
        let snapshot = run_snapshots::capture(&first).expect("captura worktree");
        std::fs::write(first.join("arquivo.txt"), "isolado").expect("edita worktree");
        let (_, after) = run_snapshots::finish(snapshot).expect("diff da worktree");
        assert_eq!(
            after.get("arquivo.txt").map(String::as_str),
            Some("isolado")
        );
        assert!(!repo.join("arquivo.txt").exists());
        std::fs::remove_file(first.join("arquivo.txt")).expect("limpa fixture");
        assert!(criar_worktree_subagente(&temp.join("inexistente"), &temp).is_err());
        for path in [&first, &second] {
            assert!(
                git(&["worktree", "remove", path.to_str().expect("caminho")])
                    .status
                    .success()
            );
        }
        std::fs::remove_dir_all(temp).expect("limpa fixture");
    }

    #[test]
    fn cancelar_por_id_preserva_outra_execucao() {
        let session = || {
            let (decisoes, _) = mpsc::channel();
            RunSession {
                decisoes,
                cancelar_flag: Arc::new(AtomicBool::new(false)),
                subagent_cancels: Arc::new(std::sync::Mutex::new(HashMap::new())),
                esperando: Arc::new(AtomicBool::new(false)),
                pending_approval_id: Arc::new(std::sync::Mutex::new(None)),
            }
        };
        let runs = HashMap::from([("a".into(), session()), ("b".into(), session())]);
        cancelar_execucao_por_id(&runs, "a");
        assert!(runs["a"].cancelar_flag.load(Ordering::SeqCst));
        assert!(!runs["b"].cancelar_flag.load(Ordering::SeqCst));
        cancelar_execucao_por_id(&runs, "inexistente");
        assert!(!runs["b"].cancelar_flag.load(Ordering::SeqCst));
    }

    #[test]
    fn ultima_resposta_fica_com_o_texto_depois_das_ferramentas() {
        let agente = |e| EngineEvent::Agent(e);
        let ferramenta = || {
            agente(AgentEvent::ToolUse {
                name: "Read".into(),
                summary: String::new(),
            })
        };
        let mut r = UltimaResposta::default();
        r.registrar(&agente(AgentEvent::Text("vou olhar".into())));
        r.registrar(&ferramenta());
        r.registrar(&agente(AgentEvent::TextDelta("não ".into())));
        r.registrar(&agente(AgentEvent::TextDelta("dá".into())));
        assert_eq!(r.texto(), "não dá");
        r.registrar(&agente(AgentEvent::Text("não dá".into())));
        r.registrar(&ferramenta());
        assert_eq!(r.texto(), "não dá");
    }

    #[test]
    fn decisao_rejeita_id_de_aprovacao_antigo_e_duplicado() {
        let (sender, receiver) = mpsc::channel();
        let sessao = RunSession {
            decisoes: sender,
            cancelar_flag: Arc::new(AtomicBool::new(false)),
            subagent_cancels: Arc::new(std::sync::Mutex::new(HashMap::new())),
            esperando: Arc::new(AtomicBool::new(true)),
            pending_approval_id: Arc::new(std::sync::Mutex::new(Some("approval-current".into()))),
        };

        let expirado = sessao
            .decidir("approval-old", ApprovalDecision::Approved)
            .expect_err("ID antigo não pode aprovar o gate atual");
        assert_eq!(expirado.code, "run.approval_expired");
        assert!(sessao.esperando.load(Ordering::SeqCst));

        sessao
            .decidir("approval-current", ApprovalDecision::Approved)
            .expect("ID atual aprova uma vez");
        assert!(matches!(
            receiver.try_recv(),
            Ok(ApprovalDecision::Approved)
        ));
        let repetida = sessao
            .decidir("approval-current", ApprovalDecision::Approved)
            .expect_err("decisão duplicada deve ser rejeitada");
        assert_eq!(repetida.code, "run.approval_expired");
    }

    #[test]
    fn plano_aguardando_vira_aviso_com_codigo() {
        let evento = evento_do_historico(&EngineEvent::WaitingApproval(NodeId("aprovacao".into())))
            .expect("aparece no histórico");
        let json = serde_json::to_value(&evento).expect("serializa");
        assert_eq!(json["kind"], "notice");
        assert_eq!(json["code"], "run.waiting_approval");
    }

    #[test]
    fn texto_do_modelo_continua_como_log() {
        let evento = evento_do_historico(&EngineEvent::Agent(AgentEvent::Text("olá".into())));
        assert_eq!(
            evento,
            Some(RunEvent::Log {
                text: "olá".into()
            })
        );
    }

    #[test]
    fn falha_do_agente_leva_nome_e_causa_da_ferramenta() {
        let agente = Agent::new("Planejador");
        let falha = RunState::Failed(EngineError::Run {
            node: NodeId("agente-0".into()),
            error: RunError::Failed {
                code: Some(2),
                stderr: "boom".into(),
            },
        });

        let json = serde_json::to_value(evento_de_fim(&resultado(falha, Vec::new()), &[agente]))
            .expect("serializa");

        assert_eq!(json["kind"], "done");
        assert_eq!(json["status"], "failed");
        assert_eq!(json["error"]["code"], "engine.agent_failed");
        assert_eq!(json["error"]["params"]["name"], "Planejador");
        assert_eq!(json["error"]["cause"]["code"], "tool.exit_code");
        assert_eq!(json["error"]["cause"]["params"]["code"], "2");
        assert!(json["text"]
            .as_str()
            .unwrap_or("")
            .starts_with("Execução falhou"));
    }

    #[test]
    fn limite_de_reprovacoes_do_plano_tem_codigo_proprio() {
        let falha = RunState::Failed(EngineError::LimitReached {
            from: NodeId("aprovacao".into()),
            to: NodeId("agente-0".into()),
            max_loops: 3,
        });
        let RunEvent::Done {
            error: Some(erro), ..
        } = evento_de_fim(&resultado(falha, Vec::new()), &[])
        else {
            panic!("esperava fim com erro");
        };
        assert_eq!(erro.code, "engine.plan_rejected_limit");
        assert_eq!(erro.params["max"], "3");
    }

    #[test]
    fn conclusao_com_avisos_mantem_os_avisos() {
        let fim = evento_de_fim(
            &resultado(RunState::Completed, vec!["dois inícios".into()]),
            &[],
        );
        let RunEvent::Done {
            status,
            error,
            warnings,
            text,
            ..
        } = fim
        else {
            panic!("esperava fim");
        };
        assert_eq!(status, StatusFinal::Completed);
        assert_eq!(error, None);
        assert_eq!(warnings, vec!["dois inícios"]);
        assert!(text.contains("avisos: dois inícios"));
    }
}
