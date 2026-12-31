//! Comandos Tauri para o Vault Local criptografado e Ambientes Configuráveis por projeto,
//! além do wrapper `EnvironmentRunner` que injeta variáveis/contexto e redige segredos.

use std::collections::BTreeMap;

use agork_core::{
    harness::{
        format_verification_feedback, run_verification_commands_with_options, LoopGuard,
        DEFAULT_MAX_REPEATED_EVENTS, DEFAULT_VERIFY_TIMEOUT,
    },
    normalize_project_environments, AgentEvent, AgentRunner, McpServerConfig, PermissionMode,
    ProjectEnvironments, RunError, RunOutcome, RunRequest, Tool,
};
use agork_store::{VaultError, VaultStatus};
use tauri::State;

use crate::erro::ErroApp;
use crate::state::{bloquear, AppState};

fn erro_vault(err: VaultError) -> ErroApp {
    ErroApp::new("vault.error", err.to_string())
}

#[tauri::command]
pub fn vault_status(state: State<'_, AppState>) -> Result<VaultStatus, ErroApp> {
    let vault = bloquear(&state.vault)?;
    Ok(vault.status())
}

#[tauri::command]
pub fn vault_init(
    master_password: String,
    state: State<'_, AppState>,
) -> Result<VaultStatus, ErroApp> {
    let mut vault = bloquear(&state.vault)?;
    vault.init(&master_password).map_err(erro_vault)?;
    Ok(vault.status())
}

#[tauri::command]
pub fn vault_unlock(
    master_password: String,
    state: State<'_, AppState>,
) -> Result<VaultStatus, ErroApp> {
    let mut vault = bloquear(&state.vault)?;
    vault.unlock(&master_password).map_err(erro_vault)?;
    Ok(vault.status())
}

#[tauri::command]
pub fn vault_lock(state: State<'_, AppState>) -> Result<VaultStatus, ErroApp> {
    let mut vault = bloquear(&state.vault)?;
    vault.lock();
    Ok(vault.status())
}

#[tauri::command]
pub fn vault_list_keys(state: State<'_, AppState>) -> Result<Vec<String>, ErroApp> {
    let vault = bloquear(&state.vault)?;
    vault.list_keys().map_err(erro_vault)
}

#[tauri::command]
pub fn vault_set_secret(
    key: String,
    value: String,
    state: State<'_, AppState>,
) -> Result<Vec<String>, ErroApp> {
    let mut vault = bloquear(&state.vault)?;
    vault.set_secret(&key, &value).map_err(erro_vault)?;
    vault.list_keys().map_err(erro_vault)
}

#[tauri::command]
pub fn vault_delete_secret(
    key: String,
    state: State<'_, AppState>,
) -> Result<Vec<String>, ErroApp> {
    let mut vault = bloquear(&state.vault)?;
    vault.delete_secret(&key).map_err(erro_vault)?;
    vault.list_keys().map_err(erro_vault)
}

#[tauri::command]
pub fn get_project_environments(
    project_root: Option<String>,
    state: State<'_, AppState>,
) -> Result<ProjectEnvironments, ErroApp> {
    let root = match project_root {
        Some(r) if !r.trim().is_empty() => r,
        _ => {
            let projeto = bloquear(&state.project)?;
            match projeto.as_ref() {
                Some(p) => p.root.to_string_lossy().to_string(),
                None => return Ok(ProjectEnvironments::default()),
            }
        }
    };
    let store = bloquear(&state.store)?;
    store
        .project_environments(&root)
        .map_err(|e| ErroApp::new("environments.load_failed", e.to_string()))
}

#[tauri::command]
pub fn save_project_environments(
    project_root: Option<String>,
    config: ProjectEnvironments,
    state: State<'_, AppState>,
) -> Result<ProjectEnvironments, ErroApp> {
    let root = match project_root {
        Some(r) if !r.trim().is_empty() => r,
        _ => {
            let projeto = bloquear(&state.project)?;
            match projeto.as_ref() {
                Some(p) => p.root.to_string_lossy().to_string(),
                None => {
                    return Err(ErroApp::new(
                        "environments.no_project",
                        "nenhum projeto aberto para salvar ambientes",
                    ))
                }
            }
        }
    };
    let normalized = normalize_project_environments(config)
        .map_err(|e| ErroApp::new("environments.invalid", e.to_string()))?;
    let store = bloquear(&state.store)?;
    store
        .set_project_environments(&root, &normalized)
        .map_err(|e| ErroApp::new("environments.save_failed", e.to_string()))?;
    Ok(normalized)
}

