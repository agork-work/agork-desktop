//! Autenticação na conta do `agork-server` e registro de dispositivo (#114).

use std::fmt;

use agork_store::{delete_api_key, get_api_key, set_api_key};
use serde::{Deserialize, Serialize};

pub const CLOUD_TOKEN_SECRET_KEY: &str = "agork-cloud:token";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudAccountStatus {
    pub connected: bool,
    pub server_url: String,
    pub account_email: Option<String>,
    pub device_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudDeviceCodeStart {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudSession {
    pub access_token: String,
    pub account_email: Option<String>,
    pub device_id: Option<String>,
}

#[derive(Debug)]
pub struct CloudAuthError(pub String);

impl fmt::Display for CloudAuthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CloudAuthError {}

pub fn save_cloud_token(token: &str) -> Result<(), CloudAuthError> {
    set_api_key(CLOUD_TOKEN_SECRET_KEY, token.trim())
        .map_err(|e| CloudAuthError(format!("falha ao salvar token no cofre: {e}")))
}

pub fn load_cloud_token() -> Option<String> {
    get_api_key(CLOUD_TOKEN_SECRET_KEY)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn clear_cloud_token() -> Result<(), CloudAuthError> {
    delete_api_key(CLOUD_TOKEN_SECRET_KEY)
        .map_err(|e| CloudAuthError(format!("falha ao remover token do cofre: {e}")))
}

pub async fn start_device_login(server_url: &str) -> Result<CloudDeviceCodeStart, CloudAuthError> {
    let base = server_url.trim().trim_end_matches('/');
    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{base}/api/auth/device/start"))
        .send()
        .await
        .map_err(|e| CloudAuthError(format!("erro ao iniciar login no agork-server: {e}")))?;
    if !resp.status().is_success() {
        return Err(CloudAuthError(format!(
            "agork-server retornou HTTP {} ao iniciar login.",
            resp.status().as_u16()
        )));
    }
    resp.json::<CloudDeviceCodeStart>()
        .await
        .map_err(|e| CloudAuthError(format!("resposta inválida do agork-server: {e}")))
}

/// Consulta se o código de dispositivo já foi aprovado na web. Devolve a sessão quando aprovado.
pub async fn poll_device_login(
    server_url: &str,
    device_code: &str,
) -> Result<Option<CloudSession>, CloudAuthError> {
    let base = server_url.trim().trim_end_matches('/');
    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{base}/api/auth/device/poll"))
        .json(&serde_json::json!({ "deviceCode": device_code }))
        .send()
        .await
        .map_err(|e| CloudAuthError(format!("erro ao consultar aprovação do login: {e}")))?;
    // 202/428: ainda aguardando aprovação na web.
    if resp.status().as_u16() == 202 || resp.status().as_u16() == 428 {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(CloudAuthError(format!(
            "agork-server retornou HTTP {} ao consultar o login.",
            resp.status().as_u16()
        )));
    }
    let session = resp
        .json::<CloudSession>()
        .await
        .map_err(|e| CloudAuthError(format!("resposta inválida do login: {e}")))?;
    Ok(Some(session))
}

pub async fn register_device(
    server_url: &str,
    token: &str,
    device_name: &str,
    platform: &str,
) -> Result<String, CloudAuthError> {
    let base = server_url.trim().trim_end_matches('/');
    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{base}/api/devices/register"))
        .bearer_auth(token)
        .json(&serde_json::json!({
            "name": device_name,
            "platform": platform,
        }))
        .send()
        .await
        .map_err(|e| CloudAuthError(format!("erro ao registrar dispositivo: {e}")))?;
    if !resp.status().is_success() {
        return Err(CloudAuthError(format!(
            "agork-server retornou HTTP {} ao registrar dispositivo.",
            resp.status().as_u16()
        )));
    }
    let val: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| CloudAuthError(format!("resposta inválida ao registrar dispositivo: {e}")))?;
    Ok(val
        .get("id")
        .or_else(|| val.get("deviceId"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("registered")
        .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_device_code_and_session_roundtrip() {
        let start_json = r#"{
            "deviceCode": "dev-123",
            "userCode": "ABCD-1234",
            "verificationUri": "https://agork.example/device",
            "expiresIn": 600,
            "interval": 5
        }"#;
        let parsed: CloudDeviceCodeStart =
            serde_json::from_str(start_json).expect("deserializa start");
        assert_eq!(parsed.device_code, "dev-123");
        assert_eq!(parsed.user_code, "ABCD-1234");
        assert_eq!(parsed.interval, 5);

        let session_json = r#"{
            "accessToken": "tok-xyz",
            "accountEmail": "dev@agork.work",
            "deviceId": "mac-01"
        }"#;
        let session: CloudSession =
            serde_json::from_str(session_json).expect("deserializa session");
        assert_eq!(session.access_token, "tok-xyz");
        assert_eq!(session.account_email.as_deref(), Some("dev@agork.work"));
        assert_eq!(session.device_id.as_deref(), Some("mac-01"));
    }
}
