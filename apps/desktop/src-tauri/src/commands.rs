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
use agork_core::{Agent, AgentDefaults, AgentId, AgentLimit, Profile, Project, Role, Tool};
use agork_store::Store;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::dto::{
    AgentDefaultsDto, AgentDto, FileEntryDto, PositionDto, ProfileDto, ProjectInfoDto,
    ToolStatusDto, WorkflowEdgeRuleDto, WorkflowPreviewDto,
};
use crate::erro::{erro_das_pendencias, ErroApp};
use crate::files;
use crate::run;
use crate::state::{bloquear, erro_interno, AppState};
use crate::terminal::TerminalSession;
use crate::workflow;

/// Nome do workflow montado pelo `start_run`.
const NOME_DO_PEDIDO: &str = "pedido";

// ---------------------------------------------------------------------------------------------
// Perfil e padrões
// ---------------------------------------------------------------------------------------------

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
        return Ok(fonts.into_iter().collect());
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
    let mut salvo = AgentDto::from(&agente);
    salvo.avatar = avatar.to_string();
    Ok(salvo)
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
pub fn clear_agork_data(state: State<'_, AppState>) -> Result<(), ErroApp> {
    if let Some(run) = bloquear(&state.run)?.take() {
        run.cancelar();
    }
    if let Some(terminal) = bloquear(&state.terminal)?.take() {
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
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            fs::remove_file(&path).map_err(erro_interno)?;
        }
        Ok(_) => fs::remove_dir_all(&path).map_err(erro_interno)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(erro_interno(error)),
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
        Tool::DeepSeek => None,
    }
}

