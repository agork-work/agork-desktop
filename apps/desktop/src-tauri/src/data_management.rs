use std::fs;
use std::path::PathBuf;

use agork_core::McpServerConfig;
use agork_store::{delete_api_key, get_api_key, LocalVault, VaultStatus};
use serde_json::json;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::erro::ErroApp;
use crate::state::{bloquear, pasta_do_agork, AppState};

const CHAVE_RECENTES: &str = "projects.recent";
const CHAVE_MCP_SERVERS: &str = "tools.mcp_servers";

const OPENAI_COMPAT_PROVIDERS: &[&str] = &[
    "freeai",
    "groq",
    "cerebras",
    "muse-spark",
    "aws-bedrock",
    "nvidia",
    "openai",
    "deepseek",
    "openrouter",
    "together",
    "mistral",
    "xai",
    "custom",
];

fn erro_interno(error: impl std::fmt::Display) -> ErroApp {
    ErroApp::interno(error.to_string())
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xffff_ffff;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

/// Builds a standard uncompressed (STORED) ZIP archive in memory.
fn build_zip_archive(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central_dir = Vec::new();

    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        let crc = crc32_ieee(data);
        let size = data.len() as u32;
        let local_offset = out.len() as u32;

        // Local file header
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        out.extend_from_slice(&0u16.to_le_bytes()); // method: stored
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory header
        central_dir.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central_dir.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // method: stored
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // mod time
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // mod date
        central_dir.extend_from_slice(&crc.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central_dir.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central_dir.extend_from_slice(&local_offset.to_le_bytes());
        central_dir.extend_from_slice(name_bytes);
    }

    let cd_offset = out.len() as u32;
    let cd_size = central_dir.len() as u32;
    out.extend_from_slice(&central_dir);

    // End of central directory record
    let count = entries.len() as u16;
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0u16.to_le_bytes()); // cd start disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len

    out
}

pub fn verificar_senha_vault_se_inicializado(
    state: &AppState,
    vault_password: Option<String>,
) -> Result<(), ErroApp> {
    let mut vault = bloquear(&state.vault)?;
    if matches!(vault.status(), VaultStatus::Uninitialized) {
        return Ok(());
    }
    let password = vault_password
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ErroApp::new(
                "vault.password_required",
                "Digite a senha do Vault para confirmar esta operação.",
            )
        })?;
    vault
        .unlock(&password)
        .map_err(|_| ErroApp::new("vault.invalid_password", "Senha do Vault incorreta."))?;
    Ok(())
}

fn listar_skills_instaladas() -> Vec<serde_json::Value> {
    let Some(base) = pasta_do_agork() else {
        return Vec::new();
    };
    let skills_dir = base.join("skills");
    let Ok(entries) = fs::read_dir(&skills_dir) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = entry.file_name().to_string_lossy().to_string();
            let skill_md = fs::read_to_string(path.join("SKILL.md")).ok();
            result.push(json!({
                "name": name,
                "path": path.to_string_lossy(),
                "skillMd": skill_md,
            }));
        }
    }
    result
}

