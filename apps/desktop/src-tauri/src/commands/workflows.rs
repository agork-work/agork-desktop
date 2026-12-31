//! Comandos de workflows salvos, canvas e histórico de execuções.

use super::*;

#[tauri::command]
pub fn list_workflows(state: State<'_, AppState>) -> Result<WorkflowListDto, ErroApp> {
    let chave_ativo = chave_do_workflow(&state, CHAVE_WORKFLOW_ATIVO)?;
    let chave_ordem = chave_do_workflow(&state, CHAVE_ORDEM_WORKFLOW)?;
    let store = bloquear(&state.store)?;
    let mut persisted = store.list_workflows().map_err(erro_interno)?;

    // Migração automática (#111): se ainda não há workflow salvo no banco mas existe
    // uma ordem legada configurada, converte para um workflow salvo "Padrão (migrado)".
    if persisted.is_empty() {
        if let Ok(ordem_legada) = ordem_efetiva(&store, &chave_ordem) {
            if !ordem_legada.is_empty() {
                if let Ok(agentes) = agentes_do_pedido_com_ordem(&store, &ordem_legada) {
                    if !agentes.is_empty() {
                        let wf = sequential_workflow(&agentes, "Padrão (migrado)");
                        if store.save_workflow(&wf).is_ok() {
                            let _ = store.set_setting(&chave_ativo, &wf.id);
                            persisted.push(wf);
                        }
                    }
                }
            }
        }
    }

    let workflows = persisted
        .into_iter()
        .map(|wf| WorkflowSummaryDto {
            id: wf.id,
            name: wf.name,
        })
        .collect::<Vec<_>>();
    let active_id = store
        .setting(&chave_ativo)
        .map_err(erro_interno)?
        .filter(|id| workflows.iter().any(|wf| &wf.id == id));
    Ok(WorkflowListDto {
        active_id,
        workflows,
    })
}

#[tauri::command]
pub fn create_workflow(
    state: State<'_, AppState>,
    name: String,
) -> Result<WorkflowSummaryDto, ErroApp> {
    let nome = name.trim().to_string();
    if nome.is_empty() {
        return Err(ErroApp::new(
            "workflow.name_empty",
            "informe um nome para o workflow",
        ));
    }
    let chave_ativo = chave_do_workflow(&state, CHAVE_WORKFLOW_ATIVO)?;
    let chave_ordem = chave_do_workflow(&state, CHAVE_ORDEM_WORKFLOW)?;
    let store = bloquear(&state.store)?;
    let ordem = ordem_efetiva(&store, &chave_ordem)?;
    let agentes = agentes_do_pedido_com_ordem(&store, &ordem).unwrap_or_default();
    let wf = sequential_workflow(&agentes, &nome);
    store.save_workflow(&wf).map_err(erro_interno)?;
    store
        .set_setting(&chave_ativo, &wf.id)
        .map_err(erro_interno)?;
    Ok(WorkflowSummaryDto {
        id: wf.id,
        name: wf.name,
    })
}

#[tauri::command]
pub fn set_active_workflow(state: State<'_, AppState>, id: Option<String>) -> Result<(), ErroApp> {
    let chave_ativo = chave_do_workflow(&state, CHAVE_WORKFLOW_ATIVO)?;
    let store = bloquear(&state.store)?;
    match id.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        Some(wf_id) => {
            if store.get_workflow(wf_id).map_err(erro_interno)?.is_none() {
                return Err(ErroApp::new(
                    "workflow.not_found",
                    "workflow não encontrado",
                ));
            }
            store.set_setting(&chave_ativo, wf_id).map_err(erro_interno)
        }
        None => store.set_setting(&chave_ativo, "").map_err(erro_interno),
    }
}

#[tauri::command]
pub fn delete_workflow(state: State<'_, AppState>, id: String) -> Result<(), ErroApp> {
    let chave_ativo = chave_do_workflow(&state, CHAVE_WORKFLOW_ATIVO)?;
    let store = bloquear(&state.store)?;
    store.delete_workflow(&id).map_err(erro_interno)?;
    if store
        .setting(&chave_ativo)
        .map_err(erro_interno)?
        .as_deref()
        == Some(id.as_str())
    {
        store.set_setting(&chave_ativo, "").map_err(erro_interno)?;
    }
    Ok(())
}