#[tauri::command]
pub fn set_active_environment(
    project_root: Option<String>,
    active_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<ProjectEnvironments, ErroApp> {
    let mut current = get_project_environments(project_root.clone(), state.clone())?;
    current.active_id = active_id;
    let saved = save_project_environments(project_root, current, state)?;
    if let Some(kube_ctx) = saved
        .active()
        .and_then(|env| env.kube_context.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let _ = crate::aws_sso::kube_use_context(kube_ctx.to_string());
    }
    Ok(saved)
}

async fn test_http_mcp_server(server: &McpServerConfig) -> Result<String, ErroApp> {
    let url = server
        .url
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .ok_or_else(|| {
            ErroApp::new(
                "mcp.test_failed",
                format!("URL do servidor MCP HTTP '{}' não informada.", server.name),
            )
        })?;

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| {
            ErroApp::new(
                "mcp.test_failed",
                format!("Erro ao criar cliente HTTP: {e}"),
            )
        })?;

    let mut headers = reqwest::header::HeaderMap::new();
    for (k, v) in &server.headers {
        let name = reqwest::header::HeaderName::from_bytes(k.trim().as_bytes()).map_err(|e| {
            ErroApp::new(
                "mcp.test_failed",
                format!(
                    "Header inválido '{}' no servidor MCP '{}': {e}",
                    k, server.name
                ),
            )
        })?;
        let value = reqwest::header::HeaderValue::from_str(v).map_err(|e| {
            ErroApp::new(
                "mcp.test_failed",
                format!(
                    "Valor inválido para o header '{}' no servidor MCP '{}': {e}",
                    k, server.name
                ),
            )
        })?;
        headers.insert(name, value);
    }

    let init_payload = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": {
                "name": "agork",
                "version": env!("CARGO_PKG_VERSION"),
            }
        }
    });

    let response = client
        .post(url)
        .headers(headers.clone())
        .header(
            reqwest::header::ACCEPT,
            "application/json, text/event-stream",
        )
        .json(&init_payload)
        .send()
        .await
        .map_err(|e| {
            ErroApp::new(
                "mcp.test_failed",
                format!(
                    "Falha ao conectar ao servidor MCP HTTP '{}': {e}",
                    server.name
                ),
            )
        })?;

    let status = response.status();
    if status == reqwest::StatusCode::METHOD_NOT_ALLOWED {
        // Fallback para servidores MCP SSE legados que aceitam apenas GET.
        let get_response = client
            .get(url)
            .headers(headers)
            .header(reqwest::header::ACCEPT, "text/event-stream")
            .send()
            .await
            .map_err(|e| {
                ErroApp::new(
                    "mcp.test_failed",
                    format!(
                        "Falha ao conectar ao servidor MCP HTTP '{}': {e}",
                        server.name
                    ),
                )
            })?;
        let get_status = get_response.status();
        if get_status.is_success() {
            return Ok(format!(
                "Conectado com sucesso ao servidor MCP HTTP '{}' (HTTP {}).",
                server.name,
                get_status.as_u16()
            ));
        }
        return Err(ErroApp::new(
            "mcp.test_failed",
            format!(
                "Servidor MCP HTTP '{}' respondeu com erro HTTP {}.",
                server.name,
                get_status.as_u16()
            ),
        ));
    }

    if !status.is_success() {
        return Err(ErroApp::new(
            "mcp.test_failed",
            format!(
                "Servidor MCP HTTP '{}' respondeu com erro HTTP {}.",
                server.name,
                status.as_u16()
            ),
        ));
    }

    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    if content_type.contains("application/json") {
        if let Ok(body) = response.json::<serde_json::Value>().await {
            if let Some(err) = body.get("error") {
                let msg = err
                    .get("message")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("erro retornado pelo servidor MCP");
                return Err(ErroApp::new(
                    "mcp.test_failed",
                    format!("Servidor MCP HTTP '{}' retornou erro: {msg}", server.name),
                ));
            }
            if let Some(name) = body
                .pointer("/result/serverInfo/name")
                .and_then(serde_json::Value::as_str)
            {
                return Ok(format!(
                    "Conectado com sucesso ao servidor MCP HTTP '{}' ({name}).",
                    server.name
                ));
            }
        }
    }

    Ok(format!(
        "Conectado com sucesso ao servidor MCP HTTP '{}' (HTTP {}).",
        server.name,
        status.as_u16()
    ))
}

