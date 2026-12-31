//! Comandos de skills globais e padrão.

use super::*;

#[tauri::command]
pub async fn list_skills() -> Result<Vec<SkillInfoDto>, ErroApp> {
    tauri::async_runtime::spawn_blocking(|| {
        let global = pasta_skills_global()?;
        let skills = agork_core::skills::discover_skills(&global, None);
        skills
            .into_iter()
            .map(|skill| {
                let relative = skill.path.strip_prefix(&global).map_err(|_| {
                    ErroApp::new(
                        "skill.invalid_path",
                        "não foi possível resolver o caminho de uma skill global",
                    )
                })?;
                let path = format!("@skills/{}/SKILL.md", relative.to_string_lossy());
                Ok(SkillInfoDto {
                    name: skill.name,
                    description: skill.description,
                    source: "global".into(),
                    path: Some(path),
                })
            })
            .collect()
    })
    .await
    .map_err(erro_interno)?
}

/// Skills padrão (repositório `agork-work/skills`) já instaladas no disco.
#[tauri::command]
pub fn list_default_skills() -> Result<Vec<DefaultSkillDto>, ErroApp> {
    Ok(default_skills_dto(&pasta_skills_global()?))
}

/// Aplica a cópia embutida no build e baixa a versão mais recente do repositório oficial.
/// `online = false` usa só a cópia embutida.
#[tauri::command]
pub async fn sync_default_skills(
    app: tauri::AppHandle,
    online: bool,
) -> Result<Vec<DefaultSkillDto>, ErroApp> {
    use tauri::Manager;
    let global = pasta_skills_global()?;
    let bundled = app
        .path()
        .resource_dir()
        .ok()
        .map(|dir| dir.join("default-skills"))
        .filter(|dir| dir.is_dir())
        .or_else(|| {
            let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/default-skills");
            dev.is_dir().then_some(dev)
        });
    let destino = global.clone();
    tauri::async_runtime::spawn_blocking(move || {
        agork_core::skills::sync_default_skills(
            &destino,
            bundled.as_deref(),
            agork_core::skills::DEFAULT_SKILLS_REPO,
            online,
        )
    })
    .await
    .map_err(|err| ErroApp::new("skill.sync_failed", err.to_string()))?
    .map_err(|err| ErroApp::new("skill.sync_failed", err.to_string()))?;
    Ok(default_skills_dto(&global))
}

#[tauri::command]
pub fn create_skill_draft(name: String) -> Result<String, ErroApp> {
    let folder_name = slug_da_skill(&name)?;
    let content = format!(
        "---\nname: {folder_name}\ndescription: Describe what this skill does.\n---\n\n# {folder_name}\n\n## Instructions\n\nDescribe the steps this skill should follow.\n"
    );
    gravar_nova_skill_global(&folder_name, &content)
}

#[tauri::command]
pub fn import_skill_content(content: String) -> Result<SkillFileDto, ErroApp> {
    let skill = agork_core::skills::parse_skill_md(&content).map_err(ErroApp::from)?;
    let folder_name = slug_da_skill(&skill.name)?;
    let path = gravar_nova_skill_global(&folder_name, &content)?;
    Ok(SkillFileDto {
        name: skill.name,
        description: skill.description,
        path,
    })
}

#[tauri::command]
pub async fn install_skills_from_repo(repo_url: String) -> Result<Vec<SkillFileDto>, ErroApp> {
    tauri::async_runtime::spawn_blocking(move || {
        let skills_root = pasta_skills_global()?;
        let installed =
            agork_core::skills::install_skills_from_repo(&repo_url, &skills_root, false)
                .map_err(ErroApp::from)?;
        installed
            .into_iter()
            .map(|folder_name| {
                let path = format!("@skills/{folder_name}/SKILL.md");
                let content =
                    fs::read_to_string(resolver_skill_global(&path)?).map_err(erro_interno)?;
                let skill = agork_core::skills::parse_skill_md(&content).map_err(ErroApp::from)?;
                Ok(SkillFileDto {
                    name: skill.name,
                    description: skill.description,
                    path,
                })
            })
            .collect()
    })
    .await
    .map_err(|e| ErroApp::new("skill.install_failed", e.to_string()))?
}

#[tauri::command]
pub fn delete_skill(path: String) -> Result<(), ErroApp> {
    let resolved = resolver_skill_global(&path)?;
    let skills_root = pasta_skills_global()?;
    let skill_dir = resolved
        .parent()
        .ok_or_else(|| ErroApp::new("skill.invalid_path", "caminho de skill inválido"))?;
    if !skill_dir.starts_with(&skills_root) || skill_dir == skills_root {
        return Err(ErroApp::new(
            "skill.invalid_path",
            "não é permitido remover diretórios fora da pasta global de skills",
        ));
    }
    if !skill_dir.exists() {
        return Err(ErroApp::new("skill.not_found", "skill não encontrada"));
    }
    fs::remove_dir_all(skill_dir).map_err(erro_interno)?;
    Ok(())
}