#[tauri::command]
pub fn add_workflow_node(
    state: State<'_, AppState>,
    kind: String,
    agent_id: Option<String>,
) -> Result<(), ErroApp> {
    let chave_ativo = chave_do_workflow(&state, CHAVE_WORKFLOW_ATIVO)?;
    let store = bloquear(&state.store)?;
    let mut wf = carregar_workflow_ativo(&store, &chave_ativo)?.ok_or_else(|| {
        ErroApp::new(
            "workflow.default_readonly",
            "crie ou selecione um workflow salvo para adicionar nós",
        )
    })?;
    let node_kind = match kind.as_str() {
        "approval" => NodeKind::HumanApproval,
        "agent" => {
            let id = agent_id.ok_or_else(|| {
                ErroApp::new("workflow.agent_required", "selecione um agente para o nó")
            })?;
            NodeKind::Agent {
                agent: AgentId(id),
                require_approval: false,
                only_if_assigned: false,
            }
        }
        _ => {
            return Err(ErroApp::new(
                "workflow.node_kind_invalid",
                "tipo de nó inválido",
            ))
        }
    };
    let pos_x = (wf.nodes.len() as f32) * 240.0 + 60.0;
    wf.nodes.push(Node {
        id: NodeId(format!("no-{}", uuid::Uuid::new_v4())),
        kind: node_kind,
        position: (pos_x, 120.0),
    });
    store.save_workflow(&wf).map_err(erro_interno)
}

#[tauri::command]
pub fn remove_workflow_node(state: State<'_, AppState>, node_id: String) -> Result<(), ErroApp> {
    let chave_ativo = chave_do_workflow(&state, CHAVE_WORKFLOW_ATIVO)?;
    let store = bloquear(&state.store)?;
    let mut wf = carregar_workflow_ativo(&store, &chave_ativo)?.ok_or_else(|| {
        ErroApp::new(
            "workflow.default_readonly",
            "crie ou selecione um workflow salvo para remover nós",
        )
    })?;
    if wf.nodes.len() <= 1 {
        return Err(ErroApp::new(
            "workflow.min_nodes",
            "o workflow precisa ter pelo menos um nó",
        ));
    }
    wf.nodes.retain(|node| node.id.0 != node_id);
    wf.edges
        .retain(|edge| edge.from.0 != node_id && edge.to.0 != node_id);
    store.save_workflow(&wf).map_err(erro_interno)
}

#[tauri::command]
pub fn update_workflow_node(
    state: State<'_, AppState>,
    node_id: String,
    require_approval: bool,
    only_if_assigned: bool,
) -> Result<(), ErroApp> {
    let chave_ativo = chave_do_workflow(&state, CHAVE_WORKFLOW_ATIVO)?;
    let store = bloquear(&state.store)?;
    let mut wf = carregar_workflow_ativo(&store, &chave_ativo)?.ok_or_else(|| {
        ErroApp::new(
            "workflow.default_readonly",
            "crie ou selecione um workflow salvo para editar propriedades do nó",
        )
    })?;
    let Some(node) = wf.nodes.iter_mut().find(|node| node.id.0 == node_id) else {
        return Err(ErroApp::new(
            "workflow.node_not_found",
            "etapa não encontrada",
        ));
    };
    if let NodeKind::Agent {
        require_approval: ref mut req,
        only_if_assigned: ref mut only,
        ..
    } = node.kind
    {
        *req = require_approval;
        *only = only_if_assigned;
    }
    store.save_workflow(&wf).map_err(erro_interno)
}

