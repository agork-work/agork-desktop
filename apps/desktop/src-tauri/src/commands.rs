//! Comandos chamados pelo frontend com `invoke`. Cada um segue o `CONTRATO.md`: nome em
//! `snake_case`, erro como `ErroApp` (código, parâmetros e mensagem; ver `erro.rs`). A regra
//! fica nas funções `pub(crate)` ou em `agork-core`; os comandos só travam o estado e
//! convertem tipos.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use agork_adapters::process::find_executable;
use agork_core::domain::{Condition, Edge, Node, NodeId, NodeKind, Workflow};
use agork_core::engine::{sequential_workflow, ApprovalDecision};
use agork_core::roles::{agents_in_order, effective_execution_order, normalize_roles};
use agork_core::{
    Agent, AgentDefaults, AgentId, AgentLimit, McpServerConfig, PermissionMode, Profile, Project,
    ProjectGitConfig, Role, Tool,
};
use agork_store::{delete_api_key, get_api_key, set_api_key, SecretError, Store};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::dto::{
    AgentDefaultsDto, AgentDto, FileEntryDto, PositionDto, ProfileDto, ProjectInfoDto,
    RunRecordDto, ToolStatusDto, WorkflowEdgeRuleDto, WorkflowListDto, WorkflowPreviewDto,
    WorkflowSummaryDto,
};
use crate::erro::{erro_das_pendencias, ErroApp};
use crate::files;
use crate::run;
use crate::state::{
    arquivo_de_historico_de_chat, bloquear, erro_interno, pasta_de_arquivos_de_chat, AppState,
};
use crate::terminal::TerminalSession;
use crate::workflow;

// Comandos separados por assunto (#113). Os itens são reexportados para manter
// `commands::<comando>` válido para o registro do Tauri e para o restante do crate.
mod conversations;
pub use conversations::*;
mod app;
pub use app::*;
mod agents;
pub use agents::*;
mod tools;
pub use tools::*;
mod git;
pub use git::*;
mod projects;
pub use projects::*;
mod file_ops;
pub use file_ops::*;
mod skills;
pub use skills::*;
mod workflows;
pub use workflows::*;
mod execution;
pub use execution::*;

fn arquivo_de_historico_de_projeto(root: &str) -> Option<PathBuf> {
    let base = arquivo_de_historico_de_chat()?.parent()?.to_path_buf();
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in root.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    Some(base.join("project-chats").join(format!("{hash:016x}.json")))
}

fn list_system_fonts_blocking() -> Result<Vec<String>, ErroApp> {
    #[cfg(target_os = "linux")]
    let output = Command::new("fc-list")
        .args(["--format", "%{family[0]}\\n"])
        .output()
        .map_err(erro_interno)?;

    #[cfg(target_os = "macos")]
    let output = Command::new("system_profiler")
        .args(["SPFontsDataType", "-json"])
        .output()
        .map_err(erro_interno)?;

    #[cfg(target_os = "windows")]
    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "Add-Type -AssemblyName System.Drawing; (New-Object System.Drawing.Text.InstalledFontCollection).Families | ForEach-Object { $_.Name }",
        ])
        .output()
        .map_err(erro_interno)?;

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    let output = return Err(ErroApp::new(
        "font.list_failed",
        "a listagem de fontes não é compatível com este sistema",
    ));

    if !output.status.success() {
        return Err(ErroApp::new(
            "font.list_failed",
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ));
    }

    #[cfg(target_os = "macos")]
    {
        let json: serde_json::Value =
            serde_json::from_slice(&output.stdout).map_err(erro_interno)?;
        let mut fonts = BTreeSet::new();
        collect_font_families(&json, &mut fonts);
        Ok(fonts.into_iter().collect())
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    {
        let text = String::from_utf8_lossy(&output.stdout);
        let fonts = text
            .lines()
            .map(str::trim)
            .filter(|font| !font.is_empty())
            .collect::<BTreeSet<_>>();
        Ok(fonts.into_iter().map(str::to_owned).collect())
    }
}

#[cfg(target_os = "macos")]
fn collect_font_families(value: &serde_json::Value, fonts: &mut BTreeSet<String>) {
    match value {
        serde_json::Value::Object(object) => {
            if let Some(family) = object.get("family") {
                match family {
                    serde_json::Value::String(name) if !name.trim().is_empty() => {
                        fonts.insert(name.trim().to_owned());
                    }
                    serde_json::Value::Array(names) => {
                        for name in names.iter().filter_map(serde_json::Value::as_str) {
                            if !name.trim().is_empty() {
                                fonts.insert(name.trim().to_owned());
                            }
                        }
                    }
                    _ => {}
                }
            }
            for child in object.values() {
                collect_font_families(child, fonts);
            }
        }
        serde_json::Value::Array(values) => {
            for child in values {
                collect_font_families(child, fonts);
            }
        }
        _ => {}
    }
}

fn gravar_perfil(store: &Store, profile: ProfileDto) -> Result<(), ErroApp> {
    let nome = profile.name.trim();
    if nome.is_empty() {
        return Err(ErroApp::new(
            "profile.name_empty",
            "o nome do perfil não pode ficar vazio",
        ));
    }
    validar_avatar(&profile.avatar)?;
    store
        .set_profile(&Profile {
            name: nome.to_string(),
        })
        .map_err(erro_interno)?;
    store
        .set_setting("profile.avatar", profile.avatar.trim())
        .map_err(erro_interno)
}

/// Grava o agente. Sem `id` (ou com `id` desconhecido) é criação e passa pelo limite; com
/// `id` existente é edição e não conta no limite. Pendências do agente voltam em `issues`.
pub(crate) fn salvar_agente(store: &Store, dto: AgentDto) -> Result<AgentDto, ErroApp> {
    let nome = dto.name.trim().to_string();
    if nome.is_empty() {
        return Err(ErroApp::new("agent.name_missing", "falta o nome do agente"));
    }
    validar_avatar(&dto.avatar)?;

    let id_pedido = dto.id.trim();
    let id = if id_pedido.is_empty() {
        AgentId::new()
    } else {
        AgentId(id_pedido.to_string())
    };

    let ja_existe = store.get_agent(&id).map_err(erro_interno)?.is_some();
    if !ja_existe {
        let limite = store.agent_limit().map_err(erro_interno)?;
        let quantidade = store.list_agents().map_err(erro_interno)?.len();
        limite.check_can_add(quantidade).map_err(ErroApp::from)?;
    }

    let skills = dto
        .skills
        .iter()
        .map(|skill| skill.trim())
        .filter(|skill| !skill.is_empty())
        .map(str::to_string)
        .collect();

    let agente = Agent {
        id,
        name: nome,
        role: dto.role.trim().to_string(),
        tool: dto.tool,
        model: dto.model.trim().to_string(),
        effort: dto.effort,
        skills,
        permission: dto.permission,
    };
    store.save_agent(&agente).map_err(erro_interno)?;
    let avatar = dto.avatar.trim();
    store
        .set_setting(&format!("agent.avatar.{}", agente.id.0), avatar)
        .map_err(erro_interno)?;
    let allowed_envs: Vec<String> = dto
        .allowed_environment_ids
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let allowed_envs_json =
        serde_json::to_string(&allowed_envs).unwrap_or_else(|_| "[]".to_string());
    store
        .set_setting(
            &format!("agent.allowed_envs.{}", agente.id.0),
            &allowed_envs_json,
        )
        .map_err(erro_interno)?;
    let parent_id = dto
        .parent_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != agente.id.0)
        .map(str::to_string);
    store
        .set_setting(
            &format!("agent.parent.{}", agente.id.0),
            parent_id.as_deref().unwrap_or(""),
        )
        .map_err(erro_interno)?;
    let mut salvo = AgentDto::from(&agente);
    salvo.avatar = avatar.to_string();
    salvo.allowed_environment_ids = allowed_envs;
    salvo.parent_id = parent_id;
    Ok(salvo)
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRealignmentEntryDto {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub tool: Option<Tool>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub execution_order: Option<u32>,
    #[serde(default)]
    pub mentor: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRealignmentEdgeDto {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRealignmentInputDto {
    pub agents: Vec<AgentRealignmentEntryDto>,
    #[serde(default)]
    pub workflow_order: Option<Vec<String>>,
    #[serde(default)]
    pub edges: Option<Vec<AgentRealignmentEdgeDto>>,
    #[serde(default)]
    pub project_root: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRealignmentResultDto {
    pub agents: Vec<AgentDto>,
    pub workflow_order: Vec<String>,
    pub updated_count: usize,
    pub setup_json_updated: bool,
}

pub(crate) fn aplicar_realinhamento_agentes(
    store: &Store,
    input: AgentRealignmentInputDto,
    project_root: Option<&str>,
    chave_ordem: Option<&str>,
    chave_arestas: Option<&str>,
) -> Result<AgentRealignmentResultDto, ErroApp> {
    let existentes = store.list_agents().map_err(erro_interno)?;
    let mut roles_existentes = store.roles().map_err(erro_interno)?;
    let mut roles_alterados = false;
    let mut updated_count = 0usize;

    for entry in &input.agents {
        let nome_alvo = entry.name.trim().trim_start_matches('@').to_lowercase();
        let encontrado = existentes.iter().find(|a| {
            entry
                .id
                .as_deref()
                .map(|id| !id.trim().is_empty() && a.id.0 == id.trim())
                .unwrap_or(false)
                || a.name.trim().to_lowercase() == nome_alvo
        });
        let Some(atual) = encontrado else {
            continue;
        };
        let mut atualizado = atual.clone();
        if let Some(role) = entry
            .role
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            atualizado.role = role.to_string();
            if !roles_existentes
                .iter()
                .any(|r| r.name.eq_ignore_ascii_case(role))
            {
                roles_existentes.push(Role {
                    name: role.to_string(),
                    skills: Vec::new(),
                });
                roles_alterados = true;
            }
        }
        if let Some(tool) = entry.tool {
            atualizado.tool = Some(tool);
        }
        if let Some(model) = entry
            .model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            atualizado.model = model.to_string();
        }
        store.save_agent(&atualizado).map_err(erro_interno)?;
        updated_count += 1;
    }

    if roles_alterados {
        store.set_roles(&roles_existentes).map_err(erro_interno)?;
    }

    let ordem_final: Vec<String> = if let Some(order) = input.workflow_order.as_ref() {
        order
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    } else {
        let mut ordenados: Vec<&AgentRealignmentEntryDto> = input
            .agents
            .iter()
            .filter(|e| {
                e.role
                    .as_deref()
                    .map(|r| !r.trim().is_empty())
                    .unwrap_or(false)
            })
            .collect();
        ordenados.sort_by_key(|e| e.execution_order.unwrap_or(u32::MAX));
        let mut vistos = std::collections::HashSet::new();
        let mut res = Vec::new();
        for e in ordenados {
            if let Some(role) = e.role.as_deref().map(str::trim) {
                let chave = role.to_lowercase();
                if vistos.insert(chave) {
                    res.push(role.to_string());
                }
            }
        }
        res
    };

    if !ordem_final.is_empty() {
        store
            .set_workflow_order(&ordem_final)
            .map_err(erro_interno)?;
        if let Some(chave) = chave_ordem {
            if let Ok(json) = serde_json::to_string(&ordem_final) {
                let _ = store.set_setting(chave, &json);
            }
        }
    }

    let todos_atualizados = store.list_agents().map_err(erro_interno)?;

    for entry in &input.agents {
        let Some(mentor_ref) = entry
            .mentor
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let nome_alvo = entry.name.trim().trim_start_matches('@').to_lowercase();
        let Some(agente) = todos_atualizados.iter().find(|a| {
            entry
                .id
                .as_deref()
                .map(|id| !id.trim().is_empty() && a.id.0 == id.trim())
                .unwrap_or(false)
                || a.name.trim().to_lowercase() == nome_alvo
        }) else {
            continue;
        };
        let mentor_limpo = mentor_ref.trim_start_matches('@').to_lowercase();
        if let Some(mentor_agente) = todos_atualizados.iter().find(|a| {
            a.id.0 != agente.id.0
                && (a.id.0.to_lowercase() == mentor_limpo
                    || a.name.trim().to_lowercase() == mentor_limpo
                    || a.role.trim().to_lowercase() == mentor_limpo)
        }) {
            let _ = store.set_setting(
                &format!("agent.parent.{}", agente.id.0),
                &mentor_agente.id.0,
            );
        }
    }

    if let (Some(edges_in), Some(chave_a)) = (input.edges.as_ref(), chave_arestas) {
        let resolver_no = |ref_str: &str| -> Option<String> {
            let limpo = ref_str.trim().trim_start_matches('@').to_lowercase();
            todos_atualizados
                .iter()
                .find(|a| {
                    a.id.0.to_lowercase() == limpo
                        || a.name.trim().to_lowercase() == limpo
                        || a.role.trim().to_lowercase() == limpo
                })
                .map(|a| a.id.0.clone())
        };
        let arestas: Vec<Edge> = edges_in
            .iter()
            .filter_map(|e| {
                let from = resolver_no(&e.from)?;
                let to = resolver_no(&e.to)?;
                if from == to {
                    return None;
                }
                Some(Edge {
                    from: NodeId(from),
                    to: NodeId(to),
                    condition: Condition::Always,
                    max_loops: None,
                    when_contains: None,
                })
            })
            .collect();
        if !arestas.is_empty() {
            if let Ok(json) = serde_json::to_string(&arestas) {
                let _ = store.set_setting(chave_a, &json);
            }
        }
    }

    let mut setup_json_updated = false;
    if let Some(root) = project_root.filter(|r| !r.trim().is_empty()) {
        let setup_dir = std::path::Path::new(root).join(".agork");
        let setup_path = setup_dir.join("setup.json");
        let mut doc = std::fs::read_to_string(&setup_path)
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        doc.insert(
            "updated_at".to_string(),
            serde_json::Value::String(ts.to_string()),
        );
        doc.insert("workflow_order".to_string(), serde_json::json!(ordem_final));
        doc.insert("agents".to_string(), serde_json::json!(input.agents));
        if std::fs::create_dir_all(&setup_dir).is_ok() {
            if let Ok(serializado) = serde_json::to_string_pretty(&serde_json::Value::Object(doc)) {
                if std::fs::write(&setup_path, serializado).is_ok() {
                    setup_json_updated = true;
                }
            }
        }
    }

    let agents_dto = todos_atualizados
        .into_iter()
        .map(|a| {
            let mut dto = AgentDto::from(&a);
            if let Ok(Some(av)) = store.setting(&format!("agent.avatar.{}", a.id.0)) {
                dto.avatar = av;
            }
            if let Ok(Some(envs)) = store.setting(&format!("agent.allowed_envs.{}", a.id.0)) {
                dto.allowed_environment_ids = serde_json::from_str(&envs).unwrap_or_default();
            }
            if let Ok(Some(parent)) = store.setting(&format!("agent.parent.{}", a.id.0)) {
                if !parent.trim().is_empty() {
                    dto.parent_id = Some(parent);
                }
            }
            dto
        })
        .collect();

    Ok(AgentRealignmentResultDto {
        agents: agents_dto,
        workflow_order: ordem_final,
        updated_count,
        setup_json_updated,
    })
}

fn validar_avatar(avatar: &str) -> Result<(), ErroApp> {
    const BUILT_INS: [&str; 8] = [
        "robot",
        "fox",
        "owl",
        "cat",
        "astronaut",
        "alien",
        "plant",
        "lightning",
    ];
    if avatar.is_empty() || BUILT_INS.contains(&avatar) {
        return Ok(());
    }
    if avatar.len() > 3_000_000 {
        return Err(ErroApp::new(
            "avatar.too_large",
            "a imagem do avatar deve ter no máximo 2 MB",
        ));
    }
    let Some((tipo, dados)) = avatar.split_once(',') else {
        return Err(ErroApp::new("avatar.invalid", "avatar inválido"));
    };
    if ![
        "data:image/png;base64",
        "data:image/jpeg;base64",
        "data:image/webp;base64",
        "data:image/gif;base64",
    ]
    .contains(&tipo)
        || dados.is_empty()
        || !dados
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'='))
    {
        return Err(ErroApp::new(
            "avatar.unsupported_type",
            "use uma imagem PNG, JPEG, WebP ou GIF",
        ));
    }
    Ok(())
}

