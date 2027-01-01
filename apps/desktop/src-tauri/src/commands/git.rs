//! Comandos de Git: dependências, autenticação, status, branch, commit e push.

use super::*;

/// Verifica as duas ferramentas usadas pela aba Git e prepara um comando adequado ao sistema.
#[tauri::command]
pub async fn git_dependency_statuses() -> Vec<GitDependencyStatusDto> {
    tauri::async_runtime::spawn_blocking(|| {
        ["git", "gh"]
            .into_iter()
            .map(|executable| {
                let path = find_executable(executable, Tool::Codex).ok();
                let version_output = path
                    .as_ref()
                    .and_then(|path| Command::new(path).arg("--version").output().ok());
                let version = version_output
                    .as_ref()
                    .filter(|output| output.status.success())
                    .map(|output| {
                        let text = String::from_utf8_lossy(&output.stdout);
                        text.lines().next().unwrap_or_default().trim().to_owned()
                    })
                    .filter(|text| !text.is_empty());
                let auth_output = (executable == "gh")
                    .then(|| {
                        path.as_ref().and_then(|path| {
                            Command::new(path)
                                .args(["auth", "status", "--hostname", "github.com"])
                                .output()
                                .ok()
                        })
                    })
                    .flatten();
                let account = auth_output.as_ref().and_then(|output| {
                    if !output.status.success() {
                        return None;
                    }
                    String::from_utf8_lossy(&output.stdout)
                        .lines()
                        .find(|line| line.contains("account "))
                        .map(str::trim)
                        .map(str::to_owned)
                });
                GitDependencyStatusDto {
                    executable: executable.to_owned(),
                    installed: path.is_some(),
                    version,
                    install_command: if path.is_none() {
                        comando_instalacao_git(executable)
                    } else {
                        None
                    },
                    authenticated: (executable == "gh").then(|| {
                        auth_output
                            .as_ref()
                            .is_some_and(|output| output.status.success())
                    }),
                    account,
                }
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
pub fn git_auth_config(state: State<'_, AppState>) -> Result<GitAuthConfigDto, ErroApp> {
    let store = bloquear(&state.store)?;
    let Some(json) = store
        .setting(CHAVE_CONFIG_AUTENTICACAO_GIT)
        .map_err(erro_interno)?
    else {
        return Ok(git_auth_config_with_ssh_profiles(
            GitAuthConfigDto::default(),
        ));
    };
    let config = serde_json::from_str(&json).map_err(erro_interno)?;
    Ok(git_auth_config_with_ssh_profiles(config))
}

#[tauri::command]
pub fn save_git_auth_config(
    state: State<'_, AppState>,
    mut config: GitAuthConfigDto,
) -> Result<GitAuthConfigDto, ErroApp> {
    if !matches!(config.git_protocol.as_str(), "ssh" | "https")
        || !matches!(config.github_protocol.as_str(), "ssh" | "https")
    {
        return Err(ErroApp::new(
            "git.auth_protocol_invalid",
            "o protocolo de autenticação deve ser SSH ou HTTPS",
        ));
    }
    config.ssh_key_path = config
        .ssh_key_path
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(|path| {
            let caminho = expandir_caminho_home(path);
            if !caminho.is_absolute()
                || !caminho.is_file()
                || caminho
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("pub"))
                || path.chars().any(char::is_control)
            {
                return Err(ErroApp::new(
                    "git.ssh_key_invalid",
                    "selecione um arquivo de chave SSH privado existente",
                ));
            }
            caminho
                .canonicalize()
                .map(|path| path.display().to_string())
                .map_err(erro_interno)
        })
        .transpose()?;
    let mut stored_config = config.clone();
    stored_config.ssh_profiles.clear();
    let json = serde_json::to_string(&stored_config).map_err(erro_interno)?;
    bloquear(&state.store)?
        .set_setting(CHAVE_CONFIG_AUTENTICACAO_GIT, &json)
        .map_err(erro_interno)?;
    Ok(git_auth_config_with_ssh_profiles(config))
}

/// Abre o seletor de chave sem copiar nem ler o conteúdo do arquivo privado.
#[tauri::command]
pub async fn pick_ssh_private_key(app: AppHandle) -> Result<Option<Vec<String>>, ErroApp> {
    let (sender, receiver) = std::sync::mpsc::channel();
    app.dialog().file().pick_files(move |files| {
        let result = files
            .map(|files| {
                files
                    .into_iter()
                    .map(|file| file.into_path().map_err(erro_interno))
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose();
        let _ = sender.send(result);
    });
    let path = tauri::async_runtime::spawn_blocking(move || receiver.recv())
        .await
        .map_err(erro_interno)?
        .map_err(erro_interno)??;
    let Some(paths) = path else {
        return Ok(None);
    };
    let mut paths = paths;
    paths.retain(|path| {
        path.is_file()
            && !path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("pub"))
    });
    if paths.is_empty() {
        return Err(ErroApp::new(
            "git.ssh_key_invalid",
            "selecione pelo menos um arquivo de chave SSH privada",
        ));
    }
    Ok(Some(
        paths
            .into_iter()
            .map(|path| path.display().to_string())
            .collect(),
    ))
}

#[tauri::command]
pub async fn git_repository_status(
    state: State<'_, AppState>,
    repo_path: Option<String>,
) -> Result<GitRepositoryStatusDto, ErroApp> {
    let root = repositorio_git(&state, repo_path.as_deref())?;
    tauri::async_runtime::spawn_blocking(move || git_status_no_bloqueante(&root))
        .await
        .map_err(erro_interno)?
}

#[tauri::command]
pub async fn git_repository_history(
    state: State<'_, AppState>,
    repo_path: Option<String>,
) -> Result<GitHistoryDto, ErroApp> {
    let root = repositorio_git(&state, repo_path.as_deref())?;
    tauri::async_runtime::spawn_blocking(move || carregar_historico_git(&root))
        .await
        .map_err(erro_interno)?
}

#[tauri::command]
pub async fn git_create_branch(
    state: State<'_, AppState>,
    name: String,
    repo_path: Option<String>,
) -> Result<GitActionResultDto, ErroApp> {
    let root = repositorio_git(&state, repo_path.as_deref())?;
    tauri::async_runtime::spawn_blocking(move || criar_branch_no_repo(root, name))
        .await
        .map_err(erro_interno)?
}

fn criar_branch_no_repo(root: RepositorioGit, name: String) -> Result<GitActionResultDto, ErroApp> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ErroApp::new(
            "git.branch_name_empty",
            "informe o nome da nova branch",
        ));
    }
    let validation = executar_git(&root, &["check-ref-format", "--branch", name])?;
    if !validation.status.success() {
        return Err(ErroApp::new(
            "git.branch_name_invalid",
            "o nome da branch não é válido",
        ));
    }
    let output = executar_git(&root, &["switch", "-c", name])?;
    if !output.status.success() {
        return Err(erro_git(&output));
    }
    Ok(GitActionResultDto {
        message: String::from_utf8_lossy(&output.stdout).trim().to_owned(),
        status: git_status_no_bloqueante(&root)?,
    })
}

#[tauri::command]
pub async fn git_commit_changes(
    state: State<'_, AppState>,
    message: String,
    repo_path: Option<String>,
) -> Result<GitActionResultDto, ErroApp> {
    let root = repositorio_git(&state, repo_path.as_deref())?;
    tauri::async_runtime::spawn_blocking(move || commitar_no_repo(root, message))
        .await
        .map_err(erro_interno)?
}

fn commitar_no_repo(root: RepositorioGit, message: String) -> Result<GitActionResultDto, ErroApp> {
    let message = message.trim();
    if message.is_empty() {
        return Err(ErroApp::new(
            "git.commit_message_empty",
            "informe a mensagem do commit",
        ));
    }
    let status = git_status_no_bloqueante(&root)?;
    if status.changes.is_empty() {
        return Err(ErroApp::new(
            "git.nothing_to_commit",
            "não há alterações para commitar",
        ));
    }
    let add = executar_git(&root, &["add", "--all"])?;
    if !add.status.success() {
        return Err(erro_git(&add));
    }
    let commit = executar_git(&root, &["commit", "-m", message])?;
    if !commit.status.success() {
        return Err(erro_git(&commit));
    }
    Ok(GitActionResultDto {
        message: String::from_utf8_lossy(&commit.stdout).trim().to_owned(),
        status: git_status_no_bloqueante(&root)?,
    })
}

#[tauri::command]
pub async fn git_push(
    state: State<'_, AppState>,
    repo_path: Option<String>,
) -> Result<GitActionResultDto, ErroApp> {
    let root = repositorio_git(&state, repo_path.as_deref())?;
    tauri::async_runtime::spawn_blocking(move || enviar_no_repo(root))
        .await
        .map_err(erro_interno)?
}

fn enviar_no_repo(root: RepositorioGit) -> Result<GitActionResultDto, ErroApp> {
    let status = git_status_no_bloqueante(&root)?;
    if status.branch.is_empty() {
        return Err(ErroApp::new(
            "git.detached_head",
            "crie ou selecione uma branch antes de fazer push",
        ));
    }
    let output = if status.has_upstream {
        executar_git(&root, &["push"])?
    } else {
        executar_git(&root, &["push", "--set-upstream", "origin", &status.branch])?
    };
    if !output.status.success() {
        return Err(erro_git(&output));
    }
    let message = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    Ok(GitActionResultDto {
        message,
        status: git_status_no_bloqueante(&root)?,
    })
}

#[cfg(test)]
mod git_actions_tests {
    use super::*;

    fn git_at(path: &std::path::Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .current_dir(path)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    #[test]
    fn branch_commit_and_push_only_touch_selected_temporary_repository() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let selected = root.join("selected");
        let other = root.join("other");
        let remote = root.join("remote.git");
        for dir in [&selected, &other, &remote] {
            std::fs::create_dir(dir).unwrap();
        }
        git_at(&remote, &["init", "--bare"]);
        let hooks = root.join("empty-hooks");
        std::fs::create_dir(&hooks).unwrap();
        git_at(
            &remote,
            &["config", "core.hooksPath", hooks.to_str().unwrap()],
        );
        for dir in [&selected, &other] {
            git_at(dir, &["init"]);
            git_at(dir, &["config", "core.hooksPath", hooks.to_str().unwrap()]);
            git_at(dir, &["config", "commit.gpgsign", "false"]);
            git_at(dir, &["config", "user.name", "Agork test"]);
            git_at(dir, &["config", "user.email", "test@example.invalid"]);
            std::fs::write(dir.join("file.txt"), "initial").unwrap();
            git_at(dir, &["add", "."]);
            git_at(dir, &["commit", "-m", "initial"]);
        }
        git_at(
            &selected,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        let other_head = git_at(&other, &["rev-parse", "HEAD"]);
        let repo = || RepositorioGit {
            projeto: root.to_path_buf(),
            pasta: selected.clone(),
        };
        assert!(criar_branch_no_repo(repo(), "../invalid".into()).is_err());
        criar_branch_no_repo(repo(), "feature/test".into()).unwrap();
        std::fs::write(selected.join("file.txt"), "changed").unwrap();
        commitar_no_repo(repo(), "test change".into()).unwrap();
        enviar_no_repo(repo()).unwrap();
        assert_eq!(
            git_at(&selected, &["branch", "--show-current"]),
            "feature/test"
        );
        assert_eq!(
            git_at(&selected, &["rev-parse", "HEAD"]),
            git_at(&remote, &["rev-parse", "refs/heads/feature/test"])
        );
        assert_eq!(git_at(&other, &["rev-parse", "HEAD"]), other_head);
        assert!(git_at(&other, &["status", "--porcelain"]).is_empty());
    }
}
