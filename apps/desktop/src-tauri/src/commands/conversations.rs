//! Comandos de histórico de conversas do chat e dos projetos.

use super::*;

// ---------------------------------------------------------------------------------------------
// Perfil e padrões
// ---------------------------------------------------------------------------------------------

/// Restaura do disco as conversas independentes de projeto.
#[tauri::command]
pub fn load_chat_history() -> Result<serde_json::Value, ErroApp> {
    let Some(path) = arquivo_de_historico_de_chat() else {
        return Err(ErroApp::new(
            "history.load_failed",
            "HOME não está definido",
        ));
    };
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(erro_interno),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(serde_json::Value::Array(Vec::new()))
        }
        Err(error) => Err(erro_interno(error)),
    }
}

/// Persiste o histórico completo por gravação atômica para evitar arquivos parciais.
#[tauri::command]
pub async fn save_chat_history(history: serde_json::Value) -> Result<(), ErroApp> {
    if !history.is_array() {
        return Err(ErroApp::new(
            "history.save_failed",
            "formato de histórico inválido",
        ));
    }
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = arquivo_de_historico_de_chat() else {
            return Err(ErroApp::new(
                "history.save_failed",
                "HOME não está definido",
            ));
        };
        let parent = path
            .parent()
            .ok_or_else(|| ErroApp::new("history.save_failed", "caminho inválido"))?;
        fs::create_dir_all(parent).map_err(erro_interno)?;
        let temporary = parent.join("chat-history.json.tmp");
        let bytes = serde_json::to_vec(&history).map_err(erro_interno)?;
        fs::write(&temporary, bytes).map_err(erro_interno)?;
        fs::rename(&temporary, &path).map_err(erro_interno)
    })
    .await
    .map_err(erro_interno)?
}

/// Restaura do disco o histórico de mensagens de um projeto (compartilhado entre dev e produção).
#[tauri::command]
pub async fn load_project_messages(root: String) -> Result<serde_json::Value, ErroApp> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = arquivo_de_historico_de_projeto(&root) else {
            return Err(ErroApp::new(
                "history.load_failed",
                "HOME não está definido",
            ));
        };
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(erro_interno),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Ok(serde_json::Value::Array(Vec::new()))
            }
            Err(error) => Err(erro_interno(error)),
        }
    })
    .await
    .map_err(erro_interno)?
}

/// Persiste o histórico de mensagens de um projeto por gravação atômica em `~/.agork/project-chats/`.
#[tauri::command]
pub async fn save_project_messages(
    root: String,
    messages: serde_json::Value,
) -> Result<(), ErroApp> {
    if !messages.is_array() {
        return Err(ErroApp::new(
            "history.save_failed",
            "formato de histórico inválido",
        ));
    }
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = arquivo_de_historico_de_projeto(&root) else {
            return Err(ErroApp::new(
                "history.save_failed",
                "HOME não está definido",
            ));
        };
        let parent = path
            .parent()
            .ok_or_else(|| ErroApp::new("history.save_failed", "caminho inválido"))?;
        fs::create_dir_all(parent).map_err(erro_interno)?;
        let temporary = path.with_extension("json.tmp");
        let bytes = serde_json::to_vec(&messages).map_err(erro_interno)?;
        fs::write(&temporary, bytes).map_err(erro_interno)?;
        fs::rename(&temporary, &path).map_err(erro_interno)
    })
    .await
    .map_err(erro_interno)?
}