fn gravar_limite(store: &Store, limite: usize) -> Result<(), ErroApp> {
    let limite = AgentLimit::new(limite).map_err(ErroApp::from)?;
    store.set_agent_limit(limite).map_err(erro_interno)
}

/// Nome do executável de cada ferramenta. DeepSeek ainda não tem CLI.
fn cli_da_ferramenta(tool: Tool) -> Option<&'static str> {
    match tool {
        Tool::ClaudeCode => Some("claude"),
        Tool::Codex => Some("codex"),
        Tool::Antigravity => Some("agy"),
        Tool::OpenCode => Some("opencode"),
        Tool::DeepSeek | Tool::OpenAiCompatible => None,
    }
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenAiCompatibleConfigDto {
    pub provider: String,
    pub base_url: String,
    pub has_api_key: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDependencyStatusDto {
    pub executable: String,
    pub installed: bool,
    pub version: Option<String>,
    pub install_command: Option<String>,
    pub authenticated: Option<bool>,
    pub account: Option<String>,
}

const CHAVE_CONFIG_AUTENTICACAO_GIT: &str = "tools.git.auth";

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitAuthConfigDto {
    pub git_protocol: String,
    pub ssh_key_path: Option<String>,
    pub github_protocol: String,
    #[serde(default)]
    pub ssh_profiles: Vec<SshProfileDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshProfileDto {
    pub host: String,
    pub hostname: Option<String>,
    pub user: Option<String>,
    pub identity_file: Option<String>,
    pub identities_only: Option<bool>,
}

impl Default for GitAuthConfigDto {
    fn default() -> Self {
        Self {
            git_protocol: "https".to_owned(),
            ssh_key_path: None,
            github_protocol: "https".to_owned(),
            ssh_profiles: Vec::new(),
        }
    }
}

fn git_auth_config_with_ssh_profiles(mut config: GitAuthConfigDto) -> GitAuthConfigDto {
    config.ssh_profiles = carregar_perfis_ssh();
    config
}

/// Lê apenas as diretivas de configuração do OpenSSH. `IdentityFile` é um caminho;
/// nenhum arquivo de chave privada é aberto ou incluído na resposta.
fn carregar_perfis_ssh() -> Vec<SshProfileDto> {
    let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) else {
        return Vec::new();
    };
    let path = PathBuf::from(&home).join(".ssh/config");
    let Ok(contents) = fs::read_to_string(path) else {
        return Vec::new();
    };

    let mut profiles = Vec::new();
    let mut current: Vec<SshProfileDto> = Vec::new();
    for line in contents.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(directive) = parts.next() else {
            continue;
        };
        let value = parts.collect::<Vec<_>>().join(" ");
        if directive.eq_ignore_ascii_case("host") {
            profiles.append(&mut current);
            let hosts: Vec<_> = value
                .split_whitespace()
                .filter(|host| !host.contains('*') && !host.contains('?') && !host.starts_with('!'))
                .collect();
            current = hosts
                .into_iter()
                .map(|host| SshProfileDto {
                    host: host.to_owned(),
                    hostname: None,
                    user: None,
                    identity_file: None,
                    identities_only: None,
                })
                .collect();
            continue;
        }
        if directive.eq_ignore_ascii_case("match") {
            profiles.append(&mut current);
            continue;
        }
        for profile in &mut current {
            match directive.to_ascii_lowercase().as_str() {
                "hostname" => profile.hostname = Some(value.clone()),
                "user" => profile.user = Some(value.clone()),
                "identityfile" => {
                    let path = expandir_caminho_home(&value);
                    let path = if path.is_absolute() {
                        path
                    } else {
                        PathBuf::from(&home).join(path)
                    };
                    profile.identity_file = Some(path.display().to_string());
                }
                "identitiesonly" => {
                    profile.identities_only = match value.to_ascii_lowercase().as_str() {
                        "yes" | "true" => Some(true),
                        "no" | "false" => Some(false),
                        _ => None,
                    }
                }
                _ => {}
            }
        }
    }
    profiles.append(&mut current);
    profiles
}