#[tauri::command]
pub async fn backup_agork_settings(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<String>, ErroApp> {
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let default_name = format!("agork-backup-{timestamp}.zip");

    let dest: Option<PathBuf> = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_file_name(&default_name)
            .add_filter("ZIP Archive", &["zip"])
            .blocking_save_file()
            .and_then(|fp| fp.into_path().ok())
    })
    .await
    .map_err(erro_interno)?;

    let Some(dest_path) = dest else {
        return Ok(None);
    };

    let (
        agents_json,
        projects_json,
        roles_json,
        mcp_json,
        workflows_json,
        conversations_json,
        environments_json,
    ) = {
        let store = bloquear(&state.store)?;
        let agents = store.list_agents().map_err(erro_interno)?;
        let roles = store.roles().map_err(erro_interno)?;
        let workflows = store.list_workflows().map_err(erro_interno)?;
        let conversations = store.list_conversations(None).map_err(erro_interno)?;
        let projects_raw = store
            .setting(CHAVE_RECENTES)
            .map_err(erro_interno)?
            .unwrap_or_else(|| "[]".to_string());
        let mcp_raw = store
            .setting(CHAVE_MCP_SERVERS)
            .map_err(erro_interno)?
            .unwrap_or_else(|| "[]".to_string());

        let mut env_map = std::collections::BTreeMap::new();
        if let Ok(proj_list) = serde_json::from_str::<Vec<serde_json::Value>>(&projects_raw) {
            for item in proj_list {
                if let Some(root) = item.get("root").and_then(serde_json::Value::as_str) {
                    if let Ok(envs) = store.project_environments(root) {
                        env_map.insert(root.to_string(), envs);
                    }
                }
            }
        }

        (
            serde_json::to_vec_pretty(&agents).map_err(erro_interno)?,
            projects_raw.into_bytes(),
            serde_json::to_vec_pretty(&roles).map_err(erro_interno)?,
            mcp_raw.into_bytes(),
            serde_json::to_vec_pretty(&workflows).map_err(erro_interno)?,
            serde_json::to_vec_pretty(&conversations).map_err(erro_interno)?,
            serde_json::to_vec_pretty(&env_map).map_err(erro_interno)?,
        )
    };

    let providers: Vec<serde_json::Value> = OPENAI_COMPAT_PROVIDERS
        .iter()
        .map(|provider| {
            let key_name = format!("openai-compatible:{provider}");
            let configured = get_api_key(&key_name)
                .map(|v| !v.trim().is_empty())
                .unwrap_or(false);
            json!({ "provider": provider, "configured": configured })
        })
        .collect();
    let openrouter_configured = get_api_key("openrouter")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);
    let providers_json = serde_json::to_vec_pretty(&json!({
        "openrouterConfigured": openrouter_configured,
        "openaiCompatible": providers,
    }))
    .map_err(erro_interno)?;

    let vault_status = bloquear(&state.vault)?.status();
    let vault_json = serde_json::to_vec_pretty(&json!({
        "status": vault_status,
        "note": "Segredos do Vault não são exportados em texto puro por segurança.",
    }))
    .map_err(erro_interno)?;

    let skills_json =
        serde_json::to_vec_pretty(&listar_skills_instaladas()).map_err(erro_interno)?;

    let manifest_json = serde_json::to_vec_pretty(&json!({
        "app": "agork-desktop",
        "exportedAtUnix": timestamp,
        "modules": [
            "agents.json",
            "projects.json",
            "roles.json",
            "workflows.json",
            "conversations.json",
            "environments.json",
            "providers.json",
            "vault.json",
            "mcp.json",
            "skills.json"
        ]
    }))
    .map_err(erro_interno)?;

    let archive = build_zip_archive(&[
        ("manifest.json", manifest_json),
        ("agents.json", agents_json),
        ("projects.json", projects_json),
        ("roles.json", roles_json),
        ("workflows.json", workflows_json),
        ("conversations.json", conversations_json),
        ("environments.json", environments_json),
        ("providers.json", providers_json),
        ("vault.json", vault_json),
        ("mcp.json", mcp_json),
        ("skills.json", skills_json),
    ]);

    fs::write(&dest_path, archive).map_err(erro_interno)?;
    Ok(Some(dest_path.to_string_lossy().to_string()))
}

fn parse_zip_archive(bytes: &[u8]) -> Result<std::collections::BTreeMap<String, Vec<u8>>, ErroApp> {
    let mut entries = std::collections::BTreeMap::new();
    let mut offset = 0usize;
    while offset + 30 <= bytes.len() {
        let sig = u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ]);
        if sig != 0x0403_4b50 {
            break;
        }
        let compression = u16::from_le_bytes([bytes[offset + 8], bytes[offset + 9]]);
        if compression != 0 {
            return Err(ErroApp::new(
                "backup.unsupported_compression",
                "Apenas arquivos ZIP sem compressão gerados pelo Agork são suportados.",
            ));
        }
        let comp_size = u32::from_le_bytes([
            bytes[offset + 18],
            bytes[offset + 19],
            bytes[offset + 20],
            bytes[offset + 21],
        ]) as usize;
        let name_len = u16::from_le_bytes([bytes[offset + 26], bytes[offset + 27]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[offset + 28], bytes[offset + 29]]) as usize;
        let name_start = offset + 30;
        let data_start = name_start + name_len + extra_len;
        let data_end = data_start + comp_size;
        if data_end > bytes.len() {
            return Err(ErroApp::new(
                "backup.corrupted",
                "Arquivo de backup ZIP truncado ou corrompido.",
            ));
        }
        let name = String::from_utf8_lossy(&bytes[name_start..name_start + name_len]).to_string();
        entries.insert(name, bytes[data_start..data_end].to_vec());
        offset = data_end;
    }
    Ok(entries)
}

