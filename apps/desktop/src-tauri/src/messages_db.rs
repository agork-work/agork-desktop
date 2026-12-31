//! Comandos Tauri para persistência incremental de mensagens no SQLite e diffs por hash (#99, #100).

use agork_store::{ConversationRecord, MessageDiffContent, MessageDiffMeta, MessageRecord};
use tauri::State;

use crate::erro::ErroApp;
use crate::state::{bloquear, AppState};

#[tauri::command]
pub fn db_upsert_conversation(
    conversation: ConversationRecord,
    state: State<'_, AppState>,
) -> Result<(), ErroApp> {
    state.ensure_writable_store()?;
    let store = bloquear(&state.store)?;
    store
        .upsert_conversation(&conversation)
        .map_err(|e| ErroApp::new("messages_db.save_failed", e.to_string()))
}

#[tauri::command]
pub fn db_upsert_message(
    message: MessageRecord,
    state: State<'_, AppState>,
) -> Result<(), ErroApp> {
    state.ensure_writable_store()?;
    let store = bloquear(&state.store)?;
    store
        .upsert_message(&message)
        .map_err(|e| ErroApp::new("messages_db.save_failed", e.to_string()))
}

#[tauri::command]
pub fn db_list_messages_page(
    conversation_id: String,
    before_seq: Option<i64>,
    limit: Option<usize>,
    state: State<'_, AppState>,
) -> Result<Vec<MessageRecord>, ErroApp> {
    let store = bloquear(&state.store)?;
    store
        .list_messages_page(&conversation_id, before_seq, limit.unwrap_or(50))
        .map_err(|e| ErroApp::new("messages_db.load_failed", e.to_string()))
}

#[tauri::command]
pub fn db_save_message_diff(
    message_id: String,
    file_path: String,
    before: Option<String>,
    after: Option<String>,
    state: State<'_, AppState>,
) -> Result<MessageDiffMeta, ErroApp> {
    state.ensure_writable_store()?;
    let store = bloquear(&state.store)?;
    store
        .save_message_diff(&message_id, &file_path, before.as_deref(), after.as_deref())
        .map_err(|e| ErroApp::new("messages_db.diff_save_failed", e.to_string()))
}

#[tauri::command]
pub fn db_list_message_diffs_meta(
    message_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<MessageDiffMeta>, ErroApp> {
    let store = bloquear(&state.store)?;
    store
        .list_message_diffs_meta(&message_id)
        .map_err(|e| ErroApp::new("messages_db.diff_load_failed", e.to_string()))
}

#[tauri::command]
pub fn db_get_message_diff(
    message_id: String,
    file_path: String,
    state: State<'_, AppState>,
) -> Result<Option<MessageDiffContent>, ErroApp> {
    let store = bloquear(&state.store)?;
    store
        .get_message_diff_content(&message_id, &file_path)
        .map_err(|e| ErroApp::new("messages_db.diff_load_failed", e.to_string()))
}