#[tauri::command]
pub fn list_workflow_runs(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<Vec<RunRecordDto>, ErroApp> {
    let project_root = {
        let projeto = bloquear(&state.project)?;
        projeto.as_ref().map(|p| p.root.display().to_string())
    };
    let store = bloquear(&state.store)?;
    let runs = store
        .list_runs(project_root.as_deref(), limit.unwrap_or(30))
        .map_err(erro_interno)?;
    Ok(runs
        .into_iter()
        .map(|run| RunRecordDto {
            id: run.id,
            workflow_id: run.workflow_id,
            workflow_name: run.workflow_name,
            project_root: run.project_root,
            request_text: run.request_text,
            status: run.status,
            steps: run.steps,
            sessions: run.sessions,
            warnings: run.warnings,
            error: run.error,
            started_at: run.started_at,
            finished_at: run.finished_at,
        })
        .collect())
}

#[tauri::command]
pub fn workflow_preview(state: State<'_, AppState>) -> Result<WorkflowPreviewDto, ErroApp> {
    let chave_ativo = chave_do_workflow(&state, CHAVE_WORKFLOW_ATIVO)?;
    let chave_arestas = chave_do_workflow(&state, CHAVE_ARESTAS_WORKFLOW)?;
    let chave_ordem = chave_do_workflow(&state, CHAVE_ORDEM_WORKFLOW)?;
    let store = bloquear(&state.store)?;
    let agentes = store.list_agents().map_err(erro_interno)?;
    let mut preview = if let Some(wf) = carregar_workflow_ativo(&store, &chave_ativo)? {
        workflow::previa_do_workflow(&wf, &agentes)
    } else {
        let papeis = store.roles().map_err(erro_interno)?;
        let ordem = ordem_efetiva(&store, &chave_ordem)?;
        let customizadas =
            carregar_arestas_workflow(&store, &agentes, &papeis, &ordem, &chave_arestas)?;
        workflow::previa(&agentes, &papeis, &ordem, customizadas.as_deref())
    };
    let profile = store.profile().map_err(erro_interno)?;
    for node in &mut preview.nodes {
        if node.kind == "approval" {
            node.label = profile.name.clone();
            node.agent_role = Some("Aprovação do plano".into());
            node.avatar = store
                .setting("profile.avatar")
                .map_err(erro_interno)?
                .unwrap_or_default();
        } else if let Some(agent_id) = &node.agent_id {
            node.avatar = store
                .setting(&format!("agent.avatar.{agent_id}"))
                .map_err(erro_interno)?
                .unwrap_or_default();
        }
    }
    Ok(preview)
}

/// Salva as transições editáveis do canvas.
#[tauri::command]
pub fn set_workflow_edges(
    state: State<'_, AppState>,
    edges: Vec<WorkflowEdgeRuleDto>,
) -> Result<(), ErroApp> {
    let chave_ativo = chave_do_workflow(&state, CHAVE_WORKFLOW_ATIVO)?;
    let chave_arestas = chave_do_workflow(&state, CHAVE_ARESTAS_WORKFLOW)?;
    let chave_ordem = chave_do_workflow(&state, CHAVE_ORDEM_WORKFLOW)?;
    let store = bloquear(&state.store)?;
    let agentes = store.list_agents().map_err(erro_interno)?;
    let arestas = edges
        .into_iter()
        .map(|edge| Edge {
            from: NodeId(edge.from),
            to: NodeId(edge.to),
            condition: edge.condition,
            max_loops: edge.max_loops,
            when_contains: edge.when_contains,
        })
        .collect::<Vec<_>>();
    if let Some(mut wf) = carregar_workflow_ativo(&store, &chave_ativo)? {
        let previa = workflow::previa_do_workflow(&wf, &agentes);
        validar_arestas_workflow(&arestas, &previa)?;
        wf.edges = arestas;
        return store.save_workflow(&wf).map_err(erro_interno);
    }
    let papeis = store.roles().map_err(erro_interno)?;
    let ordem = ordem_efetiva(&store, &chave_ordem)?;
    let previa = workflow::previa(&agentes, &papeis, &ordem, None);
    validar_arestas_workflow(&arestas, &previa)?;
    let json = serde_json::to_string(&arestas).map_err(erro_interno)?;
    store
        .set_setting(&chave_arestas, &json)
        .map_err(erro_interno)
}

#[tauri::command]
pub fn get_canvas_layout(
    state: State<'_, AppState>,
) -> Result<HashMap<String, PositionDto>, ErroApp> {
    let chave = chave_do_workflow(&state, CHAVE_LAYOUT)?;
    let store = bloquear(&state.store)?;
    ler_layout(&store, &chave)
}

#[tauri::command]
pub fn set_canvas_layout(
    state: State<'_, AppState>,
    layout: HashMap<String, PositionDto>,
) -> Result<(), ErroApp> {
    let chave = chave_do_workflow(&state, CHAVE_LAYOUT)?;
    let store = bloquear(&state.store)?;
    gravar_layout(&store, &layout, &chave)
}