#[tauri::command]
pub async fn test_mcp_server(server: McpServerConfig) -> Result<String, ErroApp> {
    if server.transport != "stdio" {
        return test_http_mcp_server(&server).await;
    }
    tauri::async_runtime::spawn_blocking(move || {
        let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("/tmp"));
        let env = BTreeMap::new();
        let mut status_msg = String::new();
        let pool = agork_adapters::mcp_client::McpSessionPool::connect(
            &[server],
            &cwd,
            &env,
            &mut |msg| {
                status_msg = msg;
            },
        );
        let count = pool.openai_tool_definitions().len();
        if count > 0 {
            Ok(if status_msg.is_empty() {
                format!("Conectado com sucesso ({count} ferramentas).")
            } else {
                status_msg
            })
        } else {
            Err(ErroApp::new(
                "mcp.test_failed",
                if status_msg.is_empty() {
                    "não foi possível conectar ao servidor MCP".to_string()
                } else {
                    status_msg
                },
            ))
        }
    })
    .await
    .map_err(|e| ErroApp::new("mcp.test_failed", e.to_string()))?
}

/// Dados resolvidos do ambiente ativo para injetar numa execução de agente.
#[derive(Clone, Default)]
pub struct ResolvedRunEnvironment {
    pub env_vars: BTreeMap<String, String>,
    pub environment_context: Option<String>,
    pub secret_values: Vec<String>,
    pub mcp_servers: Vec<McpServerConfig>,
    pub verification_commands: Vec<String>,
}

