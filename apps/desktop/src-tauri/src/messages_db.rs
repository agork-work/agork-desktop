//! Comandos Tauri para persistência incremental de mensagens no SQLite e diffs por hash (#99, #100).

use agork_store::{ConversationRecord, MessageDiffContent, MessageDiffMeta, MessageRecord};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::erro::ErroApp;
use crate::state::{bloquear, AppState};

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn db_apply_conversation(
    conversation: ConversationRecord,
    messages: Vec<MessageRecord>,
    deleted: Vec<String>,
    migrate_only: bool,
    expected: Option<std::collections::BTreeMap<String, String>>,
    previous_order: Option<Vec<String>>,
    next_order: Option<Vec<String>>,
    expected_title: Option<String>,
    state: State<'_, AppState>,
) -> Result<bool, ErroApp> {
    state.ensure_writable_store()?;
    let mut store = bloquear(&state.store)?;
    store
        .apply_conversation_changes_guarded(
            &conversation,
            &messages,
            &deleted,
            migrate_only,
            expected.as_ref(),
            previous_order.as_deref().zip(next_order.as_deref()),
            expected_title.as_deref(),
        )
        .map_err(|e| match e {
            agork_store::StoreError::HistoryConflict => ErroApp::new(
                "messages_db.conflict",
                "Outra instância alterou esta conversa. Copie suas alterações pendentes antes de reabrir o histórico.",
            ),
            error => ErroApp::new("messages_db.save_failed", error.to_string()),
        })
}

#[tauri::command]
pub fn db_history_migrated(id: String, state: State<'_, AppState>) -> Result<bool, ErroApp> {
    let store = bloquear(&state.store)?;
    store
        .history_migrated(&id)
        .map_err(|e| ErroApp::new("messages_db.load_failed", e.to_string()))
}

#[tauri::command]
pub fn db_list_conversations(
    kind: String,
    state: State<'_, AppState>,
) -> Result<Vec<ConversationRecord>, ErroApp> {
    let store = bloquear(&state.store)?;
    store
        .list_conversations(Some(&kind))
        .map_err(|e| ErroApp::new("messages_db.load_failed", e.to_string()))
}

#[tauri::command]
pub fn db_delete_conversation(id: String, state: State<'_, AppState>) -> Result<(), ErroApp> {
    state.ensure_writable_store()?;
    let mut store = bloquear(&state.store)?;
    store
        .delete_conversation(&id)
        .map_err(|e| ErroApp::new("messages_db.save_failed", e.to_string()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDiffRefs {
    pub before_hash: Option<String>,
    pub after_hash: Option<String>,
}

#[tauri::command]
pub fn db_store_file_diff(
    before: Option<String>,
    after: Option<String>,
    state: State<'_, AppState>,
) -> Result<FileDiffRefs, ErroApp> {
    state.ensure_writable_store()?;
    let store = bloquear(&state.store)?;
    let save = |value: Option<&str>| {
        value
            .map(|s| store.save_content_blob(s))
            .transpose()
            .map_err(|e| ErroApp::new("messages_db.diff_save_failed", e.to_string()))
    };
    Ok(FileDiffRefs {
        before_hash: save(before.as_deref())?,
        after_hash: save(after.as_deref())?,
    })
}

#[tauri::command]
pub fn db_load_file_diff(
    refs: FileDiffRefs,
    state: State<'_, AppState>,
) -> Result<(Option<String>, Option<String>), ErroApp> {
    let store = bloquear(&state.store)?;
    let load = |hash: Option<&str>| -> Result<Option<String>, ErroApp> {
        let Some(hash) = hash else { return Ok(None) };
        store
            .get_content_blob(hash)
            .map_err(|e| ErroApp::new("messages_db.diff_load_failed", e.to_string()))?
            .map(Some)
            .ok_or_else(|| {
                ErroApp::new(
                    "messages_db.diff_load_failed",
                    "Conteúdo do diff não encontrado",
                )
            })
    };
    Ok((
        load(refs.before_hash.as_deref())?,
        load(refs.after_hash.as_deref())?,
    ))
}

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
