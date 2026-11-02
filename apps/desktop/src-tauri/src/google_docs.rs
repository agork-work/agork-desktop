//! Integração direta com Google Drive/Docs para documentos Google.
//!
//! O OAuth é executado como app desktop pelo navegador do sistema, usando loopback e PKCE.
//! O refresh token fica no cofre do sistema; o client ID é uma configuração pública do app.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::time::{Duration, Instant};

use agork_store::{delete_api_key, get_api_key, set_api_key};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tauri::State;
use uuid::Uuid;

use crate::dto::ProjectInfoDto;
use crate::erro::ErroApp;
use crate::state::{bloquear, AppState};

const CLIENT_ID_SETTING: &str = "google.docs.client_id";
const ACCOUNT_SETTING: &str = "google.docs.account";
const REFRESH_TOKEN_KEY: &str = "google-docs-refresh-token";
const ENABLED_SETTING: &str = "plugins.google_drive.enabled";
const GOOGLE_SCOPES: &str = "openid email https://www.googleapis.com/auth/drive.metadata.readonly https://www.googleapis.com/auth/documents.readonly";
const RECENT_PROJECTS_KEY: &str = "projects.recent";
const MAX_RECENT_PROJECTS: usize = 20;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleDocSummary {
    pub id: String,
    pub name: String,
    pub modified_time: Option<String>,
    pub web_view_link: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleDocsStatus {
    pub enabled: bool,
    pub client_id_configured: bool,
    pub client_id: Option<String>,
    pub connected: bool,
    pub account: Option<String>,
}

fn api_error(message: impl Into<String>) -> ErroApp {
    ErroApp::new("google_docs.error", message)
}

fn client_id(state: &AppState) -> Result<String, ErroApp> {
    bloquear(&state.store)?
        .setting(CLIENT_ID_SETTING)
        .map_err(ErroApp::interno)?
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| api_error("Configure o OAuth Client ID do Google para conectar o Docs."))
}

#[tauri::command]
pub fn google_docs_status(state: State<'_, AppState>) -> Result<GoogleDocsStatus, ErroApp> {
    let store = bloquear(&state.store)?;
    let enabled = store
        .setting(ENABLED_SETTING)
        .map_err(ErroApp::interno)?
        .is_some_and(|value| value == "true");
    let client_id = store
        .setting(CLIENT_ID_SETTING)
        .map_err(ErroApp::interno)?
        .filter(|value| !value.trim().is_empty());
    let account = store.setting(ACCOUNT_SETTING).map_err(ErroApp::interno)?;
    let connected = get_api_key(REFRESH_TOKEN_KEY).is_ok();
    Ok(GoogleDocsStatus {
        enabled,
        client_id_configured: client_id.is_some(),
        client_id,
        connected,
        account,
    })
}

#[tauri::command]
pub fn google_docs_set_enabled(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<GoogleDocsStatus, ErroApp> {
    bloquear(&state.store)?
        .set_setting(ENABLED_SETTING, if enabled { "true" } else { "false" })
        .map_err(ErroApp::interno)?;
    google_docs_status(state)
}

#[tauri::command]
pub fn google_docs_set_client_id(
    state: State<'_, AppState>,
    client_id: String,
) -> Result<GoogleDocsStatus, ErroApp> {
    let client_id = client_id.trim();
    if !client_id.ends_with(".apps.googleusercontent.com") {
        return Err(api_error(
            "Informe um OAuth Client ID do tipo aplicativo para computador.",
        ));
    }
    bloquear(&state.store)?
        .set_setting(CLIENT_ID_SETTING, client_id)
        .map_err(ErroApp::interno)?;
    google_docs_status(state)
}

#[tauri::command]
pub async fn google_docs_connect(state: State<'_, AppState>) -> Result<GoogleDocsStatus, ErroApp> {
    ensure_enabled(&state)?;
    let client_id = client_id(&state)?;
    let listener = TcpListener::bind("127.0.0.1:0").map_err(ErroApp::interno)?;
    listener.set_nonblocking(true).map_err(ErroApp::interno)?;
    let address = listener.local_addr().map_err(ErroApp::interno)?;
    let redirect_uri = format!("http://{address}");
    let verifier = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let challenge = base64_url(&Sha256::digest(verifier.as_bytes()));
    let oauth_state = Uuid::new_v4().to_string();
    let expected_state = oauth_state.clone();
    let auth_url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&code_challenge={}&code_challenge_method=S256&state={}&access_type=offline&prompt=consent",
        encode(&client_id), encode(&redirect_uri), encode(GOOGLE_SCOPES),
        encode(&challenge), encode(&oauth_state),
    );
    open_system_browser(&auth_url)?;

    let listener_task = tauri::async_runtime::spawn_blocking(move || {
        wait_for_oauth_callback(listener, &expected_state)
    });
    let (code, callback_state) = listener_task.await.map_err(ErroApp::interno)??;
    if callback_state != oauth_state {
        return Err(api_error(
            "A validação de segurança do login do Google falhou.",
        ));
    }

    let client = reqwest::Client::new();
    let response = client
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("client_id", client_id.as_str()),
            ("code", code.as_str()),
            ("code_verifier", verifier.as_str()),
            ("grant_type", "authorization_code"),
            ("redirect_uri", redirect_uri.as_str()),
        ])
        .send()
        .await
        .map_err(ErroApp::interno)?;
    let token: Value = response.json().await.map_err(ErroApp::interno)?;
    if !token.get("access_token").and_then(Value::as_str).is_some() {
        return Err(api_error(google_error(&token)));
    }
    let refresh = token.get("refresh_token").and_then(Value::as_str)
        .ok_or_else(|| api_error("O Google não retornou um refresh token. Revogue o acesso do Agork e tente novamente."))?;
    set_api_key(REFRESH_TOKEN_KEY, refresh).map_err(ErroApp::interno)?;
    let access = token["access_token"].as_str().unwrap_or_default();
    let profile: Value = client
        .get("https://openidconnect.googleapis.com/v1/userinfo")
        .bearer_auth(access)
        .send()
        .await
        .map_err(ErroApp::interno)?
        .json()
        .await
        .map_err(ErroApp::interno)?;
    let email = profile
        .get("email")
        .and_then(Value::as_str)
        .unwrap_or("Conta Google");
    bloquear(&state.store)?
        .set_setting(ACCOUNT_SETTING, email)
        .map_err(ErroApp::interno)?;
    google_docs_status(state)
}

