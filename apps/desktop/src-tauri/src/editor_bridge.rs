//! Ponte local entre o Agork e o Agork Editor.
//!
//! A ponte escuta apenas em loopback. O token efêmero é publicado em `~/.agork` com
//! permissão privada e substituído a cada inicialização do Agork.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Listener, Manager};

use crate::commands;
use crate::dto::AgentDto;
use crate::state::AppState;

const EVENTO_EXECUCAO: &str = "run-event";
const LIMITE_PEDIDO: u64 = 12 * 1024 * 1024;
const LIMITE_RESPOSTA: usize = 4 * 1024 * 1024;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BridgeManifest {
    port: u16,
    token: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BridgeRequest {
    token: String,
    action: String,
    agent_id: Option<String>,
    prompt: Option<String>,
    workspace_root: Option<String>,
    #[serde(default)]
    stream: bool,
}

/// Inicia o servidor em loopback e publica o endereço de sessão para o Agork Editor.
pub fn start(app: AppHandle) -> Result<(), String> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|error| error.to_string())?;
    let port = listener
        .local_addr()
        .map_err(|error| error.to_string())?
        .port();
    let token = uuid::Uuid::new_v4().to_string();
    let manifest_path = manifest_path()?;
    let manifest = BridgeManifest { port, token };
    write_manifest(&manifest_path, &manifest)?;

    std::thread::Builder::new()
        .name("agork-editor-bridge".into())
        .spawn(move || {
            for stream in listener.incoming() {
                match stream {
                    Ok(stream) => {
                        let app = app.clone();
                        let token = manifest.token.clone();
                        let _ = std::thread::Builder::new()
                            .name("agork-editor-bridge-request".into())
                            .spawn(move || handle_connection(app, token, stream));
                    }
                    Err(error) => eprintln!("agork: erro na ponte local: {error}"),
                }
            }
        })
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn manifest_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or_else(|| "HOME não está definido".to_owned())?;
    Ok(PathBuf::from(home).join(".agork/editor-bridge.json"))
}

fn write_manifest(path: &PathBuf, manifest: &BridgeManifest) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "caminho da ponte inválido".to_owned())?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let temporary = parent.join("editor-bridge.json.tmp");
    let serialized = serde_json::to_vec(manifest).map_err(|error| error.to_string())?;
    fs::write(&temporary, serialized).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&temporary, fs::Permissions::from_mode(0o600))
            .map_err(|error| error.to_string())?;
    }
    fs::rename(temporary, path).map_err(|error| error.to_string())
}

fn handle_connection(app: AppHandle, token: String, mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(620)));
    let mut bytes = Vec::new();
    let read_result = BufReader::new(&mut stream)
        .take(LIMITE_PEDIDO)
        .read_until(b'\n', &mut bytes);
    let response = match read_result {
        Ok(length) if length > 0 && length as u64 <= LIMITE_PEDIDO => {
            match serde_json::from_slice::<BridgeRequest>(&bytes) {
                Ok(request) if token_matches(&token, &request.token) => {
                    if request.action == "assist" && request.stream {
                        handle_stream_request(&app, request, &stream)
                    } else {
                        handle_request(&app, request)
                    }
                }
                Ok(_) => json!({ "ok": false, "error": "token da ponte inválido" }),
                Err(error) => json!({ "ok": false, "error": format!("pedido inválido: {error}") }),
            }
        }
        Ok(_) => json!({ "ok": false, "error": "pedido vazio ou muito grande" }),
        Err(error) => {
            json!({ "ok": false, "error": format!("não foi possível ler o pedido: {error}") })
        }
    };
    let mut response = serde_json::to_vec(&response).unwrap_or_else(|_| b"{\"ok\":false}".to_vec());
    response.push(b'\n');
    let _ = stream.write_all(&response);
}

fn token_matches(expected: &str, actual: &str) -> bool {
    expected.len() == actual.len()
        && expected
            .bytes()
            .zip(actual.bytes())
            .fold(0_u8, |difference, (left, right)| {
                difference | (left ^ right)
            })
            == 0
}

fn handle_request(app: &AppHandle, request: BridgeRequest) -> Value {
    match request.action.as_str() {
        "authorize" => request_editor_consent(app),
        "revoke" => match editor_bridge_set_consent(false) {
            Ok(()) => json!({ "ok": true }),
            Err(error) => json!({ "ok": false, "error": error }),
        },
        "agents" if editor_consent_granted() => list_agents(app),
        "agents" => {
            json!({ "ok": false, "error": "o Agork Editor ainda não tem autorização para acessar os agentes" })
        }
        "settings" if editor_settings_consent_granted() => editor_settings(app),
        "settings" => request_editor_settings_consent(app),
        "assist" if !editor_consent_granted() => {
            json!({ "ok": false, "error": "o Agork Editor ainda não tem autorização para acessar os agentes" })
        }
        "assist" => match (request.agent_id, request.prompt) {
            (Some(agent_id), Some(prompt)) => {
                run_assistance(app, agent_id, prompt, request.workspace_root, None)
            }
            _ => json!({ "ok": false, "error": "agente ou instrução ausente" }),
        },
        _ => json!({ "ok": false, "error": "ação desconhecida" }),
    }
}

