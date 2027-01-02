//! Comandos Tauri de Artifacts HTML por projeto (#181).

use super::*;
use agork_store::{ArtifactRecord, ArtifactVersionRecord};
use std::time::{SystemTime, UNIX_EPOCH};

fn artifacts_base_dir() -> PathBuf {
    crate::state::pasta_do_agork()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("artifacts")
}

fn hash_content(html: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in html.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[tauri::command]
pub fn list_artifacts(
    state: State<'_, AppState>,
    project_root: String,
) -> Result<Vec<ArtifactRecord>, ErroApp> {
    let store = bloquear(&state.store)?;
    store.list_artifacts(&project_root).map_err(erro_interno)
}

#[tauri::command]
pub fn create_artifact(
    state: State<'_, AppState>,
    project_root: String,
    title: String,
    description: Option<String>,
    instructions: Option<String>,
    html: String,
) -> Result<ArtifactRecord, ErroApp> {
    let title = title.trim().to_string();
    if title.is_empty() {
        return Err(ErroApp::new(
            "artifacts.title_empty",
            "informe um título para o artifact",
        ));
    }
    let now = now_unix();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let id = format!("art-{nanos:x}");
    let version_dir = artifacts_base_dir().join(&id).join("v1");
    fs::create_dir_all(&version_dir).map_err(erro_interno)?;
    fs::write(version_dir.join("index.html"), html.as_bytes()).map_err(erro_interno)?;

    let artifact = ArtifactRecord {
        id: id.clone(),
        project_root,
        kind: "user".to_string(),
        title,
        description: description.unwrap_or_default(),
        current_version: 1,
        theme_mode: "app".to_string(),
        instructions: instructions.unwrap_or_default(),
        agent_id: None,
        thread_id: None,
        created_at: now,
        updated_at: now,
        deleted_at: None,
    };
    let version = ArtifactVersionRecord {
        artifact_id: id,
        version: 1,
        content_hash: hash_content(&html),
        size: html.len() as i64,
        source: "create".to_string(),
        run_id: None,
        created_at: now,
    };
    let store = bloquear(&state.store)?;
    store
        .create_artifact(&artifact, &version)
        .map_err(erro_interno)?;
    Ok(artifact)
}

#[tauri::command]
pub fn get_artifact_html(
    state: State<'_, AppState>,
    artifact_id: String,
) -> Result<String, ErroApp> {
    let store = bloquear(&state.store)?;
    let artifact = store
        .get_artifact(&artifact_id)
        .map_err(erro_interno)?
        .ok_or_else(|| ErroApp::new("artifacts.not_found", "artifact não encontrado"))?;
    let path = artifacts_base_dir()
        .join(&artifact.id)
        .join(format!("v{}", artifact.current_version))
        .join("index.html");
    fs::read_to_string(&path).map_err(erro_interno)
}

#[tauri::command]
pub fn delete_artifact(state: State<'_, AppState>, artifact_id: String) -> Result<(), ErroApp> {
    let store = bloquear(&state.store)?;
    store.delete_artifact(&artifact_id).map_err(erro_interno)
}