/// Resolve o ambiente alvo do projeto (explicitamente solicitado no prompt ou ativo),
/// combinando env vars isoladas, segredos do Vault, kubeconfig isolado e MCPs.
pub fn resolve_run_environment(
    state: &AppState,
    project_root: Option<&str>,
    default_mcps: Vec<McpServerConfig>,
    participating_agents: &[agork_core::Agent],
    user_prompt: Option<&str>,
) -> Result<ResolvedRunEnvironment, ErroApp> {
    let Some(root) = project_root else {
        return Ok(ResolvedRunEnvironment {
            mcp_servers: default_mcps,
            ..Default::default()
        });
    };

    let envs = {
        let store = bloquear(&state.store)?;
        store
            .project_environments(root)
            .map_err(|e| ErroApp::new("environments.load_failed", e.to_string()))?
    };

    let requested_in_prompt = user_prompt.and_then(|p| envs.find_mentioned_in_prompt(p));
    let Some(active) = requested_in_prompt.or_else(|| envs.active()) else {
        let environment_context = envs.available_environments_summary().map(|summary| {
            format!(
                "{summary}\n\nREGRA DE ISOLAMENTO DE AMBIENTE: Nenhum ambiente está ativo no momento. Se o usuário pedir para acessar ou verificar um ambiente listado acima, use APENAS as configurações isoladas daquele ambiente (nunca use credenciais, perfis ou kubeconfig locais do host como substituto)."
            )
        });
        return Ok(ResolvedRunEnvironment {
            environment_context,
            mcp_servers: default_mcps,
            ..Default::default()
        });
    };

    // Enforcement rígido de escopo de ambiente por agente + mapa de delegação entre agentes.
    let mut delegation_lines: Vec<String> = Vec::new();
    {
        let store = bloquear(&state.store)?;
        let env_name_by_id: std::collections::HashMap<&str, &str> = envs
            .environments
            .iter()
            .map(|e| (e.id.as_str(), e.name.as_str()))
            .collect();

        for agente in participating_agents {
            let allowed: Vec<String> = store
                .setting(&format!("agent.allowed_envs.{}", agente.id.0))
                .ok()
                .flatten()
                .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
                .unwrap_or_default();
            if !allowed.is_empty() && !allowed.iter().any(|id| id == &active.id) {
                let allowed_names: Vec<&str> = allowed
                    .iter()
                    .map(|id| {
                        env_name_by_id
                            .get(id.as_str())
                            .copied()
                            .unwrap_or(id.as_str())
                    })
                    .collect();
                return Err(ErroApp::new(
                    "agent.environment_forbidden",
                    format!(
                        "O agente '{}' não tem permissão para atuar no ambiente '{}' (escopo permitido: {}). Acione o agente responsável por '{}' ou habilite este ambiente nas configurações do agente.",
                        agente.name,
                        active.name,
                        allowed_names.join(", "),
                        active.name
                    ),
                ));
            }
        }

        if let Ok(all_agents) = store.list_agents() {
            let participating_ids: std::collections::HashSet<&str> = participating_agents
                .iter()
                .map(|a| a.id.0.as_str())
                .collect();
            for ag in all_agents {
                let allowed: Vec<String> = store
                    .setting(&format!("agent.allowed_envs.{}", ag.id.0))
                    .ok()
                    .flatten()
                    .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
                    .unwrap_or_default();
                let parent_id = store
                    .setting(&format!("agent.parent.{}", ag.id.0))
                    .ok()
                    .flatten()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                let is_direct_child = parent_id
                    .as_deref()
                    .is_some_and(|pid| participating_ids.contains(pid));
                let env_label = if allowed.is_empty() {
                    "ambiente ativo".to_string()
                } else {
                    allowed
                        .iter()
                        .map(|id| {
                            env_name_by_id
                                .get(id.as_str())
                                .copied()
                                .unwrap_or(id.as_str())
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                if is_direct_child {
                    let skills_str = if ag.skills.is_empty() {
                        String::new()
                    } else {
                        format!(" · skills: {}", ag.skills.join(", "))
                    };
                    delegation_lines.push(format!(
                        "- @{} [SUBAGENTE DIRETO] (papel: {} · env: {}{})",
                        ag.name, ag.role, env_label, skills_str
                    ));
                } else if !allowed.is_empty() {
                    delegation_lines.push(format!(
                        "- @{} (papel: {} · env: {})",
                        ag.name, ag.role, env_label
                    ));
                }
            }
        }
    }

    let mut env_vars = active.env_vars.clone();
    env_vars.insert("AGORK_ENV_ID".to_string(), active.id.clone());
    env_vars.insert("AGORK_ENV_NAME".to_string(), active.name.clone());
    env_vars.insert("AGORK_ENV_ISOLATED".to_string(), "1".to_string());
    let mut all_secret_bindings = active.secret_bindings.clone();
    let mut default_kube_context = active
        .kube_context
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    let accounts = active.effective_cloud_accounts();
    let mut seen_providers = std::collections::HashSet::new();
    for acc in &accounts {
        for (env_key, vault_key) in &acc.secret_bindings {
            all_secret_bindings
                .entry(env_key.clone())
                .or_insert_with(|| vault_key.clone());
        }
        let is_primary = acc.is_default || seen_providers.insert(acc.provider);
        let provider_slug = match acc.provider {
            agork_core::CloudProvider::Aws => "AWS",
            agork_core::CloudProvider::Digitalocean => "DIGITALOCEAN",
            agork_core::CloudProvider::Linode => "LINODE",
            agork_core::CloudProvider::Cloudflare => "CLOUDFLARE",
            agork_core::CloudProvider::Gcp => "GCP",
            agork_core::CloudProvider::Azure => "AZURE",
            agork_core::CloudProvider::Cloudamqp => "CLOUDAMQP",
        };
        let alias_slug: String = acc
            .label
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_uppercase()
                } else {
                    '_'
                }
            })
            .collect();
        let alias_slug = alias_slug.trim_matches('_');
        if !alias_slug.is_empty() {
            if let Some(p) = acc
                .profile
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                env_vars.insert(
                    format!("AGORK_{provider_slug}_{alias_slug}_PROFILE"),
                    p.to_string(),
                );
            }
            if let Some(id) = acc
                .account_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                env_vars.insert(
                    format!("AGORK_{provider_slug}_{alias_slug}_ACCOUNT_ID"),
                    id.to_string(),
                );
            }
            if let Some(r) = acc
                .region
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                env_vars.insert(
                    format!("AGORK_{provider_slug}_{alias_slug}_REGION"),
                    r.to_string(),
                );
            }
            if let Some(c) = acc
                .cluster
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                env_vars.insert(
                    format!("AGORK_{provider_slug}_{alias_slug}_CLUSTER"),
                    c.to_string(),
                );
            }
            if let Some(k) = acc
                .kube_context
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                env_vars.insert(
                    format!("AGORK_{provider_slug}_{alias_slug}_KUBE_CONTEXT"),
                    k.to_string(),
                );
            }
        }
        if is_primary {
            match acc.provider {
                agork_core::CloudProvider::Aws => {
                    env_vars
                        .entry("AWS_SDK_LOAD_CONFIG".to_string())
                        .or_insert_with(|| "1".to_string());
                    if acc.auth_mode == agork_core::CloudAuthMode::Sso {
                        if let Some(p) = acc
                            .profile
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            env_vars
                                .entry("AWS_PROFILE".to_string())
                                .or_insert_with(|| p.to_string());
                            env_vars
                                .entry("AWS_DEFAULT_PROFILE".to_string())
                                .or_insert_with(|| p.to_string());
                        }
                        // Evita herdar credenciais estáticas locais do host quando o ambiente usa SSO.
                        if !all_secret_bindings.contains_key("AWS_ACCESS_KEY_ID") {
                            env_vars.entry("AWS_ACCESS_KEY_ID".to_string()).or_default();
                        }
                        if !all_secret_bindings.contains_key("AWS_SECRET_ACCESS_KEY") {
                            env_vars
                                .entry("AWS_SECRET_ACCESS_KEY".to_string())
                                .or_default();
                        }
                        if !all_secret_bindings.contains_key("AWS_SESSION_TOKEN") {
                            env_vars.entry("AWS_SESSION_TOKEN".to_string()).or_default();
                        }
                    } else {
                        // Modo credenciais/Vault: limpa AWS_PROFILE para não cair no perfil local do host.
                        env_vars.entry("AWS_PROFILE".to_string()).or_default();
                        env_vars
                            .entry("AWS_DEFAULT_PROFILE".to_string())
                            .or_default();
                    }
                    if let Some(r) = acc
                        .region
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        env_vars
                            .entry("AWS_REGION".to_string())
                            .or_insert_with(|| r.to_string());
                        env_vars
                            .entry("AWS_DEFAULT_REGION".to_string())
                            .or_insert_with(|| r.to_string());
                    }
                }
                agork_core::CloudProvider::Digitalocean => {
                    if let Some(p) = acc
                        .profile
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        env_vars
                            .entry("DIGITALOCEAN_CONTEXT".to_string())
                            .or_insert_with(|| p.to_string());
                    }
                }
                agork_core::CloudProvider::Linode => {
                    if let Some(r) = acc
                        .region
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        env_vars
                            .entry("LINODE_CLI_DEFAULT_REGION".to_string())
                            .or_insert_with(|| r.to_string());
                    }
                }
                agork_core::CloudProvider::Cloudflare => {
                    if let Some(id) = acc
                        .account_id
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        env_vars
                            .entry("CLOUDFLARE_ACCOUNT_ID".to_string())
                            .or_insert_with(|| id.to_string());
                    }
                }
                agork_core::CloudProvider::Gcp => {
                    if let Some(p) = acc
                        .profile
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        env_vars
                            .entry("CLOUDSDK_ACTIVE_CONFIG_NAME".to_string())
                            .or_insert_with(|| p.to_string());
                    }
                    if let Some(id) = acc
                        .account_id
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        env_vars
                            .entry("CLOUDSDK_CORE_PROJECT".to_string())
                            .or_insert_with(|| id.to_string());
                        env_vars
                            .entry("GOOGLE_CLOUD_PROJECT".to_string())
                            .or_insert_with(|| id.to_string());
                    }
                    if let Some(r) = acc
                        .region
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        env_vars
                            .entry("CLOUDSDK_COMPUTE_REGION".to_string())
                            .or_insert_with(|| r.to_string());
                    }
                }
                agork_core::CloudProvider::Azure => {
                    if let Some(id) = acc
                        .account_id
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        env_vars
                            .entry("AZURE_SUBSCRIPTION_ID".to_string())
                            .or_insert_with(|| id.to_string());
                    }
                }
                agork_core::CloudProvider::Cloudamqp => {}
            }
            if default_kube_context.is_none() {
                default_kube_context = acc
                    .kube_context
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
            }
        }
    }

    if let Some(isolated_kubeconfig) =
        crate::aws_sso::env_kubeconfig_path(&active.id).filter(|p| p.is_file())
    {
        env_vars
            .entry("KUBECONFIG".to_string())
            .or_insert_with(|| isolated_kubeconfig.to_string_lossy().to_string());
    }
    if let Some(kube_ctx) = default_kube_context {
        if !env_vars.contains_key("KUBECONFIG") {
            let _ = crate::aws_sso::kube_use_context(kube_ctx.clone());
        }
        env_vars
            .entry("KUBE_CONTEXT".to_string())
            .or_insert(kube_ctx);
    }
    let mut secret_values = Vec::new();
    if !all_secret_bindings.is_empty() {
        let vault = bloquear(&state.vault)?;
        let resolved_secrets = vault.resolve_env_map(&all_secret_bindings).map_err(|e| {
            ErroApp::new(
                "vault.locked_for_environment",
                format!(
                    "o ambiente '{}' usa segredos do Vault, mas o cofre não está destrancado: {e}",
                    active.name
                ),
            )
        })?;
        for (env_name, secret_val) in resolved_secrets {
            if secret_val.len() >= 4 {
                secret_values.push(secret_val.clone());
            }
            env_vars.insert(env_name, secret_val);
        }
    }

    let mcp_servers = if active.mcp_server_ids.is_empty() {
        default_mcps
    } else {
        default_mcps
            .into_iter()
            .filter(|m| active.mcp_server_ids.iter().any(|id| id == &m.id))
            .collect()
    };

    let mut harness_ctx = active.harness_context();
    if let Some(kubeconfig_path) = env_vars.get("KUBECONFIG").filter(|s| !s.trim().is_empty()) {
        harness_ctx.push_str(&format!(
            "\nKubeconfig isolado do ambiente (KUBECONFIG): {kubeconfig_path}"
        ));
    }
    if let Some(all_summary) = envs.available_environments_summary() {
        harness_ctx.push_str("\n\n");
        harness_ctx.push_str(&all_summary);
    }
    harness_ctx.push_str(&format!(
        "\n\nREGRA DE ISOLAMENTO DE AMBIENTE: Você está operando exclusivamente no ambiente '{}'. Utilize SOMENTE as variáveis, credenciais, perfis e kubeconfig injetados deste ambiente (`AGORK_ENV_NAME`, `AWS_PROFILE`, `KUBECONFIG`, `KUBE_CONTEXT`, etc.). NUNCA faça fallback para configurações ou credenciais locais do host (`~/.kube/config` padrão, perfil `default` do host, etc.) e NUNCA acesse contas, clusters ou bancos de outros ambientes. Se alguma credencial ou contexto do ambiente estiver ausente ou expirado, informe o erro claramente ao usuário.",
        active.name
    ));
    if !delegation_lines.is_empty() {
        harness_ctx.push_str("\nAgentes e seus ambientes autorizados (delegue para o agente correspondente quando precisar de outro ambiente):\n");
        harness_ctx.push_str(&delegation_lines.join("\n"));
    }

    Ok(ResolvedRunEnvironment {
        env_vars,
        environment_context: Some(harness_ctx),
        secret_values,
        mcp_servers,
        verification_commands: active.verification_commands.clone(),
    })
}

