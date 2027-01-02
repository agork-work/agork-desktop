//! Comandos Tauri de Artifacts HTML por projeto (#181).

use super::*;
use crate::artifact_run;
use agork_store::ArtifactRecord;
use serde::Serialize;
use tauri::Manager;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactDto {
    #[serde(flatten)]
    artifact: ArtifactRecord,
    /// A versão atual foi escrita por um agente. Antes disso, a página é só um modelo.
    has_content: bool,
    generation_run_id: Option<String>,
    generation_error: Option<ErroApp>,
    /// Arquivos do projeto que mudaram durante a última geração.
    changed_files: Vec<String>,
}

fn tem_conteudo(store: &agork_store::Store, artifact: &ArtifactRecord) -> Result<bool, ErroApp> {
    Ok(store
        .list_artifact_versions(&artifact.id)
        .map_err(erro_interno)?
        .iter()
        .any(|versao| versao.version == artifact.current_version && versao.run_id.is_some()))
}

fn para_dto(store: &agork_store::Store, artifact: ArtifactRecord) -> Result<ArtifactDto, ErroApp> {
    let has_content = artifact.kind == "system" || tem_conteudo(store, &artifact)?;
    let situacao = artifact_run::situacao(&artifact.id);
    Ok(ArtifactDto {
        artifact,
        has_content,
        generation_run_id: situacao.run_id,
        generation_error: situacao.erro,
        changed_files: situacao.arquivos_alterados,
    })
}

fn artifact_ativo(
    store: &agork_store::Store,
    artifact_id: &str,
) -> Result<ArtifactRecord, ErroApp> {
    store
        .get_artifact(artifact_id)
        .map_err(erro_interno)?
        .filter(|artifact| artifact.deleted_at.is_none())
        .ok_or_else(|| ErroApp::new("artifacts.not_found", "artifact não encontrado"))
}

#[tauri::command]
pub fn list_artifacts(
    state: State<'_, AppState>,
    project_root: String,
) -> Result<Vec<ArtifactDto>, ErroApp> {
    let store = bloquear(&state.store)?;
    store
        .list_artifacts(&project_root)
        .map_err(erro_interno)?
        .into_iter()
        .map(|artifact| para_dto(&store, artifact))
        .collect()
}

/// Registra o artifact ainda sem página. O conteúdo vem de `generate_artifact`.
#[tauri::command]
pub fn create_artifact(
    state: State<'_, AppState>,
    project_root: String,
    title: String,
    instructions: String,
) -> Result<ArtifactDto, ErroApp> {
    let title = title.trim().to_string();
    if title.is_empty() {
        return Err(ErroApp::new(
            "artifacts.title_empty",
            "informe um título para o artifact",
        ));
    }
    let now = artifact_run::agora_unix();
    let instructions = instructions.trim().to_string();
    let artifact = ArtifactRecord {
        id: format!("art-{}", uuid::Uuid::new_v4()),
        project_root,
        kind: "user".to_string(),
        title,
        description: instructions.clone(),
        current_version: 0,
        theme_mode: "app".to_string(),
        instructions,
        agent_id: None,
        thread_id: None,
        created_at: now,
        updated_at: now,
        deleted_at: None,
    };
    let store = bloquear(&state.store)?;
    store.create_artifact(&artifact).map_err(erro_interno)?;
    para_dto(&store, artifact)
}

/// Inicia o agente que responde na conversa do artifact e escreve a página. `message` é o que o
/// usuário pediu agora e `conversation`, as mensagens anteriores. O fim chega por `artifact-event`.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn generate_artifact(
    app: AppHandle,
    state: State<'_, AppState>,
    artifact_id: String,
    agent_id: String,
    run_id: String,
    message: Option<String>,
    conversation: Option<String>,
    attachments: Vec<String>,
    today: String,
) -> Result<(), ErroApp> {
    let (artifact, anterior) = {
        let store = bloquear(&state.store)?;
        let artifact = artifact_ativo(&store, &artifact_id)?;
        if artifact.kind == "system" {
            return Err(ErroApp::new(
                "artifacts.system",
                "o Project report não pode ser gerado por um agente",
            ));
        }
        let anterior = tem_conteudo(&store, &artifact)?
            .then(|| artifact_run::arquivo_da_versao(&artifact.id, artifact.current_version))
            .filter(|arquivo| arquivo.is_file());
        (artifact, anterior)
    };
    // `start_run` usa o projeto aberto: nunca gere com os dados de outro projeto.
    let projeto_aberto = bloquear(&state.project)?
        .as_ref()
        .map(|projeto| projeto.root.to_string_lossy().into_owned());
    if projeto_aberto.as_deref() != Some(artifact.project_root.as_str()) {
        return Err(ErroApp::new(
            "artifacts.project_not_open",
            "abra o projeto deste artifact antes de gerar a página",
        ));
    }
    let mensagem = message.as_deref().filter(|s| !s.trim().is_empty());
    let conversa = conversation.as_deref().filter(|s| !s.trim().is_empty());
    let origem = match (artifact.current_version, mensagem) {
        (0, _) => "create",
        (_, Some(_)) => "edit",
        (_, None) => "manual_refresh",
    };
    let rascunho = artifact_run::registrar(&run_id, &artifact.id, anterior.as_deref(), origem)?;
    // A trava do banco precisa ser solta antes de `start_run`, que também a usa.
    let agente_salvo = bloquear(&state.store).and_then(|store| {
        store
            .set_artifact_agent(&artifact.id, &agent_id)
            .map_err(erro_interno)
    });
    agente_salvo
        .and_then(|()| {
            start_run(
                app.clone(),
                app.state(),
                artifact_run::montar_pedido(
                    &artifact,
                    &rascunho,
                    anterior.is_some(),
                    mensagem,
                    conversa,
                    &today,
                ),
                Some(agent_id),
                true,
                false,
                attachments,
                Some(format!("artifact-{}", artifact.id)),
                Some(run_id.clone()),
                false,
                None,
                None,
                None,
            )
        })
        .inspect_err(|erro| artifact_run::desistir(&run_id, erro))
}

#[tauri::command]
pub fn get_artifact_html(
    state: State<'_, AppState>,
    artifact_id: String,
) -> Result<String, ErroApp> {
    let store = bloquear(&state.store)?;
    let artifact = artifact_ativo(&store, &artifact_id)?;
    let arquivo = artifact_run::arquivo_da_versao(&artifact.id, artifact.current_version);
    fs::read_to_string(arquivo).map_err(erro_interno)
}

#[tauri::command]
pub fn delete_artifact(state: State<'_, AppState>, artifact_id: String) -> Result<(), ErroApp> {
    bloquear(&state.store)?
        .delete_artifact(&artifact_id)
        .map_err(erro_interno)?;
    if let Some(run_id) = artifact_run::situacao(&artifact_id).run_id {
        crate::run::cancelar_execucao_por_id(&*bloquear(&state.runs)?, &run_id);
    }
    Ok(())
}
