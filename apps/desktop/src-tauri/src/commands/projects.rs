//! Comandos de projetos: abrir, criar, listar e salvar configurações.

use super::*;

pub(crate) const WORK_PROFILES_KEY: &str = "settings.work_profiles.v1";

fn project_focus_key(root: &str) -> Result<String, ErroApp> {
    let path = std::fs::canonicalize(root)
        .map_err(|e| ErroApp::new("project.invalid_root", e.to_string()))?;
    if !path.is_dir() {
        return Err(ErroApp::new("project.invalid_root", "projeto inválido"));
    }
    Ok(format!("project.work_profile:{}", path.to_string_lossy()))
}

#[tauri::command]
pub fn get_project_work_profile(
    project_root: String,
    state: State<'_, AppState>,
) -> Result<Option<String>, ErroApp> {
    let key = project_focus_key(&project_root)?;
    bloquear(&state.store)?.setting(&key).map_err(erro_interno)
}

#[tauri::command]
pub fn save_project_work_profile(
    project_root: String,
    focus: String,
    only_if_absent: Option<bool>,
    state: State<'_, AppState>,
) -> Result<(), ErroApp> {
    state.ensure_writable_store()?;
    if !matches!(focus.as_str(), "general" | "devops" | "developer") {
        return Err(ErroApp::new(
            "profiles.invalid",
            "perfil de trabalho inválido",
        ));
    }
    let key = project_focus_key(&project_root)?;
    let store = bloquear(&state.store)?;
    if only_if_absent == Some(true) && store.setting(&key).map_err(erro_interno)?.is_some() {
        return Ok(());
    }
    store.set_setting(&key, &focus).map_err(erro_interno)
}

pub(crate) fn work_profile_for_project(
    store: &agork_store::Store,
    root: &str,
) -> Result<Option<WorkProfileConfig>, ErroApp> {
    let key = project_focus_key(root)?;
    let focus = store
        .setting(&key)
        .map_err(erro_interno)?
        .unwrap_or_else(|| "general".into());
    let Some(raw) = store.setting(WORK_PROFILES_KEY).map_err(erro_interno)? else {
        return Ok(None);
    };
    let profiles: Vec<WorkProfileConfig> = serde_json::from_str(&raw).map_err(erro_interno)?;
    validate_work_profiles(&profiles)?;
    Ok(profiles.into_iter().find(|profile| profile.id == focus))
}

#[cfg(test)]
mod work_profile_tests {
    use super::*;

    fn profiles() -> Vec<WorkProfileConfig> {
        ["general", "devops", "developer"]
            .into_iter()
            .map(|id| WorkProfileConfig {
                id: id.into(),
                label: id.into(),
                description: format!("Scope {id}"),
                skills: vec![format!("{id}-skill")],
                plugins: vec![],
                connectors: vec![],
            })
            .collect()
    }

