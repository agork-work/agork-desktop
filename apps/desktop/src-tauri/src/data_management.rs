use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use std::fs;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

use agork_core::McpServerConfig;
use agork_store::{delete_api_key, get_api_key, LocalVault, SecretError, VaultStatus};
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

impl From<agork_store::StoreError> for ErroApp {
    fn from(erro: agork_store::StoreError) -> Self {
        erro_interno(erro)
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct HistoricoBackup {
    messages: Vec<agork_store::MessageRecord>,
    diffs: Vec<agork_store::MessageDiffContent>,
}

fn exportar_historicos(store: &agork_store::Store) -> Result<HistoricoBackup, ErroApp> {
    let mut messages = Vec::new();
    let mut diffs = Vec::new();
    for conversa in store.list_conversations(None)? {
        let mut cursor = None;
        loop {
            let pagina = store.list_messages_page(&conversa.id, cursor, 500)?;
            if pagina.is_empty() {
                break;
            }
            cursor = pagina.first().map(|mensagem| mensagem.seq);
            for mensagem in pagina {
                for meta in store.list_message_diffs_meta(&mensagem.id)? {
                    if let Some(diff) =
                        store.get_message_diff_content(&mensagem.id, &meta.file_path)?
                    {
                        diffs.push(diff);
                    }
                }
                messages.push(mensagem);
            }
        }
    }
    Ok(HistoricoBackup { messages, diffs })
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

#[derive(serde::Serialize, serde::Deserialize)]
struct SkillBackup {
    name: String,
    #[serde(rename = "skillMd")]
    skill_md: Option<String>,
    #[serde(default)]
    files: std::collections::BTreeMap<String, String>,
}

fn arquivos_skill(
    root: &Path,
    pasta: &Path,
    arquivos: &mut std::collections::BTreeMap<String, String>,
) -> Result<(), ErroApp> {
    for entrada in fs::read_dir(pasta).map_err(erro_interno)? {
        let entrada = entrada.map_err(erro_interno)?;
        let tipo = entrada.file_type().map_err(erro_interno)?;
        let caminho = entrada.path();
        if tipo.is_symlink() {
            continue;
        }
        if tipo.is_dir() {
            arquivos_skill(root, &caminho, arquivos)?;
        } else if tipo.is_file() && caminho != root.join("SKILL.md") {
            let relativo = caminho
                .strip_prefix(root)
                .map_err(erro_interno)?
                .to_string_lossy()
                .replace('\\', "/");
            if !caminho_skill_seguro(&relativo) {
                return Err(ErroApp::new(
                    "backup.invalid_skill",
                    "Uma skill contém um nome de arquivo que não pode ser restaurado com segurança.",
                ));
            }
            arquivos.insert(
                relativo,
                BASE64.encode(fs::read(caminho).map_err(erro_interno)?),
            );
        }
    }
    Ok(())
}

fn listar_skills_instaladas() -> Result<Vec<SkillBackup>, ErroApp> {
    let Some(base) = pasta_do_agork() else {
        return Ok(Vec::new());
    };
    let raiz = base.join("skills");
    if !raiz.exists() {
        return Ok(Vec::new());
    }
    let mut result = Vec::new();
    for entrada in fs::read_dir(&raiz).map_err(erro_interno)? {
        let entrada = entrada.map_err(erro_interno)?;
        if !entrada.file_type().map_err(erro_interno)?.is_dir() {
            continue;
        }
        let pasta = entrada.path();
        let md_path = pasta.join("SKILL.md");
        let Ok(md_type) = fs::symlink_metadata(&md_path).map(|m| m.file_type()) else {
            continue;
        };
        if !md_type.is_file() || md_type.is_symlink() {
            continue;
        }
        if !nome_skill_seguro(&entrada.file_name().to_string_lossy()) {
            return Err(ErroApp::new(
                "backup.invalid_skill",
                "Uma skill contém um nome de pasta que não pode ser restaurado com segurança.",
            ));
        }
        let skill_md = fs::read_to_string(md_path).map_err(erro_interno)?;
        let mut files = std::collections::BTreeMap::new();
        arquivos_skill(&pasta, &pasta, &mut files)?;
        result.push(SkillBackup {
            name: entrada.file_name().to_string_lossy().into_owned(),
            skill_md: Some(skill_md),
            files,
        });
    }
    Ok(result)
}

#[tauri::command]
pub async fn backup_agork_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    password: Option<String>,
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
        history_json,
        environments_json,
        quality_json,
        work_profiles_json,
        project_preferences_json,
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
        let mut quality_map = std::collections::BTreeMap::new();
        for (key, _) in store.settings_with_prefix("project.environments::")? {
            if let Some(root) = key.strip_prefix("project.environments::") {
                env_map.insert(root.to_string(), store.project_environments(root)?);
            }
        }
        for (key, raw) in store.settings_with_prefix("quality.preferences:")? {
            if let Some(root) = key.strip_prefix("quality.preferences:") {
                let mut prefs: crate::quality_gate::QualityPreferences =
                    serde_json::from_str(&raw).map_err(erro_interno)?;
                // Aprovações de comandos pertencem a este computador.
                prefs.approved_signature = None;
                prefs.approved_signatures.clear();
                quality_map.insert(root.to_string(), prefs);
            }
        }

        (
            serde_json::to_vec_pretty(&agents).map_err(erro_interno)?,
            projects_raw.into_bytes(),
            serde_json::to_vec_pretty(&roles).map_err(erro_interno)?,
            mcp_raw.into_bytes(),
            serde_json::to_vec_pretty(&workflows).map_err(erro_interno)?,
            serde_json::to_vec_pretty(&conversations).map_err(erro_interno)?,
            serde_json::to_vec_pretty(&exportar_historicos(&store)?).map_err(erro_interno)?,
            serde_json::to_vec_pretty(&env_map).map_err(erro_interno)?,
            serde_json::to_vec_pretty(&quality_map).map_err(erro_interno)?,
            store
                .setting(crate::commands::WORK_PROFILES_KEY)?
                .map(String::into_bytes),
            serde_json::to_vec_pretty(
                &[
                    store.settings_with_prefix("project.work_profile:")?,
                    store.settings_with_prefix("project.agent_selection:")?,
                ]
                .into_iter()
                .flatten()
                .collect::<std::collections::BTreeMap<_, _>>(),
            )
            .map_err(erro_interno)?,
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
        serde_json::to_vec_pretty(&listar_skills_instaladas()?).map_err(erro_interno)?;
    let provider_secrets = if let Some(password) = password.filter(|p| !p.is_empty()) {
        let password = Zeroizing::new(password);
        let mut keys = std::collections::BTreeMap::new();
        for name in OPENAI_COMPAT_PROVIDERS
            .iter()
            .map(|p| format!("openai-compatible:{p}"))
            .chain(std::iter::once("openrouter".into()))
        {
            match get_api_key(&name) {
                Ok(value) => {
                    keys.insert(name, value);
                }
                Err(SecretError::NotFound) => {}
                Err(error) => return Err(erro_interno(error)),
            }
        }
        let plaintext = Zeroizing::new(serde_json::to_vec(&keys).map_err(erro_interno)?);
        for value in keys.values_mut() {
            use zeroize::Zeroize;
            value.zeroize();
        }
        Some(agork_store::selar_backup(&plaintext, &password).map_err(erro_interno)?)
    } else {
        None
    };

    let manifest_json = serde_json::to_vec_pretty(&json!({
        "app": "agork-desktop",
        "exportedAtUnix": timestamp,
        "modules": [
            "agents.json",
            "projects.json",
            "roles.json",
            "workflows.json",
            "conversations.json",
            "history.json",
            "environments.json",
            "quality.json",
            "providers.json",
            "vault.json",
            "mcp.json",
            "skills.json"
        ]
    }))
    .map_err(erro_interno)?;

    let mut entries = vec![
        ("manifest.json", manifest_json),
        ("agents.json", agents_json),
        ("projects.json", projects_json),
        ("roles.json", roles_json),
        ("workflows.json", workflows_json),
        ("conversations.json", conversations_json),
        ("history.json", history_json),
        ("environments.json", environments_json),
        ("quality.json", quality_json),
        ("providers.json", providers_json),
        ("vault.json", vault_json),
        ("mcp.json", mcp_json),
        ("skills.json", skills_json),
    ];
    if let Some(sealed) = provider_secrets {
        entries.push(("providers.enc", sealed));
    }
    if let Some(profiles) = work_profiles_json {
        entries.push(("work-profiles.json", profiles));
    }
    entries.push(("project-preferences.json", project_preferences_json));
    let project_vaults = {
        let _vaults = bloquear(&state.project_vaults)?;
        let legacy = bloquear(&state.vault)?;
        let dir = legacy
            .path()
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("project-vaults");
        read_project_vault_backups(&dir)?
    };
    for (name, bytes) in &project_vaults {
        entries.push((name.as_str(), bytes.clone()));
    }
    let archive = build_zip_archive(&entries);

    use std::io::Write;
    let parent = dest_path
        .parent()
        .ok_or_else(|| ErroApp::new("backup.invalid_path", "Destino de backup inválido."))?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(erro_interno)?;
    temp.write_all(&archive)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(erro_interno)?;
    temp.persist(&dest_path).map_err(erro_interno)?;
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
        let crc_esperado = u32::from_le_bytes([
            bytes[offset + 14],
            bytes[offset + 15],
            bytes[offset + 16],
            bytes[offset + 17],
        ]);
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
        if crc32_ieee(&bytes[data_start..data_end]) != crc_esperado || entries.contains_key(&name) {
            return Err(ErroApp::new(
                "backup.corrupted",
                "Arquivo de backup corrompido ou com entradas duplicadas.",
            ));
        }
        entries.insert(name, bytes[data_start..data_end].to_vec());
        offset = data_end;
    }
    if entries.is_empty()
        || offset + 4 > bytes.len()
        || bytes[offset..offset + 4] != [0x50, 0x4b, 0x01, 0x02]
        || bytes.len() < 22
        || bytes[bytes.len() - 22..bytes.len() - 18] != [0x50, 0x4b, 0x05, 0x06]
    {
        return Err(ErroApp::new(
            "backup.corrupted",
            "Arquivo de backup ZIP incompleto.",
        ));
    }
    Ok(entries)
}

#[tauri::command]
pub async fn restore_agork_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    password: Option<String>,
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

    let runs = bloquear(&state.runs)?;
    if !runs.is_empty() {
        return Err(ErroApp::new(
            "backup.runs_active",
            "Pare as execuções antes de restaurar o backup.",
        ));
    }
    let store = bloquear(&state.store)?;
    let raiz_skills = pasta_do_agork().map(|p| p.join("skills"));
    let _vaults = bloquear(&state.project_vaults)?;
    let vault_dir = {
        let legacy = bloquear(&state.vault)?;
        legacy
            .path()
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("project-vaults")
    };
    let senha = password.map(Zeroizing::new);
    let resultado = restaurar_com_arquivos(
        &store,
        &entries,
        raiz_skills.as_deref(),
        senha.as_deref().map(String::as_str),
        Some(&vault_dir),
    )
    .map(Some);
    drop(runs);
    resultado
}

fn nome_skill_seguro(nome: &str) -> bool {
    !nome.is_empty()
        && !nome.starts_with('.')
        && !nome.ends_with(['.', ' '])
        && nome.len() <= 128
        && nome
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ' '))
}

