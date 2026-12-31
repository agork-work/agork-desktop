//! Comandos de leitura e escrita de arquivos e imagens do projeto e do chat.

use super::*;

#[tauri::command]
pub fn list_dir(state: State<'_, AppState>, path: String) -> Result<Vec<FileEntryDto>, ErroApp> {
    com_projeto(&state, |projeto| files::listar_pasta(projeto, &path))
}

#[tauri::command]
pub async fn list_chat_images() -> Result<Vec<FileEntryDto>, ErroApp> {
    tauri::async_runtime::spawn_blocking(files::listar_imagens_de_chat)
        .await
        .map_err(erro_interno)?
}

#[tauri::command]
pub fn read_project_image(state: State<'_, AppState>, path: String) -> Result<Vec<u8>, ErroApp> {
    com_projeto(&state, |projeto| files::ler_imagem(projeto, &path))
}

#[tauri::command]
pub fn read_chat_image(state: State<'_, AppState>, path: String) -> Result<Vec<u8>, ErroApp> {
    let projeto = bloquear(&state.project)?;
    match files::ler_imagem_de_resposta(
        &path,
        projeto.as_ref().map(|project| project.root.as_path()),
    ) {
        Ok(bytes) => Ok(bytes),
        Err(_) => files::ler_imagem_de_chat(&path),
    }
}

#[tauri::command]
pub fn read_file(state: State<'_, AppState>, path: String) -> Result<String, ErroApp> {
    if path.starts_with("@skills/") {
        return fs::read_to_string(resolver_skill_global(&path)?).map_err(erro_interno);
    }
    com_projeto(&state, |projeto| files::ler_arquivo(projeto, &path))
}

#[tauri::command]
pub fn write_file(
    state: State<'_, AppState>,
    path: String,
    content: String,
) -> Result<(), ErroApp> {
    if path.starts_with("@skills/") {
        return fs::write(resolver_skill_global(&path)?, content).map_err(erro_interno);
    }
    com_projeto(&state, |projeto| {
        files::gravar_arquivo(projeto, &path, &content)
    })
}

#[tauri::command]
pub fn restore_files(
    state: State<'_, AppState>,
    changes: Vec<crate::run::FileChange>,
) -> Result<(), ErroApp> {
    com_projeto(&state, |projeto| {
        for change in &changes {
            let path = projeto.resolve(&change.path).map_err(ErroApp::from)?;
            let parent = path
                .parent()
                .ok_or_else(|| ErroApp::new("files.io", "caminho de arquivo inválido"))?;
            let mut ancestor = parent;
            while !ancestor.exists() {
                ancestor = ancestor
                    .parent()
                    .ok_or_else(|| ErroApp::new("files.io", "caminho de arquivo inválido"))?;
            }
            if !ancestor
                .canonicalize()
                .map_err(erro_interno)?
                .starts_with(&projeto.root)
            {
                return Err(ErroApp::new(
                    "files.io",
                    "o caminho sai da pasta do projeto",
                ));
            }
            if fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
                return Err(ErroApp::new(
                    "files.io",
                    "não é possível restaurar por um link simbólico",
                ));
            }
            fs::create_dir_all(parent).map_err(erro_interno)?;
            match &change.original {
                Some(content) => fs::write(path, content).map_err(erro_interno)?,
                None => match fs::remove_file(path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(erro_interno(error)),
                },
            }
        }
        Ok(())
    })
}

#[tauri::command]
pub fn save_plan(state: State<'_, AppState>, content: String) -> Result<String, ErroApp> {
    com_projeto(&state, |projeto| files::gravar_plano(projeto, &content))
}