#[tauri::command]
pub async fn tool_statuses() -> Vec<ToolStatusDto> {
    tauri::async_runtime::spawn_blocking(|| {
        Tool::ALL
            .into_iter()
            .map(|tool| ToolStatusDto {
                tool,
                installed: cli_da_ferramenta(tool)
                    .is_some_and(|nome| find_executable(nome, tool).is_ok()),
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RtkStatusDto {
    pub installed: bool,
    pub version: Option<String>,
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

/// Detecta o catálogo de modelos quando a CLI da ferramenta o expõe.
/// Ferramentas sem um comando de listagem confiável devolvem uma lista vazia; o campo da
/// interface continua livre para receber IDs digitados pelo usuário.
#[tauri::command]
pub async fn list_tool_models(tool: Tool) -> Vec<String> {
    tauri::async_runtime::spawn_blocking(move || detectar_modelos(tool))
        .await
        .unwrap_or_default()
}

fn detectar_modelos(tool: Tool) -> Vec<String> {
    let (programa, args): (&str, &[&str]) = match tool {
        Tool::Antigravity => ("agy", &["models"]),
        Tool::OpenCode => ("opencode", &["models"]),
        Tool::Codex => return detectar_modelos_codex(),
        // Claude Code não oferece um comando estável de listagem. DeepSeek ainda não tem CLI.
        Tool::ClaudeCode | Tool::DeepSeek => return Vec::new(),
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
                    && line.split_whitespace().count() > 1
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
    let store = bloquear(&state.store)?;
    ordem_efetiva(&store)
}

#[tauri::command]
pub fn set_workflow_order(
    state: State<'_, AppState>,
    order: Vec<String>,
) -> Result<Vec<String>, ErroApp> {
    let store = bloquear(&state.store)?;
    store.set_workflow_order(&order).map_err(erro_interno)?;
    ordem_efetiva(&store)
}

fn ordem_efetiva(store: &Store) -> Result<Vec<String>, ErroApp> {
    let papeis = store.roles().map_err(erro_interno)?;
    let ordem = store.workflow_order().map_err(erro_interno)?;
    let agentes = store.list_agents().map_err(erro_interno)?;
    let efetiva = effective_execution_order(&ordem, &agentes, &papeis);
    if efetiva != ordem {
        store.set_workflow_order(&efetiva).map_err(erro_interno)?;
    }
    Ok(efetiva)
}

/// Agentes que atendem um pedido, na ordem configurada, com as skills do papel.
/// Sem papéis cadastrados, todos os agentes na ordem de cadastro.
pub(crate) fn agentes_do_pedido(store: &Store) -> Result<Vec<Agent>, ErroApp> {
    let agentes = store.list_agents().map_err(erro_interno)?;
    let papeis = store.roles().map_err(erro_interno)?;
    let ordem = store.workflow_order().map_err(erro_interno)?;
    agents_in_order(&agentes, &papeis, &ordem).map_err(ErroApp::from)
}

// ---------------------------------------------------------------------------------------------
// Projeto
// ---------------------------------------------------------------------------------------------

fn info_do_projeto(projeto: &Project) -> ProjectInfoDto {
    ProjectInfoDto {
        name: projeto.name.clone(),
        root: projeto.root.display().to_string(),
    }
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
/// Quantidade máxima de projetos guardados na lista de recentes.
const MAX_RECENTES: usize = 20;

fn ler_recentes(store: &Store) -> Result<Vec<ProjectInfoDto>, ErroApp> {
    match store.setting(CHAVE_RECENTES).map_err(erro_interno)? {
        None => Ok(Vec::new()),
        Some(json) => serde_json::from_str(&json).map_err(erro_interno),
    }
}

/// Coloca o projeto no topo da lista de recentes, sem duplicar.
fn registrar_recente(state: &AppState, info: &ProjectInfoDto) -> Result<(), ErroApp> {
    let store = bloquear(&state.store)?;
    let mut lista = ler_recentes(&store)?;
    lista.retain(|item| item.root != info.root);
    lista.insert(0, info.clone());
    lista.truncate(MAX_RECENTES);
    let json = serde_json::to_string(&lista).map_err(erro_interno)?;
    store
        .set_setting(CHAVE_RECENTES, &json)
        .map_err(erro_interno)
}

/// Projetos recentes que ainda existem no disco, do mais recente para o mais antigo.
#[tauri::command]
pub fn list_projects(state: State<'_, AppState>) -> Result<Vec<ProjectInfoDto>, ErroApp> {
    let store = bloquear(&state.store)?;
    Ok(ler_recentes(&store)?
        .into_iter()
        .filter(|item| Path::new(&item.root).is_dir())
        .collect())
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
pub fn open_project(state: State<'_, AppState>, path: String) -> Result<ProjectInfoDto, ErroApp> {
    let projeto = Project::open(Path::new(&path)).map_err(ErroApp::from)?;
    let info = info_do_projeto(&projeto);
    registrar_recente(&state, &info)?;
    preparar_troca_de_projeto(&state, &projeto)?;
    *bloquear(&state.project)? = Some(projeto);
    Ok(info)
}

#[tauri::command]
pub fn create_project(
    state: State<'_, AppState>,
    parent: String,
    name: String,
) -> Result<ProjectInfoDto, ErroApp> {
    let projeto = Project::create(Path::new(&parent), &name).map_err(ErroApp::from)?;
    let info = info_do_projeto(&projeto);
    registrar_recente(&state, &info)?;
    preparar_troca_de_projeto(&state, &projeto)?;
    *bloquear(&state.project)? = Some(projeto);
    Ok(info)
}

/// Cancela recursos que pertencem ao projeto anterior antes de ativar outro.
fn preparar_troca_de_projeto(state: &AppState, proximo: &Project) -> Result<(), ErroApp> {
    let mudou = bloquear(&state.project)?
        .as_ref()
        .is_none_or(|atual| atual.root != proximo.root);
    if !mudou {
        return Ok(());
    }

    if let Some(run) = bloquear(&state.run)?.as_ref() {
        run.cancelar();
    }
    if let Some(terminal) = bloquear(&state.terminal)?.take() {
        terminal.encerrar();
    }
    Ok(())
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
            arquivo
                .into_path()
                .map(|path| path.display().to_string())
                .map_err(erro_interno)
        })
        .collect()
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
pub fn read_project_image(state: State<'_, AppState>, path: String) -> Result<Vec<u8>, ErroApp> {
    com_projeto(&state, |projeto| files::ler_imagem(projeto, &path))
}

#[tauri::command]
pub fn read_chat_image(state: State<'_, AppState>, path: String) -> Result<Vec<u8>, ErroApp> {
    let projeto = bloquear(&state.project)?;
    files::ler_imagem_de_resposta(
        &path,
        projeto.as_ref().map(|project| project.root.as_path()),
    )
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
    name: String,
    description: String,
    path: String,
}

#[tauri::command]
pub fn list_skills() -> Result<Vec<SkillInfoDto>, ErroApp> {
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
pub fn install_skills_from_repo(repo_url: String) -> Result<Vec<SkillFileDto>, ErroApp> {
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
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|home| home.join(".agork/skills"))
        .ok_or_else(|| ErroApp::new("home.missing", "a variável HOME não está definida"))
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

#[tauri::command]
pub fn workflow_preview(state: State<'_, AppState>) -> Result<WorkflowPreviewDto, ErroApp> {
    let store = bloquear(&state.store)?;
    let agentes = store.list_agents().map_err(erro_interno)?;
    let papeis = store.roles().map_err(erro_interno)?;
    let ordem = store.workflow_order().map_err(erro_interno)?;
    let customizadas = carregar_arestas_workflow(&store, &agentes, &papeis, &ordem)?;
    Ok(workflow::previa(
        &agentes,
        &papeis,
        &ordem,
        customizadas.as_deref(),
    ))
}

/// Salva as transições editáveis do canvas.
#[tauri::command]
pub fn set_workflow_edges(
    state: State<'_, AppState>,
    edges: Vec<WorkflowEdgeRuleDto>,
) -> Result<(), ErroApp> {
    let store = bloquear(&state.store)?;
    let agentes = store.list_agents().map_err(erro_interno)?;
    let papeis = store.roles().map_err(erro_interno)?;
    let ordem = store.workflow_order().map_err(erro_interno)?;
    let previa = workflow::previa(&agentes, &papeis, &ordem, None);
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
    validar_arestas_workflow(&arestas, &previa)?;
    let json = serde_json::to_string(&arestas).map_err(erro_interno)?;
    store
        .set_setting(CHAVE_ARESTAS_WORKFLOW, &json)
        .map_err(erro_interno)
}

const CHAVE_ARESTAS_WORKFLOW: &str = "workflow.edges";

fn carregar_arestas_workflow(
    store: &Store,
    agentes: &[Agent],
    papeis: &[Role],
    ordem: &[String],
) -> Result<Option<Vec<Edge>>, ErroApp> {
    let Some(json) = store
        .setting(CHAVE_ARESTAS_WORKFLOW)
        .map_err(erro_interno)?
    else {
        return Ok(None);
    };
    let arestas: Vec<Edge> = serde_json::from_str(&json).map_err(erro_interno)?;
    let previa = workflow::previa(agentes, papeis, ordem, None);
    if validar_arestas_workflow(&arestas, &previa).is_err() {
        return Ok(None);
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
        if edge.condition != Condition::Always && *origem != "approval" {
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
        if id.0 == workflow::ID_APROVACAO {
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

#[tauri::command]
pub fn get_canvas_layout(
    state: State<'_, AppState>,
) -> Result<HashMap<String, PositionDto>, ErroApp> {
    let store = bloquear(&state.store)?;
    ler_layout(&store)
}

#[tauri::command]
pub fn set_canvas_layout(
    state: State<'_, AppState>,
    layout: HashMap<String, PositionDto>,
) -> Result<(), ErroApp> {
    let store = bloquear(&state.store)?;
    gravar_layout(&store, &layout)
}

pub(crate) fn ler_layout(store: &Store) -> Result<HashMap<String, PositionDto>, ErroApp> {
    match store.setting(CHAVE_LAYOUT).map_err(erro_interno)? {
        None => Ok(HashMap::new()),
        Some(json) => serde_json::from_str(&json).map_err(erro_interno),
    }
}

/// Grava as posições, recusando coordenadas que não são números finitos.
pub(crate) fn gravar_layout(
    store: &Store,
    layout: &HashMap<String, PositionDto>,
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
    store.set_setting(CHAVE_LAYOUT, &json).map_err(erro_interno)
}

#[tauri::command]
pub fn start_run(
    app: AppHandle,
    state: State<'_, AppState>,
    request: String,
    selected_agent: Option<String>,
    chat_only: bool,
) -> Result<(), ErroApp> {
    let pedido = request.trim().to_string();
    if pedido.is_empty() {
        return Err(ErroApp::new(
            "run.request_empty",
            "escreva o pedido antes de executar",
        ));
    }
    if chat_only && selected_agent.is_none() {
        return Err(ErroApp::new(
            "run.chat_needs_agent",
            "marque um agente com @ para iniciar um novo chat",
        ));
    }
    let raiz = if chat_only {
        std::env::temp_dir()
    } else {
        com_projeto(&state, |projeto| Ok(projeto.root.clone()))?
    };

    let (agentes, workflow) = {
        let store = bloquear(&state.store)?;
        if let Some(id) = selected_agent {
            let agent_id = AgentId(id);
            let mut agente = store
                .list_agents()
                .map_err(erro_interno)?
                .into_iter()
                .find(|agente| agente.id == agent_id)
                .ok_or_else(|| {
                    ErroApp::new("run.agent_gone", "o agente marcado com @ não existe mais")
                })?;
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
                kind: NodeKind::Agent {
                    agent: agente.id.clone(),
                },
                position: (0.0, 0.0),
            });
            (vec![agente], workflow)
        } else {
            let agentes = agentes_do_pedido(&store)?;
            let mut workflow = sequential_workflow(&agentes, NOME_DO_PEDIDO);
            let papeis = store.roles().map_err(erro_interno)?;
            let ordem = store.workflow_order().map_err(erro_interno)?;
            if let Some(arestas) = carregar_arestas_workflow(&store, &agentes, &papeis, &ordem)? {
                workflow.edges = arestas_para_runtime(&arestas, &agentes)?;
            }
            (agentes, workflow)
        }
    };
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

    // O lock segue até a sessão ser guardada, para que a thread não limpe antes de existir.
    let mut slot = bloquear(&state.run)?;
    if slot.is_some() {
        return Err(ErroApp::new(
            "run.already_running",
            "já existe uma execução em andamento",
        ));
    }
    *slot = Some(run::iniciar(app, pedido, workflow, agentes, raiz));
    Ok(())
}

#[tauri::command]
pub fn decide_plan(
    state: State<'_, AppState>,
    approved: bool,
    feedback: String,
) -> Result<(), ErroApp> {
    let slot = bloquear(&state.run)?;
    let sessao = slot
        .as_ref()
        .ok_or_else(|| ErroApp::new("run.not_running", "não há execução em andamento"))?;
    let decisao = if approved {
        ApprovalDecision::Approved
    } else {
        ApprovalDecision::Rejected {
            feedback: feedback.trim().to_string(),
        }
    };
    sessao.decidir(decisao)
}

#[tauri::command]
pub fn cancel_run(state: State<'_, AppState>) -> Result<(), ErroApp> {
    let slot = bloquear(&state.run)?;
    if let Some(sessao) = slot.as_ref() {
        sessao.cancelar();
    }
    Ok(())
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
    cols: u16,
    rows: u16,
) -> Result<(), ErroApp> {
    let cwd = pasta_do_terminal(&state)?;
    let sessao = TerminalSession::iniciar(app, cwd, cols, rows)?;
    let mut slot = bloquear(&state.terminal)?;
    if let Some(anterior) = slot.take() {
        anterior.encerrar();
    }
    *slot = Some(sessao);
    Ok(())
}

#[tauri::command]
pub fn terminal_write(state: State<'_, AppState>, data: String) -> Result<(), ErroApp> {
    let mut slot = bloquear(&state.terminal)?;
    let sessao = slot
        .as_mut()
        .ok_or_else(|| ErroApp::new("terminal.not_open", "o terminal não está aberto"))?;
    sessao.escrever(data.as_bytes())
}

#[tauri::command]
pub fn terminal_resize(state: State<'_, AppState>, cols: u16, rows: u16) -> Result<(), ErroApp> {
    let slot = bloquear(&state.terminal)?;
    match slot.as_ref() {
        Some(sessao) => sessao.redimensionar(cols, rows),
        None => Ok(()),
    }
}

#[tauri::command]
pub fn terminal_stop(state: State<'_, AppState>) -> Result<(), ErroApp> {
    let mut slot = bloquear(&state.terminal)?;
    if let Some(sessao) = slot.take() {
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
        assert!(ler_layout(&store).expect("lê").is_empty());

        let layout = HashMap::from([
            (
                "papel:planner".to_string(),
                PositionDto { x: 10.0, y: 20.5 },
            ),
            ("aprovacao".to_string(), PositionDto { x: 300.0, y: -40.0 }),
        ]);
        gravar_layout(&store, &layout).expect("grava");
        assert_eq!(ler_layout(&store).expect("lê"), layout);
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
        assert!(gravar_layout(&store, &layout).is_err());
        assert!(ler_layout(&store).expect("lê").is_empty());
    }
}