fn caminho_skill_seguro(nome: &str) -> bool {
    !nome.is_empty() && nome.split('/').all(nome_skill_seguro) && nome != "SKILL.md"
}

fn nome_cofre_projeto_seguro(nome: &str) -> bool {
    nome.strip_suffix(".enc")
        .is_some_and(|hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn read_project_vault_backups(dir: &Path) -> Result<Vec<(String, Vec<u8>)>, ErroApp> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir).map_err(erro_interno)? {
        let entry = entry.map_err(erro_interno)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if nome_cofre_projeto_seguro(&name) && entry.file_type().map_err(erro_interno)?.is_file() {
            entries.push((
                format!("project-vaults/{name}"),
                fs::read(entry.path()).map_err(erro_interno)?,
            ));
        }
    }
    Ok(entries)
}

fn restaurar_com_arquivos(
    store: &agork_store::Store,
    entries: &std::collections::BTreeMap<String, Vec<u8>>,
    raiz_skills: Option<&Path>,
    senha: Option<&str>,
    raiz_cofres: Option<&Path>,
) -> Result<String, ErroApp> {
    let skills: Vec<SkillBackup> = entries
        .get("skills.json")
        .map(|raw| serde_json::from_slice(raw).map_err(erro_interno))
        .transpose()?
        .unwrap_or_default();
    let mut plano = Vec::new();
    for skill in skills {
        if !nome_skill_seguro(&skill.name) {
            return Err(ErroApp::new(
                "backup.invalid_skill",
                "Nome de skill inválido no backup.",
            ));
        }
        let md = skill
            .skill_md
            .ok_or_else(|| ErroApp::new("backup.invalid_skill", "Skill sem SKILL.md."))?;
        agork_core::skills::parse_skill_md(&md).map_err(ErroApp::from)?;
        let mut files = vec![("SKILL.md".to_string(), md.into_bytes())];
        for (nome, data) in skill.files {
            if !caminho_skill_seguro(&nome) {
                return Err(ErroApp::new(
                    "backup.invalid_skill",
                    "Caminho de skill inválido no backup.",
                ));
            }
            files.push((nome, BASE64.decode(data).map_err(erro_interno)?));
        }
        plano.push((skill.name, files));
    }
    let mut chaves = std::collections::BTreeMap::<String, String>::new();
    if let Some(raw) = entries.get("providers.enc") {
        let senha = senha.filter(|p| !p.is_empty()).ok_or_else(|| {
            ErroApp::new(
                "backup.password_required",
                "Informe a senha do backup para restaurar as credenciais.",
            )
        })?;
        let plaintext = agork_store::abrir_backup(raw, senha).map_err(erro_interno)?;
        chaves = serde_json::from_slice(&plaintext).map_err(erro_interno)?;
        if chaves.keys().any(|k| {
            k != "openrouter"
                && !OPENAI_COMPAT_PROVIDERS
                    .iter()
                    .any(|p| *k == format!("openai-compatible:{p}"))
        }) {
            return Err(ErroApp::new(
                "backup.invalid_provider",
                "Provedor inválido no backup.",
            ));
        }
    }
    let mut arquivos_criados: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    let mut pastas_criadas: Vec<PathBuf> = Vec::new();
    let mut inseridas = Vec::new();
    let mut ignoradas = 0usize;
    let resultado = restaurar_entradas_com(store, entries, || {
        for (entry, bytes) in entries {
            let Some(name) = entry.strip_prefix("project-vaults/") else {
                continue;
            };
            if !nome_cofre_projeto_seguro(name) {
                return Err(ErroApp::new(
                    "backup.invalid_vault",
                    "Nome de cofre inválido.",
                ));
            }
            let dir = raiz_cofres
                .ok_or_else(|| ErroApp::new("home.missing", "Pasta de cofres indisponível."))?;
            fs::create_dir_all(dir).map_err(erro_interno)?;
            if fs::symlink_metadata(dir)
                .map_err(erro_interno)?
                .file_type()
                .is_symlink()
            {
                return Err(ErroApp::new(
                    "backup.invalid_vault",
                    "Pasta de cofres inválida.",
                ));
            }
            let path = dir.join(name);
            use std::io::Write;
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut file) => {
                    arquivos_criados.push((path, bytes.clone()));
                    file.write_all(bytes).map_err(erro_interno)?;
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    if fs::read(&path).map_err(erro_interno)? != *bytes {
                        return Err(ErroApp::new("backup.vault_collision", "Um cofre de projeto já existe com conteúdo diferente. Restauração cancelada."));
                    }
                }
                Err(error) => return Err(erro_interno(error)),
            }
        }
        if !plano.is_empty() {
            let raiz = raiz_skills
                .ok_or_else(|| ErroApp::new("home.missing", "Pasta de skills indisponível."))?;
            fs::create_dir_all(raiz).map_err(erro_interno)?;
            if fs::symlink_metadata(raiz)
                .map_err(erro_interno)?
                .file_type()
                .is_symlink()
            {
                return Err(ErroApp::new(
                    "backup.invalid_skill",
                    "A pasta de skills não pode ser um link simbólico.",
                ));
            }
            for (nome, files) in &plano {
                let pasta = raiz.join(nome);
                match fs::create_dir(&pasta) {
                    Ok(()) => pastas_criadas.push(pasta.clone()),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                        ignoradas += 1;
                        continue;
                    }
                    Err(e) => return Err(erro_interno(e)),
                }
                for (relativo, bytes) in files {
                    let destino = pasta.join(relativo);
                    if let Some(parent) = destino.parent() {
                        let mut atual = pasta.clone();
                        if let Ok(rell) = parent.strip_prefix(&pasta) {
                            for parte in rell.components() {
                                atual.push(parte);
                                if !atual.exists() {
                                    fs::create_dir(&atual).map_err(erro_interno)?;
                                    pastas_criadas.push(atual.clone());
                                }
                            }
                        }
                    }
                    use std::io::Write;
                    let mut file = fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&destino)
                        .map_err(erro_interno)?;
                    arquivos_criados.push((destino, bytes.clone()));
                    file.write_all(bytes).map_err(erro_interno)?;
                }
            }
        }
        if !chaves.is_empty() {
            inseridas = agork_store::importar_chaves_ausentes(&chaves).map_err(erro_interno)?;
        }
        Ok(())
    });
    if resultado.is_err() {
        if !inseridas.is_empty() {
            if let Err(error) = agork_store::desfazer_chaves_importadas(&chaves, &inseridas) {
                for value in chaves.values_mut() {
                    use zeroize::Zeroize;
                    value.zeroize();
                }
                return Err(ErroApp::new("backup.rollback_failed", format!("A restauração falhou e não foi possível desfazer as novas credenciais: {error}")));
            }
        }
        for (path, bytes) in arquivos_criados.iter().rev() {
            if fs::read(path).is_ok_and(|atual| bytes.starts_with(&atual)) {
                let _ = fs::remove_file(path);
            }
        }
        for path in pastas_criadas.iter().rev() {
            let _ = fs::remove_dir(path);
        }
    }
    for value in chaves.values_mut() {
        use zeroize::Zeroize;
        value.zeroize();
    }
    resultado.map(|mut mensagem| {
        if ignoradas > 0 {
            mensagem.push_str(&format!(" {ignoradas} skills existentes preservadas."));
        }
        if !chaves.is_empty() {
            mensagem.push_str(&format!(
                " {} credenciais adicionadas; existentes preservadas.",
                inseridas.len()
            ));
        }
        mensagem
    })
}