fn expandir_caminho_home(path: &str) -> PathBuf {
    if path == "~" || path.starts_with("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(path.strip_prefix("~/").unwrap_or(""));
        }
    }
    PathBuf::from(path)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubRepositoryDto {
    pub name_with_owner: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubIssueDto {
    pub number: u64,
    pub title: String,
    pub state: String,
    pub url: String,
    pub updated_at: Option<String>,
    pub author: Option<GitHubAuthorDto>,
    #[serde(default)]
    pub labels: Vec<GitHubLabelDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GitHubAuthorDto {
    pub login: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GitHubLabelDto {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubRunDto {
    pub database_id: u64,
    pub display_title: String,
    pub event: String,
    pub status: String,
    pub conclusion: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub url: String,
    pub head_branch: Option<String>,
    pub workflow_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubDashboardDto {
    pub repository: GitHubRepositoryDto,
    pub issues: Vec<GitHubIssueDto>,
    pub runs: Vec<GitHubRunDto>,
    pub pull_requests: Vec<GitHubPullRequestDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubPullRequestDto {
    pub number: u64,
    pub title: String,
    pub state: String,
    pub url: String,
    pub updated_at: Option<String>,
    pub author: Option<GitHubAuthorDto>,
    pub head_ref_name: String,
    pub base_ref_name: String,
    pub is_draft: bool,
    pub merged_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitBranchDto {
    pub name: String,
    pub is_remote: bool,
    pub is_current: bool,
    pub upstream: Option<String>,
    pub commit: String,
    pub subject: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitDto {
    pub hash: String,
    pub short_hash: String,
    pub parents: Vec<String>,
    pub author: String,
    pub date: String,
    pub subject: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHistoryDto {
    pub branches: Vec<GitBranchDto>,
    pub commits: Vec<GitCommitDto>,
    pub merges: Vec<GitCommitDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitChangeDto {
    pub path: String,
    pub status: String,
    pub additions: usize,
    pub deletions: usize,
    pub diff: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitRepositoryStatusDto {
    pub branch: String,
    pub has_upstream: bool,
    pub changes: Vec<GitChangeDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitActionResultDto {
    pub message: String,
    pub status: GitRepositoryStatusDto,
}

#[allow(dead_code)]
fn carregar_painel_github(root: &Path) -> Result<GitHubDashboardDto, ErroApp> {
    let git = find_executable("git", Tool::Codex)
        .map_err(|_| ErroApp::new("github.git_not_installed", "git não está instalado"))?;
    let gh = find_executable("gh", Tool::Codex)
        .map_err(|_| ErroApp::new("github.gh_not_installed", "GitHub CLI não está instalado"))?;

    let top_level = Command::new(&git)
        .current_dir(root)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .map_err(erro_interno)?;
    if !top_level.status.success() {
        return Err(ErroApp::new(
            "github.not_git_repository",
            "o projeto aberto não é um repositório Git",
        ));
    }
    let repo_root = PathBuf::from(String::from_utf8_lossy(&top_level.stdout).trim());

    let auth = Command::new(&gh)
        .current_dir(&repo_root)
        .args(["auth", "status", "--hostname", "github.com"])
        .output()
        .map_err(erro_interno)?;
    if !auth.status.success() {
        return Err(ErroApp::new(
            "github.not_authenticated",
            "autentique a GitHub CLI em Configurações > Tools > Git",
        ));
    }

    let repository: GitHubRepositoryDto = gh_json(
        &gh,
        &repo_root,
        &["repo", "view", "--json", "nameWithOwner,url"],
    )?;
    let issues: Vec<GitHubIssueDto> = gh_json(
        &gh,
        &repo_root,
        &[
            "issue",
            "list",
            "--state",
            "all",
            "--limit",
            "30",
            "--json",
            "number,title,state,url,updatedAt,author,labels",
        ],
    )?;
    let runs: Vec<GitHubRunDto> = gh_json(
        &gh,
        &repo_root,
        &[
            "run",
            "list",
            "--limit",
            "20",
            "--json",
            "databaseId,displayTitle,event,status,conclusion,createdAt,updatedAt,url,headBranch,workflowName",
        ],
    )?;
    let pull_requests: Vec<GitHubPullRequestDto> = gh_json(
        &gh,
        &repo_root,
        &[
            "pr",
            "list",
            "--state",
            "all",
            "--limit",
            "30",
            "--json",
            "number,title,state,url,updatedAt,author,headRefName,baseRefName,isDraft,mergedAt",
        ],
    )?;
    Ok(GitHubDashboardDto {
        repository,
        issues,
        runs,
        pull_requests,
    })
}

fn carregar_historico_git(root: &RepositorioGit) -> Result<GitHistoryDto, ErroApp> {
    let branches_output = executar_git(
        root,
        &[
            "for-each-ref",
            "--format=%(refname)%00%(HEAD)%00%(upstream:short)%00%(objectname)%00%(subject)",
            "refs/heads",
            "refs/remotes",
        ],
    )?;
    if !branches_output.status.success() {
        return Err(erro_git(&branches_output));
    }
    let branches = String::from_utf8_lossy(&branches_output.stdout)
        .lines()
        .filter_map(|record| {
            let mut fields = record.split('\0');
            let reference = fields.next()?;
            let current = fields.next()?;
            let upstream = fields.next().unwrap_or_default();
            let commit = fields.next().unwrap_or_default();
            let subject = fields.next().unwrap_or_default();
            if reference.ends_with("/HEAD") {
                return None;
            }
            let is_remote = reference.starts_with("refs/remotes/");
            let prefix = if is_remote {
                "refs/remotes/"
            } else {
                "refs/heads/"
            };
            Some(GitBranchDto {
                name: reference
                    .strip_prefix(prefix)
                    .unwrap_or(reference)
                    .to_owned(),
                is_remote,
                is_current: current == "*",
                upstream: (!upstream.is_empty()).then(|| upstream.to_owned()),
                commit: commit.to_owned(),
                subject: subject.to_owned(),
            })
        })
        .collect();

    let has_head = executar_git(root, &["rev-parse", "--verify", "HEAD"])?
        .status
        .success();
    let commits = if has_head {
        carregar_commits(
            root,
            &[
                "log",
                "--all",
                "-n",
                "80",
                "--format=%H%x00%h%x00%P%x00%an%x00%aI%x00%s",
            ],
        )?
    } else {
        Vec::new()
    };
    let merges = if has_head {
        carregar_commits(
            root,
            &[
                "log",
                "--all",
                "--merges",
                "-n",
                "30",
                "--format=%H%x00%h%x00%P%x00%an%x00%aI%x00%s",
            ],
        )?
    } else {
        Vec::new()
    };
    Ok(GitHistoryDto {
        branches,
        commits,
        merges,
    })
}

fn carregar_commits(root: &RepositorioGit, args: &[&str]) -> Result<Vec<GitCommitDto>, ErroApp> {
    let output = executar_git(root, args)?;
    if !output.status.success() {
        return Err(erro_git(&output));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|record| {
            let mut fields = record.split('\0');
            Some(GitCommitDto {
                hash: fields.next()?.to_owned(),
                short_hash: fields.next()?.to_owned(),
                parents: fields
                    .next()
                    .unwrap_or_default()
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect(),
                author: fields.next()?.to_owned(),
                date: fields.next()?.to_owned(),
                subject: fields.next()?.to_owned(),
            })
        })
        .collect())
}

/// Repositório em que um comando Git atua: a pasta escolhida e a raiz do projeto, de onde vem a
/// configuração de autenticação que vale para todos os repositórios dele.
struct RepositorioGit {
    projeto: PathBuf,
    pasta: PathBuf,
}

/// Sem `repo_path`, é a raiz do projeto; com ele, um repositório listado por `github_list_subrepos`.
fn repositorio_git(state: &AppState, repo_path: Option<&str>) -> Result<RepositorioGit, ErroApp> {
    let projeto = bloquear(&state.project)?
        .as_ref()
        .cloned()
        .ok_or_else(|| ErroApp::new("git.no_project", "abra um projeto primeiro"))?;
    let repo = RepositorioGit {
        pasta: crate::github::resolve_repo_dir(state, repo_path)?,
        projeto: projeto.root.clone(),
    };
    let requested = repo.pasta.canonicalize().map_err(erro_interno)?;
    if !projeto.contains(&requested) {
        return Err(ErroApp::new(
            "git.outside_project",
            "repositório fora do projeto",
        ));
    }
    let top = executar_git(&repo, &["rev-parse", "--show-toplevel"])?;
    if !top.status.success() {
        return Err(erro_git(&top));
    }
    let top = PathBuf::from(String::from_utf8_lossy(&top.stdout).trim())
        .canonicalize()
        .map_err(erro_interno)?;
    if !projeto.contains(&top) {
        return Err(ErroApp::new(
            "git.outside_project",
            "repositório fora do projeto",
        ));
    }
    Ok(repo)
}

fn executar_git(repo: &RepositorioGit, args: &[&str]) -> Result<std::process::Output, ErroApp> {
    let git = find_executable("git", Tool::Codex)
        .map_err(|_| ErroApp::new("git.not_installed", "git não está instalado"))?;
    let repository = Command::new(&git)
        .current_dir(&repo.pasta)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .map_err(erro_interno)?;
    if !repository.status.success() {
        return Err(ErroApp::new(
            "git.not_repository",
            "o projeto aberto não é um repositório Git",
        ));
    }
    let repository_root = PathBuf::from(String::from_utf8_lossy(&repository.stdout).trim());
    let mut command = Command::new(git);
    command.current_dir(repository_root).args(args);
    for (key, value) in agork_adapters::process::project_git_environment(&repo.projeto) {
        command.env(key, value);
    }
    command.output().map_err(erro_interno)
}

fn git_status_no_bloqueante(root: &RepositorioGit) -> Result<GitRepositoryStatusDto, ErroApp> {
    let branch_output = executar_git(root, &["branch", "--show-current"])?;
    if !branch_output.status.success() {
        return Err(erro_git(&branch_output));
    }
    let branch = String::from_utf8_lossy(&branch_output.stdout)
        .trim()
        .to_owned();
    let upstream = executar_git(
        root,
        &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"],
    )?;
    let has_upstream = upstream.status.success();
    let has_head = executar_git(root, &["rev-parse", "--verify", "HEAD"])?
        .status
        .success();
    let status = executar_git(
        root,
        &["status", "--porcelain=v1", "--untracked-files=all", "-z"],
    )?;
    if !status.status.success() {
        return Err(erro_git(&status));
    }
    let mut records = status
        .stdout
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty());
    let mut changes = Vec::new();
    while let Some(record) = records.next() {
        if record.len() < 4 {
            continue;
        }
        let status_code = String::from_utf8_lossy(&record[..2]).into_owned();
        let path = String::from_utf8_lossy(&record[3..]).into_owned();
        if status_code.contains('R') || status_code.contains('C') {
            let _ = records.next();
        }
        let diff_output = if status_code == "??" {
            let output = executar_git(
                root,
                &[
                    "diff",
                    "--no-index",
                    "--no-ext-diff",
                    "--",
                    "/dev/null",
                    &path,
                ],
            )?;
            output.stdout
        } else if !has_head {
            let staged = executar_git(
                root,
                &[
                    "diff",
                    "--cached",
                    "--no-ext-diff",
                    "--unified=3",
                    "--",
                    &path,
                ],
            )?;
            let unstaged =
                executar_git(root, &["diff", "--no-ext-diff", "--unified=3", "--", &path])?;
            [staged.stdout, unstaged.stdout].concat()
        } else {
            executar_git(
                root,
                &["diff", "--no-ext-diff", "--unified=3", "HEAD", "--", &path],
            )?
            .stdout
        };
        let diff = String::from_utf8_lossy(&diff_output);
        let (additions, deletions) = contar_linhas_diff(&diff);
        const LIMITE_DIFF: usize = 120_000;
        let mut diff = diff.chars().take(LIMITE_DIFF).collect::<String>();
        if diff_output.len() > LIMITE_DIFF {
            diff.push_str("\n… diff truncado (arquivo muito grande) …");
        }
        changes.push(GitChangeDto {
            path,
            status: status_code,
            additions,
            deletions,
            diff,
        });
    }
    Ok(GitRepositoryStatusDto {
        branch,
        has_upstream,
        changes,
    })
}

fn contar_linhas_diff(diff: &str) -> (usize, usize) {
    diff.lines().fold((0, 0), |(additions, deletions), line| {
        if line.starts_with("+++") || line.starts_with("---") {
            (additions, deletions)
        } else if line.starts_with('+') {
            (additions + 1, deletions)
        } else if line.starts_with('-') {
            (additions, deletions + 1)
        } else {
            (additions, deletions)
        }
    })
}

fn erro_git(output: &std::process::Output) -> ErroApp {
    let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    ErroApp::new("git.command_failed", "o comando Git falhou").param("detail", detail)
}

#[allow(dead_code)]
fn gh_json<T: serde::de::DeserializeOwned>(
    gh: &Path,
    cwd: &Path,
    args: &[&str],
) -> Result<T, ErroApp> {
    let output = Command::new(gh)
        .current_dir(cwd)
        .args(args)
        .output()
        .map_err(erro_interno)?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(ErroApp::new(
            "github.command_failed",
            "não foi possível carregar os dados do GitHub",
        )
        .param("detail", detail.trim()));
    }
    serde_json::from_slice(&output.stdout).map_err(erro_interno)
}

fn comando_instalacao_git(executable: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        Some(format!("brew install {executable}"))
    }
    #[cfg(target_os = "linux")]
    {
        if find_executable("apt-get", Tool::Codex).is_ok() {
            return Some(format!(
                "sudo apt-get update && sudo apt-get install -y {executable}"
            ));
        }
        if find_executable("dnf", Tool::Codex).is_ok() {
            return Some(format!("sudo dnf install -y {executable}"));
        }
        if find_executable("pacman", Tool::Codex).is_ok() {
            let package = if executable == "gh" {
                "github-cli"
            } else {
                "git"
            };
            return Some(format!("sudo pacman -S --needed {package}"));
        }
        if find_executable("zypper", Tool::Codex).is_ok() {
            return Some(format!("sudo zypper install -y {executable}"));
        }
        None
    }
    #[cfg(target_os = "windows")]
    {
        let package = if executable == "gh" {
            "GitHub.cli"
        } else {
            "Git.Git"
        };
        if find_executable("winget", Tool::Codex).is_ok() {
            return Some(format!("winget install --id {package} -e"));
        }
        None
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    None
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RtkStatusDto {
    pub installed: bool,
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RtkToolStatusDto {
    pub tool: Tool,
    pub supported: bool,
    pub configured: bool,
    pub working: bool,
}

fn arquivo_da_integracao_rtk(tool: Tool) -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    Some(match tool {
        Tool::ClaudeCode => home.join(".claude/settings.json"),
        Tool::Codex => std::env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".codex"))
            .join("hooks.json"),
        Tool::Antigravity => home.join(".gemini/config/plugins/rtk/hooks.json"),
        Tool::OpenCode => home.join(".config/opencode/plugins/rtk.ts"),
        Tool::DeepSeek | Tool::OpenAiCompatible => return None,
    })
}

fn comando_hook_rtk(tool: Tool) -> Option<&'static str> {
    match tool {
        Tool::ClaudeCode => Some("rtk hook claude"),
        Tool::Codex => Some("rtk hook codex"),
        Tool::Antigravity => Some("rtk hook antigravity"),
        Tool::OpenCode => Some("rtk hook opencode"),
        Tool::DeepSeek | Tool::OpenAiCompatible => None,
    }
}

fn verificar_integracao_rtk(tool: Tool) -> RtkToolStatusDto {
    let supported = comando_hook_rtk(tool).is_some();
    let configured = supported
        && arquivo_da_integracao_rtk(tool)
            .and_then(|path| fs::read_to_string(path).ok())
            .zip(comando_hook_rtk(tool))
            .is_some_and(|(contents, command)| contents.contains(command));
    let working = configured && testar_reescrita_rtk(tool);
    RtkToolStatusDto {
        tool,
        supported,
        configured,
        working,
    }
}

fn testar_reescrita_rtk(tool: Tool) -> bool {
    let Ok(rtk) = find_executable("rtk", Tool::Codex) else {
        return false;
    };
    let Some(hook) = comando_hook_rtk(tool) else {
        return false;
    };
    let output = if tool == Tool::OpenCode {
        Command::new(rtk)
            .args(["hook", "opencode", "git status"])
            .output()
    } else {
        let agente = hook.strip_prefix("rtk hook ").unwrap_or_default();
        Command::new(rtk)
            .args(["hook", "check", "--agent", agente, "git status"])
            .output()
    };
    let Ok(output) = output else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    if tool == Tool::OpenCode {
        serde_json::from_str::<serde_json::Value>(stdout.trim())
            .ok()
            .and_then(|value| value.get("command")?.as_str().map(str::to_owned))
            .is_some_and(|command| command == "rtk git status")
    } else {
        stdout.trim() == "rtk git status"
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BillionContextStatusDto {
    pub installed: bool,
    pub enabled: bool,
    pub version: Option<String>,
}

fn arquivo_billion_context_enabled() -> Result<PathBuf, ErroApp> {
    crate::state::pasta_do_agork()
        .map(|folder| folder.join("billion-context-enabled"))
        .ok_or_else(|| ErroApp::new("billion_context.home_missing", "HOME não está definido"))
}

fn detectar_modelos(tool: Tool) -> Vec<String> {
    let (programa, args): (&str, &[&str]) = match tool {
        Tool::Antigravity => ("agy", &["models"]),
        Tool::OpenCode => ("opencode", &["models"]),
        Tool::Codex => {
            let cache = detectar_modelos_cache_codex();
            if !cache.is_empty() {
                return cache;
            }
            let catalogo = detectar_modelos_codex();
            return if catalogo.is_empty() {
                [
                    "gpt-6.1-sol",
                    "gpt-6.1-terra",
                    "gpt-6.1-luna",
                    "gpt-6-astra",
                ]
                .into_iter()
                .map(str::to_owned)
                .collect()
            } else {
                catalogo
            };
        }
        // Claude Code não tem comando estável para consultar o catálogo; ofereça aliases e
        // modelos ativos documentados para que o campo não pareça sem opções.
        Tool::ClaudeCode => {
            return [
                "sonnet",
                "opus",
                "claude-sonnet-5",
                "claude-sonnet-4-6",
                "claude-opus-5",
                "claude-opus-4-8",
                "claude-opus-4-6",
                "claude-haiku-4-5-20251001",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect()
        }
        Tool::DeepSeek => return Vec::new(),
        Tool::OpenAiCompatible => {
            return agork_adapters::openai_compatible::list_models_for_provider(None);
        }
    };
    let Ok(executable) = find_executable(programa, tool) else {
        return Vec::new();
    };

    let Some(output) = executar_cli_modelos(&executable, args, None, Duration::from_secs(8)) else {
        return Vec::new();
    };
    let mut models = Vec::new();
    for line in output.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        let token = line.split_whitespace().next().unwrap_or_default();
        let is_model = match tool {
            Tool::Antigravity => {
                !token.is_empty()
                    && token
                        .chars()
                        .any(|c| c.is_ascii_digit() || "-/.".contains(c))
                    && !token.ends_with(':')
                    && token
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "-_.:/".contains(c))
            }
            Tool::OpenCode => {
                token.contains('/')
                    && token
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "-_.:/#".contains(c))
            }
            _ => false,
        };
        if is_model && !models.iter().any(|model| model == token) {
            models.push(token.to_owned());
        }
    }
    models
}

/// Reutiliza o catálogo que o próprio Codex CLI mantém atualizado localmente. Só lê os slugs
/// dos modelos; outros metadados do cache, como identidade e ETag, nunca são expostos.
fn detectar_modelos_cache_codex() -> Vec<String> {
    let home = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".codex")))
        .or_else(|| std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join(".codex")));
    let Some(path) = home.map(|home| home.join("models_cache.json")) else {
        return Vec::new();
    };
    let Ok(contents) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(payload) = serde_json::from_str::<serde_json::Value>(&contents) else {
        return Vec::new();
    };
    let Some(models) = payload.get("models").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let mut catalogo = models
        .iter()
        .filter_map(|model| model.get("slug").and_then(serde_json::Value::as_str))
        .filter(|slug| !matches!(*slug, "gpt-reserve" | "codex-auto-review"))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    catalogo.sort();
    catalogo.dedup();
    catalogo
}

fn detectar_modelos_codex() -> Vec<String> {
    let Ok(executable) = find_executable("codex", Tool::Codex) else {
        return Vec::new();
    };
    let protocolo = concat!(
        r#"{"id":1,"method":"initialize","params":{"clientInfo":{"name":"agork","title":"Agork","version":"0.1.0"},"capabilities":{"experimentalApi":true}}}"#,
        "\n",
        r#"{"method":"initialized"}"#,
        "\n",
        r#"{"id":2,"method":"model/list","params":{"limit":100,"cursor":null,"includeHidden":false}}"#,
        "\n"
    );
    let Some(output) = executar_cli_modelos(
        &executable,
        &["app-server", "--listen", "stdio://"],
        Some(protocolo),
        Duration::from_secs(12),
    ) else {
        return Vec::new();
    };

    let mut models = Vec::new();
    for line in output.lines() {
        let Ok(message) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if message.get("id").and_then(serde_json::Value::as_i64) != Some(2) {
            continue;
        }
        let Some(entries) = message
            .get("result")
            .and_then(|result| result.get("data"))
            .and_then(serde_json::Value::as_array)
        else {
            continue;
        };
        models.extend(entries.iter().filter_map(|entry| {
            entry
                .get("model")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        }));
    }
    models
}

fn executar_cli_modelos(
    executable: &Path,
    args: &[&str],
    stdin_text: Option<&str>,
    timeout: Duration,
) -> Option<String> {
    let mut child = Command::new(executable)
        .args(args)
        .stdin(if stdin_text.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    if let (Some(input), Some(mut stdin)) = (stdin_text, child.stdin.take()) {
        if stdin.write_all(input.as_bytes()).is_err() {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
    }
    let mut stdout = child.stdout.take()?;
    let reader = thread::spawn(move || {
        let mut output = Vec::new();
        let _ = stdout.read_to_end(&mut output);
        output
    });

    let inicio = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if inicio.elapsed() < timeout => thread::sleep(Duration::from_millis(40)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let bytes = reader.join().ok()?;
    if !status.is_some_and(|status| status.success()) {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Grava a lista inteira de papéis, já limpa. A ordem guardada não muda: a ordem efetiva
/// descarta papéis removidos e acrescenta os novos.
pub(crate) fn gravar_papeis(store: &Store, roles: &[Role]) -> Result<Vec<Role>, ErroApp> {
    let limpos = normalize_roles(roles).map_err(ErroApp::from)?;
    store.set_roles(&limpos).map_err(erro_interno)?;
    Ok(limpos)
}

const CHAVE_ORDEM_WORKFLOW: &str = "workflow.order";

fn ordem_efetiva(store: &Store, chave: &str) -> Result<Vec<String>, ErroApp> {
    let papeis = store.roles().map_err(erro_interno)?;
    let ordem = match store.setting(chave).map_err(erro_interno)? {
        Some(json) => serde_json::from_str(&json).map_err(erro_interno)?,
        None if chave != CHAVE_ORDEM_WORKFLOW => {
            let legado = store.workflow_order().map_err(erro_interno)?;
            let json = serde_json::to_string(&legado).map_err(erro_interno)?;
            store.set_setting(chave, &json).map_err(erro_interno)?;
            legado
        }
        None => store.workflow_order().map_err(erro_interno)?,
    };
    let agentes = store.list_agents().map_err(erro_interno)?;
    let efetiva = effective_execution_order(&ordem, &agentes, &papeis);
    if efetiva != ordem {
        let json = serde_json::to_string(&efetiva).map_err(erro_interno)?;
        store.set_setting(chave, &json).map_err(erro_interno)?;
    }
    Ok(efetiva)
}

/// Agentes que atendem um pedido, na ordem configurada, com as skills do papel.
/// Sem papéis cadastrados, todos os agentes na ordem de cadastro.
#[cfg(test)]
pub(crate) fn agentes_do_pedido(store: &Store) -> Result<Vec<Agent>, ErroApp> {
    let agentes = store.list_agents().map_err(erro_interno)?;
    let papeis = store.roles().map_err(erro_interno)?;
    let ordem = store.workflow_order().map_err(erro_interno)?;
    agents_in_order(&agentes, &papeis, &ordem).map_err(ErroApp::from)
}

fn agentes_do_pedido_com_ordem(store: &Store, ordem: &[String]) -> Result<Vec<Agent>, ErroApp> {
    let agentes = store.list_agents().map_err(erro_interno)?;
    let papeis = store.roles().map_err(erro_interno)?;
    agents_in_order(&agentes, &papeis, ordem).map_err(ErroApp::from)
}

// ---------------------------------------------------------------------------------------------
// Projeto
// ---------------------------------------------------------------------------------------------

pub(crate) fn info_do_projeto(projeto: &Project) -> ProjectInfoDto {
    ProjectInfoDto {
        name: projeto.name.clone(),
        root: projeto.root.display().to_string(),
        kind: "local".to_owned(),
        git_config: projeto.git_config.clone(),
        appearance: projeto.appearance.clone(),
        allow_local_disk_search: projeto.settings.allow_local_disk_search,
        description: projeto.description.clone(),
        directories: projeto
            .directories
            .iter()
            .map(|diretorio| diretorio.display().to_string())
            .collect(),
    }
}

pub(crate) fn ativar_projeto(
    state: &AppState,
    projeto: Project,
) -> Result<ProjectInfoDto, ErroApp> {
    let info = info_do_projeto(&projeto);
    registrar_recente(state, &info)?;
    let terminais = preparar_troca_de_projeto(state, &projeto)?;
    *bloquear(&state.project)? = Some(projeto);
    if !terminais.is_empty() {
        tauri::async_runtime::spawn_blocking(move || {
            for terminal in terminais {
                terminal.encerrar();
            }
        });
    }
    Ok(info)
}

/// Valida protocolo, perfil e chaves, e troca os caminhos das chaves pelos canônicos.
pub(crate) fn validar_configuracao_git(config: &mut ProjectGitConfig) -> Result<(), ErroApp> {
    if config
        .protocol
        .as_deref()
        .is_some_and(|protocol| !matches!(protocol, "ssh" | "https"))
    {
        return Err(ErroApp::new(
            "git.auth_protocol_invalid",
            "o protocolo de autenticação deve ser SSH ou HTTPS",
        ));
    }
    if config.ssh_host.as_ref().is_some_and(|host| {
        host.is_empty()
            || host.starts_with('-')
            || host
                .chars()
                .any(|character| !(character.is_ascii_alphanumeric() || ".-_".contains(character)))
            || !carregar_perfis_ssh()
                .iter()
                .any(|profile| profile.host.as_str() == host)
    }) {
        return Err(ErroApp::new(
            "git.ssh_profile_invalid",
            "selecione um perfil SSH válido de ~/.ssh/config",
        ));
    }
    for key in &mut config.ssh_key_paths {
        let path = expandir_caminho_home(key);
        if !path.is_absolute()
            || !path.is_file()
            || path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("pub"))
            || key.chars().any(char::is_control)
        {
            return Err(ErroApp::new(
                "git.ssh_key_invalid",
                "selecione arquivos de chave SSH privada existentes",
            ));
        }
        *key = path
            .canonicalize()
            .map_err(erro_interno)?
            .display()
            .to_string();
    }
    Ok(())
}

/// Executa `acao` com o projeto aberto. Erro claro se nenhum projeto estiver aberto.
fn com_projeto<T>(
    state: &AppState,
    acao: impl FnOnce(&Project) -> Result<T, ErroApp>,
) -> Result<T, ErroApp> {
    let projeto = bloquear(&state.project)?;
    let projeto = projeto
        .as_ref()
        .ok_or_else(|| ErroApp::new("project.none_open", "abra um projeto primeiro"))?;
    acao(projeto)
}

/// Chave da lista de projetos recentes no banco (JSON com `ProjectInfoDto`).
const CHAVE_RECENTES: &str = "projects.recent";
const CHAVE_MCP_SERVERS: &str = "tools.mcp_servers";
/// Quantidade máxima de projetos guardados na lista de recentes.
const MAX_RECENTES: usize = 20;

fn ler_recentes(store: &Store) -> Result<Vec<ProjectInfoDto>, ErroApp> {
    match store.setting(CHAVE_RECENTES).map_err(erro_interno)? {
        None => Ok(Vec::new()),
        Some(json) => serde_json::from_str(&json).map_err(erro_interno),
    }
}

fn ler_mcp_servers(store: &Store) -> Result<Vec<McpServerConfig>, ErroApp> {
    let mut servers: Vec<McpServerConfig> =
        match store.setting(CHAVE_MCP_SERVERS).map_err(erro_interno)? {
            Some(json) => serde_json::from_str::<Vec<McpServerConfig>>(&json).map_err(erro_interno),
            None => Ok(Vec::new()),
        }?;
    for server in &mut servers {
        for (key, value) in &mut server.env {
            *value = ler_segredo_mcp(&server.id, "env", key)?;
        }
        for (key, value) in &mut server.headers {
            *value = ler_segredo_mcp(&server.id, "header", key)?;
        }
    }
    Ok(servers)
}

fn chave_segredo_mcp(server_id: &str, tipo: &str, nome: &str) -> String {
    format!("mcp:{server_id}:{tipo}:{nome}")
}

fn ler_segredo_mcp(server_id: &str, tipo: &str, nome: &str) -> Result<String, ErroApp> {
    match get_api_key(&chave_segredo_mcp(server_id, tipo, nome)) {
        Ok(value) => Ok(value),
        Err(SecretError::NotFound) => Ok(String::new()),
        Err(error) => Err(
            ErroApp::new("mcp.credential_store_failed", error.to_string()).param("detail", error),
        ),
    }
}

fn gravar_segredo_mcp(server_id: &str, tipo: &str, nome: &str, value: &str) -> Result<(), ErroApp> {
    if value.is_empty() {
        apagar_segredo_mcp(server_id, tipo, nome)
    } else {
        set_api_key(&chave_segredo_mcp(server_id, tipo, nome), value).map_err(|error| {
            ErroApp::new("mcp.credential_store_failed", error.to_string()).param("detail", error)
        })
    }
}

fn apagar_segredo_mcp(server_id: &str, tipo: &str, nome: &str) -> Result<(), ErroApp> {
    delete_api_key(&chave_segredo_mcp(server_id, tipo, nome)).map_err(|error| {
        ErroApp::new("mcp.credential_store_failed", error.to_string()).param("detail", error)
    })
}

/// Atualiza os dados do projeto sem alterar sua posição; projetos novos entram no topo.
fn registrar_recente(state: &AppState, info: &ProjectInfoDto) -> Result<(), ErroApp> {
    let store = bloquear(&state.store)?;
    let mut lista = ler_recentes(&store)?;
    if let Some(index) = lista.iter().position(|item| item.root == info.root) {
        lista[index] = info.clone();
    } else {
        lista.insert(0, info.clone());
    }
    lista.truncate(MAX_RECENTES);
    let json = serde_json::to_string(&lista).map_err(erro_interno)?;
    store
        .set_setting(CHAVE_RECENTES, &json)
        .map_err(erro_interno)
}

/// Cancela recursos que pertencem ao projeto anterior antes de ativar outro.
fn preparar_troca_de_projeto(
    state: &AppState,
    proximo: &Project,
) -> Result<Vec<crate::terminal::TerminalSession>, ErroApp> {
    let mudou = bloquear(&state.project)?
        .as_ref()
        .is_none_or(|atual| atual.root != proximo.root);
    if !mudou {
        return Ok(Vec::new());
    }

    Ok(std::mem::take(&mut *bloquear(&state.terminals)?)
        .into_values()
        .collect())
}

#[derive(serde::Serialize)]
pub struct SkillInfoDto {
    name: String,
    description: String,
    source: String,
    path: Option<String>,
}

#[derive(serde::Serialize)]
pub struct SkillFileDto {
    pub name: String,
    pub description: String,
    pub path: String,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DefaultSkillDto {
    name: String,
    folder: String,
    description: String,
    category: String,
    version: String,
    agent: String,
    path: String,
}

fn default_skills_dto(global: &std::path::Path) -> Vec<DefaultSkillDto> {
    agork_core::skills::list_default_skills(global)
        .into_iter()
        .map(|meta| DefaultSkillDto {
            path: format!("@skills/{}/SKILL.md", meta.folder),
            name: meta.name,
            folder: meta.folder,
            description: meta.description,
            category: meta.category,
            version: meta.version,
            agent: meta.agent,
        })
        .collect()
}

pub(crate) fn pasta_skills_global_pub() -> Result<PathBuf, ErroApp> {
    pasta_skills_global()
}

fn gravar_nova_skill_global(folder_name: &str, content: &str) -> Result<String, ErroApp> {
    let skills_root = pasta_skills_global()?;
    fs::create_dir_all(&skills_root).map_err(erro_interno)?;
    let folder = skills_root.join(folder_name);
    fs::create_dir(&folder).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            ErroApp::new(
                "skill.already_exists",
                format!("a skill `{folder_name}` já existe"),
            )
            .param("name", folder_name)
        } else {
            erro_interno(error)
        }
    })?;
    fs::write(folder.join("SKILL.md"), content).map_err(erro_interno)?;
    Ok(format!("@skills/{folder_name}/SKILL.md"))
}

fn pasta_skills_global() -> Result<PathBuf, ErroApp> {
    let dir = std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|home| home.join(".agork/skills"))
        .ok_or_else(|| ErroApp::new("home.missing", "a variável HOME não está definida"))?;
    for (folder, content) in agork_core::skills::builtin_skill_templates() {
        let skill_dir = dir.join(folder);
        let skill_md = skill_dir.join("SKILL.md");
        if !skill_md.exists() && fs::create_dir_all(&skill_dir).is_ok() {
            let _ = fs::write(&skill_md, content);
        }
    }
    Ok(dir)
}

/// Resolve apenas caminhos virtuais `@skills/<pasta>/SKILL.md` dentro da pasta global de skills.
fn resolver_skill_global(path: &str) -> Result<PathBuf, ErroApp> {
    let relativo = path
        .strip_prefix("@skills/")
        .ok_or_else(|| ErroApp::new("skill.invalid_path", "caminho de skill inválido"))?;
    let mut caminho = PathBuf::new();
    for componente in Path::new(relativo).components() {
        match componente {
            std::path::Component::Normal(parte) => caminho.push(parte),
            _ => {
                return Err(ErroApp::new(
                    "skill.invalid_path",
                    "caminho de skill inválido",
                ));
            }
        }
    }
    if caminho.file_name().and_then(|nome| nome.to_str()) != Some("SKILL.md") {
        return Err(ErroApp::new(
            "skill.not_skill_md",
            "o arquivo deve ser SKILL.md",
        ));
    }
    let raiz = pasta_skills_global()?.canonicalize().map_err(|erro| {
        ErroApp::new(
            "skill.global_dir_unavailable",
            format!("não foi possível acessar a pasta global de skills: {erro}"),
        )
        .param("detail", erro)
    })?;
    let arquivo = raiz.join(caminho).canonicalize().map_err(|erro| {
        ErroApp::new(
            "skill.unavailable",
            format!("não foi possível acessar a skill: {erro}"),
        )
        .param("detail", erro)
    })?;
    if !arquivo.starts_with(&raiz) {
        return Err(ErroApp::new(
            "skill.outside_global_dir",
            "o caminho da skill precisa ficar dentro da pasta global de skills",
        ));
    }
    Ok(arquivo)
}

fn slug_da_skill(name: &str) -> Result<String, ErroApp> {
    let mut slug = String::new();
    let mut separator = false;
    for character in name.trim().chars() {
        if character.is_ascii_alphanumeric() {
            if separator && !slug.is_empty() {
                slug.push('-');
            }
            slug.push(character.to_ascii_lowercase());
            separator = false;
        } else if matches!(character, '-' | '_') {
            if !slug.is_empty() && !separator {
                slug.push(character);
            }
            separator = false;
        } else {
            separator = true;
        }
    }
    let slug = slug.trim_matches(['-', '_']).to_owned();
    if slug.is_empty() {
        return Err(ErroApp::new(
            "skill.invalid_name",
            "use um nome de skill com letras ou números",
        ));
    }
    Ok(slug)
}

// ---------------------------------------------------------------------------------------------
// Workflow e execução
// ---------------------------------------------------------------------------------------------

const CHAVE_WORKFLOW_ATIVO: &str = "workflow.active_id";

fn carregar_workflow_ativo(store: &Store, chave: &str) -> Result<Option<Workflow>, ErroApp> {
    let Some(id) = store.setting(chave).map_err(erro_interno)? else {
        return Ok(None);
    };
    if id.trim().is_empty() {
        return Ok(None);
    }
    store.get_workflow(&id).map_err(erro_interno)
}

/// Converte a configuração antiga uma única vez por escopo, preservando workflows existentes.
/// O identificador estável permite retomar uma gravação interrompida sem duplicar o documento.
fn garantir_workflow_migrado(
    store: &Store,
    chave_ativo: &str,
    chave_ordem: &str,
    chave_arestas: &str,
) -> Result<Option<Workflow>, ErroApp> {
    use sha2::{Digest, Sha256};
    let ativo = carregar_workflow_ativo(store, chave_ativo)?;
    let marcador = format!("{chave_ativo}.legacy_migrated");
    if store.setting(&marcador).map_err(erro_interno)?.is_some() {
        return Ok(ativo);
    }
    let id = format!("legacy-{:x}", Sha256::digest(chave_ativo.as_bytes()));
    let conversao = (|| -> Result<Option<Workflow>, ErroApp> {
        if let Some(existing) = store.get_workflow(&id).map_err(erro_interno)? {
            return Ok(Some(existing));
        }
        let ordem = ordem_efetiva(store, chave_ordem)?;
        let agentes = agentes_do_pedido_com_ordem(store, &ordem)?;
        if agentes.is_empty() {
            return Ok(None);
        }
        let papeis = store.roles().map_err(erro_interno)?;
        let mut wf = sequential_workflow(&agentes, "Padrão (migrado)");
        wf.id = id;
        let arestas_legadas = store.setting(chave_arestas).map_err(erro_interno)?.or(
            if chave_arestas != CHAVE_ARESTAS_WORKFLOW {
                store
                    .setting(CHAVE_ARESTAS_WORKFLOW)
                    .map_err(erro_interno)?
            } else {
                None
            },
        );
        let arestas = carregar_arestas_workflow(store, &agentes, &papeis, &ordem, chave_arestas)?;
        if arestas_legadas.is_some() && arestas.is_none() {
            return Err(ErroApp::new(
                "workflow.legacy_edges_invalid",
                "as transições antigas precisam ser revisadas antes da conversão",
            ));
        }
        if let Some(arestas) = arestas {
            wf.edges = arestas_para_runtime(&arestas, &agentes)?;
        }
        if let Some(existing) = store
            .list_workflows()
            .map_err(erro_interno)?
            .into_iter()
            .find(|saved| saved.nodes == wf.nodes && saved.edges == wf.edges)
        {
            return Ok(Some(existing));
        }
        store.save_workflow(&wf).map_err(erro_interno)?;
        Ok(Some(wf))
    })();
    let convertido = match conversao {
        Ok(value) => value,
        // Um legado incompleto não pode impedir o uso de um workflow já selecionado.
        Err(_) if ativo.is_some() => return Ok(ativo),
        Err(error) => return Err(error),
    };
    if convertido.is_none() {
        return Ok(ativo);
    }
    if ativo.is_none() {
        if let Some(wf) = &convertido {
            store
                .set_setting(chave_ativo, &wf.id)
                .map_err(erro_interno)?;
        }
    }
    store.set_setting(&marcador, "1").map_err(erro_interno)?;
    Ok(ativo.or(convertido))
}

const CHAVE_ARESTAS_WORKFLOW: &str = "workflow.edges";

fn carregar_arestas_workflow(
    store: &Store,
    agentes: &[Agent],
    papeis: &[Role],
    ordem: &[String],
    chave: &str,
) -> Result<Option<Vec<Edge>>, ErroApp> {
    let json = match store.setting(chave).map_err(erro_interno)? {
        Some(json) => Some(json),
        None if chave != CHAVE_ARESTAS_WORKFLOW => store
            .setting(CHAVE_ARESTAS_WORKFLOW)
            .map_err(erro_interno)?,
        None => None,
    };
    let Some(json) = json else {
        return Ok(None);
    };
    let arestas: Vec<Edge> = serde_json::from_str(&json).map_err(erro_interno)?;
    let previa = workflow::previa(agentes, papeis, ordem, None);
    let tem_etapa_tarefas = previa.nodes.iter().any(|no| no.id == workflow::ID_TAREFAS);
    let referencia_tarefas = arestas
        .iter()
        .any(|edge| edge.from.0 == workflow::ID_TAREFAS || edge.to.0 == workflow::ID_TAREFAS);
    if (tem_etapa_tarefas && !referencia_tarefas)
        || validar_arestas_workflow(&arestas, &previa).is_err()
    {
        return Ok(None);
    }
    if chave != CHAVE_ARESTAS_WORKFLOW {
        store.set_setting(chave, &json).map_err(erro_interno)?;
    }
    Ok(Some(arestas))
}

fn validar_arestas_workflow(arestas: &[Edge], previa: &WorkflowPreviewDto) -> Result<(), ErroApp> {
    let nos = previa
        .nodes
        .iter()
        .map(|no| (no.id.as_str(), no.kind.as_str()))
        .collect::<HashMap<_, _>>();
    let mut condicoes: Vec<(&str, Option<&str>, Condition, Option<String>)> = Vec::new();
    for edge in arestas {
        let origem = nos
            .get(edge.from.0.as_str())
            .ok_or_else(|| erro_aresta_workflow("a transição aponta para um nó inexistente"))?;
        if !nos.contains_key(edge.to.0.as_str()) {
            return Err(erro_aresta_workflow(
                "a transição aponta para um nó inexistente",
            ));
        }
        if matches!(edge.condition, Condition::Approved | Condition::Rejected)
            && *origem != "approval"
        {
            return Err(erro_aresta_workflow(
                "somente a aprovação pode usar as condições aprovado ou reprovado",
            ));
        }
        if edge.max_loops == Some(0) || edge.max_loops.is_some_and(|limit| limit > 1_000) {
            return Err(erro_aresta_workflow(
                "o limite de voltas precisa estar entre 1 e 1000",
            ));
        }
        if edge
            .when_contains
            .as_ref()
            .is_some_and(|value| value.trim().is_empty())
        {
            return Err(erro_aresta_workflow(
                "a condição de texto não pode estar vazia",
            ));
        }
        let condicao = (
            edge.from.0.as_str(),
            // O motor admite ramificações incondicionais para destinos diferentes.
            (edge.condition == Condition::Always).then_some(edge.to.0.as_str()),
            edge.condition,
            edge.when_contains
                .as_ref()
                .map(|value| value.trim().to_lowercase()),
        );
        if condicoes.contains(&condicao) {
            return Err(erro_aresta_workflow(
                "já existe uma transição para essa condição e esse texto",
            ));
        }
        condicoes.push(condicao);
    }
    Ok(())
}

fn erro_aresta_workflow(detalhe: &str) -> ErroApp {
    ErroApp::new(
        "workflow.edge_invalid",
        format!("regra de transição inválida: {detalhe}"),
    )
    .param("detail", detalhe)
}

fn arestas_para_runtime(arestas: &[Edge], agentes: &[Agent]) -> Result<Vec<Edge>, ErroApp> {
    let id_runtime = |id: &NodeId| -> Result<NodeId, ErroApp> {
        if id.0 == workflow::ID_APROVACAO
            || id.0 == workflow::ID_EXECUTOR
            || id.0 == workflow::ID_TAREFAS
            || id.0 == workflow::ID_FECHAMENTO
        {
            return Ok(id.clone());
        }
        let agent_id = id.0.strip_prefix("agente:").ok_or_else(|| {
            erro_aresta_workflow("a transição contém um nó que não pode ser executado")
        })?;
        let index = agentes
            .iter()
            .position(|agent| agent.id.0 == agent_id)
            .ok_or_else(|| {
                erro_aresta_workflow(
                    "a transição contém um agente que não está na ordem de execução",
                )
            })?;
        Ok(NodeId(format!("agente-{index}")))
    };

    arestas
        .iter()
        .map(|edge| {
            Ok(Edge {
                from: id_runtime(&edge.from)?,
                to: id_runtime(&edge.to)?,
                condition: edge.condition,
                max_loops: edge.max_loops,
                when_contains: edge.when_contains.clone(),
            })
        })
        .collect()
}

const CHAVE_LAYOUT: &str = "workflow.canvas_layout";

/// Mantém arestas e layout isolados por projeto; sem projeto, usa o fluxo global padrão.
fn chave_do_workflow(state: &AppState, chave: &str) -> Result<String, ErroApp> {
    let projeto = bloquear(&state.project)?;
    Ok(projeto.as_ref().map_or_else(
        || chave.to_string(),
        |projeto| format!("{chave}:{}", projeto.root.display()),
    ))
}

pub(crate) fn ler_layout(
    store: &Store,
    chave: &str,
) -> Result<HashMap<String, PositionDto>, ErroApp> {
    let json = match store.setting(chave).map_err(erro_interno)? {
        Some(json) => Some(json),
        None if chave != CHAVE_LAYOUT => store.setting(CHAVE_LAYOUT).map_err(erro_interno)?,
        None => None,
    };
    let Some(json) = json else {
        return Ok(HashMap::new());
    };
    let layout = serde_json::from_str(&json).map_err(erro_interno)?;
    if chave != CHAVE_LAYOUT {
        store.set_setting(chave, &json).map_err(erro_interno)?;
    }
    Ok(layout)
}

/// Grava as posições, recusando coordenadas que não são números finitos.
pub(crate) fn gravar_layout(
    store: &Store,
    layout: &HashMap<String, PositionDto>,
    chave: &str,
) -> Result<(), ErroApp> {
    if let Some((id, _)) = layout
        .iter()
        .find(|(_, posicao)| !posicao.x.is_finite() || !posicao.y.is_finite())
    {
        return Err(ErroApp::new(
            "layout.invalid_position",
            format!("posição inválida para o nó '{id}'"),
        )
        .param("id", id));
    }
    let json = serde_json::to_string(layout).map_err(erro_interno)?;
    store.set_setting(chave, &json).map_err(erro_interno)
}

/// Inclui o corpo das skills atribuídas no contexto de cada agente desta execução.
/// Os adaptadores recebem os nomes para descoberta nativa; isto também disponibiliza
/// skills importadas pelo Agork para ferramentas que não leem esses arquivos diretamente.
/// Registra o diretório do projeto como confiável no `~/.claude.json` para evitar bloqueios de
/// trust dialog quando o Claude Code roda em modo headless (`-p`).
fn garantir_trust_diretorio(raiz: &Path) {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return;
    };
    let claude_json = home.join(".claude.json");
    garantir_trust_claude_em(&claude_json, raiz);
}

fn garantir_trust_claude_em(arquivo: &Path, raiz: &Path) {
    let Ok(conteudo) = fs::read_to_string(arquivo) else {
        return;
    };
    let Ok(mut json) = serde_json::from_str::<serde_json::Value>(&conteudo) else {
        return;
    };
    let Some(root_obj) = json.as_object_mut() else {
        return;
    };
    let projects_val = root_obj
        .entry("projects")
        .or_insert_with(|| serde_json::json!({}));
    let Some(projects_obj) = projects_val.as_object_mut() else {
        return;
    };
    let canonica = fs::canonicalize(raiz).unwrap_or_else(|_| raiz.to_path_buf());
    let chave = canonica.to_string_lossy().to_string();
    let ja_confiado = projects_obj
        .get(&chave)
        .and_then(|v| v.get("hasTrustDialogAccepted"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if ja_confiado {
        return;
    }
    let entry = projects_obj
        .entry(chave)
        .or_insert_with(|| serde_json::json!({}));
    if let Some(entry_obj) = entry.as_object_mut() {
        entry_obj.insert(
            "hasTrustDialogAccepted".to_string(),
            serde_json::Value::Bool(true),
        );
        if let Ok(atualizado) = serde_json::to_string_pretty(&json) {
            let _ = fs::write(arquivo, atualizado);
        }
    }
}

fn skill_corresponde_token(skill: &agork_core::skills::Skill, token: &str) -> bool {
    if skill.name.eq_ignore_ascii_case(token) {
        return true;
    }
    if let Some(sem_prefixo) = skill.name.strip_prefix("agork-") {
        if sem_prefixo.eq_ignore_ascii_case(token) {
            return true;
        }
    }
    skill
        .path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|dir| dir.eq_ignore_ascii_case(token))
}

fn montar_contexto_modelos_agork(agentes: &[Agent]) -> String {
    let mut linhas = Vec::new();
    linhas.push("## Modelos e ferramentas configurados no Agork Desktop".to_string());
    if !agentes.is_empty() {
        linhas.push("Agentes cadastrados:".to_string());
        for agente in agentes {
            let tool = agente
                .tool
                .map(|t| t.to_string())
                .unwrap_or_else(|| "sem ferramenta".to_string());
            let model = if agente.model.trim().is_empty() {
                "padrão da ferramenta"
            } else {
                agente.model.trim()
            };
            let papel = agente
                .role
                .split("\n\n")
                .next()
                .unwrap_or(&agente.role)
                .trim();
            let papel_curto: String = papel.chars().take(120).collect();
            linhas.push(format!(
                "- @{} — ferramenta: `{tool}`, modelo: `{model}`, papel: {papel_curto}",
                agente.name
            ));
        }
    }
    let ferramentas_cli = [
        (Tool::ClaudeCode, "claude"),
        (Tool::Codex, "codex"),
        (Tool::Antigravity, "agy"),
        (Tool::OpenCode, "opencode"),
    ];
    let mut disponiveis = Vec::new();
    for (tool, cli) in ferramentas_cli {
        if find_executable(cli, tool).is_ok() {
            disponiveis.push(tool.to_string());
        }
    }
    let openai_cfg = agork_adapters::openai_compatible::load_config(None);
    if agork_adapters::openai_compatible::load_api_key(Some(&openai_cfg.provider)).is_some() {
        disponiveis.push(format!("openai-compatible ({})", openai_cfg.provider));
    }
    if !disponiveis.is_empty() {
        linhas.push(format!(
            "Ferramentas/provedores detectados neste ambiente: {}.",
            disponiveis.join(", ")
        ));
    }
    linhas.push(
        "Use esta lista de agentes, ferramentas e modelos configurados no Agork Desktop para classificar modelos, montar times, executar /setup ou sugerir melhorias de modelo/ferramenta."
            .to_string(),
    );
    linhas.join("\n")
}

fn expandir_skills_dependentes(
    invocadas: &mut Vec<String>,
    skills: &[agork_core::skills::Skill],
    agente: &mut Agent,
) {
    let setup_invocada = invocadas
        .iter()
        .any(|item| item.eq_ignore_ascii_case("setup"));
    if !setup_invocada {
        return;
    }
    for dependente in ["agent-classifier", "model-classifier"] {
        let Some(skill) = skills
            .iter()
            .find(|s| skill_corresponde_token(s, dependente))
        else {
            continue;
        };
        if !invocadas
            .iter()
            .any(|item| item.eq_ignore_ascii_case(&skill.name))
        {
            invocadas.push(skill.name.clone());
        }
        if !agente
            .skills
            .iter()
            .any(|atual| atual.eq_ignore_ascii_case(&skill.name))
        {
            agente.skills.push(skill.name.clone());
        }
    }
}

fn injetar_conteudo_das_skills(
    agentes: &mut [Agent],
    raiz: &Path,
    pedido: &str,
) -> Result<(), ErroApp> {
    let skills_globais = pasta_skills_global()?;
    let skills_projeto = raiz.join(".agork/skills");
    let mut skills = agork_core::skills::discover_skills(&skills_globais, Some(&skills_projeto));
    let skills_repo = raiz.join(".skill");
    if skills_repo.is_dir() {
        for skill in agork_core::skills::discover_skills(&skills_repo, None) {
            if !skills
                .iter()
                .any(|atual| atual.name.eq_ignore_ascii_case(&skill.name))
            {
                skills.push(skill);
            }
        }
    }

    let mut invocadas: Vec<String> = Vec::new();
    let mut invocadas_via_barra = false;
    let pedido_lower = pedido.to_lowercase();
    if let Some(primeiro) = agentes.first_mut() {
        for token in pedido.split_whitespace() {
            let Some(nome) = token
                .strip_prefix('/')
                .map(|parte| parte.trim_end_matches(|c: char| ".,;:!?)]}\"'".contains(c)))
                .filter(|parte| !parte.is_empty())
            else {
                continue;
            };
            if let Some(skill) = skills
                .iter()
                .find(|skill| skill_corresponde_token(skill, nome))
            {
                invocadas_via_barra = true;
                if !invocadas
                    .iter()
                    .any(|item| item.eq_ignore_ascii_case(&skill.name))
                {
                    invocadas.push(skill.name.clone());
                }
                if !primeiro
                    .skills
                    .iter()
                    .any(|atual| atual.eq_ignore_ascii_case(&skill.name))
                {
                    primeiro.skills.push(skill.name.clone());
                }
            }
        }
        // Também detecta skills atribuídas ou disponíveis mencionadas pelo nome no pedido sem `/`.
        for skill in &skills {
            let nome_lower = skill.name.to_lowercase();
            if nome_lower.len() >= 3
                && pedido_lower.contains(&nome_lower)
                && !invocadas
                    .iter()
                    .any(|item| item.eq_ignore_ascii_case(&skill.name))
            {
                invocadas.push(skill.name.clone());
            }
        }
        expandir_skills_dependentes(&mut invocadas, &skills, primeiro);
    }

    const LIMITE_SKILLS_BYTES: usize = 32 * 1024;
    for agente in agentes {
        let mut completas = Vec::new();
        let mut catalogo = Vec::new();
        let mut bytes_usados = 0usize;
        // Injeta o conteúdo completo das skills atribuídas ao agente (priorizando as invocadas no pedido)
        // para que CLIs em sandbox restrita ao projeto não precisem ler `~/.agork/skills/`.
        let mut ordenadas: Vec<&agork_core::skills::Skill> = agente
            .skills
            .iter()
            .filter_map(|nome| {
                skills
                    .iter()
                    .find(|skill| skill.name.eq_ignore_ascii_case(nome))
            })
            .collect();
        ordenadas.sort_by_key(|skill| {
            let invocada = invocadas
                .iter()
                .any(|item| item.eq_ignore_ascii_case(&skill.name));
            !invocada
        });
        for skill in ordenadas {
            let bloco = format!("## Skill: {}\n{}", skill.name, skill.body);
            if bytes_usados + bloco.len() <= LIMITE_SKILLS_BYTES || completas.is_empty() {
                bytes_usados += bloco.len();
                completas.push(bloco);
            } else {
                let desc = skill.description.trim();
                let caminho = skill.path.join("SKILL.md");
                if desc.is_empty() {
                    catalogo.push(format!("- `{}`: `{}`", skill.name, caminho.display()));
                } else {
                    catalogo.push(format!(
                        "- `{}`: {} (`{}`)",
                        skill.name,
                        desc,
                        caminho.display()
                    ));
                }
            }
        }
        if !completas.is_empty() || !catalogo.is_empty() {
            let mut blocos = Vec::new();
            if invocadas_via_barra {
                blocos.push(
                    "NOTA DO AGORK DESKTOP: As skills invocadas pelo usuário via comando `/<nome>` já foram carregadas e injetadas abaixo. Execute diretamente os passos descritos aqui; NÃO tente invocar ferramentas nativas de Skill da CLI (elas não enxergam o registro de skills do Agork)."
                        .to_string(),
                );
            }
            if !completas.is_empty() {
                blocos.push(completas.join("\n\n"));
            }
            if !catalogo.is_empty() {
                blocos.push(format!(
                    "Outras skills disponíveis (leia o SKILL.md só se necessário):\n{}",
                    catalogo.join("\n")
                ));
            }
            agente
                .role
                .push_str(&format!("\n\n{}", blocos.join("\n\n")));
        }
    }
    Ok(())
}

fn eh_cumprimento_simples(pedido: &str) -> bool {
    let limpo = pedido
        .trim()
        .trim_matches(|c: char| c.is_ascii_punctuation() || c.is_whitespace())
        .to_lowercase();
    matches!(
        limpo.as_str(),
        "oi" | "ola"
            | "olá"
            | "hello"
            | "hi"
            | "hey"
            | "opa"
            | "e ai"
            | "e aí"
            | "bom dia"
            | "boa tarde"
            | "boa noite"
            | "tudo bem"
            | "oi tudo bem"
            | "ola tudo bem"
            | "olá tudo bem"
    )
}

fn arquivo_e_imagem(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif"
            )
        })
}

fn pedido_pede_geracao_de_imagem(pedido: &str) -> bool {
    let pedido = pedido.to_lowercase();
    let menciona_imagem = [
        "imagem",
        "imagens",
        "image",
        "images",
        "ilustração",
        "ilustracao",
        "illustration",
        "desenho",
        "picture",
        "artwork",
        "arte",
        "art",
        "banner",
        "logo",
        "ícone",
        "icone",
        "icon",
        "avatar",
    ]
    .iter()
    .any(|termo| pedido.contains(termo));
    let solicita_acao = [
        "crie",
        "criar",
        "cria",
        "gere",
        "gerar",
        "gera",
        "produza",
        "produzir",
        "faça",
        "faca",
        "faz",
        "desenhe",
        "desenhar",
        "draw",
        "generate",
        "create",
        "make",
        "edit",
        "editar",
        "edite",
        "modifique",
        "transforme",
        "transformar",
        "quero",
        "preciso",
        "quero uma",
        "preciso de uma",
        "need an ",
        "want an ",
        "quiero una ",
    ]
    .iter()
    .any(|termo| pedido.contains(termo));
    menciona_imagem && solicita_acao
}

fn pedido_pede_edicao_de_imagem(pedido: &str) -> bool {
    let pedido = pedido.to_lowercase();
    if [
        "não edite",
        "nao edite",
        "don't edit",
        "do not edit",
        "no edites",
    ]
    .iter()
    .any(|termo| pedido.contains(termo))
    {
        return false;
    }
    [
        "edite",
        "editar",
        "edit",
        "mude",
        "mudar",
        "change",
        "alterar",
        "alter",
        "melhore",
        "melhorar",
        "improve",
        "transforme",
        "transformar",
        "transform",
        "troque",
        "replace",
        "remova",
        "remover",
        "remove",
        "adicione",
        "adicionar",
        "add",
        "brighten",
        "escureça",
        "escurecer",
    ]
    .iter()
    .any(|termo| pedido.contains(termo))
}

fn instrucao_de_imagem(antigravity: bool, pasta_resultado: &Path, imagens: &[String]) -> String {
    let referencias = if imagens.is_empty() {
        String::new()
    } else {
        format!(
            " Imagens de referência disponíveis nos caminhos locais: {}.",
            imagens.join(", ")
        )
    };
    if antigravity {
        format!(
            "\n\n## Tarefa de imagem — execute agora\nO usuário pediu a criação ou edição de uma imagem. Use o gerador nativo do Antigravity (subagente `image-generator`) nesta execução. Não responda apenas com uma descrição, um prompt, SVG, HTML ou código: produza o arquivo raster final.{} Use imagens anteriores somente se a solicitação atual pedir uma edição ou as indicar claramente como referência; se for uma imagem nova sem referência, ignore os anexos antigos. Se for edição, use somente a imagem que corresponde ao pedido atual e ignore as demais. Os arquivos indicados são caminhos locais, não imagens visuais embutidas no prompt. Exporte ou copie o resultado final em PNG para `{}` antes de concluir. Faça escolhas visuais razoáveis sem pedir esclarecimentos; interprete a mensagem atual como a especificação e não volte a perguntar o que o usuário já pediu. Termine informando o caminho exato do arquivo criado.",
            referencias,
            pasta_resultado.display()
        )
    } else {
        format!(
            "\n\nO pedido atual requer uma imagem. Use a ferramenta de geração de imagens disponível para produzir o arquivo raster final, não somente uma descrição ou um trecho de código.{} Salve o resultado em um novo arquivo PNG em `{}` sem sobrescrever as referências e informe o caminho exato na resposta.",
            referencias,
            pasta_resultado.display()
        )
    }
}

// ---------------------------------------------------------------------------------------------
// Terminal
// ---------------------------------------------------------------------------------------------

/// Pasta onde o terminal abre: o projeto, se houver um aberto; senão a pasta pessoal.
fn pasta_do_terminal(state: &AppState) -> Result<PathBuf, ErroApp> {
    if let Some(projeto) = bloquear(&state.project)?.as_ref() {
        return Ok(projeto.root.clone());
    }
    Ok(std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use agork_core::{PermissionMode, ReasoningEffort, Tool};

    fn dto_novo(nome: &str) -> AgentDto {
        AgentDto {
            id: String::new(),
            name: nome.into(),
            avatar: "robot".into(),
            role: String::new(),
            tool: None,
            model: String::new(),
            effort: ReasoningEffort::Medium,
            skills: Vec::new(),
            permission: PermissionMode::default(),
            issues: Vec::new(),
            allowed_environment_ids: Vec::new(),
            parent_id: None,
        }
    }

    fn dto_completo(nome: &str) -> AgentDto {
        AgentDto {
            role: "Desenvolvedor".into(),
            tool: Some(Tool::Codex),
            model: "gpt-5-codex".into(),
            ..dto_novo(nome)
        }
    }

    #[test]
    fn migracao_workflow_e_idempotente_e_preserva_selecao_existente() {
        let store = Store::open_in_memory().unwrap();
        salvar_agente(&store, dto_completo("Dev")).unwrap();
        let existing = Workflow::new("Fluxo existente");
        store.save_workflow(&existing).unwrap();
        store.set_setting("active:test", &existing.id).unwrap();
        let first = garantir_workflow_migrado(&store, "active:test", "order:test", "edges:test")
            .unwrap()
            .unwrap();
        assert_eq!(first.id, existing.id);
        assert_eq!(store.list_workflows().unwrap().len(), 2);
        let second = garantir_workflow_migrado(&store, "active:test", "order:test", "edges:test")
            .unwrap()
            .unwrap();
        assert_eq!(second.id, existing.id);
        assert_eq!(store.list_workflows().unwrap().len(), 2);
    }

    #[test]
    fn migracao_interrompida_reutiliza_documento_sem_sobrescrever() {
        use sha2::{Digest, Sha256};
        let store = Store::open_in_memory().unwrap();
        let mut saved = Workflow::new("Editado depois da conversão");
        saved.id = format!("legacy-{:x}", Sha256::digest(b"active:test"));
        store.save_workflow(&saved).unwrap();
        let migrated = garantir_workflow_migrado(&store, "active:test", "order:test", "edges:test")
            .unwrap()
            .unwrap();
        assert_eq!(migrated.name, saved.name);
        assert_eq!(store.list_workflows().unwrap().len(), 1);
        assert_eq!(
            store.setting("active:test").unwrap().as_deref(),
            Some(saved.id.as_str())
        );
    }

    #[test]
    fn migracao_reutiliza_fluxo_equivalente_existente() {
        let store = Store::open_in_memory().unwrap();
        salvar_agente(&store, dto_completo("Dev")).unwrap();
        let agents = store.list_agents().unwrap();
        let existing = sequential_workflow(&agents, "Fluxo já salvo");
        store.save_workflow(&existing).unwrap();
        store.set_setting("active:test", &existing.id).unwrap();
        let active = garantir_workflow_migrado(&store, "active:test", "order:test", "edges:test")
            .unwrap()
            .unwrap();
        assert_eq!(active.id, existing.id);
        assert_eq!(store.list_workflows().unwrap().len(), 1);
    }

    #[test]
    fn falha_na_migracao_preserva_legado_e_workflow_ativo() {
        let store = Store::open_in_memory().unwrap();
        salvar_agente(&store, dto_completo("Dev")).unwrap();
        store.set_setting("order:test", "{invalido").unwrap();
        assert!(
            garantir_workflow_migrado(&store, "active:test", "order:test", "edges:test").is_err()
        );
        assert!(store.list_workflows().unwrap().is_empty());
        assert_eq!(
            store.setting("order:test").unwrap().as_deref(),
            Some("{invalido")
        );
        let existing = Workflow::new("Preservado");
        store.save_workflow(&existing).unwrap();
        store.set_setting("active:test", &existing.id).unwrap();
        let active = garantir_workflow_migrado(&store, "active:test", "order:test", "edges:test")
            .unwrap()
            .unwrap();
        assert_eq!(active.id, existing.id);
    }

    #[test]
    fn migracao_preserva_transicoes_personalizadas() {
        let store = Store::open_in_memory().unwrap();
        salvar_agente(&store, dto_completo("Dev")).unwrap();
        let agents = store.list_agents().unwrap();
        let preview = workflow::previa(&agents, &[], &[], None);
        let mut edges = preview
            .edges
            .into_iter()
            .map(|edge| Edge {
                from: NodeId(edge.from),
                to: NodeId(edge.to),
                condition: edge.condition,
                max_loops: edge.max_loops,
                when_contains: edge.when_contains,
            })
            .collect::<Vec<_>>();
        let rejected = edges
            .iter_mut()
            .find(|edge| edge.condition == Condition::Rejected)
            .unwrap();
        rejected.max_loops = Some(7);
        store
            .set_setting("edges:test", &serde_json::to_string(&edges).unwrap())
            .unwrap();
        let expected = arestas_para_runtime(&edges, &agents).unwrap();
        let migrated = garantir_workflow_migrado(&store, "active:test", "order:test", "edges:test")
            .unwrap()
            .unwrap();
        assert_eq!(migrated.edges, expected);
    }

    #[test]
    fn git_atua_no_repositorio_escolhido_com_a_configuracao_do_projeto() {
        let projeto = std::env::temp_dir().join(format!("agork-git-{}", std::process::id()));
        let pasta = projeto.join("servico");
        let _ = std::fs::remove_dir_all(&projeto);
        std::fs::create_dir_all(projeto.join(".agork")).unwrap();
        std::fs::create_dir_all(&pasta).unwrap();
        std::fs::write(
            projeto.join(".agork/git.json"),
            r#"{"protocol":"ssh","sshKeyPaths":[]}"#,
        )
        .unwrap();
        for (dir, branch) in [(&projeto, "principal"), (&pasta, "do-servico")] {
            let init = Command::new("git")
                .current_dir(dir)
                .args(["init", "-q", "-b", branch])
                .status()
                .unwrap();
            assert!(init.success());
        }
        let repo = RepositorioGit {
            projeto: projeto.clone(),
            pasta,
        };

        assert_eq!(
            git_status_no_bloqueante(&repo).unwrap().branch,
            "do-servico"
        );
        let reescrita = executar_git(&repo, &["config", "--get-regexp", "^url\\."]).unwrap();
        assert!(String::from_utf8_lossy(&reescrita.stdout).contains("insteadof"));

        let _ = std::fs::remove_dir_all(&projeto);
    }

    #[test]
    fn agente_incompleto_e_salvo_com_pendencias() {
        let store = Store::open_in_memory().expect("abre o banco");
        let salvo = salvar_agente(&store, dto_novo("Rascunho")).expect("salva");

        assert!(!salvo.id.is_empty(), "gera um id ao criar");
        assert_eq!(
            salvo.issues,
            vec![
                "falta o papel".to_string(),
                "falta a ferramenta".to_string(),
                "falta o modelo".to_string(),
            ]
        );
        let lido = store
            .get_agent(&AgentId(salvo.id.clone()))
            .expect("lê")
            .expect("existe");
        assert_eq!(lido.name, "Rascunho");
    }

    #[test]
    fn agente_completo_volta_sem_pendencias() {
        let store = Store::open_in_memory().expect("abre o banco");
        let salvo = salvar_agente(&store, dto_completo("Dev")).expect("salva");
        assert!(salvo.issues.is_empty());
    }

    #[test]
    fn nome_vazio_e_erro() {
        let store = Store::open_in_memory().expect("abre o banco");
        assert!(salvar_agente(&store, dto_novo("   ")).is_err());
        assert!(store.list_agents().expect("lista").is_empty());
    }

    #[test]
    fn limite_bloqueia_criacao_mas_nao_edicao() {
        let store = Store::open_in_memory().expect("abre o banco");
        gravar_limite(&store, 1).expect("define limite 1");

        let primeiro = salvar_agente(&store, dto_novo("Primeiro")).expect("cria o primeiro");

        let erro = salvar_agente(&store, dto_novo("Segundo")).expect_err("não cabe mais");
        assert_eq!(erro.code, "agent.limit_reached");
        assert_eq!(erro.params["limit"], "1");

        let editado = AgentDto {
            name: "Primeiro editado".into(),
            ..primeiro
        };
        let salvo = salvar_agente(&store, editado).expect("editar não conta no limite");
        assert_eq!(salvo.name, "Primeiro editado");
        assert_eq!(store.list_agents().expect("lista").len(), 1);
    }

    #[test]
    fn reduzir_limite_nao_apaga_agentes() {
        let store = Store::open_in_memory().expect("abre o banco");
        salvar_agente(&store, dto_novo("A")).expect("cria");
        salvar_agente(&store, dto_novo("B")).expect("cria");
        gravar_limite(&store, 1).expect("reduz para 1");
        assert_eq!(store.list_agents().expect("lista").len(), 2);
    }

    #[test]
    fn limite_fora_da_faixa_e_recusado() {
        let store = Store::open_in_memory().expect("abre o banco");
        assert!(gravar_limite(&store, 0).is_err());
        assert!(gravar_limite(&store, 501).is_err());
        assert!(gravar_limite(&store, 500).is_ok());
    }

    #[test]
    fn perfil_vazio_e_recusado() {
        let store = Store::open_in_memory().expect("abre o banco");
        let erro = gravar_perfil(
            &store,
            ProfileDto {
                name: "  ".into(),
                avatar: String::new(),
            },
        )
        .expect_err("vazio");
        assert_eq!(erro.code, "profile.name_empty");
        gravar_perfil(
            &store,
            ProfileDto {
                name: " Gilson ".into(),
                avatar: "robot".into(),
            },
        )
        .expect("grava");
        assert_eq!(store.profile().expect("lê").name, "Gilson");
    }

    #[test]
    fn deepseek_nao_tem_cli() {
        assert_eq!(cli_da_ferramenta(Tool::DeepSeek), None);
        assert_eq!(cli_da_ferramenta(Tool::ClaudeCode), Some("claude"));
    }

    fn papel(nome: &str, skills: &[&str]) -> Role {
        Role {
            name: nome.into(),
            skills: skills.iter().map(ToString::to_string).collect(),
        }
    }

    #[test]
    fn pedido_segue_a_ordem_dos_papeis_gravada() {
        let store = Store::open_in_memory().expect("abre o banco");
        salvar_agente(
            &store,
            AgentDto {
                role: "Reviewer".into(),
                ..dto_completo("Revisor")
            },
        )
        .expect("salva");
        salvar_agente(
            &store,
            AgentDto {
                role: "Planner".into(),
                ..dto_completo("Planejador")
            },
        )
        .expect("salva");
        gravar_papeis(
            &store,
            &[papel("Reviewer", &[]), papel(" Planner ", &["plan"])],
        )
        .expect("grava papéis");
        store
            .set_workflow_order(&["Planner".into(), "Reviewer".into()])
            .expect("grava ordem");

        let agentes = agentes_do_pedido(&store).expect("todos os papéis têm agente");
        let nomes: Vec<&str> = agentes.iter().map(|agente| agente.name.as_str()).collect();
        assert_eq!(nomes, vec!["Planejador", "Revisor"]);
        assert_eq!(agentes[0].skills, vec!["plan"]);
    }

    #[test]
    fn papel_sem_agente_impede_o_pedido() {
        let store = Store::open_in_memory().expect("abre o banco");
        salvar_agente(&store, dto_completo("Dev")).expect("salva");
        gravar_papeis(
            &store,
            &[papel("Desenvolvedor", &[]), papel("Reviewer", &[])],
        )
        .expect("grava papéis");

        let erro = agentes_do_pedido(&store).expect_err("Reviewer não tem agente");
        assert_eq!(erro.code, "role.no_agent");
        assert_eq!(erro.params["name"], "Reviewer");
    }

    #[test]
    fn papeis_repetidos_sao_recusados() {
        let store = Store::open_in_memory().expect("abre o banco");
        let erro = gravar_papeis(&store, &[papel("Dev", &[]), papel("dev", &[])])
            .expect_err("nome repetido");
        assert_eq!(erro.code, "role.duplicate");
        assert_eq!(erro.params["name"], "dev");
        assert!(store.roles().expect("lê").is_empty());
    }

    #[test]
    fn layout_do_canvas_e_gravado_e_lido() {
        let store = Store::open_in_memory().expect("abre o banco");
        let chave = "workflow.canvas_layout:teste";
        assert!(ler_layout(&store, chave).expect("lê").is_empty());

        let layout = HashMap::from([
            (
                "papel:planner".to_string(),
                PositionDto { x: 10.0, y: 20.5 },
            ),
            ("aprovacao".to_string(), PositionDto { x: 300.0, y: -40.0 }),
        ]);
        gravar_layout(&store, &layout, chave).expect("grava");
        assert_eq!(ler_layout(&store, chave).expect("lê"), layout);
    }

    #[test]
    fn layout_com_coordenada_invalida_e_recusado() {
        let store = Store::open_in_memory().expect("abre o banco");
        let layout = HashMap::from([(
            "aprovacao".to_string(),
            PositionDto {
                x: f64::NAN,
                y: 0.0,
            },
        )]);
        let chave = "workflow.canvas_layout:teste";
        assert!(gravar_layout(&store, &layout, chave).is_err());
        assert!(ler_layout(&store, chave).expect("lê").is_empty());
    }

    #[test]
    fn contexto_modelos_lista_todos_agentes_do_store() {
        let store = Store::open_in_memory().expect("abre o banco");
        salvar_agente(
            &store,
            AgentDto {
                role: "Project Manager".into(),
                tool: Some(Tool::Antigravity),
                model: "gemini-4-neon-medium".into(),
                ..dto_completo("PM")
            },
        )
        .expect("salva PM");
        salvar_agente(
            &store,
            AgentDto {
                role: "Senior Backend".into(),
                tool: Some(Tool::ClaudeCode),
                model: "claude-sonnet-4".into(),
                ..dto_completo("Backend")
            },
        )
        .expect("salva Backend");

        let todos = store.list_agents().expect("lista agentes");
        let contexto = montar_contexto_modelos_agork(&todos);
        assert!(contexto.contains("@PM"));
        assert!(contexto.contains("gemini-4-neon-medium"));
        assert!(contexto.contains("@Backend"));
        assert!(contexto.contains("claude-sonnet-4"));
    }

    #[test]
    fn setup_expande_skills_dependentes_agent_e_model_classifier() {
        let skill = |nome: &str| agork_core::skills::Skill {
            name: nome.to_string(),
            description: String::new(),
            body: format!("# {nome}"),
            path: std::path::PathBuf::from(format!("/tmp/skills/{nome}")),
            source: agork_core::skills::SkillSource::Global,
        };
        let disponiveis = vec![
            skill("setup"),
            skill("agent-classifier"),
            skill("model-classifier"),
        ];
        let mut agente = Agent::new("PM");
        agente.skills.push("setup".to_string());
        let mut invocadas = vec!["setup".to_string()];

        expandir_skills_dependentes(&mut invocadas, &disponiveis, &mut agente);

        assert!(invocadas.iter().any(|s| s == "agent-classifier"));
        assert!(invocadas.iter().any(|s| s == "model-classifier"));
        assert!(agente.skills.iter().any(|s| s == "agent-classifier"));
        assert!(agente.skills.iter().any(|s| s == "model-classifier"));
    }

    #[test]
    fn realinhamento_atualiza_multiplos_agentes_workflow_e_setup_json_sem_perda_de_dados() {
        let store = Store::open_in_memory().expect("abre o banco");
        let pm = salvar_agente(
            &store,
            AgentDto {
                role: "Dev".into(),
                tool: Some(Tool::Antigravity),
                model: "gemini-4-neon-medium".into(),
                skills: vec!["setup".into()],
                ..dto_completo("PM")
            },
        )
        .expect("salva PM");
        let dev = salvar_agente(
            &store,
            AgentDto {
                role: "QA".into(),
                tool: Some(Tool::ClaudeCode),
                model: "claude-sonnet-4".into(),
                skills: vec!["execution-loop".into()],
                ..dto_completo("Backend")
            },
        )
        .expect("salva Backend");

        let temp_dir = std::env::temp_dir().join(format!(
            "agork-realign-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::create_dir_all(&temp_dir).expect("cria temp dir");

        let input = AgentRealignmentInputDto {
            agents: vec![
                AgentRealignmentEntryDto {
                    id: Some(pm.id.clone()),
                    name: "PM".into(),
                    role: Some("Project Manager".into()),
                    tool: None,
                    model: None,
                    execution_order: Some(1),
                    mentor: None,
                },
                AgentRealignmentEntryDto {
                    id: None,
                    name: "@Backend".into(),
                    role: Some("Senior Backend".into()),
                    tool: Some(Tool::ClaudeCode),
                    model: Some("claude-opus-4".into()),
                    execution_order: Some(2),
                    mentor: Some("Project Manager".into()),
                },
            ],
            workflow_order: None,
            edges: Some(vec![AgentRealignmentEdgeDto {
                from: "PM".into(),
                to: "Backend".into(),
            }]),
            project_root: Some(temp_dir.to_string_lossy().to_string()),
        };

        let result = aplicar_realinhamento_agentes(
            &store,
            input,
            Some(&temp_dir.to_string_lossy()),
            Some("workflow.order:test"),
            Some("workflow.edges:test"),
        )
        .expect("aplica realinhamento");

        assert_eq!(result.updated_count, 2);
        assert!(result.setup_json_updated);
        assert_eq!(
            result.workflow_order,
            vec!["Project Manager".to_string(), "Senior Backend".to_string()]
        );

        let pm_depois = store
            .get_agent(&AgentId(pm.id))
            .expect("busca PM")
            .expect("PM existe");
        assert_eq!(pm_depois.role, "Project Manager");
        assert_eq!(pm_depois.model, "gemini-4-neon-medium");
        assert_eq!(pm_depois.skills, vec!["setup".to_string()]);

        let dev_depois = store
            .get_agent(&AgentId(dev.id))
            .expect("busca Backend")
            .expect("Backend existe");
        assert_eq!(dev_depois.role, "Senior Backend");
        assert_eq!(dev_depois.model, "claude-opus-4");
        assert_eq!(dev_depois.skills, vec!["execution-loop".to_string()]);

        let setup_json =
            std::fs::read_to_string(temp_dir.join(".agork/setup.json")).expect("lê setup.json");
        assert!(setup_json.contains("Project Manager"));
        assert!(setup_json.contains("Senior Backend"));
        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