#[tauri::command]
pub async fn restore_agork_settings(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<String>, ErroApp> {
    state.ensure_writable_store()?;
    let source: Option<PathBuf> = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter("ZIP Archive", &["zip"])
            .blocking_pick_file()
            .and_then(|fp| fp.into_path().ok())
    })
    .await
    .map_err(erro_interno)?;

    let Some(source_path) = source else {
        return Ok(None);
    };
    let bytes = fs::read(&source_path).map_err(erro_interno)?;
    let entries = parse_zip_archive(&bytes)?;

    let store = bloquear(&state.store)?;
    let mut restored_parts: Vec<&'static str> = Vec::new();

    if let Some(raw) = entries.get("agents.json") {
        let agents: Vec<agork_core::Agent> = serde_json::from_slice(raw).map_err(erro_interno)?;
        for agent in agents {
            store.save_agent(&agent).map_err(erro_interno)?;
        }
        restored_parts.push("agentes");
    }
    if let Some(raw) = entries.get("workflows.json") {
        let workflows: Vec<agork_core::Workflow> =
            serde_json::from_slice(raw).map_err(erro_interno)?;
        for wf in workflows {
            store.save_workflow(&wf).map_err(erro_interno)?;
        }
        restored_parts.push("workflows");
    }
    if let Some(raw) = entries.get("roles.json") {
        let roles: Vec<agork_core::Role> = serde_json::from_slice(raw).map_err(erro_interno)?;
        store.set_roles(&roles).map_err(erro_interno)?;
        restored_parts.push("papéis");
    }
    if let Some(raw) = entries.get("projects.json") {
        let text = String::from_utf8(raw.clone()).map_err(erro_interno)?;
        store
            .set_setting(CHAVE_RECENTES, &text)
            .map_err(erro_interno)?;
        restored_parts.push("projetos");
    }
    if let Some(raw) = entries.get("mcp.json") {
        let text = String::from_utf8(raw.clone()).map_err(erro_interno)?;
        store
            .set_setting(CHAVE_MCP_SERVERS, &text)
            .map_err(erro_interno)?;
        restored_parts.push("MCPs");
    }
    if let Some(raw) = entries.get("environments.json") {
        let env_map: std::collections::BTreeMap<String, agork_core::ProjectEnvironments> =
            serde_json::from_slice(raw).map_err(erro_interno)?;
        for (root, envs) in env_map {
            store
                .set_project_environments(&root, &envs)
                .map_err(erro_interno)?;
        }
        restored_parts.push("ambientes");
    }
    if let Some(raw) = entries.get("conversations.json") {
        let convs: Vec<agork_store::ConversationRecord> =
            serde_json::from_slice(raw).map_err(erro_interno)?;
        for conv in convs {
            store.upsert_conversation(&conv).map_err(erro_interno)?;
        }
        restored_parts.push("conversas");
    }

    Ok(Some(format!(
        "Backup restaurado com sucesso ({}).",
        restored_parts.join(", ")
    )))
}

#[tauri::command]
pub fn clear_agork_module(
    state: State<'_, AppState>,
    module: String,
    vault_password: Option<String>,
) -> Result<(), ErroApp> {
    match module.as_str() {
        "agents" => {
            let store = bloquear(&state.store)?;
            for agent in store.list_agents().map_err(erro_interno)? {
                store.delete_agent(&agent.id).map_err(erro_interno)?;
            }
            Ok(())
        }
        "projects" => {
            *bloquear(&state.project)? = None;
            let store = bloquear(&state.store)?;
            store
                .set_setting(CHAVE_RECENTES, "[]")
                .map_err(erro_interno)?;
            store
                .set_setting(crate::project_setup::CHAVE_CONTEXTOS, "{}")
                .map_err(erro_interno)?;
            if let Some(base) = pasta_do_agork() {
                let chats_dir = base.join("project-chats");
                if chats_dir.exists() {
                    let _ = fs::remove_dir_all(&chats_dir);
                }
            }
            Ok(())
        }
        "roles" => {
            let store = bloquear(&state.store)?;
            store.set_roles(&[]).map_err(erro_interno)?;
            store.set_workflow_order(&[]).map_err(erro_interno)?;
            Ok(())
        }
        "providers" => {
            let _ = delete_api_key("openrouter");
            for provider in OPENAI_COMPAT_PROVIDERS {
                let _ = delete_api_key(&format!("openai-compatible:{provider}"));
            }
            Ok(())
        }
        "vault" => {
            verificar_senha_vault_se_inicializado(&state, vault_password)?;
            let mut vault = bloquear(&state.vault)?;
            vault.lock();
            if let Some(base) = pasta_do_agork() {
                for fname in ["vault.enc", "vault.json"] {
                    let p = base.join(fname);
                    if p.exists() {
                        fs::remove_file(&p).map_err(erro_interno)?;
                    }
                }
                *vault = LocalVault::open(base.join("vault.enc"));
            }
            Ok(())
        }
        "mcp" => {
            let store = bloquear(&state.store)?;
            let mcp_servers = match store.setting(CHAVE_MCP_SERVERS).map_err(erro_interno)? {
                Some(json) => {
                    serde_json::from_str::<Vec<McpServerConfig>>(&json).unwrap_or_default()
                }
                None => Vec::new(),
            };
            for server in mcp_servers {
                for name in server.env.keys() {
                    let _ = delete_api_key(&format!("mcp:{}:env:{name}", server.id));
                }
                for name in server.headers.keys() {
                    let _ = delete_api_key(&format!("mcp:{}:header:{name}", server.id));
                }
            }
            store
                .set_setting(CHAVE_MCP_SERVERS, "[]")
                .map_err(erro_interno)?;
            Ok(())
        }
        "skills" => {
            if let Some(base) = pasta_do_agork() {
                let skills_dir = base.join("skills");
                if skills_dir.exists() {
                    fs::remove_dir_all(&skills_dir).map_err(erro_interno)?;
                }
            }
            Ok(())
        }
        other => Err(ErroApp::new(
            "clear_data.unknown_module",
            format!("Módulo desconhecido: {other}"),
        )),
    }
}