fn handle_stream_request(app: &AppHandle, request: BridgeRequest, stream: &TcpStream) -> Value {
    if !editor_consent_granted() {
        return json!({ "ok": false, "error": "o Agork Editor ainda não tem autorização para acessar os agentes" });
    }
    let (Some(agent_id), Some(prompt)) = (request.agent_id, request.prompt) else {
        return json!({ "ok": false, "error": "agente ou instrução ausente" });
    };
    let Ok(writer) = stream.try_clone() else {
        return json!({ "ok": false, "error": "não foi possível iniciar a transmissão da resposta" });
    };
    run_assistance(
        app,
        agent_id,
        prompt,
        request.workspace_root,
        Some(Arc::new(Mutex::new(writer))),
    )
}

fn consent_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or_else(|| "HOME não está definido".to_owned())?;
    Ok(PathBuf::from(home).join(".agork/editor-bridge-consent"))
}

fn settings_consent_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or_else(|| "HOME não está definido".to_owned())?;
    Ok(PathBuf::from(home).join(".agork/editor-settings-consent"))
}

fn editor_consent_granted() -> bool {
    consent_path()
        .ok()
        .and_then(|path| fs::read_to_string(path).ok())
        .is_some_and(|value| value.trim() == "allowed")
}

#[tauri::command]
pub fn editor_bridge_set_consent(allowed: bool) -> Result<(), String> {
    let path = consent_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    fs::write(&path, if allowed { "allowed" } else { "denied" })
        .map_err(|error| error.to_string())?;
    if !allowed {
        if let Ok(settings_path) = settings_consent_path() {
            let _ = fs::write(settings_path, "denied");
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn editor_bridge_set_settings_consent(allowed: bool) -> Result<(), String> {
    let path = settings_consent_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    fs::write(&path, if allowed { "allowed" } else { "denied" })
        .map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn request_editor_consent(app: &AppHandle) -> Value {
    if let Ok(path) = consent_path() {
        let _ = fs::write(path, "pending");
    }
    let request_id = uuid::Uuid::new_v4().to_string();
    if app
        .emit("editor-access-request", json!({ "requestId": request_id }))
        .is_err()
    {
        return json!({ "ok": false, "error": "não foi possível mostrar o pedido de autorização no Agork" });
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(300);
    let mut next_reminder = std::time::Instant::now() + Duration::from_secs(2);
    while std::time::Instant::now() < deadline {
        if let Ok(path) = consent_path() {
            if let Ok(value) = fs::read_to_string(path) {
                match value.trim() {
                    "allowed" => return json!({ "ok": true, "authorized": true }),
                    "denied" => {
                        return json!({ "ok": false, "error": "o acesso do Agork Editor foi recusado" })
                    }
                    _ => {}
                }
            }
        }
        if std::time::Instant::now() >= next_reminder {
            let _ = app.emit("editor-access-request", json!({ "requestId": request_id }));
            next_reminder = std::time::Instant::now() + Duration::from_secs(2);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    json!({ "ok": false, "error": "o pedido de autorização expirou" })
}

fn editor_settings_consent_granted() -> bool {
    settings_consent_path()
        .ok()
        .and_then(|path| fs::read_to_string(path).ok())
        .is_some_and(|value| value.trim() == "allowed")
}

fn request_editor_settings_consent(app: &AppHandle) -> Value {
    let Ok(path) = settings_consent_path() else {
        return json!({ "ok": false, "error": "não foi possível solicitar autorização para as preferências" });
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(&path, "pending");
    let request_id = uuid::Uuid::new_v4().to_string();
    if app
        .emit(
            "editor-settings-access-request",
            json!({ "requestId": request_id }),
        )
        .is_err()
    {
        return json!({ "ok": false, "error": "não foi possível mostrar o pedido de autorização no Agork" });
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(300);
    let mut next_reminder = std::time::Instant::now() + Duration::from_secs(2);
    while std::time::Instant::now() < deadline {
        if let Ok(value) = fs::read_to_string(&path) {
            match value.trim() {
                "allowed" => return editor_settings(app),
                "denied" => {
                    return json!({ "ok": false, "error": "a importação das preferências do Agork foi recusada" })
                }
                _ => {}
            }
        }
        if std::time::Instant::now() >= next_reminder {
            let _ = app.emit(
                "editor-settings-access-request",
                json!({ "requestId": request_id }),
            );
            next_reminder = std::time::Instant::now() + Duration::from_secs(2);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    json!({ "ok": false, "error": "o pedido de autorização para importar preferências expirou" })
}

fn list_agents(app: &AppHandle) -> Value {
    let state = app.state::<AppState>();
    let Ok(store) = state.store.lock() else {
        return json!({ "ok": false, "error": "não foi possível acessar as configurações do Agork" });
    };
    match store.list_agents() {
        Ok(agents) => {
            let agents: Vec<AgentDto> = agents.iter().map(AgentDto::from).collect();
            json!({ "ok": true, "agents": agents })
        }
        Err(error) => json!({ "ok": false, "error": error.to_string() }),
    }
}

fn editor_settings(app: &AppHandle) -> Value {
    let state = app.state::<AppState>();
    let Ok(store) = state.store.lock() else {
        return json!({ "ok": false, "error": "não foi possível acessar as configurações do Agork" });
    };
    let profile = match store.profile() {
        Ok(profile) => profile,
        Err(error) => return json!({ "ok": false, "error": error.to_string() }),
    };
    let avatar = match store.setting("profile.avatar") {
        Ok(avatar) => avatar.unwrap_or_default(),
        Err(error) => return json!({ "ok": false, "error": error.to_string() }),
    };
    let preferences = store
        .setting("editor.preferences")
        .ok()
        .flatten()
        .and_then(|serialized| serde_json::from_str::<Value>(&serialized).ok())
        .unwrap_or_else(|| json!({}));
    json!({
        "ok": true,
        "settings": {
            "profileName": profile.name,
            "profileAvatar": avatar,
            "theme": preferences.get("theme").cloned().unwrap_or_else(|| json!("default")),
            "appFont": preferences.get("appFont").cloned().unwrap_or_else(|| json!("Fira Sans")),
            "appFontSize": preferences.get("appFontSize").cloned().unwrap_or_else(|| json!(14)),
            "terminalFont": preferences.get("terminalFont").cloned().unwrap_or_else(|| json!("Fira Mono")),
            "terminalFontSize": preferences.get("terminalFontSize").cloned().unwrap_or_else(|| json!(13))
        }
    })
}

fn run_assistance(
    app: &AppHandle,
    agent_id: String,
    prompt: String,
    workspace_root: Option<String>,
    stream_writer: Option<Arc<Mutex<TcpStream>>>,
) -> Value {
    if prompt.trim().is_empty() {
        return json!({ "ok": false, "error": "a instrução está vazia" });
    }
    let (sender, receiver) = mpsc::channel::<Value>();
    let response_text = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let accumulated = response_text.clone();
    let writer = stream_writer.clone();
    let listener = app.listen(EVENTO_EXECUCAO, move |event| {
        let Ok(value) = serde_json::from_str::<Value>(event.payload()) else {
            return;
        };
        match value.get("kind").and_then(Value::as_str) {
            Some("log") => {
                if let Some(text) = value.get("text").and_then(Value::as_str) {
                    let mut streamed = String::new();
                    if let Ok(mut output) = accumulated.lock() {
                        for character in text.chars() {
                            if output.len() + character.len_utf8() > LIMITE_RESPOSTA {
                                break;
                            }
                            output.push(character);
                            streamed.push(character);
                        }
                    }
                    if !streamed.is_empty() {
                        if let Some(writer) = &writer {
                            if let Ok(mut writer) = writer.lock() {
                                let mut chunk = serde_json::to_vec(
                                    &json!({ "type": "chunk", "text": streamed }),
                                )
                                .unwrap_or_default();
                                chunk.push(b'\n');
                                let _ = writer.write_all(&chunk);
                            }
                        }
                    }
                }
            }
            Some("done") => {
                let _ = sender.send(value);
            }
            _ => {}
        }
    });

    let state = app.state::<AppState>();
    let started = commands::start_run(
        app.clone(),
        state,
        prompt,
        Some(agent_id),
        true,
        true,
        Vec::new(),
        None,
        Some(uuid::Uuid::new_v4().to_string()),
        true,
        workspace_root,
    );
    if let Err(error) = started {
        app.unlisten(listener);
        return json!({ "ok": false, "error": error.to_string() });
    }

    let result = match receiver.recv_timeout(Duration::from_secs(600)) {
        Ok(event) if event.get("status").and_then(Value::as_str) == Some("completed") => {
            let text = response_text
                .lock()
                .map(|value| value.clone())
                .unwrap_or_default();
            json!({ "ok": true, "text": text })
        }
        Ok(event) => {
            json!({ "ok": false, "error": event.get("text").and_then(Value::as_str).unwrap_or("a execução do agente não foi concluída") })
        }
        Err(_) => json!({ "ok": false, "error": "o agente excedeu o tempo limite de 10 minutos" }),
    };
    app.unlisten(listener);
    result
}