    #[test]
    fn profiles_validate_and_resolve_per_project_after_persistence() {
        let temp = tempfile::tempdir().unwrap();
        let first = temp.path().join("first");
        let second = temp.path().join("second");
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(&second).unwrap();
        let store = agork_store::Store::open(temp.path().join("test.db")).unwrap();
        let profiles = profiles();
        validate_work_profiles(&profiles).unwrap();
        assert!(validate_work_profiles(&profiles[..2]).is_err());
        store
            .set_setting(
                WORK_PROFILES_KEY,
                &serde_json::to_string(&profiles).unwrap(),
            )
            .unwrap();
        let first = first.to_str().unwrap();
        let second = second.to_str().unwrap();
        store
            .set_setting(&project_focus_key(first).unwrap(), "devops")
            .unwrap();
        drop(store);
        let store = agork_store::Store::open(temp.path().join("test.db")).unwrap();
        assert_eq!(
            work_profile_for_project(&store, first)
                .unwrap()
                .unwrap()
                .skills,
            ["devops-skill"]
        );
        assert_eq!(
            work_profile_for_project(&store, second)
                .unwrap()
                .unwrap()
                .id,
            "general"
        );
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkProfileConfig {
    pub id: String,
    pub label: String,
    pub description: String,
    pub skills: Vec<String>,
    pub plugins: Vec<String>,
    pub connectors: Vec<String>,
}

pub(crate) fn validate_work_profiles(profiles: &[WorkProfileConfig]) -> Result<(), ErroApp> {
    let ids: std::collections::HashSet<&str> = profiles.iter().map(|p| p.id.as_str()).collect();
    if profiles.len() != 3
        || ids != std::collections::HashSet::from(["general", "devops", "developer"])
    {
        return Err(ErroApp::new(
            "profiles.invalid",
            "informe os perfis General, DevOps e Developer",
        ));
    }
    Ok(())
}

#[tauri::command]
pub fn get_work_profiles(
    state: State<'_, AppState>,
) -> Result<Option<Vec<WorkProfileConfig>>, ErroApp> {
    let profiles = bloquear(&state.store)?
        .setting(WORK_PROFILES_KEY)
        .map_err(erro_interno)?
        .map(|raw| serde_json::from_str::<Vec<WorkProfileConfig>>(&raw).map_err(erro_interno))
        .transpose()?;
    if let Some(profiles) = &profiles {
        validate_work_profiles(profiles)?;
    }
    Ok(profiles)
}

#[tauri::command]
pub fn save_work_profiles(
    profiles: Vec<WorkProfileConfig>,
    only_if_absent: Option<bool>,
    state: State<'_, AppState>,
) -> Result<(), ErroApp> {
    state.ensure_writable_store()?;
    validate_work_profiles(&profiles)?;
    let json = serde_json::to_string(&profiles).map_err(erro_interno)?;
    let store = bloquear(&state.store)?;
    if only_if_absent == Some(true)
        && store
            .setting(WORK_PROFILES_KEY)
            .map_err(erro_interno)?
            .is_some()
    {
        return Ok(());
    }
    store
        .set_setting(WORK_PROFILES_KEY, &json)
        .map_err(erro_interno)
}

pub(crate) fn project_agent_selection_key(root: &str) -> Result<String, ErroApp> {
    let path = std::fs::canonicalize(root)
        .map_err(|e| ErroApp::new("project.invalid_root", e.to_string()))?;
    if !path.is_dir() {
        return Err(ErroApp::new("project.invalid_root", "projeto inválido"));
    }
    Ok(format!(
        "project.agent_selection:{}",
        path.to_string_lossy()
    ))
}

#[tauri::command]
pub fn save_project_agent_selection(
    project_root: String,
    agent_ids: Vec<String>,
    only_if_absent: Option<bool>,
    state: State<'_, AppState>,
) -> Result<(), ErroApp> {
    state.ensure_writable_store()?;
    let key = project_agent_selection_key(&project_root)?;
    let json = serde_json::to_string(&agent_ids).map_err(erro_interno)?;
    let store = bloquear(&state.store)?;
    if only_if_absent == Some(true) && store.setting(&key).map_err(erro_interno)?.is_some() {
        return Ok(());
    }
    store.set_setting(&key, &json).map_err(erro_interno)
}

#[tauri::command]
pub fn get_project_agent_selection(
    project_root: String,
    state: State<'_, AppState>,
) -> Result<Option<Vec<String>>, ErroApp> {
    let key = project_agent_selection_key(&project_root)?;
    bloquear(&state.store)?
        .setting(&key)
        .map_err(erro_interno)?
        .map(|raw| serde_json::from_str(&raw).map_err(erro_interno))
        .transpose()
}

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
        let agent_thread_creation = project.settings.agent_thread_creation;
        project
            .save_settings(agork_core::ProjectSettings {
                allow_local_disk_search,
                agent_thread_creation,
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