const MAX_VERIFICATION_RETRIES: usize = 2;

/// Decorator de `AgentRunner` que injeta variáveis/contexto do ambiente, redige segredos
/// e executa o `VerificationGate` automático após etapas de escrita.
pub struct EnvironmentRunner {
    inner: Box<dyn AgentRunner>,
    env_vars: BTreeMap<String, String>,
    environment_context: Option<String>,
    secret_values: Vec<String>,
    verification_commands: Vec<String>,
}

impl EnvironmentRunner {
    pub fn wrap(
        inner: Box<dyn AgentRunner>,
        resolved: &ResolvedRunEnvironment,
    ) -> Box<dyn AgentRunner> {
        if resolved.env_vars.is_empty()
            && resolved.environment_context.is_none()
            && resolved.secret_values.is_empty()
            && resolved.verification_commands.is_empty()
        {
            return inner;
        }
        Box::new(Self {
            inner,
            env_vars: resolved.env_vars.clone(),
            environment_context: resolved.environment_context.clone(),
            secret_values: resolved.secret_values.clone(),
            verification_commands: resolved.verification_commands.clone(),
        })
    }

    fn redact(&self, text: &str) -> String {
        if self.secret_values.is_empty() || text.is_empty() {
            return text.to_string();
        }
        let mut out = text.to_string();
        for secret in &self.secret_values {
            if out.contains(secret.as_str()) {
                out = out.replace(secret.as_str(), "***");
            }
        }
        out
    }