#[tauri::command]
pub fn google_docs_disconnect(state: State<'_, AppState>) -> Result<GoogleDocsStatus, ErroApp> {
    delete_api_key(REFRESH_TOKEN_KEY).map_err(ErroApp::interno)?;
    bloquear(&state.store)?
        .set_setting(ACCOUNT_SETTING, "")
        .map_err(ErroApp::interno)?;
    google_docs_status(state)
}

/// Registra a conexão ativa com o Drive como um projeto persistente no seletor do Agork.
#[tauri::command]
pub fn google_drive_create_project(state: State<'_, AppState>) -> Result<ProjectInfoDto, ErroApp> {
    ensure_enabled(&state)?;
    if get_api_key(REFRESH_TOKEN_KEY).is_err() {
        return Err(api_error(
            "Conecte sua conta Google antes de adicionar o Drive como projeto.",
        ));
    }
    let store = bloquear(&state.store)?;
    let account = store
        .setting(ACCOUNT_SETTING)
        .map_err(ErroApp::interno)?
        .filter(|email| !email.trim().is_empty())
        .ok_or_else(|| api_error("Não foi possível identificar a conta Google conectada."))?;
    let project = ProjectInfoDto {
        name: format!("Google Drive · {account}"),
        root: format!("google-drive://{}", encode(&account)),
        kind: "google-drive".to_owned(),
        git_config: None,
        appearance: None,
    };
    let mut recent: Vec<ProjectInfoDto> = match store
        .setting(RECENT_PROJECTS_KEY)
        .map_err(ErroApp::interno)?
    {
        Some(json) => serde_json::from_str(&json).map_err(ErroApp::interno)?,
        None => Vec::new(),
    };
    if let Some(index) = recent.iter().position(|item| item.root == project.root) {
        recent.remove(index);
    }
    recent.insert(0, project.clone());
    recent.truncate(MAX_RECENT_PROJECTS);
    store
        .set_setting(
            RECENT_PROJECTS_KEY,
            &serde_json::to_string(&recent).map_err(ErroApp::interno)?,
        )
        .map_err(ErroApp::interno)?;
    Ok(project)
}

#[tauri::command]
pub async fn google_docs_list(
    state: State<'_, AppState>,
) -> Result<Vec<GoogleDocSummary>, ErroApp> {
    let token = access_token(&state).await?;
    let response = reqwest::Client::new()
        .get("https://www.googleapis.com/drive/v3/files")
        .bearer_auth(token)
        .query(&[
            (
                "q",
                "mimeType='application/vnd.google-apps.document' and trashed=false",
            ),
            ("orderBy", "modifiedTime desc"),
            ("pageSize", "100"),
            ("fields", "files(id,name,modifiedTime,webViewLink)"),
        ])
        .send()
        .await
        .map_err(ErroApp::interno)?;
    let value: Value = response.json().await.map_err(ErroApp::interno)?;
    if value.get("error").is_some() {
        return Err(api_error(google_error(&value)));
    }
    serde_json::from_value(value.get("files").cloned().unwrap_or_else(|| json!([])))
        .map_err(ErroApp::interno)
}

#[tauri::command]
pub async fn google_docs_read(state: State<'_, AppState>, id: String) -> Result<String, ErroApp> {
    let token = access_token(&state).await?;
    let response = reqwest::Client::new()
        .get(format!(
            "https://docs.googleapis.com/v1/documents/{}",
            encode(&id)
        ))
        .bearer_auth(token)
        .send()
        .await
        .map_err(ErroApp::interno)?;
    let doc: Value = response.json().await.map_err(ErroApp::interno)?;
    if doc.get("error").is_some() {
        return Err(api_error(google_error(&doc)));
    }
    let mut text = String::new();
    collect_document_text(&doc["body"]["content"], &mut text);
    Ok(text)
}

