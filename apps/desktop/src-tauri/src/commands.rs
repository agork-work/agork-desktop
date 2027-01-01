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

/// Nome do workflow montado pelo `start_run`.
const NOME_DO_PEDIDO: &str = "pedido";

/// Retorna a versão incluída no bundle instalado.
#[tauri::command]
pub fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Motivo pelo qual o app está usando o banco temporário em memória, se aplicável.
#[tauri::command]
pub fn database_warning(state: State<'_, AppState>) -> Option<String> {
    state.aviso_banco.clone()
}

// ---------------------------------------------------------------------------------------------
// Perfil e padrões
// ---------------------------------------------------------------------------------------------

/// Restaura do disco as conversas independentes de projeto.
#[tauri::command]
pub fn load_chat_history() -> Result<serde_json::Value, ErroApp> {
    let Some(path) = arquivo_de_historico_de_chat() else {
        return Err(ErroApp::new(
            "history.load_failed",
            "HOME não está definido",
        ));
    };
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(erro_interno),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(serde_json::Value::Array(Vec::new()))
        }
        Err(error) => Err(erro_interno(error)),
    }
}

/// Persiste o histórico completo por gravação atômica para evitar arquivos parciais.
#[tauri::command]
pub async fn save_chat_history(history: serde_json::Value) -> Result<(), ErroApp> {
    if !history.is_array() {
        return Err(ErroApp::new(
            "history.save_failed",
            "formato de histórico inválido",
        ));
    }
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = arquivo_de_historico_de_chat() else {
            return Err(ErroApp::new(
                "history.save_failed",
                "HOME não está definido",
            ));
        };
        let parent = path
            .parent()
            .ok_or_else(|| ErroApp::new("history.save_failed", "caminho inválido"))?;
        fs::create_dir_all(parent).map_err(erro_interno)?;
        let temporary = parent.join("chat-history.json.tmp");
        let bytes = serde_json::to_vec(&history).map_err(erro_interno)?;
        fs::write(&temporary, bytes).map_err(erro_interno)?;
        fs::rename(&temporary, &path).map_err(erro_interno)
    })
    .await
    .map_err(erro_interno)?
}

fn arquivo_de_historico_de_projeto(root: &str) -> Option<PathBuf> {
    let base = arquivo_de_historico_de_chat()?.parent()?.to_path_buf();
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in root.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    Some(base.join("project-chats").join(format!("{hash:016x}.json")))
}

/// Restaura do disco o histórico de mensagens de um projeto (compartilhado entre dev e produção).
#[tauri::command]
pub async fn load_project_messages(root: String) -> Result<serde_json::Value, ErroApp> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = arquivo_de_historico_de_projeto(&root) else {
            return Err(ErroApp::new(
                "history.load_failed",
                "HOME não está definido",
            ));
        };
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(erro_interno),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Ok(serde_json::Value::Array(Vec::new()))
            }
            Err(error) => Err(erro_interno(error)),
        }
    })
    .await
    .map_err(erro_interno)?
}

/// Persiste o histórico de mensagens de um projeto por gravação atômica em `~/.agork/project-chats/`.
#[tauri::command]
pub async fn save_project_messages(
    root: String,
    messages: serde_json::Value,
) -> Result<(), ErroApp> {
    if !messages.is_array() {
        return Err(ErroApp::new(
            "history.save_failed",
            "formato de histórico inválido",
        ));
    }
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = arquivo_de_historico_de_projeto(&root) else {
            return Err(ErroApp::new(
                "history.save_failed",
                "HOME não está definido",
            ));
        };
        let parent = path
            .parent()
            .ok_or_else(|| ErroApp::new("history.save_failed", "caminho inválido"))?;
        fs::create_dir_all(parent).map_err(erro_interno)?;
        let temporary = path.with_extension("json.tmp");
        let bytes = serde_json::to_vec(&messages).map_err(erro_interno)?;
        fs::write(&temporary, bytes).map_err(erro_interno)?;
        fs::rename(&temporary, &path).map_err(erro_interno)
    })
    .await
    .map_err(erro_interno)?
}

/// Abre links web do chat no navegador padrão, limitando a entrada a HTTP/HTTPS.
#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), ErroApp> {
    let parsed = reqwest::Url::parse(&url).map_err(erro_interno)?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(ErroApp::new(
            "url.invalid",
            "somente links HTTP e HTTPS podem ser abertos",
        ));
    }
    #[cfg(target_os = "macos")]
    let result = Command::new("open").arg(parsed.as_str()).spawn();
    #[cfg(target_os = "linux")]
    let result = Command::new("xdg-open").arg(parsed.as_str()).spawn();
    #[cfg(target_os = "windows")]
    let result = Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", parsed.as_str()])
        .spawn();
    result.map(|_| ()).map_err(erro_interno)
}

/// Abre um arquivo ou diretório local referenciado em links Markdown do chat.
#[tauri::command]
pub fn open_local_path(state: State<'_, AppState>, path: String) -> Result<(), ErroApp> {
    let bruto = path.trim();
    if bruto.is_empty() {
        return Err(ErroApp::new("path.empty", "caminho vazio"));
    }
    let sem_ancora = bruto.split('#').next().unwrap_or(bruto);
    let caminho_str = if sem_ancora.to_ascii_lowercase().starts_with("file://") {
        let parsed = reqwest::Url::parse(sem_ancora).map_err(erro_interno)?;
        parsed
            .to_file_path()
            .map_err(|_| ErroApp::new("path.invalid", "URL file:// inválida"))?
    } else {
        let sem_linha = sem_ancora
            .rsplit_once(':')
            .and_then(|(prefixo, sufixo)| {
                sufixo
                    .chars()
                    .all(|c| c.is_ascii_digit())
                    .then_some(prefixo)
            })
            .unwrap_or(sem_ancora);
        let candidato = PathBuf::from(sem_linha);
        if candidato.is_absolute() {
            candidato
        } else {
            let projeto = bloquear(&state.project)?;
            let Some(raiz) = projeto.as_ref().map(|p| p.root.clone()) else {
                return Err(ErroApp::new(
                    "path.no_project",
                    "nenhum projeto aberto para resolver caminho relativo",
                ));
            };
            raiz.join(candidato)
        }
    };
    let canonico = caminho_str.canonicalize().map_err(|_| {
        ErroApp::new(
            "path.not_found",
            format!("arquivo ou pasta não encontrado: {}", caminho_str.display()),
        )
    })?;
    #[cfg(target_os = "macos")]
    let result = Command::new("open").arg(&canonico).spawn();
    #[cfg(target_os = "linux")]
    let result = Command::new("xdg-open").arg(&canonico).spawn();
    #[cfg(target_os = "windows")]
    let result = Command::new("rundll32")
        .args([
            "url.dll,FileProtocolHandler",
            &canonico.display().to_string(),
        ])
        .spawn();
    result.map(|_| ()).map_err(erro_interno)
}

#[tauri::command]
pub fn get_profile(state: State<'_, AppState>) -> Result<ProfileDto, ErroApp> {
    let store = bloquear(&state.store)?;
    let mut profile = store
        .profile()
        .map(ProfileDto::from)
        .map_err(erro_interno)?;
    profile.avatar = store
        .setting("profile.avatar")
        .map_err(erro_interno)?
        .unwrap_or_default();
    Ok(profile)
}

/// Mantém uma cópia mínima das preferências visuais para a integração local do Editor.
#[tauri::command]
pub fn cache_editor_preferences(
    state: State<'_, AppState>,
    preferences: serde_json::Value,
) -> Result<(), ErroApp> {
    let mut snapshot = serde_json::Map::new();
    for key in [
        "theme",
        "appFont",
        "appFontSize",
        "terminalFont",
        "terminalFontSize",
    ] {
        if let Some(value) = preferences.get(key) {
            snapshot.insert(key.to_owned(), value.clone());
        }
    }
    let serialized = serde_json::to_string(&snapshot).map_err(erro_interno)?;
    bloquear(&state.store)?
        .set_setting("editor.preferences", &serialized)
        .map_err(erro_interno)
}

/// Exibe o setup somente quando o banco e as skills globais ainda não têm configuração.
#[tauri::command]
pub fn initial_setup_pending(state: State<'_, AppState>) -> Result<bool, ErroApp> {
    let configurado_no_banco = bloquear(&state.store)?
        .has_configuration()
        .map_err(erro_interno)?;
    if configurado_no_banco {
        return Ok(false);
    }
    let skills_globais = pasta_skills_global()?;
    Ok(agork_core::skills::discover_skills(&skills_globais, None).is_empty())
}

/// Lista as famílias tipográficas instaladas pelo sistema operacional.
#[tauri::command]
pub async fn list_system_fonts() -> Result<Vec<String>, ErroApp> {
    tauri::async_runtime::spawn_blocking(list_system_fonts_blocking)
        .await
        .map_err(erro_interno)?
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

#[tauri::command]
pub fn set_profile(state: State<'_, AppState>, profile: ProfileDto) -> Result<(), ErroApp> {
    let store = bloquear(&state.store)?;
    gravar_perfil(&store, profile)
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

#[tauri::command]
pub fn get_agent_defaults(state: State<'_, AppState>) -> Result<AgentDefaultsDto, ErroApp> {
    let store = bloquear(&state.store)?;
    store
        .agent_defaults()
        .map(AgentDefaultsDto::from)
        .map_err(erro_interno)
}

#[tauri::command]
pub fn set_agent_defaults(
    state: State<'_, AppState>,
    defaults: AgentDefaultsDto,
) -> Result<(), ErroApp> {
    let store = bloquear(&state.store)?;
    store
        .set_agent_defaults(AgentDefaults::from(defaults))
        .map_err(erro_interno)
}

// ---------------------------------------------------------------------------------------------
// Agentes
// ---------------------------------------------------------------------------------------------

#[tauri::command]
pub fn get_agent_agy_permissions(
    state: State<'_, AppState>,
    agent_id: String,
) -> Result<Vec<String>, ErroApp> {
    let store = bloquear(&state.store)?;
    let key = format!("agent.agy_permissions.{}", agent_id.trim());
    let raw = store.setting(&key).map_err(erro_interno)?;
    let perms = raw
        .and_then(|v| serde_json::from_str::<Vec<String>>(&v).ok())
        .unwrap_or_default();
    Ok(perms)
}

#[tauri::command]
pub fn set_agent_agy_permissions(
    state: State<'_, AppState>,
    agent_id: String,
    permissions: Vec<String>,
) -> Result<Vec<String>, ErroApp> {
    let mut cleaned: Vec<String> = permissions
        .into_iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    cleaned.sort();
    cleaned.dedup();
    let store = bloquear(&state.store)?;
    let key = format!("agent.agy_permissions.{}", agent_id.trim());
    let json = serde_json::to_string(&cleaned).map_err(erro_interno)?;
    store.set_setting(&key, &json).map_err(erro_interno)?;
    Ok(cleaned)
}

#[tauri::command]
pub fn list_agents(state: State<'_, AppState>) -> Result<Vec<AgentDto>, ErroApp> {
    let store = bloquear(&state.store)?;
    let agentes = store.list_agents().map_err(erro_interno)?;
    agentes
        .iter()
        .map(|agente| {
            let mut dto = AgentDto::from(agente);
            dto.avatar = store
                .setting(&format!("agent.avatar.{}", agente.id.0))
                .map_err(erro_interno)?
                .unwrap_or_default();
            dto.allowed_environment_ids = store
                .setting(&format!("agent.allowed_envs.{}", agente.id.0))
                .map_err(erro_interno)?
                .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
                .unwrap_or_default();
            dto.parent_id = store
                .setting(&format!("agent.parent.{}", agente.id.0))
                .map_err(erro_interno)?
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            Ok(dto)
        })
        .collect()
}

#[tauri::command]
pub fn save_agent(state: State<'_, AppState>, agent: AgentDto) -> Result<AgentDto, ErroApp> {
    let store = bloquear(&state.store)?;
    salvar_agente(&store, agent)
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

#[tauri::command]
pub fn apply_agent_realignment(
    state: State<'_, AppState>,
    input: AgentRealignmentInputDto,
) -> Result<AgentRealignmentResultDto, ErroApp> {
    let project_root = input.project_root.clone().or_else(|| {
        state
            .project
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|p| p.root.to_string_lossy().to_string()))
    });
    let chave_ordem = chave_do_workflow(&state, CHAVE_ORDEM_WORKFLOW).ok();
    let chave_arestas = chave_do_workflow(&state, CHAVE_ARESTAS_WORKFLOW).ok();
    let store = bloquear(&state.store)?;
    aplicar_realinhamento_agentes(
        &store,
        input,
        project_root.as_deref(),
        chave_ordem.as_deref(),
        chave_arestas.as_deref(),
    )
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

#[tauri::command]
pub fn delete_agent(state: State<'_, AppState>, id: String) -> Result<(), ErroApp> {
    let store = bloquear(&state.store)?;
    store
        .delete_agent(&AgentId(id.clone()))
        .map_err(erro_interno)?;
    store
        .set_setting(&format!("agent.avatar.{id}"), "")
        .map_err(erro_interno)
}

/// Remove toda a pasta de dados do Agork após a confirmação na interface.
#[tauri::command]
pub fn clear_agork_data(
    state: State<'_, AppState>,
    vault_password: Option<String>,
) -> Result<(), ErroApp> {
    crate::data_management::verificar_senha_vault_se_inicializado(&state, vault_password)?;
    for run in std::mem::take(&mut *bloquear(&state.runs)?).into_values() {
        run.cancelar();
    }
    for terminal in std::mem::take(&mut *bloquear(&state.terminals)?).into_values() {
        terminal.encerrar();
    }
    *bloquear(&state.project)? = None;

    let Some(path) = crate::state::pasta_do_agork() else {
        return Err(ErroApp::new(
            "home.missing",
            "a variável HOME não está definida",
        ));
    };
    // Bloqueia operações de persistência durante a remoção; o frontend encerra o app ao receber
    // sucesso, então a conexão SQLite não será reutilizada.
    let _store = bloquear(&state.store)?;
    let mcp_servers = match _store.setting(CHAVE_MCP_SERVERS).map_err(erro_interno)? {
        Some(json) => serde_json::from_str::<Vec<McpServerConfig>>(&json).map_err(erro_interno)?,
        None => Vec::new(),
    };
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            fs::remove_file(&path).map_err(erro_interno)?;
        }
        Ok(_) => fs::remove_dir_all(&path).map_err(erro_interno)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(erro_interno(error)),
    }
    delete_api_key("openrouter").map_err(erro_interno)?;
    for server in mcp_servers {
        for name in server.env.keys() {
            apagar_segredo_mcp(&server.id, "env", name)?;
        }
        for name in server.headers.keys() {
            apagar_segredo_mcp(&server.id, "header", name)?;
        }
    }
    Ok(())
}

