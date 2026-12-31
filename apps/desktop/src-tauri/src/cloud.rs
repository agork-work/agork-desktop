//! Comandos Tauri da conta do `agork-server`: login por código, dispositivo, skills, gateway e uso
//! (#114, #115, #116, #117). O app continua funcionando integralmente sem conta conectada.

use agork_cloud::{
    clear_cloud_token, gateway_endpoint, load_cloud_token, poll_device_login, register_device,
    save_cloud_token, start_device_login, sync_cloud_skills, CloudAccountStatus,
    CloudDeviceCodeStart, CloudSkillManifestItem, CloudSkillsSyncReport, GatewayProviderConfig,
    UsageEventRecord, UsageQueue,
};
use tauri::{AppHandle, Manager, State};

use crate::commands::pasta_skills_global_pub;
use crate::erro::ErroApp;
use crate::state::{bloquear, pasta_do_agork, AppState};

const CHAVE_SERVER_URL: &str = "cloud.server_url";
const CHAVE_ACCOUNT_EMAIL: &str = "cloud.account_email";
const CHAVE_DEVICE_ID: &str = "cloud.device_id";

fn setting(state: &AppState, key: &str) -> Option<String> {
    bloquear(&state.store)
        .ok()
        .and_then(|s| s.setting(key).ok().flatten())
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn set_setting(state: &AppState, key: &str, value: &str) -> Result<(), ErroApp> {
    let store = bloquear(&state.store)?;
    store
        .set_setting(key, value)
        .map_err(|e| ErroApp::new("cloud.settings_failed", e.to_string()))
}

fn erro_cloud(e: impl std::fmt::Display) -> ErroApp {
    ErroApp::new("cloud.failed", e.to_string())
}

fn usage_queue_path() -> std::path::PathBuf {
    pasta_do_agork()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("cloud-usage-queue.json")
}

#[tauri::command]
pub fn cloud_status(state: State<'_, AppState>) -> CloudAccountStatus {
    CloudAccountStatus {
        connected: load_cloud_token().is_some(),
        server_url: setting(&state, CHAVE_SERVER_URL).unwrap_or_default(),
        account_email: setting(&state, CHAVE_ACCOUNT_EMAIL),
        device_id: setting(&state, CHAVE_DEVICE_ID),
    }
}

#[tauri::command]
pub async fn cloud_start_login(
    server_url: String,
    state: State<'_, AppState>,
) -> Result<CloudDeviceCodeStart, ErroApp> {
    state.ensure_writable_store()?;
    let url = server_url.trim().to_string();
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err(ErroApp::new(
            "cloud.invalid_url",
            "Informe a URL do agork-server começando com http:// ou https://.",
        ));
    }
    let start = start_device_login(&url).await.map_err(erro_cloud)?;
    set_setting(&state, CHAVE_SERVER_URL, &url)?;
    Ok(start)
}

/// Consulta a aprovação na web; quando aprovada, guarda o token no cofre e registra o dispositivo.
#[tauri::command]
pub async fn cloud_poll_login(
    device_code: String,
    state: State<'_, AppState>,
) -> Result<CloudAccountStatus, ErroApp> {
    let url = setting(&state, CHAVE_SERVER_URL)
        .ok_or_else(|| ErroApp::new("cloud.no_server", "Servidor agork-server não configurado."))?;
    if let Some(session) = poll_device_login(&url, &device_code)
        .await
        .map_err(erro_cloud)?
    {
        save_cloud_token(&session.access_token).map_err(erro_cloud)?;
        // Gateway de modelos como provedor selecionável (#116), com o mesmo token da conta.
        let gateway = gateway_endpoint(&url);
        let _ = agork_adapters::openai_compatible::save_config(
            Some(&gateway.provider_id),
            &gateway.base_url,
        );
        let _ = agork_adapters::openai_compatible::save_api_key(
            Some(&gateway.provider_id),
            Some(&session.access_token),
        );
        if let Some(email) = &session.account_email {
            set_setting(&state, CHAVE_ACCOUNT_EMAIL, email)?;
        }
        let name = std::env::var("HOSTNAME")
            .or_else(|_| std::env::var("HOST"))
            .unwrap_or_else(|_| "Agork Desktop".to_string());
        // Falha ao registrar o dispositivo não invalida o login; fica registrada apenas sem id.
        if let Ok(device_id) =
            register_device(&url, &session.access_token, &name, std::env::consts::OS).await
        {
            set_setting(&state, CHAVE_DEVICE_ID, &device_id)?;
        }
    }
    Ok(cloud_status(state))
}