async fn access_token(state: &AppState) -> Result<String, ErroApp> {
    ensure_enabled_ref(state)?;
    let refresh = get_api_key(REFRESH_TOKEN_KEY)
        .map_err(|_| api_error("Conecte sua conta Google para usar o Docs."))?;
    let client_id = client_id(state)?;
    let response = reqwest::Client::new()
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("client_id", client_id.as_str()),
            ("refresh_token", refresh.as_str()),
            ("grant_type", "refresh_token"),
        ])
        .send()
        .await
        .map_err(ErroApp::interno)?;
    let token: Value = response.json().await.map_err(ErroApp::interno)?;
    token
        .get("access_token")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| api_error(google_error(&token)))
}

fn ensure_enabled(state: &AppState) -> Result<(), ErroApp> {
    ensure_enabled_ref(state)
}

fn ensure_enabled_ref(state: &AppState) -> Result<(), ErroApp> {
    let enabled = bloquear(&state.store)?
        .setting(ENABLED_SETTING)
        .map_err(ErroApp::interno)?
        .is_some_and(|value| value == "true");
    if enabled {
        Ok(())
    } else {
        Err(api_error(
            "O plugin Google Drive está desativado. Ative-o em Configurações > Plugins.",
        ))
    }
}

fn collect_document_text(content: &Value, output: &mut String) {
    let Some(items) = content.as_array() else {
        return;
    };
    for item in items {
        if let Some(elements) = item
            .get("paragraph")
            .and_then(|p| p.get("elements"))
            .and_then(Value::as_array)
        {
            for element in elements {
                if let Some(value) = element
                    .get("textRun")
                    .and_then(|run| run.get("content"))
                    .and_then(Value::as_str)
                {
                    output.push_str(value);
                }
            }
        }
        if let Some(table) = item
            .get("table")
            .and_then(|t| t.get("tableRows"))
            .and_then(Value::as_array)
        {
            for row in table {
                if let Some(cells) = row.get("tableCells").and_then(Value::as_array) {
                    for cell in cells {
                        collect_document_text(&cell["content"], output);
                    }
                }
            }
        }
    }
}

fn google_error(value: &Value) -> String {
    value
        .pointer("/error/message")
        .and_then(Value::as_str)
        .or_else(|| value.get("error").and_then(Value::as_str))
        .unwrap_or("Falha ao comunicar com o Google Docs.")
        .to_owned()
}

fn wait_for_oauth_callback(
    listener: TcpListener,
    expected_state: &str,
) -> Result<(String, String), ErroApp> {
    let deadline = Instant::now() + Duration::from_secs(300);
    while Instant::now() < deadline {
        match listener.accept() {
            Ok((mut stream, _)) => {
                let mut request = [0_u8; 8192];
                let count = stream.read(&mut request).map_err(ErroApp::interno)?;
                let line = String::from_utf8_lossy(&request[..count])
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_owned();
                let query = line
                    .split_whitespace()
                    .nth(1)
                    .and_then(|uri| uri.split_once('?').map(|(_, q)| q))
                    .unwrap_or("");
                let params = query
                    .split('&')
                    .filter_map(|pair| pair.split_once('='))
                    .collect::<std::collections::HashMap<_, _>>();
                let code = params.get("code").copied().ok_or_else(|| {
                    api_error("O login do Google foi cancelado ou retornou um erro.")
                })?;
                let state = params.get("state").copied().unwrap_or_default();
                let page = "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<!doctype html><meta charset=utf-8><title>Agork</title><p>Conta conectada. Você pode voltar ao Agork.</p>";
                let _ = stream.write_all(page.as_bytes());
                if state != expected_state {
                    return Err(api_error(
                        "A validação de segurança do login do Google falhou.",
                    ));
                }
                return Ok((code.to_owned(), state.to_owned()));
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100))
            }
            Err(error) => return Err(ErroApp::interno(error)),
        }
    }
    Err(api_error("O login do Google expirou. Tente novamente."))
}

fn open_system_browser(url: &str) -> Result<(), ErroApp> {
    #[cfg(target_os = "macos")]
    let result = Command::new("open").arg(url).spawn();
    #[cfg(target_os = "linux")]
    let result = Command::new("xdg-open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    let result = Command::new("cmd").args(["/C", "start", "", url]).spawn();
    result.map(|_| ()).map_err(|error| {
        api_error(format!(
            "Não foi possível abrir o navegador do sistema: {error}"
        ))
    })
}

fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

fn base64_url(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut output = String::new();
    for chunk in bytes.chunks(3) {
        let a = chunk[0] as usize;
        let b = *chunk.get(1).unwrap_or(&0) as usize;
        let c = *chunk.get(2).unwrap_or(&0) as usize;
        output.push(TABLE[a >> 2] as char);
        output.push(TABLE[((a & 3) << 4) | (b >> 4)] as char);
        if chunk.len() > 1 {
            output.push(TABLE[((b & 15) << 2) | (c >> 6)] as char);
        }
        if chunk.len() > 2 {
            output.push(TABLE[c & 63] as char);
        }
    }
    output
}