#[tauri::command]
pub fn get_agent_limit(state: State<'_, AppState>) -> Result<usize, ErroApp> {
    let store = bloquear(&state.store)?;
    store
        .agent_limit()
        .map(AgentLimit::get)
        .map_err(erro_interno)
}

#[tauri::command]
pub fn set_agent_limit(state: State<'_, AppState>, limit: usize) -> Result<(), ErroApp> {
    let store = bloquear(&state.store)?;
    gravar_limite(&store, limit)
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

#[tauri::command]
pub fn get_openai_compatible_config(provider: Option<String>) -> OpenAiCompatibleConfigDto {
    let cfg = agork_adapters::openai_compatible::load_config(provider.as_deref());
    let has_api_key =
        agork_adapters::openai_compatible::load_api_key(Some(&cfg.provider)).is_some();
    OpenAiCompatibleConfigDto {
        provider: cfg.provider,
        base_url: cfg.base_url,
        has_api_key,
    }
}

#[tauri::command]
pub fn set_openai_compatible_config(
    provider: Option<String>,
    base_url: String,
    api_key: Option<String>,
) -> Result<OpenAiCompatibleConfigDto, ErroApp> {
    let cfg = agork_adapters::openai_compatible::save_config(provider.as_deref(), &base_url)
        .map_err(|e| ErroApp::new("openai_compatible.save_failed", e))?;
    if let Some(key) = api_key {
        agork_adapters::openai_compatible::save_api_key(Some(&cfg.provider), Some(&key))
            .map_err(|e| ErroApp::new("openai_compatible.save_failed", e))?;
    }
    let has_api_key =
        agork_adapters::openai_compatible::load_api_key(Some(&cfg.provider)).is_some();
    Ok(OpenAiCompatibleConfigDto {
        provider: cfg.provider,
        base_url: cfg.base_url,
        has_api_key,
    })
}

#[tauri::command]
pub async fn list_openai_compatible_models(provider: Option<String>) -> Vec<String> {
    tauri::async_runtime::spawn_blocking(move || {
        agork_adapters::openai_compatible::list_models_for_provider(provider.as_deref())
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
pub async fn tool_statuses() -> Vec<ToolStatusDto> {
    tauri::async_runtime::spawn_blocking(|| {
        Tool::ALL
            .into_iter()
            .map(|tool| ToolStatusDto {
                tool,
                installed: tool == Tool::OpenAiCompatible
                    || cli_da_ferramenta(tool)
                        .is_some_and(|nome| find_executable(nome, tool).is_ok()),
            })
            .collect()
    })
    .await
    .unwrap_or_default()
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

/// Verifica as duas ferramentas usadas pela aba Git e prepara um comando adequado ao sistema.
#[tauri::command]
pub async fn git_dependency_statuses() -> Vec<GitDependencyStatusDto> {
    tauri::async_runtime::spawn_blocking(|| {
        ["git", "gh"]
            .into_iter()
            .map(|executable| {
                let path = find_executable(executable, Tool::Codex).ok();
                let version_output = path
                    .as_ref()
                    .and_then(|path| Command::new(path).arg("--version").output().ok());
                let version = version_output
                    .as_ref()
                    .filter(|output| output.status.success())
                    .map(|output| {
                        let text = String::from_utf8_lossy(&output.stdout);
                        text.lines().next().unwrap_or_default().trim().to_owned()
                    })
                    .filter(|text| !text.is_empty());
                let auth_output = (executable == "gh")
                    .then(|| {
                        path.as_ref().and_then(|path| {
                            Command::new(path)
                                .args(["auth", "status", "--hostname", "github.com"])
                                .output()
                                .ok()
                        })
                    })
                    .flatten();
                let account = auth_output.as_ref().and_then(|output| {
                    if !output.status.success() {
                        return None;
                    }
                    String::from_utf8_lossy(&output.stdout)
                        .lines()
                        .find(|line| line.contains("account "))
                        .map(str::trim)
                        .map(str::to_owned)
                });
                GitDependencyStatusDto {
                    executable: executable.to_owned(),
                    installed: path.is_some(),
                    version,
                    install_command: if path.is_none() {
                        comando_instalacao_git(executable)
                    } else {
                        None
                    },
                    authenticated: (executable == "gh").then(|| {
                        auth_output
                            .as_ref()
                            .is_some_and(|output| output.status.success())
                    }),
                    account,
                }
            })
            .collect()
    })
    .await
    .unwrap_or_default()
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

#[tauri::command]
pub fn git_auth_config(state: State<'_, AppState>) -> Result<GitAuthConfigDto, ErroApp> {
    let store = bloquear(&state.store)?;
    let Some(json) = store
        .setting(CHAVE_CONFIG_AUTENTICACAO_GIT)
        .map_err(erro_interno)?
    else {
        return Ok(git_auth_config_with_ssh_profiles(
            GitAuthConfigDto::default(),
        ));
    };
    let config = serde_json::from_str(&json).map_err(erro_interno)?;
    Ok(git_auth_config_with_ssh_profiles(config))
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

#[tauri::command]
pub fn save_git_auth_config(
    state: State<'_, AppState>,
    mut config: GitAuthConfigDto,
) -> Result<GitAuthConfigDto, ErroApp> {
    if !matches!(config.git_protocol.as_str(), "ssh" | "https")
        || !matches!(config.github_protocol.as_str(), "ssh" | "https")
    {
        return Err(ErroApp::new(
            "git.auth_protocol_invalid",
            "o protocolo de autenticação deve ser SSH ou HTTPS",
        ));
    }
    config.ssh_key_path = config
        .ssh_key_path
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(|path| {
            let caminho = expandir_caminho_home(path);
            if !caminho.is_absolute()
                || !caminho.is_file()
                || caminho
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("pub"))
                || path.chars().any(char::is_control)
            {
                return Err(ErroApp::new(
                    "git.ssh_key_invalid",
                    "selecione um arquivo de chave SSH privado existente",
                ));
            }
            caminho
                .canonicalize()
                .map(|path| path.display().to_string())
                .map_err(erro_interno)
        })
        .transpose()?;
    let mut stored_config = config.clone();
    stored_config.ssh_profiles.clear();
    let json = serde_json::to_string(&stored_config).map_err(erro_interno)?;
    bloquear(&state.store)?
        .set_setting(CHAVE_CONFIG_AUTENTICACAO_GIT, &json)
        .map_err(erro_interno)?;
    Ok(git_auth_config_with_ssh_profiles(config))
}

/// Abre o seletor de chave sem copiar nem ler o conteúdo do arquivo privado.
#[tauri::command]
pub async fn pick_ssh_private_key(app: AppHandle) -> Result<Option<Vec<String>>, ErroApp> {
    let (sender, receiver) = std::sync::mpsc::channel();
    app.dialog().file().pick_files(move |files| {
        let result = files
            .map(|files| {
                files
                    .into_iter()
                    .map(|file| file.into_path().map_err(erro_interno))
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose();
        let _ = sender.send(result);
    });
    let path = tauri::async_runtime::spawn_blocking(move || receiver.recv())
        .await
        .map_err(erro_interno)?
        .map_err(erro_interno)??;
    let Some(paths) = path else {
        return Ok(None);
    };
    let mut paths = paths;
    paths.retain(|path| {
        path.is_file()
            && !path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("pub"))
    });
    if paths.is_empty() {
        return Err(ErroApp::new(
            "git.ssh_key_invalid",
            "selecione pelo menos um arquivo de chave SSH privada",
        ));
    }
    Ok(Some(
        paths
            .into_iter()
            .map(|path| path.display().to_string())
            .collect(),
    ))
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

/// Carrega issues e execuções recentes do repositório GitHub ligado ao projeto aberto.
#[tauri::command]
pub async fn github_dashboard(state: State<'_, AppState>) -> Result<GitHubDashboardDto, ErroApp> {
    let root = bloquear(&state.project)?
        .as_ref()
        .map(|project| project.root.clone())
        .ok_or_else(|| ErroApp::new("github.no_project", "abra um projeto GitHub primeiro"))?;
    tauri::async_runtime::spawn_blocking(move || carregar_painel_github(&root))
        .await
        .map_err(erro_interno)?
}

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
        .map(|project| project.root.clone())
        .ok_or_else(|| ErroApp::new("git.no_project", "abra um projeto primeiro"))?;
    let repo = RepositorioGit {
        pasta: crate::github::resolve_repo_dir(state, repo_path)?,
        projeto,
    };
    executar_git(&repo, &["rev-parse", "--show-toplevel"])?;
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

#[tauri::command]
pub async fn git_repository_status(
    state: State<'_, AppState>,
    repo_path: Option<String>,
) -> Result<GitRepositoryStatusDto, ErroApp> {
    let root = repositorio_git(&state, repo_path.as_deref())?;
    tauri::async_runtime::spawn_blocking(move || git_status_no_bloqueante(&root))
        .await
        .map_err(erro_interno)?
}

#[tauri::command]
pub async fn git_repository_history(
    state: State<'_, AppState>,
    repo_path: Option<String>,
) -> Result<GitHistoryDto, ErroApp> {
    let root = repositorio_git(&state, repo_path.as_deref())?;
    tauri::async_runtime::spawn_blocking(move || carregar_historico_git(&root))
        .await
        .map_err(erro_interno)?
}

#[tauri::command]
pub async fn git_create_branch(
    state: State<'_, AppState>,
    name: String,
    repo_path: Option<String>,
) -> Result<GitActionResultDto, ErroApp> {
    let root = repositorio_git(&state, repo_path.as_deref())?;
    tauri::async_runtime::spawn_blocking(move || {
        let name = name.trim();
        if name.is_empty() {
            return Err(ErroApp::new(
                "git.branch_name_empty",
                "informe o nome da nova branch",
            ));
        }
        let validation = executar_git(&root, &["check-ref-format", "--branch", name])?;
        if !validation.status.success() {
            return Err(ErroApp::new(
                "git.branch_name_invalid",
                "o nome da branch não é válido",
            ));
        }
        let output = executar_git(&root, &["switch", "-c", name])?;
        if !output.status.success() {
            return Err(erro_git(&output));
        }
        Ok(GitActionResultDto {
            message: String::from_utf8_lossy(&output.stdout).trim().to_owned(),
            status: git_status_no_bloqueante(&root)?,
        })
    })
    .await
    .map_err(erro_interno)?
}

#[tauri::command]
pub async fn git_commit_changes(
    state: State<'_, AppState>,
    message: String,
    repo_path: Option<String>,
) -> Result<GitActionResultDto, ErroApp> {
    let root = repositorio_git(&state, repo_path.as_deref())?;
    tauri::async_runtime::spawn_blocking(move || {
        let message = message.trim();
        if message.is_empty() {
            return Err(ErroApp::new(
                "git.commit_message_empty",
                "informe a mensagem do commit",
            ));
        }
        let status = git_status_no_bloqueante(&root)?;
        if status.changes.is_empty() {
            return Err(ErroApp::new(
                "git.nothing_to_commit",
                "não há alterações para commitar",
            ));
        }
        let add = executar_git(&root, &["add", "--all"])?;
        if !add.status.success() {
            return Err(erro_git(&add));
        }
        let commit = executar_git(&root, &["commit", "-m", message])?;
        if !commit.status.success() {
            return Err(erro_git(&commit));
        }
        Ok(GitActionResultDto {
            message: String::from_utf8_lossy(&commit.stdout).trim().to_owned(),
            status: git_status_no_bloqueante(&root)?,
        })
    })
    .await
    .map_err(erro_interno)?
}

#[tauri::command]
pub async fn git_push(
    state: State<'_, AppState>,
    repo_path: Option<String>,
) -> Result<GitActionResultDto, ErroApp> {
    let root = repositorio_git(&state, repo_path.as_deref())?;
    tauri::async_runtime::spawn_blocking(move || {
        let status = git_status_no_bloqueante(&root)?;
        if status.branch.is_empty() {
            return Err(ErroApp::new(
                "git.detached_head",
                "crie ou selecione uma branch antes de fazer push",
            ));
        }
        let output = if status.has_upstream {
            executar_git(&root, &["push"])?
        } else {
            executar_git(&root, &["push", "--set-upstream", "origin", &status.branch])?
        };
        if !output.status.success() {
            return Err(erro_git(&output));
        }
        let message = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        Ok(GitActionResultDto {
            message,
            status: git_status_no_bloqueante(&root)?,
        })
    })
    .await
    .map_err(erro_interno)?
}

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

/// Confere o RTK oficial em toda inicialização do app.
#[tauri::command]
pub fn rtk_status() -> RtkStatusDto {
    let Ok(executable) = find_executable("rtk", Tool::Codex) else {
        return RtkStatusDto {
            installed: false,
            version: None,
        };
    };
    let output = std::process::Command::new(executable)
        .arg("--version")
        .output();
    match output {
        Ok(output) if output.status.success() => {
            let version = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            RtkStatusDto {
                installed: true,
                version: (!version.is_empty()).then_some(version),
            }
        }
        _ => RtkStatusDto {
            installed: false,
            version: None,
        },
    }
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

#[tauri::command]
pub async fn rtk_tool_statuses() -> Vec<RtkToolStatusDto> {
    tauri::async_runtime::spawn_blocking(|| {
        Tool::ALL
            .into_iter()
            .map(verificar_integracao_rtk)
            .collect()
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
pub async fn configure_rtk_tool(tool: Tool) -> Result<RtkToolStatusDto, ErroApp> {
    tauri::async_runtime::spawn_blocking(move || {
        let rtk = find_executable("rtk", Tool::Codex).map_err(|_| {
            ErroApp::new(
                "rtk.not_installed",
                "RTK não está instalado ou não foi encontrado no PATH",
            )
        })?;
        let args: &[&str] = match tool {
            Tool::ClaudeCode => &["init", "--global", "--agent", "claude", "--auto-patch"],
            Tool::Codex => &["init", "--global", "--codex"],
            Tool::Antigravity => &["init", "--global", "--agent", "antigravity", "--auto-patch"],
            Tool::OpenCode => &["init", "--global", "--opencode", "--auto-patch"],
            Tool::DeepSeek | Tool::OpenAiCompatible => {
                return Err(ErroApp::new(
                    "rtk.tool_unsupported",
                    "A ferramenta DeepSeek ainda não tem uma integração de execução no Agork",
                ));
            }
        };
        let output = Command::new(rtk)
            .args(args)
            .output()
            .map_err(erro_interno)?;
        if !output.status.success() {
            let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            let detail = if detail.is_empty() {
                String::from_utf8_lossy(&output.stdout).trim().to_owned()
            } else {
                detail
            };
            return Err(ErroApp::new(
                "rtk.configure_failed",
                "não foi possível configurar o RTK para esta ferramenta",
            )
            .param("detail", detail));
        }
        let status = verificar_integracao_rtk(tool);
        if !status.configured || !status.working {
            return Err(ErroApp::new(
                "rtk.verify_failed",
                "a integração foi criada, mas a verificação do RTK não passou para esta ferramenta",
            )
            .param("tool", tool));
        }
        Ok(status)
    })
    .await
    .map_err(erro_interno)?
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

#[tauri::command]
pub fn billion_context_status() -> BillionContextStatusDto {
    let marker = arquivo_billion_context_enabled().ok();
    let enabled = marker.as_ref().is_some_and(|path| path.is_file());
    let Ok(executable) = find_executable("bili", Tool::Codex) else {
        return BillionContextStatusDto {
            installed: false,
            enabled: false,
            version: None,
        };
    };
    let output = Command::new(executable).arg("--version").output();
    match output {
        Ok(output) if output.status.success() => {
            let version = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            BillionContextStatusDto {
                installed: true,
                enabled,
                version: (!version.is_empty()).then_some(version),
            }
        }
        _ => BillionContextStatusDto {
            installed: false,
            enabled: false,
            version: None,
        },
    }
}

#[tauri::command]
pub async fn install_billion_context() -> Result<BillionContextStatusDto, ErroApp> {
    tauri::async_runtime::spawn_blocking(|| {
        if !billion_context_status().installed {
            let npm = find_executable("npm", Tool::Codex).map_err(erro_interno)?;
            let mut command = Command::new(npm);
            command.args(["install", "--global", "billion-context"]);
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            {
                let home = std::env::var_os("HOME").map(PathBuf::from).ok_or_else(|| {
                    ErroApp::new("billion_context.home_missing", "HOME não está definido")
                })?;
                command.args(["--prefix", home.join(".local").to_string_lossy().as_ref()]);
            }
            let output = command.output().map_err(erro_interno)?;
            if !output.status.success() {
                let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                return Err(ErroApp::new(
                    "billion_context.install_failed",
                    if detail.is_empty() {
                        "npm não conseguiu instalar billion-context".to_owned()
                    } else {
                        detail
                    },
                ));
            }
        }

        let marker = arquivo_billion_context_enabled()?;
        if let Some(parent) = marker.parent() {
            fs::create_dir_all(parent).map_err(erro_interno)?;
        }
        fs::write(&marker, b"enabled\n").map_err(erro_interno)?;
        let status = billion_context_status();
        if !status.installed {
            return Err(ErroApp::new(
                "billion_context.install_not_found",
                "npm terminou a instalação, mas o comando bili não foi encontrado no PATH do Agork",
            ));
        }
        Ok(status)
    })
    .await
    .map_err(erro_interno)?
}

/// Detecta o catálogo de modelos quando a CLI da ferramenta o expõe.
/// Ferramentas sem um comando de listagem confiável devolvem uma lista vazia; o campo da
/// interface continua livre para receber IDs digitados pelo usuário.
#[tauri::command]
pub async fn list_tool_models(tool: Tool) -> Vec<String> {
    tauri::async_runtime::spawn_blocking(move || detectar_modelos(tool))
        .await
        .unwrap_or_default()
}

#[tauri::command]
pub fn openrouter_api_key_configured() -> Result<bool, ErroApp> {
    match get_api_key("openrouter") {
        Ok(_) => Ok(true),
        Err(SecretError::NotFound) => Ok(false),
        Err(error) => Err(erro_interno(error)),
    }
}

#[tauri::command]
pub fn save_openrouter_api_key(api_key: String) -> Result<(), ErroApp> {
    let api_key = api_key.trim();
    if api_key.is_empty() {
        return Err(ErroApp::new(
            "openrouter.key_empty",
            "informe uma chave de API do OpenRouter",
        ));
    }
    set_api_key("openrouter", api_key).map_err(erro_interno)
}

/// Busca modelos de texto com suporte a chamadas de ferramentas no catálogo oficial.
#[tauri::command]
pub async fn list_openrouter_models() -> Vec<String> {
    let Ok(api_key) = get_api_key("openrouter") else {
        return Vec::new();
    };
    let response = match reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
    {
        Ok(client) => client
            .get("https://openrouter.ai/api/v1/models?output_modalities=text&supported_parameters=tools&sort=most-popular&limit=1000")
            .bearer_auth(api_key)
            .send()
            .await,
        Err(_) => return Vec::new(),
    };
    let Ok(response) = response else {
        return Vec::new();
    };
    if !response.status().is_success() {
        return Vec::new();
    }
    let Ok(payload) = response.json::<serde_json::Value>().await else {
        return Vec::new();
    };
    let mut models: Vec<String> = payload
        .get("data")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|model| model.get("id").and_then(serde_json::Value::as_str))
        .map(|id| format!("openrouter/{id}"))
        .collect();
    models.sort();
    models.dedup();
    models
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

// ---------------------------------------------------------------------------------------------
// Papéis e ordem do workflow
// ---------------------------------------------------------------------------------------------

#[tauri::command]
pub fn list_roles(state: State<'_, AppState>) -> Result<Vec<Role>, ErroApp> {
    let store = bloquear(&state.store)?;
    store.roles().map_err(erro_interno)
}

#[tauri::command]
pub fn save_roles(state: State<'_, AppState>, roles: Vec<Role>) -> Result<Vec<Role>, ErroApp> {
    let store = bloquear(&state.store)?;
    gravar_papeis(&store, &roles)
}

/// Grava a lista inteira de papéis, já limpa. A ordem guardada não muda: a ordem efetiva
/// descarta papéis removidos e acrescenta os novos.
pub(crate) fn gravar_papeis(store: &Store, roles: &[Role]) -> Result<Vec<Role>, ErroApp> {
    let limpos = normalize_roles(roles).map_err(ErroApp::from)?;
    store.set_roles(&limpos).map_err(erro_interno)?;
    Ok(limpos)
}

#[tauri::command]
pub fn get_workflow_order(state: State<'_, AppState>) -> Result<Vec<String>, ErroApp> {
    let chave = chave_do_workflow(&state, CHAVE_ORDEM_WORKFLOW)?;
    let store = bloquear(&state.store)?;
    ordem_efetiva(&store, &chave)
}

#[tauri::command]
pub fn set_workflow_order(
    state: State<'_, AppState>,
    order: Vec<String>,
) -> Result<Vec<String>, ErroApp> {
    let chave = chave_do_workflow(&state, CHAVE_ORDEM_WORKFLOW)?;
    let store = bloquear(&state.store)?;
    let json = serde_json::to_string(&order).map_err(erro_interno)?;
    store.set_setting(&chave, &json).map_err(erro_interno)?;
    ordem_efetiva(&store, &chave)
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
        description: projeto.description.clone(),
        directories: projeto
            .directories
            .iter()
            .map(|diretorio| diretorio.display().to_string())
            .collect(),
    }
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

#[tauri::command]
pub fn current_project(state: State<'_, AppState>) -> Result<Option<ProjectInfoDto>, ErroApp> {
    let projeto = bloquear(&state.project)?;
    Ok(projeto.as_ref().map(info_do_projeto))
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

#[tauri::command]
pub fn list_mcp_servers(state: State<'_, AppState>) -> Result<Vec<McpServerConfig>, ErroApp> {
    let store = bloquear(&state.store)?;
    ler_mcp_servers(&store)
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

#[tauri::command]
pub fn save_mcp_servers(
    state: State<'_, AppState>,
    servers: Vec<McpServerConfig>,
) -> Result<Vec<McpServerConfig>, ErroApp> {
    if servers.len() > 100 {
        return Err(ErroApp::new(
            "mcp.limit_exceeded",
            "é possível configurar até 100 servidores MCP",
        ));
    }
    let mut ids = std::collections::HashSet::new();
    let mut names = std::collections::HashSet::new();
    for server in &servers {
        if server.id.is_empty()
            || server.id.len() > 64
            || !server
                .id
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "-_".contains(character))
            || !ids.insert(server.id.clone())
        {
            return Err(ErroApp::new(
                "mcp.server_id_invalid",
                "cada servidor precisa de um identificador único usando letras, números, hífen ou sublinhado",
            ));
        }
        if server.name.is_empty()
            || server.name.len() > 64
            || !server
                .name
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "-_".contains(character))
            || !names.insert(server.name.clone())
        {
            return Err(ErroApp::new(
                "mcp.server_name_invalid",
                "use um nome único de até 64 caracteres com letras, números, hífen ou sublinhado",
            ));
        }
        match server.transport.as_str() {
            "stdio" if server.command.as_deref().is_none_or(str::is_empty) => {
                return Err(ErroApp::new(
                    "mcp.command_missing",
                    "informe o comando do servidor MCP",
                ));
            }
            "http"
                if server.url.as_deref().is_none_or(|url| {
                    !(url.starts_with("https://") || url.starts_with("http://"))
                }) =>
            {
                return Err(ErroApp::new(
                    "mcp.url_invalid",
                    "informe uma URL HTTP ou HTTPS para o servidor MCP",
                ));
            }
            "stdio" | "http" => {}
            _ => {
                return Err(ErroApp::new(
                    "mcp.transport_invalid",
                    "o transporte MCP deve ser stdio ou HTTP",
                ));
            }
        }
        if server.args.len() > 100
            || server
                .args
                .iter()
                .any(|arg| arg.chars().any(char::is_control))
        {
            return Err(ErroApp::new(
                "mcp.arguments_invalid",
                "os argumentos do servidor MCP são inválidos",
            ));
        }
        if server.env.keys().any(|key| {
            key.is_empty()
                || !key
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || character == '_')
        }) {
            return Err(ErroApp::new(
                "mcp.environment_invalid",
                "os nomes das variáveis de ambiente devem usar letras, números ou sublinhado",
            ));
        }
        if server.headers.keys().any(|key| {
            key.is_empty()
                || key
                    .chars()
                    .any(|character| character.is_control() || character == ':')
        }) {
            return Err(ErroApp::new(
                "mcp.headers_invalid",
                "os nomes dos cabeçalhos HTTP são inválidos",
            ));
        }
    }
    let store = bloquear(&state.store)?;
    let anteriores = match store.setting(CHAVE_MCP_SERVERS).map_err(erro_interno)? {
        Some(json) => serde_json::from_str::<Vec<McpServerConfig>>(&json).map_err(erro_interno)?,
        None => Vec::new(),
    };
    let mut persistidos = servers.clone();
    for server in &servers {
        for (key, value) in &server.env {
            gravar_segredo_mcp(&server.id, "env", key, value)?;
        }
        for (key, value) in &server.headers {
            gravar_segredo_mcp(&server.id, "header", key, value)?;
        }
    }
    for anterior in anteriores {
        let atual = servers.iter().find(|server| server.id == anterior.id);
        for (kind, fields) in [("env", anterior.env), ("header", anterior.headers)] {
            for key in fields.keys() {
                let ainda_existe = atual.is_some_and(|server| {
                    let current = if kind == "env" {
                        &server.env
                    } else {
                        &server.headers
                    };
                    current.contains_key(key)
                });
                if !ainda_existe {
                    apagar_segredo_mcp(&anterior.id, kind, key)?;
                }
            }
        }
    }
    for server in &mut persistidos {
        for value in server.env.values_mut() {
            value.clear();
        }
        for value in server.headers.values_mut() {
            value.clear();
        }
    }
    let json = serde_json::to_string(&persistidos).map_err(erro_interno)?;
    store
        .set_setting(CHAVE_MCP_SERVERS, &json)
        .map_err(erro_interno)?;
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

/// Projetos recentes que ainda existem no disco, do mais recente para o mais antigo.
#[tauri::command]
pub async fn list_projects(state: State<'_, AppState>) -> Result<Vec<ProjectInfoDto>, ErroApp> {
    let (google_drive_enabled, recentes) = {
        let store = bloquear(&state.store)?;
        let google_drive_enabled = store
            .setting("plugins.google_drive.enabled")
            .map_err(erro_interno)?
            .is_some_and(|value| value == "true");
        let recentes = ler_recentes(&store)?;
        (google_drive_enabled, recentes)
    };
    tauri::async_runtime::spawn_blocking(move || {
        recentes
            .into_iter()
            .filter(|item| {
                if item.kind == "google-drive" {
                    google_drive_enabled
                } else {
                    Path::new(&item.root).is_dir()
                }
            })
            .collect()
    })
    .await
    .map_err(erro_interno)
}

/// Remove um projeto da lista de recentes sem apagar os arquivos do disco.
#[tauri::command]
pub fn remove_recent_project(state: State<'_, AppState>, path: String) -> Result<(), ErroApp> {
    let store = bloquear(&state.store)?;
    let mut lista = ler_recentes(&store)?;
    lista.retain(|item| item.root != path);
    let json = serde_json::to_string(&lista).map_err(erro_interno)?;
    store
        .set_setting(CHAVE_RECENTES, &json)
        .map_err(erro_interno)
}

#[tauri::command]
pub async fn open_project(
    state: State<'_, AppState>,
    path: String,
) -> Result<ProjectInfoDto, ErroApp> {
    let mut projeto = tauri::async_runtime::spawn_blocking(move || {
        Project::open(Path::new(&path)).map_err(ErroApp::from)
    })
    .await
    .map_err(erro_interno)??;
    crate::project_setup::carregar_contexto(&*bloquear(&state.store)?, &mut projeto)?;
    ativar_projeto(&state, projeto)
}

/// Registra o projeto nos recentes e o torna o projeto aberto.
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

/// Abre o seletor nativo de pasta. Roda como `async` para não bloquear a thread principal.
#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Result<Option<String>, ErroApp> {
    match app.dialog().file().blocking_pick_folder() {
        None => Ok(None),
        Some(escolhida) => {
            let caminho: PathBuf = escolhida.into_path().map_err(erro_interno)?;
            Ok(Some(caminho.display().to_string()))
        }
    }
}

#[tauri::command]
pub async fn pick_files(app: AppHandle) -> Result<Vec<String>, ErroApp> {
    let escolhidos = app
        .dialog()
        .file()
        .blocking_pick_files()
        .unwrap_or_default();
    escolhidos
        .into_iter()
        .map(|arquivo| {
            let path = arquivo.into_path().map_err(erro_interno)?;
            let is_image = path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    matches!(
                        extension.to_ascii_lowercase().as_str(),
                        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif"
                    )
                });
            let metadata = fs::metadata(&path).map_err(erro_interno)?;
            if is_image && metadata.len() > 20 * 1024 * 1024 {
                return Err(ErroApp::new(
                    "files.invalid_image",
                    "a imagem deve ter no máximo 20 MB",
                ));
            }
            let directory = pasta_de_arquivos_de_chat()
                .ok_or_else(|| ErroApp::new("home.missing", "HOME não está definido"))?
                .join("attachments");
            fs::create_dir_all(&directory).map_err(erro_interno)?;
            let destination = directory.join(format!(
                "{}-{}",
                uuid::Uuid::new_v4(),
                path.file_name().unwrap_or_default().to_string_lossy()
            ));
            fs::copy(&path, &destination).map_err(erro_interno)?;
            Ok(destination.display().to_string())
        })
        .collect()
}

#[tauri::command]
pub fn save_pasted_image(
    state: State<'_, AppState>,
    bytes: Vec<u8>,
    mime_type: String,
    chat_only: bool,
    selected_agent: Option<String>,
) -> Result<String, ErroApp> {
    if bytes.is_empty() || bytes.len() > 20 * 1024 * 1024 {
        return Err(ErroApp::new(
            "files.invalid_image",
            "imagem vazia ou maior que 20 MB",
        ));
    }
    let ext = match mime_type.as_str() {
        "image/png" if bytes.starts_with(b"\x89PNG\r\n\x1a\n") => "png",
        "image/jpeg" if bytes.starts_with(&[0xff, 0xd8, 0xff]) => "jpg",
        "image/gif" if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") => "gif",
        "image/webp" if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" => {
            "webp"
        }
        "image/bmp" if bytes.starts_with(b"BM") => "bmp",
        "image/avif"
            if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" && &bytes[8..12] == b"avif" =>
        {
            "avif"
        }
        _ => {
            return Err(ErroApp::new(
                "files.invalid_image",
                "formato de imagem não suportado",
            ));
        }
    };
    let name = format!("clipboard-{}.{}", uuid::Uuid::new_v4(), ext);
    let (file_path, displayed_path) = if chat_only {
        let agente = selected_agent
            .as_deref()
            .map(|id| {
                id.chars()
                    .filter(|char| char.is_ascii_alphanumeric() || *char == '-')
                    .collect::<String>()
            })
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| "sem-agente".to_owned());
        let root = pasta_de_arquivos_de_chat()
            .ok_or_else(|| ErroApp::new("home.missing", "HOME não está definido"))?
            .join(agente);
        let directory = root.join("attachments");
        fs::create_dir_all(&directory).map_err(erro_interno)?;
        let absolute = directory.join(&name);
        let canonical_root = root.canonicalize().map_err(erro_interno)?;
        let canonical_directory = directory.canonicalize().map_err(erro_interno)?;
        if !canonical_directory.starts_with(canonical_root) {
            return Err(ErroApp::new(
                "files.invalid_image",
                "pasta do anexo inválida",
            ));
        }
        (absolute.clone(), absolute.to_string_lossy().into_owned())
    } else {
        let project = bloquear(&state.project)?.as_ref().cloned().ok_or_else(|| {
            ErroApp::new(
                "project.not_open",
                "abra um projeto antes de anexar uma imagem",
            )
        })?;
        let relative = PathBuf::from("attachments").join(&name);
        let absolute = project
            .resolve(&relative.to_string_lossy())
            .map_err(erro_interno)?;
        let directory = absolute
            .parent()
            .ok_or_else(|| ErroApp::new("files.invalid_image", "caminho de anexo inválido"))?;
        fs::create_dir_all(directory).map_err(erro_interno)?;
        let canonical_root = project.root.canonicalize().map_err(erro_interno)?;
        let canonical_directory = directory.canonicalize().map_err(erro_interno)?;
        if !canonical_directory.starts_with(canonical_root) {
            return Err(ErroApp::new(
                "files.invalid_image",
                "pasta do anexo inválida",
            ));
        }
        (absolute, relative.to_string_lossy().into_owned())
    };
    fs::write(file_path, bytes).map_err(erro_interno)?;
    Ok(displayed_path)
}

#[tauri::command]
pub fn list_dir(state: State<'_, AppState>, path: String) -> Result<Vec<FileEntryDto>, ErroApp> {
    com_projeto(&state, |projeto| files::listar_pasta(projeto, &path))
}

#[tauri::command]
pub fn list_project_images(state: State<'_, AppState>) -> Result<Vec<FileEntryDto>, ErroApp> {
    com_projeto(&state, files::listar_imagens)
}

#[tauri::command]
pub async fn list_chat_images() -> Result<Vec<FileEntryDto>, ErroApp> {
    tauri::async_runtime::spawn_blocking(files::listar_imagens_de_chat)
        .await
        .map_err(erro_interno)?
}

#[tauri::command]
pub fn read_project_image(state: State<'_, AppState>, path: String) -> Result<Vec<u8>, ErroApp> {
    com_projeto(&state, |projeto| files::ler_imagem(projeto, &path))
}

#[tauri::command]
pub fn read_chat_image(state: State<'_, AppState>, path: String) -> Result<Vec<u8>, ErroApp> {
    let projeto = bloquear(&state.project)?;
    match files::ler_imagem_de_resposta(
        &path,
        projeto.as_ref().map(|project| project.root.as_path()),
    ) {
        Ok(bytes) => Ok(bytes),
        Err(_) => files::ler_imagem_de_chat(&path),
    }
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

#[tauri::command]
pub async fn list_skills() -> Result<Vec<SkillInfoDto>, ErroApp> {
    tauri::async_runtime::spawn_blocking(|| {
        let global = pasta_skills_global()?;
        let skills = agork_core::skills::discover_skills(&global, None);
        skills
            .into_iter()
            .map(|skill| {
                let relative = skill.path.strip_prefix(&global).map_err(|_| {
                    ErroApp::new(
                        "skill.invalid_path",
                        "não foi possível resolver o caminho de uma skill global",
                    )
                })?;
                let path = format!("@skills/{}/SKILL.md", relative.to_string_lossy());
                Ok(SkillInfoDto {
                    name: skill.name,
                    description: skill.description,
                    source: "global".into(),
                    path: Some(path),
                })
            })
            .collect()
    })
    .await
    .map_err(erro_interno)?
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

/// Skills padrão (repositório `agork-work/skills`) já instaladas no disco.
#[tauri::command]
pub fn list_default_skills() -> Result<Vec<DefaultSkillDto>, ErroApp> {
    Ok(default_skills_dto(&pasta_skills_global()?))
}

/// Aplica a cópia embutida no build e baixa a versão mais recente do repositório oficial.
/// `online = false` usa só a cópia embutida.
#[tauri::command]
pub async fn sync_default_skills(
    app: tauri::AppHandle,
    online: bool,
) -> Result<Vec<DefaultSkillDto>, ErroApp> {
    use tauri::Manager;
    let global = pasta_skills_global()?;
    let bundled = app
        .path()
        .resource_dir()
        .ok()
        .map(|dir| dir.join("default-skills"))
        .filter(|dir| dir.is_dir())
        .or_else(|| {
            let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/default-skills");
            dev.is_dir().then_some(dev)
        });
    let destino = global.clone();
    tauri::async_runtime::spawn_blocking(move || {
        agork_core::skills::sync_default_skills(
            &destino,
            bundled.as_deref(),
            agork_core::skills::DEFAULT_SKILLS_REPO,
            online,
        )
    })
    .await
    .map_err(|err| ErroApp::new("skill.sync_failed", err.to_string()))?
    .map_err(|err| ErroApp::new("skill.sync_failed", err.to_string()))?;
    Ok(default_skills_dto(&global))
}

#[tauri::command]
pub fn create_skill_draft(name: String) -> Result<String, ErroApp> {
    let folder_name = slug_da_skill(&name)?;
    let content = format!(
        "---\nname: {folder_name}\ndescription: Describe what this skill does.\n---\n\n# {folder_name}\n\n## Instructions\n\nDescribe the steps this skill should follow.\n"
    );
    gravar_nova_skill_global(&folder_name, &content)
}

#[tauri::command]
pub fn import_skill_content(content: String) -> Result<SkillFileDto, ErroApp> {
    let skill = agork_core::skills::parse_skill_md(&content).map_err(ErroApp::from)?;
    let folder_name = slug_da_skill(&skill.name)?;
    let path = gravar_nova_skill_global(&folder_name, &content)?;
    Ok(SkillFileDto {
        name: skill.name,
        description: skill.description,
        path,
    })
}

#[tauri::command]
pub async fn install_skills_from_repo(repo_url: String) -> Result<Vec<SkillFileDto>, ErroApp> {
    tauri::async_runtime::spawn_blocking(move || install_skills_from_repo_sync(repo_url))
        .await
        .map_err(|e| ErroApp::new("skills.install_failed", e.to_string()))?
}

fn install_skills_from_repo_sync(repo_url: String) -> Result<Vec<SkillFileDto>, ErroApp> {
    let skills_root = pasta_skills_global()?;
    let installed = agork_core::skills::install_skills_from_repo(&repo_url, &skills_root, false)
        .map_err(ErroApp::from)?;
    installed
        .into_iter()
        .map(|folder_name| {
            let path = format!("@skills/{folder_name}/SKILL.md");
            let content =
                fs::read_to_string(resolver_skill_global(&path)?).map_err(erro_interno)?;
            let skill = agork_core::skills::parse_skill_md(&content).map_err(ErroApp::from)?;
            Ok(SkillFileDto {
                name: skill.name,
                description: skill.description,
                path,
            })
        })
        .collect()
}

#[tauri::command]
pub fn delete_skill(path: String) -> Result<(), ErroApp> {
    let resolved = resolver_skill_global(&path)?;
    let skills_root = pasta_skills_global()?;
    let skill_dir = resolved
        .parent()
        .ok_or_else(|| ErroApp::new("skill.invalid_path", "caminho de skill inválido"))?;
    if !skill_dir.starts_with(&skills_root) || skill_dir == skills_root {
        return Err(ErroApp::new(
            "skill.invalid_path",
            "não é permitido remover diretórios fora da pasta global de skills",
        ));
    }
    if !skill_dir.exists() {
        return Err(ErroApp::new("skill.not_found", "skill não encontrada"));
    }
    fs::remove_dir_all(skill_dir).map_err(erro_interno)?;
    Ok(())
}

pub(crate) fn pasta_skills_global_pub() -> Result<PathBuf, ErroApp> {
    pasta_skills_global()
}

pub(crate) fn resolver_skill_global_pub(path: &str) -> Result<PathBuf, ErroApp> {
    resolver_skill_global(path)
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

#[tauri::command]
pub fn read_file(state: State<'_, AppState>, path: String) -> Result<String, ErroApp> {
    if path.starts_with("@skills/") {
        return fs::read_to_string(resolver_skill_global(&path)?).map_err(erro_interno);
    }
    com_projeto(&state, |projeto| files::ler_arquivo(projeto, &path))
}

#[tauri::command]
pub fn write_file(
    state: State<'_, AppState>,
    path: String,
    content: String,
) -> Result<(), ErroApp> {
    if path.starts_with("@skills/") {
        return fs::write(resolver_skill_global(&path)?, content).map_err(erro_interno);
    }
    com_projeto(&state, |projeto| {
        files::gravar_arquivo(projeto, &path, &content)
    })
}

#[tauri::command]
pub fn create_project_file(
    state: State<'_, AppState>,
    directory: String,
    name: String,
) -> Result<String, ErroApp> {
    com_projeto(&state, |projeto| {
        files::criar_arquivo(projeto, &directory, &name)
    })
}

#[tauri::command]
pub fn delete_project_item(state: State<'_, AppState>, path: String) -> Result<(), ErroApp> {
    com_projeto(&state, |projeto| files::excluir_item(projeto, &path))
}

#[tauri::command]
pub fn transfer_project_item(
    state: State<'_, AppState>,
    source: String,
    destination: String,
    move_item: bool,
) -> Result<String, ErroApp> {
    com_projeto(&state, |projeto| {
        files::transferir_item(projeto, &source, &destination, move_item)
    })
}

#[tauri::command]
pub fn restore_files(
    state: State<'_, AppState>,
    changes: Vec<crate::run::FileChange>,
) -> Result<(), ErroApp> {
    com_projeto(&state, |projeto| {
        for change in &changes {
            let path = projeto.resolve(&change.path).map_err(ErroApp::from)?;
            let parent = path
                .parent()
                .ok_or_else(|| ErroApp::new("files.io", "caminho de arquivo inválido"))?;
            let mut ancestor = parent;
            while !ancestor.exists() {
                ancestor = ancestor
                    .parent()
                    .ok_or_else(|| ErroApp::new("files.io", "caminho de arquivo inválido"))?;
            }
            if !ancestor
                .canonicalize()
                .map_err(erro_interno)?
                .starts_with(&projeto.root)
            {
                return Err(ErroApp::new(
                    "files.io",
                    "o caminho sai da pasta do projeto",
                ));
            }
            if fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
                return Err(ErroApp::new(
                    "files.io",
                    "não é possível restaurar por um link simbólico",
                ));
            }
            fs::create_dir_all(parent).map_err(erro_interno)?;
            match &change.original {
                Some(content) => fs::write(path, content).map_err(erro_interno)?,
                None => match fs::remove_file(path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(erro_interno(error)),
                },
            }
        }
        Ok(())
    })
}

#[tauri::command]
pub fn save_plan(state: State<'_, AppState>, content: String) -> Result<String, ErroApp> {
    com_projeto(&state, |projeto| files::gravar_plano(projeto, &content))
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

#[tauri::command]
pub fn list_workflows(state: State<'_, AppState>) -> Result<WorkflowListDto, ErroApp> {
    let chave_ativo = chave_do_workflow(&state, CHAVE_WORKFLOW_ATIVO)?;
    let store = bloquear(&state.store)?;
    let workflows = store
        .list_workflows()
        .map_err(erro_interno)?
        .into_iter()
        .map(|wf| WorkflowSummaryDto {
            id: wf.id,
            name: wf.name,
        })
        .collect::<Vec<_>>();
    let active_id = store
        .setting(&chave_ativo)
        .map_err(erro_interno)?
        .filter(|id| workflows.iter().any(|wf| &wf.id == id));
    Ok(WorkflowListDto {
        active_id,
        workflows,
    })
}

#[tauri::command]
pub fn create_workflow(
    state: State<'_, AppState>,
    name: String,
) -> Result<WorkflowSummaryDto, ErroApp> {
    let nome = name.trim().to_string();
    if nome.is_empty() {
        return Err(ErroApp::new(
            "workflow.name_empty",
            "informe um nome para o workflow",
        ));
    }
    let chave_ativo = chave_do_workflow(&state, CHAVE_WORKFLOW_ATIVO)?;
    let chave_ordem = chave_do_workflow(&state, CHAVE_ORDEM_WORKFLOW)?;
    let store = bloquear(&state.store)?;
    let ordem = ordem_efetiva(&store, &chave_ordem)?;
    let agentes = agentes_do_pedido_com_ordem(&store, &ordem).unwrap_or_default();
    let wf = sequential_workflow(&agentes, &nome);
    store.save_workflow(&wf).map_err(erro_interno)?;
    store
        .set_setting(&chave_ativo, &wf.id)
        .map_err(erro_interno)?;
    Ok(WorkflowSummaryDto {
        id: wf.id,
        name: wf.name,
    })
}

#[tauri::command]
pub fn set_active_workflow(state: State<'_, AppState>, id: Option<String>) -> Result<(), ErroApp> {
    let chave_ativo = chave_do_workflow(&state, CHAVE_WORKFLOW_ATIVO)?;
    let store = bloquear(&state.store)?;
    match id.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        Some(wf_id) => {
            if store.get_workflow(wf_id).map_err(erro_interno)?.is_none() {
                return Err(ErroApp::new(
                    "workflow.not_found",
                    "workflow não encontrado",
                ));
            }
            store.set_setting(&chave_ativo, wf_id).map_err(erro_interno)
        }
        None => store.set_setting(&chave_ativo, "").map_err(erro_interno),
    }
}

#[tauri::command]
pub fn delete_workflow(state: State<'_, AppState>, id: String) -> Result<(), ErroApp> {
    let chave_ativo = chave_do_workflow(&state, CHAVE_WORKFLOW_ATIVO)?;
    let store = bloquear(&state.store)?;
    store.delete_workflow(&id).map_err(erro_interno)?;
    if store
        .setting(&chave_ativo)
        .map_err(erro_interno)?
        .as_deref()
        == Some(id.as_str())
    {
        store.set_setting(&chave_ativo, "").map_err(erro_interno)?;
    }
    Ok(())
}

#[tauri::command]
pub fn add_workflow_node(
    state: State<'_, AppState>,
    kind: String,
    agent_id: Option<String>,
) -> Result<(), ErroApp> {
    let chave_ativo = chave_do_workflow(&state, CHAVE_WORKFLOW_ATIVO)?;
    let store = bloquear(&state.store)?;
    let mut wf = carregar_workflow_ativo(&store, &chave_ativo)?.ok_or_else(|| {
        ErroApp::new(
            "workflow.default_readonly",
            "crie ou selecione um workflow salvo para adicionar nós",
        )
    })?;
    let node_kind = match kind.as_str() {
        "approval" => NodeKind::HumanApproval,
        "agent" => {
            let id = agent_id.ok_or_else(|| {
                ErroApp::new("workflow.agent_required", "selecione um agente para o nó")
            })?;
            NodeKind::Agent {
                agent: AgentId(id),
                require_approval: false,
                only_if_assigned: false,
            }
        }
        _ => {
            return Err(ErroApp::new(
                "workflow.node_kind_invalid",
                "tipo de nó inválido",
            ))
        }
    };
    let pos_x = (wf.nodes.len() as f32) * 240.0 + 60.0;
    wf.nodes.push(Node {
        id: NodeId(format!("no-{}", uuid::Uuid::new_v4())),
        kind: node_kind,
        position: (pos_x, 120.0),
    });
    store.save_workflow(&wf).map_err(erro_interno)
}

#[tauri::command]
pub fn remove_workflow_node(state: State<'_, AppState>, node_id: String) -> Result<(), ErroApp> {
    let chave_ativo = chave_do_workflow(&state, CHAVE_WORKFLOW_ATIVO)?;
    let store = bloquear(&state.store)?;
    let mut wf = carregar_workflow_ativo(&store, &chave_ativo)?.ok_or_else(|| {
        ErroApp::new(
            "workflow.default_readonly",
            "crie ou selecione um workflow salvo para remover nós",
        )
    })?;
    if wf.nodes.len() <= 1 {
        return Err(ErroApp::new(
            "workflow.min_nodes",
            "o workflow precisa ter pelo menos um nó",
        ));
    }
    wf.nodes.retain(|node| node.id.0 != node_id);
    wf.edges
        .retain(|edge| edge.from.0 != node_id && edge.to.0 != node_id);
    store.save_workflow(&wf).map_err(erro_interno)
}

#[tauri::command]
pub fn update_workflow_node(
    state: State<'_, AppState>,
    node_id: String,
    require_approval: bool,
    only_if_assigned: bool,
) -> Result<(), ErroApp> {
    let chave_ativo = chave_do_workflow(&state, CHAVE_WORKFLOW_ATIVO)?;
    let store = bloquear(&state.store)?;
    let mut wf = carregar_workflow_ativo(&store, &chave_ativo)?.ok_or_else(|| {
        ErroApp::new(
            "workflow.default_readonly",
            "crie ou selecione um workflow salvo para editar propriedades do nó",
        )
    })?;
    let Some(node) = wf.nodes.iter_mut().find(|node| node.id.0 == node_id) else {
        return Err(ErroApp::new(
            "workflow.node_not_found",
            "etapa não encontrada",
        ));
    };
    if let NodeKind::Agent {
        require_approval: ref mut req,
        only_if_assigned: ref mut only,
        ..
    } = node.kind
    {
        *req = require_approval;
        *only = only_if_assigned;
    }
    store.save_workflow(&wf).map_err(erro_interno)
}

#[tauri::command]
pub fn list_workflow_runs(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<Vec<RunRecordDto>, ErroApp> {
    let project_root = {
        let projeto = bloquear(&state.project)?;
        projeto.as_ref().map(|p| p.root.display().to_string())
    };
    let store = bloquear(&state.store)?;
    let runs = store
        .list_runs(project_root.as_deref(), limit.unwrap_or(30))
        .map_err(erro_interno)?;
    Ok(runs
        .into_iter()
        .map(|run| RunRecordDto {
            id: run.id,
            workflow_id: run.workflow_id,
            workflow_name: run.workflow_name,
            project_root: run.project_root,
            request_text: run.request_text,
            status: run.status,
            steps: run.steps,
            sessions: run.sessions,
            warnings: run.warnings,
            error: run.error,
            started_at: run.started_at,
            finished_at: run.finished_at,
        })
        .collect())
}

#[tauri::command]
pub fn workflow_preview(state: State<'_, AppState>) -> Result<WorkflowPreviewDto, ErroApp> {
    let chave_ativo = chave_do_workflow(&state, CHAVE_WORKFLOW_ATIVO)?;
    let chave_arestas = chave_do_workflow(&state, CHAVE_ARESTAS_WORKFLOW)?;
    let chave_ordem = chave_do_workflow(&state, CHAVE_ORDEM_WORKFLOW)?;
    let store = bloquear(&state.store)?;
    let agentes = store.list_agents().map_err(erro_interno)?;
    let mut preview = if let Some(wf) = carregar_workflow_ativo(&store, &chave_ativo)? {
        workflow::previa_do_workflow(&wf, &agentes)
    } else {
        let papeis = store.roles().map_err(erro_interno)?;
        let ordem = ordem_efetiva(&store, &chave_ordem)?;
        let customizadas =
            carregar_arestas_workflow(&store, &agentes, &papeis, &ordem, &chave_arestas)?;
        workflow::previa(&agentes, &papeis, &ordem, customizadas.as_deref())
    };
    let profile = store.profile().map_err(erro_interno)?;
    for node in &mut preview.nodes {
        if node.kind == "approval" {
            node.label = profile.name.clone();
            node.agent_role = Some("Aprovação do plano".into());
            node.avatar = store
                .setting("profile.avatar")
                .map_err(erro_interno)?
                .unwrap_or_default();
        } else if let Some(agent_id) = &node.agent_id {
            node.avatar = store
                .setting(&format!("agent.avatar.{agent_id}"))
                .map_err(erro_interno)?
                .unwrap_or_default();
        }
    }
    Ok(preview)
}

/// Salva as transições editáveis do canvas.
#[tauri::command]
pub fn set_workflow_edges(
    state: State<'_, AppState>,
    edges: Vec<WorkflowEdgeRuleDto>,
) -> Result<(), ErroApp> {
    let chave_ativo = chave_do_workflow(&state, CHAVE_WORKFLOW_ATIVO)?;
    let chave_arestas = chave_do_workflow(&state, CHAVE_ARESTAS_WORKFLOW)?;
    let chave_ordem = chave_do_workflow(&state, CHAVE_ORDEM_WORKFLOW)?;
    let store = bloquear(&state.store)?;
    let agentes = store.list_agents().map_err(erro_interno)?;
    let arestas = edges
        .into_iter()
        .map(|edge| Edge {
            from: NodeId(edge.from),
            to: NodeId(edge.to),
            condition: edge.condition,
            max_loops: edge.max_loops,
            when_contains: edge.when_contains,
        })
        .collect::<Vec<_>>();
    if let Some(mut wf) = carregar_workflow_ativo(&store, &chave_ativo)? {
        let previa = workflow::previa_do_workflow(&wf, &agentes);
        validar_arestas_workflow(&arestas, &previa)?;
        wf.edges = arestas;
        return store.save_workflow(&wf).map_err(erro_interno);
    }
    let papeis = store.roles().map_err(erro_interno)?;
    let ordem = ordem_efetiva(&store, &chave_ordem)?;
    let previa = workflow::previa(&agentes, &papeis, &ordem, None);
    validar_arestas_workflow(&arestas, &previa)?;
    let json = serde_json::to_string(&arestas).map_err(erro_interno)?;
    store
        .set_setting(&chave_arestas, &json)
        .map_err(erro_interno)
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
    let mut condicoes: Vec<(&str, Condition, Option<String>)> = Vec::new();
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

#[tauri::command]
pub fn get_canvas_layout(
    state: State<'_, AppState>,
) -> Result<HashMap<String, PositionDto>, ErroApp> {
    let chave = chave_do_workflow(&state, CHAVE_LAYOUT)?;
    let store = bloquear(&state.store)?;
    ler_layout(&store, &chave)
}

#[tauri::command]
pub fn set_canvas_layout(
    state: State<'_, AppState>,
    layout: HashMap<String, PositionDto>,
) -> Result<(), ErroApp> {
    let chave = chave_do_workflow(&state, CHAVE_LAYOUT)?;
    let store = bloquear(&state.store)?;
    gravar_layout(&store, &layout, &chave)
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

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn start_run(
    app: AppHandle,
    state: State<'_, AppState>,
    request: String,
    selected_agent: Option<String>,
    chat_only: bool,
    plan_mode: bool,
    attachments: Vec<String>,
    thread_id: Option<String>,
    run_id: Option<String>,
    editor_mode: bool,
    editor_workspace_root: Option<String>,
) -> Result<(), ErroApp> {
    let mut pedido = request.trim().to_string();
    if pedido.is_empty() {
        return Err(ErroApp::new(
            "run.request_empty",
            "escreva o pedido antes de executar",
        ));
    }
    let cumprimento_simples = eh_cumprimento_simples(&pedido);
    let modo_conversa = chat_only || cumprimento_simples;
    if plan_mode && !modo_conversa {
        pedido.push_str(
            "\n\n[Modo Plano] Prepare um plano objetivo para aprovação antes de editar arquivos. Se precisar esclarecer requisitos, inicie com `[PERGUNTAS]`.",
        );
    }
    let selected_agent = if modo_conversa && selected_agent.is_none() {
        let store = bloquear(&state.store)?;
        let agentes = store.list_agents().map_err(erro_interno)?;
        let default_chat_agent = store
            .agent_defaults()
            .map_err(erro_interno)?
            .chat_agent_id
            .and_then(|id| {
                agentes
                    .iter()
                    .find(|agente| agente.id.0 == id)
                    .map(|agente| agente.id.0.clone())
            });
        if default_chat_agent.is_some() {
            default_chat_agent
        } else if agentes.len() == 1 {
            agentes.first().map(|agente| agente.id.0.clone())
        } else {
            None
        }
    } else {
        selected_agent
    };
    if chat_only && selected_agent.is_none() {
        return Err(ErroApp::new(
            "run.chat_needs_agent",
            "marque um agente com @ ou defina o agente padrão do chat em Configurações > Agentes",
        ));
    }
    let raiz = if let Some(workspace_root) = editor_workspace_root {
        let caminho = PathBuf::from(workspace_root)
            .canonicalize()
            .map_err(erro_interno)?;
        if !caminho.is_dir() {
            return Err(ErroApp::new(
                "editor.workspace_invalid",
                "a pasta do projeto do Editor não está disponível",
            ));
        }
        caminho
    } else if chat_only && editor_mode {
        // Sem projeto selecionado no Editor, mantenha a conversa numa pasta isolada;
        // nunca herde silenciosamente o projeto atualmente aberto no Agork.
        let agente = selected_agent
            .as_deref()
            .map(|id| {
                id.chars()
                    .filter(|char| char.is_ascii_alphanumeric() || *char == '-')
                    .collect::<String>()
            })
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| "sem-agente".to_owned());
        pasta_de_arquivos_de_chat()
            .ok_or_else(|| ErroApp::new("home.missing", "HOME não está definido"))?
            .join("agork-editor")
            .join(agente)
    } else if chat_only {
        // Use project instructions when a project is open; standalone chats keep a persistent
        // editable workspace and AGENTS.md for the selected agent.
        let projeto = {
            let guard = bloquear(&state.project)?;
            guard.as_ref().map(|projeto| projeto.root.clone())
        };
        match projeto {
            Some(projeto) => projeto,
            None => {
                let agente = selected_agent
                    .as_deref()
                    .map(|id| {
                        id.chars()
                            .filter(|char| char.is_ascii_alphanumeric() || *char == '-')
                            .collect::<String>()
                    })
                    .filter(|id| !id.is_empty())
                    .unwrap_or_else(|| "sem-agente".to_owned());
                pasta_de_arquivos_de_chat()
                    .ok_or_else(|| ErroApp::new("home.missing", "HOME não está definido"))?
                    .join(agente)
            }
        }
    } else {
        com_projeto(&state, |projeto| Ok(projeto.root.clone()))?
    };

    let configuracao_git_projeto = bloquear(&state.project)?
        .as_ref()
        .filter(|projeto| projeto.root == raiz)
        .and_then(|projeto| projeto.git_config.clone());
    if let Some(config) = &configuracao_git_projeto {
        let protocolo = config.protocol.as_deref().unwrap_or("global");
        let perfil = config.ssh_host.as_deref().unwrap_or("padrão do SSH");
        let chaves = if config.ssh_key_paths.is_empty() {
            "as chaves SSH padrão do usuário".to_owned()
        } else {
            config.ssh_key_paths.join(", ")
        };
        pedido.push_str(&format!(
            "\n\nConfiguração Git deste projeto: protocolo {protocolo}; perfil SSH {perfil}; identidades SSH selecionadas: {chaves}. Use essa configuração ao executar comandos Git. Ela está disponível aos processos deste projeto pelo ambiente do Git."
        ));
    }

    let (mut agentes, workflow) = {
        let chave_ativo = chave_do_workflow(&state, CHAVE_WORKFLOW_ATIVO)?;
        let chave_arestas = chave_do_workflow(&state, CHAVE_ARESTAS_WORKFLOW)?;
        let chave_ordem = chave_do_workflow(&state, CHAVE_ORDEM_WORKFLOW)?;
        let store = bloquear(&state.store)?;
        let ordem = ordem_efetiva(&store, &chave_ordem)?;
        if modo_conversa || !plan_mode {
            let mut agente = if let Some(id) = selected_agent {
                let agent_id = AgentId(id);
                store
                    .list_agents()
                    .map_err(erro_interno)?
                    .into_iter()
                    .find(|agente| agente.id == agent_id)
                    .ok_or_else(|| {
                        ErroApp::new("run.agent_gone", "o agente marcado com @ não existe mais")
                    })?
            } else {
                let candidatos = agentes_do_pedido_com_ordem(&store, &ordem)?;
                candidatos
                    .iter()
                    .find(|agente| agente.is_complete())
                    .cloned()
                    .or_else(|| candidatos.first().cloned())
                    .ok_or_else(|| {
                        ErroApp::new(
                            "run.no_agents",
                            "cadastre pelo menos um agente antes de executar",
                        )
                    })?
            };
            if !agente.is_complete() {
                return Err(ErroApp::new(
                    "run.agent_incomplete",
                    format!(
                        "configure o agente '{}' antes de usá-lo no chat",
                        agente.name
                    ),
                )
                .param("name", &agente.name));
            }
            if let Some(papel) = store
                .roles()
                .map_err(erro_interno)?
                .into_iter()
                .find(|papel| papel.name.trim().eq_ignore_ascii_case(agente.role.trim()))
            {
                for skill in papel.skills {
                    if !agente.skills.contains(&skill) {
                        agente.skills.push(skill);
                    }
                }
            }
            let mut workflow = Workflow::new("Conversa com agente");
            workflow.nodes.push(Node {
                id: NodeId("chat-agent".into()),
                kind: NodeKind::agent(agente.id.clone()),
                position: (0.0, 0.0),
            });
            (vec![agente], workflow)
        } else if let Some(wf) = carregar_workflow_ativo(&store, &chave_ativo)? {
            let papeis = store.roles().map_err(erro_interno)?;
            let agentes = store
                .list_agents()
                .map_err(erro_interno)?
                .into_iter()
                .map(|agente| agork_core::roles::with_role_skills(agente, &papeis))
                .collect();
            (agentes, wf)
        } else {
            let agentes = agentes_do_pedido_com_ordem(&store, &ordem)?;
            let mut workflow = sequential_workflow(&agentes, NOME_DO_PEDIDO);
            let papeis = store.roles().map_err(erro_interno)?;
            if let Some(arestas) =
                carregar_arestas_workflow(&store, &agentes, &papeis, &ordem, &chave_arestas)?
            {
                workflow.edges = arestas_para_runtime(&arestas, &agentes)?;
            }
            (agentes, workflow)
        }
    };
    // O Editor pede planos estruturados e aplica mudanças somente depois da confirmação
    // explícita do usuário. Não permita que a CLI escreva diretamente no projeto.
    if editor_mode {
        for agente in &mut agentes {
            agente.permission = PermissionMode::Plan;
        }
    }
    let default_mcps = {
        let store = bloquear(&state.store)?;
        ler_mcp_servers(&store)?
            .into_iter()
            .filter(|server| {
                !editor_mode
                    && (server.enabled_globally
                        || server
                            .project_roots
                            .iter()
                            .any(|root| root == &raiz.display().to_string()))
            })
            .collect::<Vec<_>>()
    };
    let project_root_str = if chat_only {
        None
    } else {
        Some(raiz.display().to_string())
    };
    let mut resolved_env = crate::vault_env::resolve_run_environment(
        &state,
        project_root_str.as_deref(),
        default_mcps,
        &agentes,
        Some(pedido.as_str()),
    )?;
    {
        let store = bloquear(&state.store)?;
        let mut agy_allows: Vec<String> = Vec::new();
        for agente in &agentes {
            if agente.tool == Some(Tool::Antigravity) {
                let key = format!("agent.agy_permissions.{}", agente.id.0);
                if let Ok(Some(raw)) = store.setting(&key) {
                    if let Ok(list) = serde_json::from_str::<Vec<String>>(&raw) {
                        for rule in list {
                            if !agy_allows.contains(&rule) {
                                agy_allows.push(rule);
                            }
                        }
                    }
                }
            }
        }
        if !agy_allows.is_empty() {
            resolved_env.env_vars.insert(
                agork_adapters::antigravity::ENV_ANTIGRAVITY_ALLOW.to_owned(),
                agy_allows.join(","),
            );
        }
    }
    let contexto_do_projeto = bloquear(&state.project)?
        .as_ref()
        .filter(|projeto| projeto.root == raiz)
        .map(crate::project_setup::contexto_para_agentes);
    if let Some((texto, diretorios)) = contexto_do_projeto {
        if !texto.is_empty() {
            resolved_env.environment_context =
                Some(match resolved_env.environment_context.take() {
                    Some(existente) if !existente.trim().is_empty() => {
                        format!("{texto}\n\n{existente}")
                    }
                    _ => texto,
                });
        }
        if !diretorios.is_empty() {
            resolved_env.env_vars.insert(
                agork_adapters::process::ENV_CONTEXT_DIRS.to_owned(),
                serde_json::to_string(&diretorios).map_err(erro_interno)?,
            );
        }
    }
    let mut mcp_servers = resolved_env.mcp_servers.clone();
    // Jira conectado: os agentes recebem o MCP dele. Um servidor "jira" configurado à mão
    // continua valendo no lugar.
    if !mcp_servers
        .iter()
        .any(|s| s.name.eq_ignore_ascii_case("jira"))
    {
        if let Some(jira) = crate::jira::servidor_para_agentes() {
            if let Some(token) = jira.headers.get("Authorization") {
                resolved_env
                    .secret_values
                    .push(token.trim_start_matches("Bearer ").to_owned());
            }
            mcp_servers.push(jira);
        }
    }
    // O delegado de subagentes e o executor usam a lista do ambiente resolvido.
    resolved_env.mcp_servers = mcp_servers.clone();
    // Conversas no modo Código precisam poder editar o workspace. `plan_mode` continua
    // respeitando a permissão configurada para cada agente durante o planejamento.
    if !plan_mode {
        for agente in &mut agentes {
            if agente.permission == PermissionMode::Plan {
                agente.permission = PermissionMode::AcceptEdits;
            }
        }
    }
    injetar_conteudo_das_skills(&mut agentes, &raiz, &pedido)?;
    let todos_agentes = {
        let store = bloquear(&state.store)?;
        store.list_agents().map_err(erro_interno)?
    };
    let contexto_modelos = montar_contexto_modelos_agork(if todos_agentes.is_empty() {
        &agentes
    } else {
        &todos_agentes
    });
    if !contexto_modelos.is_empty() {
        resolved_env.environment_context = Some(match resolved_env.environment_context.take() {
            Some(existente) if !existente.trim().is_empty() => {
                format!("{existente}\n\n{contexto_modelos}")
            }
            _ => contexto_modelos,
        });
    }
    if !chat_only {
        garantir_trust_diretorio(&raiz);
    }
    if agentes.is_empty() {
        return Err(ErroApp::new(
            "run.no_agents",
            "cadastre pelo menos um agente antes de executar",
        ));
    }
    let pendencias = workflow.issues(&agentes);
    if !pendencias.is_empty() {
        return Err(erro_das_pendencias(&pendencias, &agentes));
    }
    for agente in &agentes {
        let tool = agente.tool.ok_or_else(|| {
            ErroApp::new(
                "run.agent_without_tool",
                format!("o agente '{}' não tem ferramenta configurada", agente.name),
            )
            .param("name", &agente.name)
        })?;
        if tool == Tool::OpenAiCompatible {
            continue;
        }
        let cli = cli_da_ferramenta(tool).ok_or_else(|| {
            ErroApp::new(
                "run.tool_not_supported",
                format!("a ferramenta '{tool}' ainda não tem integração de execução"),
            )
            .param("tool", tool)
        })?;
        find_executable(cli, tool).map_err(|_| {
            ErroApp::new(
                "run.cli_not_found",
                format!(
                    "o agente '{}' usa '{tool}', mas o comando '{cli}' não foi encontrado. Instale o CLI e reabra o Agork.",
                    agente.name
                ),
            )
            .param("name", &agente.name)
            .param("tool", tool)
            .param("cli", cli)
        })?;
    }

    fs::create_dir_all(&raiz).map_err(erro_interno)?;
    let id_thread = thread_id
        .as_deref()
        .map(|id| {
            id.chars()
                .filter(|char| char.is_ascii_alphanumeric() || *char == '-')
                .collect::<String>()
        })
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let id_execucao = run_id
        .as_deref()
        .map(|id| {
            id.chars()
                .filter(|char| char.is_ascii_alphanumeric() || *char == '-')
                .collect::<String>()
        })
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let imagens_anexadas = attachments
        .iter()
        .filter(|attachment| arquivo_e_imagem(attachment))
        .cloned()
        .collect::<Vec<_>>();
    let pedido_atual = pedido
        .rsplit_once("\n\nNova mensagem do usuário:\n")
        .map(|(_, mensagem)| mensagem)
        .unwrap_or(&pedido)
        .trim()
        .to_owned();
    let antigravity = agentes
        .iter()
        .any(|agente| agente.tool == Some(Tool::Antigravity));
    let solicita_criacao_de_imagem = pedido_pede_geracao_de_imagem(&pedido_atual);
    let solicita_edicao_de_imagem =
        !imagens_anexadas.is_empty() && pedido_pede_edicao_de_imagem(&pedido_atual);
    let preparar_resultado_de_imagem = solicita_criacao_de_imagem || solicita_edicao_de_imagem;
    let tarefa_de_imagem_antigravity = antigravity && preparar_resultado_de_imagem;
    // Threads longas trazem instruções e imagens antigas que competem com o pedido atual.
    // Para geração do Antigravity, envie só a mensagem nova; os arquivos relevantes seguem
    // anexados separadamente e a instrução abaixo define quando devem ser usados.
    if tarefa_de_imagem_antigravity {
        pedido = format!("Solicitação atual do usuário:\n{pedido_atual}");
    }
    if chat_only {
        let mut referencias_de_imagem = Vec::new();
        if !attachments.is_empty() {
            let pasta_anexos = raiz.join("attachments");
            fs::create_dir_all(&pasta_anexos).map_err(erro_interno)?;
            let mut referencias = Vec::with_capacity(attachments.len());
            for (indice, origem) in attachments.iter().enumerate() {
                let origem = Path::new(origem);
                let origem_persistente = if origem.is_file() {
                    origem.to_path_buf()
                } else {
                    files::caminho_persistente_de_chat(origem)
                        .unwrap_or_else(|| origem.to_path_buf())
                };
                let origem = origem_persistente.as_path();
                if !origem.is_file() {
                    return Err(ErroApp::new(
                        "run.attachment_missing",
                        format!(
                            "o arquivo anexado não está disponível: {}",
                            origem.display()
                        ),
                    ));
                }
                // Imagens já geradas nesta conversa permanecem na raiz e não precisam ser copiadas.
                let raiz_canonica = raiz.canonicalize().map_err(erro_interno)?;
                let origem_canonica = origem.canonicalize().map_err(erro_interno)?;
                let caminho_referencia = if origem_canonica.starts_with(&raiz_canonica) {
                    origem_canonica
                } else {
                    let nome = origem.file_name().unwrap_or_default().to_string_lossy();
                    let destino = pasta_anexos.join(format!("{}-{nome}", indice + 1));
                    fs::copy(&origem_canonica, &destino).map_err(erro_interno)?;
                    destino.canonicalize().map_err(erro_interno)?
                };
                let linha = format!("- {}", caminho_referencia.display());
                referencias.push(linha.clone());
                if arquivo_e_imagem(&caminho_referencia.to_string_lossy()) {
                    referencias_de_imagem.push(caminho_referencia.display().to_string());
                }
            }
            pedido.push_str(&format!(
                "\n\nArquivos anexados e imagens anteriores desta conversa, disponíveis para leitura e edição:\n{}",
                referencias.join("\n")
            ));
            if !referencias_de_imagem.is_empty() {
                pedido.push_str(&format!(
                    "\nReferências de imagem locais: {}",
                    referencias_de_imagem.join(", ")
                ));
            }
        }
        if preparar_resultado_de_imagem {
            let pasta_resultado = raiz
                .join("thread-images")
                .join(id_thread.as_str())
                .join(id_execucao.as_str());
            fs::create_dir_all(&pasta_resultado).map_err(erro_interno)?;
            let pasta_resultado = pasta_resultado.canonicalize().map_err(erro_interno)?;
            pedido.push_str(&format!(
                "\nPasta temporária para resultados de imagem: {}",
                pasta_resultado.display()
            ));
            pedido.push_str(&instrucao_de_imagem(
                tarefa_de_imagem_antigravity,
                &pasta_resultado,
                &referencias_de_imagem,
            ));
        }
    } else {
        let pasta_anexos = std::env::temp_dir()
            .join("agork-chat")
            .join("attachments")
            .join(id_thread.as_str())
            .join(id_execucao.as_str());
        if !attachments.is_empty() {
            fs::create_dir_all(&pasta_anexos).map_err(erro_interno)?;
        }
        let mut imagens = Vec::new();
        let mut referencias = Vec::new();
        for (indice, attachment) in attachments.iter().enumerate() {
            let origem = Path::new(attachment);
            let caminho_origem = if origem.is_absolute() {
                origem.to_path_buf()
            } else {
                raiz.join(origem)
            };
            let caminho_origem = if caminho_origem.is_file() {
                caminho_origem
            } else {
                files::caminho_persistente_de_chat(&caminho_origem).unwrap_or(caminho_origem)
            };
            let caminho_origem = caminho_origem.canonicalize().map_err(|_| {
                ErroApp::new(
                    "run.attachment_missing",
                    format!(
                        "o arquivo anexado não está disponível: {}",
                        caminho_origem.display()
                    ),
                )
            })?;
            if !caminho_origem.is_file() {
                return Err(ErroApp::new(
                    "run.attachment_missing",
                    format!(
                        "o arquivo anexado não está disponível: {}",
                        caminho_origem.display()
                    ),
                ));
            }
            let nome = caminho_origem
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            let destino = pasta_anexos.join(format!("{}-{nome}", indice + 1));
            fs::copy(&caminho_origem, &destino).map_err(erro_interno)?;
            let caminho = destino.canonicalize().map_err(erro_interno)?;
            referencias.push(caminho.display().to_string());
            let eh_imagem = caminho
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    matches!(
                        extension.to_ascii_lowercase().as_str(),
                        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif"
                    )
                });
            if eh_imagem {
                imagens.push(caminho.display().to_string());
            }
        }
        if !referencias.is_empty() {
            let pasta_anexos = pasta_anexos.canonicalize().map_err(erro_interno)?;
            pedido.push_str(&format!(
                "\n\nArquivos anexados e imagens anteriores desta conversa, disponíveis para leitura e edição:\n{}",
                referencias.iter().map(|path| format!("- {path}")).collect::<Vec<_>>().join("\n")
            ));
            pedido.push_str(&format!(
                "\nPasta temporária dos anexos: {}",
                pasta_anexos.display()
            ));
        }
        if preparar_resultado_de_imagem {
            let pasta_temporaria = pasta_de_arquivos_de_chat()
                .ok_or_else(|| ErroApp::new("home.missing", "HOME não está definido"))?
                .join("project-edits")
                .join(id_thread.as_str())
                .join(id_execucao.as_str());
            fs::create_dir_all(&pasta_temporaria).map_err(erro_interno)?;
            let pasta_temporaria = pasta_temporaria.canonicalize().map_err(erro_interno)?;
            pedido.push_str(&format!(
                "\nPasta temporária para resultados de imagem: {}",
                pasta_temporaria.display()
            ));
            let referencias = imagens
                .iter()
                .map(|path| path.to_owned())
                .collect::<Vec<_>>();
            pedido.push_str(&instrucao_de_imagem(
                tarefa_de_imagem_antigravity,
                &pasta_temporaria,
                &referencias,
            ));
        }
    }

    // O lock segue até a sessão ser guardada, para que a thread não limpe antes de existir.
    let mut runs = bloquear(&state.runs)?;
    if runs.contains_key(&id_execucao) {
        return Err(ErroApp::new(
            "run.already_running",
            "já existe uma execução em andamento",
        ));
    }
    let chave_run = id_execucao.clone();
    runs.insert(
        chave_run,
        run::iniciar(
            app,
            run::RunConfig {
                pedido,
                workflow,
                agentes,
                pasta_de_trabalho: raiz,
                thread_id: id_thread,
                run_id: id_execucao,
                mcp_servers,
                resolved_env,
                remover_pasta_de_trabalho: false,
            },
        ),
    );
    Ok(())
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

#[tauri::command]
pub fn decide_plan(
    state: State<'_, AppState>,
    approval_id: String,
    approved: bool,
    feedback: String,
    run_id: Option<String>,
) -> Result<(), ErroApp> {
    let runs = bloquear(&state.runs)?;
    if runs.is_empty() {
        return Err(ErroApp::new(
            "run.not_running",
            "não há execução em andamento",
        ));
    }
    let decisao = if approved {
        ApprovalDecision::Approved
    } else {
        ApprovalDecision::Rejected {
            feedback: feedback.trim().to_string(),
        }
    };
    if let Some(id) = run_id.as_deref() {
        let sessao = runs
            .get(id)
            .ok_or_else(|| ErroApp::new("run.not_running", "não há execução em andamento"))?;
        return sessao.decidir(&approval_id, decisao);
    }
    let mut ultimo_erro = None;
    for sessao in runs.values() {
        match sessao.decidir(&approval_id, decisao.clone()) {
            Ok(()) => return Ok(()),
            Err(erro) => ultimo_erro = Some(erro),
        }
    }
    Err(ultimo_erro
        .unwrap_or_else(|| ErroApp::new("run.not_running", "não há execução em andamento")))
}

/// Resposta ao pedido de `sudo` do chat. `password = None` nega o comando.
#[tauri::command]
pub fn answer_sudo_request(request_id: String, password: Option<String>) -> Result<(), ErroApp> {
    if crate::sudo_prompt::responder(&request_id, password) {
        Ok(())
    } else {
        Err(ErroApp::new(
            "run.sudo_expired",
            "o pedido de sudo expirou ou já foi respondido",
        ))
    }
}

#[tauri::command]
pub fn cancel_run(state: State<'_, AppState>, run_id: Option<String>) -> Result<(), ErroApp> {
    let runs = bloquear(&state.runs)?;
    if let Some(id) = run_id.as_deref() {
        if let Some(sessao) = runs.get(id) {
            sessao.cancelar();
        }
    } else {
        for sessao in runs.values() {
            sessao.cancelar();
        }
    }
    Ok(())
}

#[tauri::command]
pub fn cancel_subagent(
    state: State<'_, AppState>,
    subagent_run_id: String,
) -> Result<bool, ErroApp> {
    let runs = bloquear(&state.runs)?;
    Ok(runs
        .values()
        .any(|sessao| sessao.cancelar_subagente(&subagent_run_id)))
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

/// Abre o shell. Se já houver terminal aberto, ele é encerrado e substituído.
#[tauri::command]
pub fn terminal_start(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    cols: u16,
    rows: u16,
) -> Result<(), ErroApp> {
    let cwd = pasta_do_terminal(&state)?;
    let sessao = TerminalSession::iniciar(app, id.clone(), cwd, cols, rows)?;
    let mut terminais = bloquear(&state.terminals)?;
    if let Some(anterior) = terminais.insert(id, sessao) {
        anterior.encerrar();
    }
    Ok(())
}

#[tauri::command]
pub fn terminal_write(state: State<'_, AppState>, id: String, data: String) -> Result<(), ErroApp> {
    let mut terminais = bloquear(&state.terminals)?;
    let sessao = terminais
        .get_mut(&id)
        .ok_or_else(|| ErroApp::new("terminal.not_open", "o terminal não está aberto"))?;
    sessao.escrever(data.as_bytes())
}

#[tauri::command]
pub fn terminal_resize(
    state: State<'_, AppState>,
    id: String,
    cols: u16,
    rows: u16,
) -> Result<(), ErroApp> {
    let terminais = bloquear(&state.terminals)?;
    match terminais.get(&id) {
        Some(sessao) => sessao.redimensionar(cols, rows),
        None => Ok(()),
    }
}

#[tauri::command]
pub fn terminal_stop(state: State<'_, AppState>, id: String) -> Result<(), ErroApp> {
    let mut terminais = bloquear(&state.terminals)?;
    if let Some(sessao) = terminais.remove(&id) {
        sessao.encerrar();
    }
    Ok(())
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