#[tauri::command]
pub fn cloud_disconnect(state: State<'_, AppState>) -> Result<CloudAccountStatus, ErroApp> {
    clear_cloud_token().map_err(erro_cloud)?;
    let _ = agork_adapters::openai_compatible::save_api_key(Some("agork-cloud"), None);
    set_setting(&state, CHAVE_ACCOUNT_EMAIL, "")?;
    set_setting(&state, CHAVE_DEVICE_ID, "")?;
    Ok(cloud_status(state))
}

async fn baixar_e_aplicar_skills(url: &str, token: &str) -> Result<CloudSkillsSyncReport, ErroApp> {
    let resp = reqwest::Client::new()
        .get(format!("{}/api/skills/manifest", url.trim_end_matches('/')))
        .bearer_auth(token)
        .send()
        .await
        .map_err(erro_cloud)?;
    if !resp.status().is_success() {
        return Err(ErroApp::new(
            "cloud.manifest_failed",
            format!(
                "agork-server retornou HTTP {} ao baixar o manifesto de skills.",
                resp.status().as_u16()
            ),
        ));
    }
    let items = resp
        .json::<Vec<CloudSkillManifestItem>>()
        .await
        .map_err(erro_cloud)?;
    let dir = pasta_skills_global_pub()?;
    sync_cloud_skills(&dir, &items).map_err(erro_cloud)
}

/// Baixa o manifesto de skills ao abrir o app, em segundo plano e só com conta conectada (#115).
/// Falhas são apenas registradas no log: o app segue normalmente sem a sincronização.
pub fn sincronizar_ao_abrir(app: AppHandle) {
    if load_cloud_token().is_none() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let (Some(url), Some(token)) = (setting(&state, CHAVE_SERVER_URL), load_cloud_token())
        else {
            return;
        };
        if let Err(e) = baixar_e_aplicar_skills(&url, &token).await {
            eprintln!(
                "agork: sincronização de skills ao abrir falhou: {}",
                e.message
            );
        }
    });
}

/// Envia, em segundo plano, apenas os totais de uso de uma execução (#117).
/// Cada item é `(ferramenta, modelo, tokens_de_entrada, tokens_de_saida)`; sem conta conectada
/// nada é enfileirado. Sem internet, os eventos ficam na fila em disco e seguem no próximo envio.
pub fn enviar_uso_da_execucao(
    app: AppHandle,
    run_id: String,
    totais: Vec<(String, String, u64, u64)>,
) {
    if totais.is_empty() || load_cloud_token().is_none() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let queue = UsageQueue::new(usage_queue_path());
        let agora = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        for (tool, model, input_tokens, output_tokens) in totais {
            let _ = queue.enqueue(UsageEventRecord {
                run_id: run_id.clone(),
                tool,
                model,
                input_tokens,
                output_tokens,
                total_cost_usd: None,
                timestamp_unix: agora,
            });
        }
        if let (Some(url), Some(token)) = (setting(&state, CHAVE_SERVER_URL), load_cloud_token()) {
            let _ = queue.flush(&url, &token).await;
        }
    });
}

/// Baixa o manifesto de skills do servidor e aplica em `~/.agork/skills`, guardando cópia em conflitos.
#[tauri::command]
pub async fn cloud_sync_skills(
    state: State<'_, AppState>,
) -> Result<CloudSkillsSyncReport, ErroApp> {
    let url = setting(&state, CHAVE_SERVER_URL)
        .ok_or_else(|| ErroApp::new("cloud.no_server", "Conta agork-server não conectada."))?;
    let token = load_cloud_token()
        .ok_or_else(|| ErroApp::new("cloud.not_connected", "Conta agork-server não conectada."))?;
    baixar_e_aplicar_skills(&url, &token).await
}

#[tauri::command]
pub fn cloud_gateway_provider(state: State<'_, AppState>) -> Option<GatewayProviderConfig> {
    load_cloud_token()?;
    let url = setting(&state, CHAVE_SERVER_URL)?;
    Some(gateway_endpoint(&url))
}

/// Enfileira apenas os totais de uso de uma execução (sem prompts nem código) e tenta enviar.
#[tauri::command]
pub async fn cloud_report_usage(
    event: UsageEventRecord,
    state: State<'_, AppState>,
) -> Result<usize, ErroApp> {
    let queue = UsageQueue::new(usage_queue_path());
    queue.enqueue(event).map_err(erro_cloud)?;
    let (Some(url), Some(token)) = (setting(&state, CHAVE_SERVER_URL), load_cloud_token()) else {
        return Ok(0);
    };
    queue.flush(&url, &token).await.map_err(erro_cloud)
}
