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
        let requested = changes
            .first()
            .and_then(|change| change.workspace_root.as_deref());
        if changes
            .iter()
            .any(|change| change.workspace_root.as_deref() != requested)
        {
            return Err(ErroApp::new(
                "files.io",
                "a restauração contém mais de uma pasta de trabalho",
            ));
        }
        let root = match requested {
            Some(path) => crate::run::run_snapshots::registered_worktree(
                &projeto.root,
                std::path::Path::new(path),
            )
            .map_err(|error| ErroApp::new("files.io", error))?,
            None => projeto.root.clone(),
        };
        let _workspace = crate::run::run_snapshots::WorkspaceLease::try_acquire(&root)
            .map_err(|e| ErroApp::new("files.workspace_busy", e))?;
        let mut paths = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for change in &changes {
            let path = if requested.is_some() {
                let relative = std::path::Path::new(&change.path);
                if relative.as_os_str().is_empty()
                    || !relative
                        .components()
                        .all(|part| matches!(part, std::path::Component::Normal(_)))
                {
                    return Err(ErroApp::new("files.io", "caminho de arquivo inválido"));
                }
                root.join(relative)
            } else {
                projeto.resolve(&change.path).map_err(ErroApp::from)?
            };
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
                .starts_with(&root)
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
            if !seen.insert(path.clone()) {
                return Err(ErroApp::new("files.io", "arquivo repetido na restauração"));
            }
            conferir_versao_para_restauracao(&path, change)?;
            paths.push(path);
        }
        // Valida o conjunto inteiro antes de alterar qualquer arquivo.
        for (change, path) in changes.iter().zip(paths) {
            conferir_versao_para_restauracao(&path, change)?;
            let parent = path
                .parent()
                .ok_or_else(|| ErroApp::new("files.io", "caminho de arquivo inválido"))?;
            if change.original.is_some() {
                fs::create_dir_all(parent).map_err(erro_interno)?;
            }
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

fn conferir_versao_para_restauracao(
    path: &std::path::Path,
    change: &crate::run::FileChange,
) -> Result<(), ErroApp> {
    if change.redacted {
        return Err(ErroApp::new(
            "files.redacted",
            "não é possível restaurar uma alteração com valores ocultos",
        ));
    }
    if fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        return Err(ErroApp::new(
            "files.io",
            "não é possível restaurar por um link simbólico",
        ));
    }
    let current = match fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(erro_interno(error)),
    };
    if current.as_deref() != change.updated.as_deref().map(str::as_bytes) {
        return Err(ErroApp::new(
            "files.changed_since_run",
            format!("O arquivo {} mudou depois da execução. A restauração foi interrompida para preservar suas alterações.", change.path),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests_restauracao {
    use super::*;

    #[test]
    fn recusa_restauracao_quando_outra_execucao_alterou_arquivo() {
        let dir = std::env::temp_dir().join(format!("agork-restore-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("cria fixture");
        let path = dir.join("arquivo.txt");
        fs::write(&path, "primeira execução").expect("grava");
        let change = crate::run::FileChange {
            path: "arquivo.txt".into(),
            workspace_root: None,
            original: Some("original".into()),
            updated: Some("primeira execução".into()),
            additions: 1,
            deletions: 1,
            redacted: false,
        };
        assert!(conferir_versao_para_restauracao(&path, &change).is_ok());
        fs::write(&path, "segunda execução").expect("edita");
        assert_eq!(
            conferir_versao_para_restauracao(&path, &change)
                .unwrap_err()
                .code,
            "files.changed_since_run"
        );
        assert_eq!(fs::read_to_string(&path).expect("lê"), "segunda execução");
        fs::remove_dir_all(dir).expect("limpa fixture");
    }
}

#[tauri::command]
pub fn save_plan(state: State<'_, AppState>, content: String) -> Result<String, ErroApp> {
    com_projeto(&state, |projeto| files::gravar_plano(projeto, &content))
}