#[cfg(test)]
fn restaurar_entradas(
    store: &agork_store::Store,
    entries: &std::collections::BTreeMap<String, Vec<u8>>,
) -> Result<String, ErroApp> {
    restaurar_entradas_com(store, entries, || Ok(()))
}

fn restaurar_entradas_com(
    store: &agork_store::Store,
    entries: &std::collections::BTreeMap<String, Vec<u8>>,
    depois: impl FnOnce() -> Result<(), ErroApp>,
) -> Result<String, ErroApp> {
    if !entries.contains_key("manifest.json") {
        return Err(ErroApp::new(
            "backup.invalid",
            "Arquivo sem manifesto do Agork.",
        ));
    }
    let manifesto: serde_json::Value =
        serde_json::from_slice(&entries["manifest.json"]).map_err(erro_interno)?;
    if manifesto.get("app").and_then(serde_json::Value::as_str) != Some("agork-desktop") {
        return Err(ErroApp::new(
            "backup.invalid",
            "O arquivo não é um backup do Agork.",
        ));
    }
    let historico: Option<HistoricoBackup> = entries
        .get("history.json")
        .map(|raw| serde_json::from_slice(raw).map_err(erro_interno))
        .transpose()?;
    if let Some(history) = &historico {
        let conversas: Vec<agork_store::ConversationRecord> = entries
            .get("conversations.json")
            .ok_or_else(|| ErroApp::new("backup.invalid", "Histórico sem conversas."))
            .and_then(|raw| serde_json::from_slice(raw).map_err(erro_interno))?;
        let ids: std::collections::HashSet<_> = conversas.iter().map(|c| c.id.as_str()).collect();
        let mensagens: std::collections::HashSet<_> =
            history.messages.iter().map(|m| m.id.as_str()).collect();
        if mensagens.len() != history.messages.len()
            || history
                .messages
                .iter()
                .any(|m| !ids.contains(m.conversation_id.as_str()))
            || history
                .diffs
                .iter()
                .any(|d| !mensagens.contains(d.message_id.as_str()))
        {
            return Err(ErroApp::new(
                "backup.invalid",
                "Histórico com referências inválidas.",
            ));
        }
    }
    store.transacao(|store| {
        let mut restored_parts: Vec<&'static str> = Vec::new();

        if let Some(raw) = entries.get("agents.json") {
            let agents: Vec<agork_core::Agent> =
                serde_json::from_slice(raw).map_err(erro_interno)?;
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
        if let Some(raw) = entries.get("work-profiles.json") {
            let profiles: Vec<crate::commands::WorkProfileConfig> =
                serde_json::from_slice(raw).map_err(erro_interno)?;
            crate::commands::validate_work_profiles(&profiles)?;
            let value = serde_json::to_string(&profiles).map_err(erro_interno)?;
            store
                .set_setting(crate::commands::WORK_PROFILES_KEY, &value)
                .map_err(erro_interno)?;
            restored_parts.push("perfis de trabalho");
        }
        if let Some(raw) = entries.get("project-preferences.json") {
            let prefs: std::collections::BTreeMap<String, String> =
                serde_json::from_slice(raw).map_err(erro_interno)?;
            for (key, value) in prefs {
                if key.starts_with("project.work_profile:") {
                    if !matches!(value.as_str(), "general" | "devops" | "developer") {
                        return Err(ErroApp::new(
                            "backup.invalid",
                            "Perfil de projeto inválido.",
                        ));
                    }
                } else if key.starts_with("project.agent_selection:") {
                    let _: Vec<String> = serde_json::from_str(&value).map_err(erro_interno)?;
                } else {
                    return Err(ErroApp::new(
                        "backup.invalid",
                        "Preferência de projeto inválida.",
                    ));
                }
                store.set_setting(&key, &value).map_err(erro_interno)?;
            }
            restored_parts.push("preferências de projeto");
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
        if let Some(raw) = entries.get("quality.json") {
            let map: std::collections::BTreeMap<String, crate::quality_gate::QualityPreferences> =
                serde_json::from_slice(raw).map_err(erro_interno)?;
            for (root, mut prefs) in map {
                prefs.approved_signature = None;
                prefs.approved_signatures.clear();
                let value = serde_json::to_string(&prefs).map_err(erro_interno)?;
                store
                    .set_setting(&format!("quality.preferences:{root}"), &value)
                    .map_err(erro_interno)?;
            }
            restored_parts.push("Quality Gate");
        }
        if let Some(raw) = entries.get("conversations.json") {
            let convs: Vec<agork_store::ConversationRecord> =
                serde_json::from_slice(raw).map_err(erro_interno)?;
            for conv in convs {
                store.upsert_conversation(&conv).map_err(erro_interno)?;
            }
            restored_parts.push("conversas");
        }

        if let Some(history) = historico {
            let conversas: Vec<agork_store::ConversationRecord> =
                serde_json::from_slice(&entries["conversations.json"]).map_err(erro_interno)?;
            for conversa in conversas {
                store.marcar_historico_restaurado(&conversa.id)?;
            }
            let mut mensagens = history.messages;
            mensagens.sort_by(|a, b| {
                (&a.conversation_id, a.seq, &a.id).cmp(&(&b.conversation_id, b.seq, &b.id))
            });
            for mensagem in mensagens {
                store.mesclar_mensagem_restaurada(&mensagem)?;
            }
            for diff in history.diffs {
                store.save_message_diff(
                    &diff.message_id,
                    &diff.file_path,
                    diff.before.as_deref(),
                    diff.after.as_deref(),
                )?;
            }
            restored_parts.push("mensagens e alterações");
        }
        depois()?;
        Ok(format!(
            "Backup restaurado com sucesso ({}).",
            restored_parts.join(", ")
        ))
    })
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
            let _ = delete_api_key("jira-oauth");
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

#[cfg(test)]
mod backup_tests {
    use super::*;
    use agork_store::{ConversationRecord, MessageRecord, Store};

    fn json_bytes(value: &impl serde::Serialize) -> Vec<u8> {
        serde_json::to_vec(value).unwrap()
    }

    fn manifesto() -> Vec<u8> {
        json_bytes(&json!({"app": "agork-desktop"}))
    }

    #[test]
    fn work_profiles_and_project_preferences_restore_atomically() {
        let store = Store::open_in_memory().unwrap();
        let profiles = ["general", "devops", "developer"].map(|id| {
            json!({
                "id": id, "label": id, "description": "scope",
                "skills": ["review"], "plugins": [], "connectors": []
            })
        });
        let mut entries = std::collections::BTreeMap::from([
            ("manifest.json".into(), manifesto()),
            ("work-profiles.json".into(), json_bytes(&profiles)),
            (
                "project-preferences.json".into(),
                json_bytes(&json!({
                    "project.work_profile:/test": "devops",
                    "project.agent_selection:/test": "[\"agent\"]"
                })),
            ),
        ]);
        restaurar_entradas(&store, &entries).unwrap();
        assert!(store
            .setting(crate::commands::WORK_PROFILES_KEY)
            .unwrap()
            .is_some());
        assert_eq!(
            store
                .setting("project.work_profile:/test")
                .unwrap()
                .as_deref(),
            Some("devops")
        );
        entries.insert("work-profiles.json".into(), b"[]".to_vec());
        assert!(restaurar_entradas(&store, &entries).is_err());
        assert_eq!(
            store
                .setting("project.work_profile:/test")
                .unwrap()
                .as_deref(),
            Some("devops")
        );
    }

    #[test]
    fn project_vault_restore_preserves_existing_files_and_rolls_back_collisions() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("vaults");
        fs::create_dir(&dir).unwrap();
        let first = format!("{}.enc", "a".repeat(64));
        let second = format!("{}.enc", "b".repeat(64));
        fs::write(dir.join(&second), b"existing").unwrap();
        let store = Store::open_in_memory().unwrap();
        let mut entries = std::collections::BTreeMap::from([
            ("manifest.json".into(), manifesto()),
            (format!("project-vaults/{first}"), b"new".to_vec()),
            (format!("project-vaults/{second}"), b"different".to_vec()),
        ]);
        assert!(restaurar_com_arquivos(&store, &entries, None, None, Some(&dir)).is_err());
        assert!(!dir.join(&first).exists());
        assert_eq!(fs::read(dir.join(&second)).unwrap(), b"existing");
        entries.insert(format!("project-vaults/{second}"), b"existing".to_vec());
        restaurar_com_arquivos(&store, &entries, None, None, Some(&dir)).unwrap();
        assert_eq!(fs::read(dir.join(&first)).unwrap(), b"new");
        assert_eq!(read_project_vault_backups(&dir).unwrap().len(), 2);
        entries.insert("project-vaults/../unsafe.enc".into(), b"bad".to_vec());
        assert!(restaurar_com_arquivos(&store, &entries, None, None, Some(&dir)).is_err());
    }

    #[test]
    fn restaura_conversas_mensagens_diffs_workflows_e_ambientes() {
        let temp = tempfile::tempdir().unwrap();
        let origem = Store::open(temp.path().join("origem.db")).unwrap();
        let destino = Store::open(temp.path().join("destino.db")).unwrap();
        let conversa = ConversationRecord {
            id: "project:teste".into(),
            kind: "project".into(),
            title: "Teste".into(),
            project_root: Some("/projeto".into()),
            updated_at: 123,
        };
        origem.upsert_conversation(&conversa).unwrap();
        for seq in 1..=502 {
            origem
                .upsert_message(&MessageRecord {
                    id: format!("msg-{seq}"),
                    conversation_id: conversa.id.clone(),
                    seq,
                    role: "assistant".into(),
                    payload: format!("{{\"text\":\"{seq}\"}}"),
                    created_at: seq,
                })
                .unwrap();
        }
        origem
            .save_message_diff("msg-1", "a.rs", Some("antes"), Some("depois"))
            .unwrap();
        let workflow = agork_core::Workflow {
            id: "wf".into(),
            name: "Workflow".into(),
            nodes: vec![],
            edges: vec![],
        };
        origem.save_workflow(&workflow).unwrap();
        let env = agork_core::ProjectEnvironments::default();
        origem.set_project_environments("/projeto", &env).unwrap();
        let envs = std::collections::BTreeMap::from([("/projeto", env)]);
        let entries: std::collections::BTreeMap<String, Vec<u8>> =
            std::collections::BTreeMap::from([
                ("manifest.json".into(), manifesto()),
                (
                    "conversations.json".into(),
                    json_bytes(&origem.list_conversations(None).unwrap()),
                ),
                (
                    "history.json".into(),
                    json_bytes(&exportar_historicos(&origem).unwrap()),
                ),
                (
                    "workflows.json".into(),
                    json_bytes(&origem.list_workflows().unwrap()),
                ),
                ("environments.json".into(), json_bytes(&envs)),
            ]);
        let parts: Vec<_> = entries
            .iter()
            .map(|(name, bytes)| (name.as_str(), bytes.clone()))
            .collect();
        let zip = build_zip_archive(&parts);
        let parsed = parse_zip_archive(&zip).unwrap();
        restaurar_entradas(&destino, &parsed).unwrap();
        let history = exportar_historicos(&destino).unwrap();
        assert_eq!(history.messages.len(), 502);
        assert_eq!(history.diffs[0].before.as_deref(), Some("antes"));
        assert_eq!(history.diffs[0].after.as_deref(), Some("depois"));
        assert!(destino.history_migrated(&conversa.id).unwrap());
        assert!(destino.get_workflow("wf").unwrap().is_some());
        assert_eq!(
            json_bytes(&destino.project_environments("/projeto").unwrap()),
            json_bytes(&envs["/projeto"])
        );
    }

    #[test]
    fn backup_antigo_funciona_e_falha_reverte_gravacoes() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::open(temp.path().join("teste.db")).unwrap();
        store.set_setting(CHAVE_RECENTES, "[\"original\"]").unwrap();
        let mut entries = std::collections::BTreeMap::from([
            ("manifest.json".into(), manifesto()),
            ("projects.json".into(), b"[\"novo\"]".to_vec()),
            ("environments.json".into(), b"invalid".to_vec()),
        ]);
        assert!(restaurar_entradas(&store, &entries).is_err());
        assert_eq!(
            store.setting(CHAVE_RECENTES).unwrap().as_deref(),
            Some("[\"original\"]")
        );
        entries.remove("environments.json");
        restaurar_entradas(&store, &entries).unwrap();
        assert_eq!(
            store.setting(CHAVE_RECENTES).unwrap().as_deref(),
            Some("[\"novo\"]")
        );
    }

    #[test]
    fn mesclagem_preserva_ordem_e_colisao_reverte() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::open(temp.path().join("mescla.db")).unwrap();
        let conversa = ConversationRecord {
            id: "c".into(),
            kind: "project".into(),
            title: "C".into(),
            project_root: None,
            updated_at: 1,
        };
        store.upsert_conversation(&conversa).unwrap();
        let mensagem = |id: &str, conversa: &str, seq| MessageRecord {
            id: id.into(),
            conversation_id: conversa.into(),
            seq,
            role: "user".into(),
            payload: id.into(),
            created_at: 1,
        };
        store
            .upsert_message(&mensagem("existente", "c", 1))
            .unwrap();
        let mut entries = std::collections::BTreeMap::from([
            ("manifest.json".to_string(), manifesto()),
            (
                "conversations.json".into(),
                json_bytes(&vec![conversa.clone()]),
            ),
            (
                "history.json".into(),
                json_bytes(&HistoricoBackup {
                    messages: vec![mensagem("novo", "c", 1)],
                    diffs: vec![],
                }),
            ),
        ]);
        restaurar_entradas(&store, &entries).unwrap();
        let rows = store.list_messages_page("c", None, 10).unwrap();
        assert_eq!(
            rows.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            ["existente", "novo"]
        );
        let outra = ConversationRecord {
            id: "outra".into(),
            ..conversa
        };
        entries.insert("conversations.json".into(), json_bytes(&vec![outra]));
        entries.insert(
            "history.json".into(),
            json_bytes(&HistoricoBackup {
                messages: vec![mensagem("existente", "outra", 1)],
                diffs: vec![],
            }),
        );
        assert!(restaurar_entradas(&store, &entries).is_err());
        assert_eq!(store.list_conversations(None).unwrap().len(), 1);
        assert_eq!(store.list_messages_page("c", None, 10).unwrap().len(), 2);
    }

    #[test]
    fn restaura_skills_sem_sobrescrever_e_rejeita_caminhos_invalidos() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::open(temp.path().join("teste.db")).unwrap();
        let root = temp.path().join("skills");
        fs::create_dir_all(root.join("existente")).unwrap();
        fs::write(root.join("existente/SKILL.md"), "original").unwrap();
        let md = "---\nname: teste\ndescription: Teste\n---\nInstruções";
        let mut entries = std::collections::BTreeMap::from([
            ("manifest.json".to_string(), manifesto()),
            (
                "skills.json".into(),
                json_bytes(&serde_json::json!([
                    {"name": "existente", "path": "/ignorado", "skillMd": md},
                    {"name": "nova", "skillMd": md, "files": {"docs/guia.txt": BASE64.encode("guia")}}
                ])),
            ),
        ]);
        let mensagem = restaurar_com_arquivos(&store, &entries, Some(&root), None, None).unwrap();
        assert!(mensagem.contains("existentes preservadas"));
        assert_eq!(
            fs::read_to_string(root.join("existente/SKILL.md")).unwrap(),
            "original"
        );
        assert_eq!(
            fs::read_to_string(root.join("nova/docs/guia.txt")).unwrap(),
            "guia"
        );
        entries.insert(
            "skills.json".into(),
            json_bytes(&serde_json::json!([
                {"name": "invalida", "skillMd": md, "files": {"../fora": BASE64.encode("x")}}
            ])),
        );
        assert!(restaurar_com_arquivos(&store, &entries, Some(&root), None, None).is_err());
        assert!(!temp.path().join("fora").exists());
    }

    #[test]
    fn senha_incorreta_nao_altera_banco_ou_skills() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::open(temp.path().join("teste.db")).unwrap();
        store.set_setting(CHAVE_RECENTES, "original").unwrap();
        let sealed = agork_store::selar_backup(b"{}", "correta").unwrap();
        let entries = std::collections::BTreeMap::from([
            ("manifest.json".to_string(), manifesto()),
            ("projects.json".into(), b"novo".to_vec()),
            ("providers.enc".into(), sealed),
        ]);
        assert!(
            restaurar_com_arquivos(&store, &entries, Some(temp.path()), Some("errada"), None)
                .is_err()
        );
        assert_eq!(
            store.setting(CHAVE_RECENTES).unwrap().as_deref(),
            Some("original")
        );
    }

    #[test]
    fn zip_corrompido_e_rejeitado() {
        let mut zip = build_zip_archive(&[("manifest.json", manifesto())]);
        zip[30 + "manifest.json".len()] ^= 1;
        assert!(parse_zip_archive(&zip).is_err());
        let valid = build_zip_archive(&[("manifest.json", manifesto())]);
        assert!(parse_zip_archive(&valid[..valid.len() - 22]).is_err());
    }
}
