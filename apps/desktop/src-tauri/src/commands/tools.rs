//! Comandos de ferramentas (CLIs), provedores de modelos, RTK e servidores MCP.

use super::*;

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

#[tauri::command]
pub fn list_mcp_servers(state: State<'_, AppState>) -> Result<Vec<McpServerConfig>, ErroApp> {
    let store = bloquear(&state.store)?;
    ler_mcp_servers(&store)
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
