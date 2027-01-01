//! Comandos de agentes, papéis, limites e ordem de workflow legada.

use super::*;

#[tauri::command]
pub fn get_agent_defaults(state: State<'_, AppState>) -> Result<AgentDefaultsDto, ErroApp> {
    let store = bloquear(&state.store)?;
    store
        .agent_defaults()
        .map(AgentDefaultsDto::from)
        .map_err(erro_interno)
}

#[tauri::command]
pub fn set_agent_defaults(
    state: State<'_, AppState>,
    defaults: AgentDefaultsDto,
) -> Result<(), ErroApp> {
    let store = bloquear(&state.store)?;
    store
        .set_agent_defaults(AgentDefaults::from(defaults))
        .map_err(erro_interno)
}

// ---------------------------------------------------------------------------------------------
// Agentes
// ---------------------------------------------------------------------------------------------

#[tauri::command]
pub fn get_agent_agy_permissions(
    state: State<'_, AppState>,
    agent_id: String,
) -> Result<Vec<String>, ErroApp> {
    let store = bloquear(&state.store)?;
    let key = format!("agent.agy_permissions.{}", agent_id.trim());
    let raw = store.setting(&key).map_err(erro_interno)?;
    let perms = raw
        .and_then(|v| serde_json::from_str::<Vec<String>>(&v).ok())
        .unwrap_or_default();
    Ok(perms)
}

#[tauri::command]
pub fn set_agent_agy_permissions(
    state: State<'_, AppState>,
    agent_id: String,
    permissions: Vec<String>,
) -> Result<Vec<String>, ErroApp> {
    let mut cleaned: Vec<String> = permissions
        .into_iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    cleaned.sort();
    cleaned.dedup();
    let store = bloquear(&state.store)?;
    let key = format!("agent.agy_permissions.{}", agent_id.trim());
    let json = serde_json::to_string(&cleaned).map_err(erro_interno)?;
    store.set_setting(&key, &json).map_err(erro_interno)?;
    Ok(cleaned)
}

#[tauri::command]
pub fn list_agents(state: State<'_, AppState>) -> Result<Vec<AgentDto>, ErroApp> {
    let store = bloquear(&state.store)?;
    let agentes = store.list_agents().map_err(erro_interno)?;
    agentes
        .iter()
        .map(|agente| {
            let mut dto = AgentDto::from(agente);
            dto.avatar = store
                .setting(&format!("agent.avatar.{}", agente.id.0))
                .map_err(erro_interno)?
                .unwrap_or_default();
            dto.allowed_environment_ids = store
                .setting(&format!("agent.allowed_envs.{}", agente.id.0))
                .map_err(erro_interno)?
                .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
                .unwrap_or_default();
            dto.parent_id = store
                .setting(&format!("agent.parent.{}", agente.id.0))
                .map_err(erro_interno)?
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            Ok(dto)
        })
        .collect()
}

#[tauri::command]
pub fn save_agent(state: State<'_, AppState>, agent: AgentDto) -> Result<AgentDto, ErroApp> {
    let store = bloquear(&state.store)?;
    salvar_agente(&store, agent)
}

#[tauri::command]
pub fn apply_agent_realignment(
    state: State<'_, AppState>,
    input: AgentRealignmentInputDto,
) -> Result<AgentRealignmentResultDto, ErroApp> {
    let project_root = input.project_root.clone().or_else(|| {
        state
            .project
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|p| p.root.to_string_lossy().to_string()))
    });
    let chave_ordem = chave_do_workflow(&state, CHAVE_ORDEM_WORKFLOW).ok();
    let chave_arestas = chave_do_workflow(&state, CHAVE_ARESTAS_WORKFLOW).ok();
    let store = bloquear(&state.store)?;
    aplicar_realinhamento_agentes(
        &store,
        input,
        project_root.as_deref(),
        chave_ordem.as_deref(),
        chave_arestas.as_deref(),
    )
}

#[tauri::command]
pub fn delete_agent(state: State<'_, AppState>, id: String) -> Result<(), ErroApp> {
    let store = bloquear(&state.store)?;
    store
        .delete_agent(&AgentId(id.clone()))
        .map_err(erro_interno)?;
    store
        .set_setting(&format!("agent.avatar.{id}"), "")
        .map_err(erro_interno)
}

#[tauri::command]
pub fn get_agent_limit(state: State<'_, AppState>) -> Result<usize, ErroApp> {
    let store = bloquear(&state.store)?;
    store
        .agent_limit()
        .map(AgentLimit::get)
        .map_err(erro_interno)
}

#[tauri::command]
pub fn set_agent_limit(state: State<'_, AppState>, limit: usize) -> Result<(), ErroApp> {
    let store = bloquear(&state.store)?;
    gravar_limite(&store, limit)
}

// ---------------------------------------------------------------------------------------------
// Papéis e ordem do workflow
// ---------------------------------------------------------------------------------------------

#[tauri::command]
pub fn list_roles(state: State<'_, AppState>) -> Result<Vec<Role>, ErroApp> {
    let store = bloquear(&state.store)?;
    store.roles().map_err(erro_interno)
}

#[tauri::command]
pub fn save_roles(state: State<'_, AppState>, roles: Vec<Role>) -> Result<Vec<Role>, ErroApp> {
    let store = bloquear(&state.store)?;
    gravar_papeis(&store, &roles)
}

#[tauri::command]
pub fn get_workflow_order(state: State<'_, AppState>) -> Result<Vec<String>, ErroApp> {
    let chave = chave_do_workflow(&state, CHAVE_ORDEM_WORKFLOW)?;
    let store = bloquear(&state.store)?;
    ordem_efetiva(&store, &chave)
}

#[tauri::command]
pub fn set_workflow_order(
    state: State<'_, AppState>,
    order: Vec<String>,
) -> Result<Vec<String>, ErroApp> {
    let chave = chave_do_workflow(&state, CHAVE_ORDEM_WORKFLOW)?;
    let store = bloquear(&state.store)?;
    let json = serde_json::to_string(&order).map_err(erro_interno)?;
    store.set_setting(&chave, &json).map_err(erro_interno)?;
    ordem_efetiva(&store, &chave)
}