    fn redact_event(&self, event: AgentEvent) -> AgentEvent {
        if self.secret_values.is_empty() {
            return event;
        }
        match event {
            AgentEvent::Text(t) => AgentEvent::Text(self.redact(&t)),
            AgentEvent::TextDelta(t) => AgentEvent::TextDelta(self.redact(&t)),
            AgentEvent::ToolUse { name, summary } => AgentEvent::ToolUse {
                name,
                summary: self.redact(&summary),
            },
            AgentEvent::ToolActivity {
                call_id,
                name,
                summary,
                status,
                input,
                output,
            } => AgentEvent::ToolActivity {
                call_id,
                name,
                summary: self.redact(&summary),
                status,
                input: input.map(|v| self.redact(&v)),
                output: output.map(|v| self.redact(&v)),
            },
            AgentEvent::Limit { message } => AgentEvent::Limit {
                message: self.redact(&message),
            },
            AgentEvent::Error(e) => AgentEvent::Error(self.redact(&e)),
            other => other,
        }
    }
}

impl AgentRunner for EnvironmentRunner {
    fn tool(&self) -> Tool {
        self.inner.tool()
    }

    fn run(
        &self,
        request: &RunRequest,
        on_event: &mut dyn FnMut(AgentEvent),
    ) -> Result<RunOutcome, RunError> {
        let mut enriched = request.clone();
        for (k, v) in &self.env_vars {
            enriched
                .env_vars
                .entry(k.clone())
                .or_insert_with(|| v.clone());
        }
        if enriched.environment_context.is_none() {
            enriched.environment_context = self.environment_context.clone();
        }

        let mut current_request = enriched;
        let should_verify = !self.verification_commands.is_empty()
            && current_request.permission != PermissionMode::Plan;
        let mut last_verification_feedback: Option<String> = None;

        for attempt in 0..=MAX_VERIFICATION_RETRIES {
            let mut loop_guard = LoopGuard::new(DEFAULT_MAX_REPEATED_EVENTS);
            let mut loop_detected_reason: Option<String> = None;
            let cancel_flag = current_request.cancel.clone();

            let mut wrapped_cb = |event: AgentEvent| {
                let redacted = self.redact_event(event);
                if loop_detected_reason.is_none() {
                    if let Some(reason) = loop_guard.observe(&redacted) {
                        loop_detected_reason = Some(reason.clone());
                        cancel_flag.store(true, std::sync::atomic::Ordering::Relaxed);
                        on_event(AgentEvent::Error(reason));
                    }
                }
                on_event(redacted);
            };

            let run_result = self.inner.run(&current_request, &mut wrapped_cb);
            if let Some(reason) = loop_detected_reason {
                return Err(RunError::Failed {
                    code: None,
                    stderr: reason,
                });
            }

            let outcome = match run_result {
                Ok(mut out) => {
                    out.final_text = self.redact(&out.final_text);
                    out
                }
                Err(RunError::Failed { code, stderr }) => {
                    return Err(RunError::Failed {
                        code,
                        stderr: self.redact(&stderr),
                    })
                }
                Err(RunError::Protocol(detail)) => {
                    return Err(RunError::Protocol(self.redact(&detail)))
                }
                Err(other) => return Err(other),
            };

            if !should_verify
                || current_request
                    .cancel
                    .load(std::sync::atomic::Ordering::Relaxed)
            {
                return Ok(outcome);
            }

            let results = run_verification_commands_with_options(
                &current_request.working_dir,
                &self.verification_commands,
                &current_request.env_vars,
                DEFAULT_VERIFY_TIMEOUT,
                &current_request.cancel,
            );
            if current_request
                .cancel
                .load(std::sync::atomic::Ordering::Relaxed)
            {
                return Err(RunError::Cancelled);
            }
            let passed_count = results.iter().filter(|r| r.passed).count();
            on_event(AgentEvent::ToolUse {
                name: "verification-gate".to_string(),
                summary: format!(
                    "VerificationGate: {passed_count}/{} comandos aprovados (tentativa {})",
                    results.len(),
                    attempt + 1
                ),
            });

            let Some(raw_feedback) = format_verification_feedback(&results) else {
                return Ok(outcome);
            };
            let feedback = self.redact(&raw_feedback);

            if last_verification_feedback.as_deref() == Some(feedback.as_str()) {
                return Err(RunError::Failed {
                    code: None,
                    stderr: format!(
                        "VerificationGate estagnado: o mesmo erro se repetiu na tentativa {} sem progresso:\n{feedback}",
                        attempt + 1
                    ),
                });
            }
            last_verification_feedback = Some(feedback.clone());

            if attempt == MAX_VERIFICATION_RETRIES {
                return Err(RunError::Failed {
                    code: None,
                    stderr: format!(
                        "VerificationGate falhou após {} tentativas:\n{feedback}",
                        MAX_VERIFICATION_RETRIES + 1
                    ),
                });
            }

            current_request.session_id = outcome.session_id.or(current_request.session_id);
            current_request.prompt = feedback;
        }

        unreachable!("o laço de verificação sempre retorna")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn sample_http_server(url: Option<String>) -> McpServerConfig {
        McpServerConfig {
            id: "mcp-http-1".to_string(),
            name: "teste-http".to_string(),
            transport: "http".to_string(),
            command: None,
            args: Vec::new(),
            env: BTreeMap::new(),
            headers: BTreeMap::new(),
            url,
            enabled_globally: true,
            project_roots: Vec::new(),
        }
    }

    fn spawn_mock_http_server(response: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock mcp server");
        let addr = listener.local_addr().expect("local addr");
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        format!("http://{addr}/mcp")
    }

    #[test]
    fn test_http_mcp_server_succeeds_on_valid_initialize_response() {
        let body = r#"{"jsonrpc":"2.0","id":1,"result":{"serverInfo":{"name":"mock-mcp"}}}"#;
        let response: &'static str = Box::leak(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .into_boxed_str(),
        );
        let url = spawn_mock_http_server(response);
        let server = sample_http_server(Some(url));

        let result = tauri::async_runtime::block_on(test_http_mcp_server(&server));
        let msg = result.expect("esperava sucesso na conexão MCP HTTP");
        assert!(msg.contains("mock-mcp"), "mensagem inesperada: {msg}");
    }

    #[test]
    fn test_http_mcp_server_fails_on_http_error_status() {
        let response =
            "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let url = spawn_mock_http_server(response);
        let server = sample_http_server(Some(url));

        let result = tauri::async_runtime::block_on(test_http_mcp_server(&server));
        let err = result.expect_err("esperava falha para HTTP 500");
        assert!(
            err.message.contains("500"),
            "erro inesperado: {}",
            err.message
        );
    }

    #[test]
    fn test_http_mcp_server_fails_when_unreachable() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
        let addr = listener.local_addr().expect("local addr");
        drop(listener);
        let server = sample_http_server(Some(format!("http://{addr}/mcp")));

        let result = tauri::async_runtime::block_on(test_http_mcp_server(&server));
        assert!(
            result.is_err(),
            "esperava erro ao conectar em porta fechada"
        );
    }

    #[test]
    fn test_http_mcp_server_fails_when_url_missing() {
        let server = sample_http_server(None);
        let result = tauri::async_runtime::block_on(test_http_mcp_server(&server));
        assert!(result.is_err(), "esperava erro quando URL não é informada");
    }
}
