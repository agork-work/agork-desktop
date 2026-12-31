//! Comandos de projetos: abrir, criar, listar e salvar configurações.

use super::*;

#[tauri::command]
pub fn save_project_settings(
    state: State<'_, AppState>,
    allow_local_disk_search: bool,
) -> Result<ProjectInfoDto, ErroApp> {
    let info = {
        let mut project = bloquear(&state.project)?;
        let project = project
            .as_mut()
            .ok_or_else(|| ErroApp::new("project.none_open", "abra um projeto primeiro"))?;
        project
            .save_settings(agork_core::ProjectSettings {
                allow_local_disk_search,
            })
            .map_err(ErroApp::from)?;
        info_do_projeto(project)
    };
    registrar_recente(&state, &info)?;
    Ok(info)
}

#[tauri::command]
pub fn save_project_appearance(
    state: State<'_, AppState>,
    appearance: Option<agork_core::ProjectAppearance>,
) -> Result<ProjectInfoDto, ErroApp> {
    let info = {
        let mut project = bloquear(&state.project)?;
        let project = project
            .as_mut()
            .ok_or_else(|| ErroApp::new("project.none_open", "abra um projeto primeiro"))?;
        if let Some(appearance) = appearance.as_ref() {
            if ![
                "folder",
                "code",
                "device",
                "globe",
                "database",
                "palette",
                "rocket",
                "briefcase",
            ]
            .contains(&appearance.icon.as_str())
            {
                return Err(ErroApp::new(
                    "project.appearance_icon_invalid",
                    "ícone de projeto inválido",
                ));
            }
            if ![
                "blue", "cyan", "grape", "green", "orange", "pink", "red", "teal", "violet",
                "yellow",
            ]
            .contains(&appearance.color.as_str())
            {
                return Err(ErroApp::new(
                    "project.appearance_color_invalid",
                    "cor de projeto inválida",
                ));
            }
        }
        project.save_appearance(appearance).map_err(ErroApp::from)?;
        info_do_projeto(project)
    };
    registrar_recente(&state, &info)?;
    Ok(info)
}

#[tauri::command]
pub fn save_project_git_config(
    state: State<'_, AppState>,
    mut config: Option<ProjectGitConfig>,
) -> Result<ProjectInfoDto, ErroApp> {
    let mut project = bloquear(&state.project)?;
    let project = project
        .as_mut()
        .ok_or_else(|| ErroApp::new("project.none_open", "abra um projeto primeiro"))?;
    if let Some(config) = config.as_mut() {
        if config
            .protocol
            .as_deref()
            .is_some_and(|protocol| !matches!(protocol, "ssh" | "https"))
        {
            return Err(ErroApp::new(
                "git.auth_protocol_invalid",
                "o protocolo de autenticação deve ser SSH ou HTTPS",
            ));
        }
        if config.ssh_host.as_ref().is_some_and(|host| {
            host.is_empty()
                || host.starts_with('-')
                || host.chars().any(|character| {
                    !(character.is_ascii_alphanumeric() || ".-_".contains(character))
                })
                || !carregar_perfis_ssh()
                    .iter()
                    .any(|profile| profile.host.as_str() == host)
        }) {
            return Err(ErroApp::new(
                "git.ssh_profile_invalid",
                "selecione um perfil SSH válido de ~/.ssh/config",
            ));
        }
        for key in &mut config.ssh_key_paths {
            let path = expandir_caminho_home(key);
            if !path.is_absolute()
                || !path.is_file()
                || path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("pub"))
                || key.chars().any(char::is_control)
            {
                return Err(ErroApp::new(
                    "git.ssh_key_invalid",
                    "selecione arquivos de chave SSH privada existentes",
                ));
            }
            *key = path
                .canonicalize()
                .map_err(erro_interno)?
                .display()
                .to_string();
        }
    }
    project.save_git_config(config).map_err(ErroApp::from)?;
    Ok(info_do_projeto(project))
}

#[tauri::command]
pub fn current_project(state: State<'_, AppState>) -> Result<Option<ProjectInfoDto>, ErroApp> {
    let projeto = bloquear(&state.project)?;
    Ok(projeto.as_ref().map(info_do_projeto))
}

/// Projetos recentes que ainda existem no disco, do mais recente para o mais antigo.
#[tauri::command]
pub async fn list_projects(state: State<'_, AppState>) -> Result<Vec<ProjectInfoDto>, ErroApp> {
    let (google_drive_enabled, recentes) = {
        let store = bloquear(&state.store)?;
        let google_drive_enabled = store
            .setting("plugins.google_drive.enabled")
            .map_err(erro_interno)?
            .is_some_and(|value| value == "true");
        let recentes = ler_recentes(&store)?;
        (google_drive_enabled, recentes)
    };
    tauri::async_runtime::spawn_blocking(move || {
        recentes
            .into_iter()
            .filter(|item| {
                if item.kind == "google-drive" {
                    google_drive_enabled
                } else {
                    Path::new(&item.root).is_dir()
                }
            })
            .collect()
    })
    .await
    .map_err(erro_interno)
}

/// Remove um projeto da lista de recentes sem apagar os arquivos do disco.
#[tauri::command]
pub fn remove_recent_project(state: State<'_, AppState>, path: String) -> Result<(), ErroApp> {
    let store = bloquear(&state.store)?;
    let mut lista = ler_recentes(&store)?;
    lista.retain(|item| item.root != path);
    let json = serde_json::to_string(&lista).map_err(erro_interno)?;
    store
        .set_setting(CHAVE_RECENTES, &json)
        .map_err(erro_interno)
}

#[tauri::command]
pub async fn open_project(
    state: State<'_, AppState>,
    path: String,
) -> Result<ProjectInfoDto, ErroApp> {
    let projeto = tauri::async_runtime::spawn_blocking(move || {
        Project::open(Path::new(&path)).map_err(ErroApp::from)
    })
    .await
    .map_err(erro_interno)??;
    let info = info_do_projeto(&projeto);
    registrar_recente(&state, &info)?;
    let terminais = preparar_troca_de_projeto(&state, &projeto)?;
    *bloquear(&state.project)? = Some(projeto);
    if !terminais.is_empty() {
        tauri::async_runtime::spawn_blocking(move || {
            for terminal in terminais {
                terminal.encerrar();
            }
        });
    }
    Ok(info)
}

#[tauri::command]
pub fn create_project(
    state: State<'_, AppState>,
    parent: String,
    name: String,
) -> Result<ProjectInfoDto, ErroApp> {
    let projeto = Project::create(Path::new(&parent), &name).map_err(ErroApp::from)?;
    let info = info_do_projeto(&projeto);
    registrar_recente(&state, &info)?;
    let terminais = preparar_troca_de_projeto(&state, &projeto)?;
    *bloquear(&state.project)? = Some(projeto);
    if !terminais.is_empty() {
        tauri::async_runtime::spawn_blocking(move || {
            for terminal in terminais {
                terminal.encerrar();
            }
        });
    }
    Ok(info)
}
