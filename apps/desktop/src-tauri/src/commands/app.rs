//! Comandos do aplicativo: perfil, preferências, sistema operacional e seletores de arquivos.

use super::*;

/// Abre links web do chat no navegador padrão, limitando a entrada a HTTP/HTTPS.
#[tauri::command]
pub async fn open_external_url(url: String) -> Result<(), ErroApp> {
    let parsed = reqwest::Url::parse(&url).map_err(erro_interno)?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(ErroApp::new(
            "url.invalid",
            "somente links HTTP e HTTPS podem ser abertos",
        ));
    }
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(target_os = "macos")]
        let result = Command::new("open").arg(parsed.as_str()).status();
        #[cfg(target_os = "linux")]
        let result = Command::new("xdg-open").arg(parsed.as_str()).status();
        #[cfg(target_os = "windows")]
        let result = Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", parsed.as_str()])
            .status();
        let status = result.map_err(erro_interno)?;
        if !status.success() {
            return Err(ErroApp::interno("Não foi possível abrir o link."));
        }
        Ok(())
    })
    .await
    .map_err(erro_interno)?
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

#[tauri::command]
pub fn set_profile(state: State<'_, AppState>, profile: ProfileDto) -> Result<(), ErroApp> {
    let store = bloquear(&state.store)?;
    gravar_perfil(&store, profile)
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
