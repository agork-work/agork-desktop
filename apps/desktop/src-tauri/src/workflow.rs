//! Visão do workflow para o canvas e textos de pendência para o usuário.
//!
//! A estrutura (quem vem depois de quem, a aprovação e a volta da reprovação) é a de
//! `agork_core::engine::sequential_workflow`, a mesma que o `start_run` executa. A visão mostra
//! também o que ainda impede a execução, como um papel sem agente, em vez de falhar.

use agork_core::engine::sequential_workflow;
use agork_core::roles::effective_execution_order;
use agork_core::{Agent, AgentId, Condition, Edge, NodeId, NodeKind, Role, WorkflowIssue};

use crate::dto::{WorkflowEdgeDto, WorkflowNodeDto, WorkflowPreviewDto};

/// Nome do workflow gerado para a visualização.
const NOME_DO_WORKFLOW: &str = "padrao";
const ROTULO_APROVACAO: &str = "Aprovação do plano";
/// Id do nó de aprovação no canvas (fixo, para a posição salva valer entre aberturas).
pub const ID_APROVACAO: &str = "aprovacao";
/// Id do nó executor quando há apenas um agente no workflow.
pub const ID_EXECUTOR: &str = "agente-executor";
pub const ID_TAREFAS: &str = agork_core::engine::ID_TAREFAS;
pub const ID_FECHAMENTO: &str = agork_core::engine::ID_FECHAMENTO;
const SEM_AGENTE: &str = "nenhum agente completo tem este papel";

/// Uma etapa da sequência, identificada por uma chave estável usada como id do nó.
struct Etapa {
    chave: String,
    papel: Option<String>,
    agente: Option<Agent>,
    pendencia: Option<String>,
}

/// Id do nó de um papel: o nome sem diferenciar maiúsculas, como na escolha do agente.
pub fn id_do_papel(nome: &str) -> String {
    format!("papel:{}", nome.trim().to_lowercase())
}

/// Visão do workflow que o `start_run` rodaria: com papéis, um nó por papel na ordem efetiva;
/// sem papéis, um nó por agente na ordem de cadastro.
pub fn previa(
    agentes: &[Agent],
    papeis: &[Role],
    ordem: &[String],
    arestas_customizadas: Option<&[Edge]>,
) -> WorkflowPreviewDto {
    let etapas: Vec<Etapa> = if papeis.is_empty() {
        agentes
            .iter()
            .map(|agente| Etapa {
                chave: format!("agente:{}", agente.id.0),
                papel: None,
                agente: Some(agente.clone()),
                pendencia: pendencia_do_agente(agente),
            })
            .collect()
    } else {
        effective_execution_order(ordem, agentes, papeis)
            .into_iter()
            .map(|key| {
                if let Some(agente) = agentes.iter().find(|agente| agente.id.0 == key) {
                    Etapa {
                        chave: format!("agente:{}", agente.id.0),
                        papel: Some(agente.role.clone()),
                        agente: Some(agente.clone()),
                        pendencia: None,
                    }
                } else {
                    Etapa {
                        chave: id_do_papel(&key),
                        papel: Some(key),
                        agente: None,
                        pendencia: Some(SEM_AGENTE.to_string()),
                    }
                }
            })
            .collect()
    };

    // O motor monta a sequência a partir de agentes; cada etapa entra como um agente marcador
    // cujo id é a chave da etapa, e os ids de nó do motor são trocados por essas chaves.
    let marcadores: Vec<Agent> = etapas
        .iter()
        .map(|etapa| Agent {
            id: AgentId(etapa.chave.clone()),
            ..Agent::new(&etapa.chave)
        })
        .collect();
    let workflow = sequential_workflow(&marcadores, NOME_DO_WORKFLOW);

    let id_do_no = |node: &agork_core::Node| -> String {
        match &node.kind {
            NodeKind::Agent { .. } if node.id.0 == ID_EXECUTOR => ID_EXECUTOR.to_string(),
            NodeKind::Agent { .. } if node.id.0 == ID_TAREFAS => ID_TAREFAS.to_string(),
            NodeKind::Agent { .. } if node.id.0 == ID_FECHAMENTO => ID_FECHAMENTO.to_string(),
            NodeKind::Agent { agent, .. } => agent.0.clone(),
            NodeKind::HumanApproval => ID_APROVACAO.to_string(),
        }
    };

    let id_no_canvas = |id: &NodeId| -> String {
        workflow
            .nodes
            .iter()
            .find(|node| &node.id == id)
            .map(id_do_no)
            .unwrap_or_else(|| id.0.clone())
    };

    let nodes = workflow
        .nodes
        .iter()
        .map(|node| match &node.kind {
            NodeKind::Agent {
                agent,
                require_approval,
                only_if_assigned,
            } => {
                let etapa = etapas.iter().find(|etapa| etapa.chave == agent.0);
                let agente = etapa.and_then(|etapa| etapa.agente.as_ref());
                WorkflowNodeDto {
                    id: id_do_no(node),
                    label: agente.map_or_else(|| "Sem agente".into(), |a| a.name.clone()),
                    kind: "agent".into(),
                    agent_id: agente.map(|a| a.id.0.clone()),
                    role: etapa.and_then(|etapa| etapa.papel.clone()),
                    agent_role: agente.map(|a| a.role.clone()),
                    model: agente.map(|a| a.model.clone()),
                    avatar: String::new(),
                    issue: etapa.and_then(|etapa| etapa.pendencia.clone()),
                    require_approval: *require_approval,
                    only_if_assigned: *only_if_assigned,
                }
            }
            NodeKind::HumanApproval => WorkflowNodeDto {
                id: ID_APROVACAO.into(),
                label: ROTULO_APROVACAO.into(),
                kind: "approval".into(),
                agent_id: None,
                role: None,
                agent_role: None,
                model: None,
                avatar: String::new(),
                issue: None,
                require_approval: false,
                only_if_assigned: false,
            },
        })
        .collect();

    let edges = arestas_customizadas
        .unwrap_or(&workflow.edges)
        .iter()
        .map(|edge| WorkflowEdgeDto {
            from: id_no_canvas(&edge.from),
            to: id_no_canvas(&edge.to),
            label: rotulo_da_condicao(edge.condition).into(),
            condition: edge.condition,
            max_loops: edge.max_loops,
            when_contains: edge.when_contains.clone(),
        })
        .collect();

    WorkflowPreviewDto { nodes, edges }
}

/// Constrói a prévia do canvas para um workflow salvo explicitamente no banco.
pub fn previa_do_workflow(workflow: &agork_core::Workflow, agentes: &[Agent]) -> WorkflowPreviewDto {
    let nodes = workflow
        .nodes
        .iter()
        .map(|node| match &node.kind {
            NodeKind::Agent {
                agent: agent_id,
                require_approval,
                only_if_assigned,
            } => {
                let agente = agentes.iter().find(|a| &a.id == agent_id);
                WorkflowNodeDto {
                    id: node.id.0.clone(),
                    label: agente.map_or_else(|| "Agente removido".into(), |a| a.name.clone()),
                    kind: "agent".into(),
                    agent_id: agente.map(|a| a.id.0.clone()),
                    role: None,
                    agent_role: agente.map(|a| a.role.clone()),
                    model: agente.map(|a| a.model.clone()),
                    avatar: String::new(),
                    issue: agente.map_or_else(
                        || Some("agente não encontrado".into()),
                        pendencia_do_agente,
                    ),
                    require_approval: *require_approval,
                    only_if_assigned: *only_if_assigned,
                }
            }
            NodeKind::HumanApproval => WorkflowNodeDto {
                id: node.id.0.clone(),
                label: ROTULO_APROVACAO.into(),
                kind: "approval".into(),
                agent_id: None,
                role: None,
                agent_role: None,
                model: None,
                avatar: String::new(),
                issue: None,
                require_approval: false,
                only_if_assigned: false,
            },
        })
        .collect();

    let edges = workflow
        .edges
        .iter()
        .map(|edge| WorkflowEdgeDto {
            from: edge.from.0.clone(),
            to: edge.to.0.clone(),
            label: rotulo_da_condicao(edge.condition).into(),
            condition: edge.condition,
            max_loops: edge.max_loops,
            when_contains: edge.when_contains.clone(),
        })
        .collect();

    WorkflowPreviewDto { nodes, edges }
}

fn pendencia_do_agente(agente: &Agent) -> Option<String> {
    let faltas: Vec<String> = agente.issues().iter().map(ToString::to_string).collect();
    (!faltas.is_empty()).then(|| faltas.join(", "))
}

fn nome_do_agente(id: &AgentId, agentes: &[Agent]) -> String {
    agentes
        .iter()
        .find(|agente| &agente.id == id)
        .map(|agente| agente.name.clone())
        .unwrap_or_else(|| id.0.clone())
}

fn rotulo_da_condicao(condicao: Condition) -> &'static str {
    match condicao {
        Condition::Always => "Sempre",
        Condition::Request => "Pedido",
        Condition::Approved => "Aprovado",
        Condition::Rejected => "Reprovado",
    }
}

/// Uma linha por pendência, em português, pronta para o erro devolvido ao frontend.
pub fn descrever_pendencias(pendencias: &[WorkflowIssue], agentes: &[Agent]) -> String {
    pendencias
        .iter()
        .map(|pendencia| descrever_pendencia(pendencia, agentes))
        .collect::<Vec<_>>()
        .join("; ")
}

fn descrever_pendencia(pendencia: &WorkflowIssue, agentes: &[Agent]) -> String {
    match pendencia {
        WorkflowIssue::Empty => "o workflow não tem nenhum nó".into(),
        WorkflowIssue::DuplicateNode(id) => format!("nó duplicado: {}", id.0),
        WorkflowIssue::UnknownNode(id) => {
            format!("conexão aponta para um nó inexistente: {}", id.0)
        }
        WorkflowIssue::UnknownAgent(id) => format!("agente não encontrado: {}", id.0),
        WorkflowIssue::IncompleteAgent { agent, missing } => {
            let faltas: Vec<String> = missing.iter().map(ToString::to_string).collect();
            format!(
                "agente '{}' incompleto ({})",
                nome_do_agente(agent, agentes),
                faltas.join(", ")
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agork_core::{PermissionMode, Tool};

    fn agente_completo(nome: &str) -> Agent {
        Agent {
            tool: Some(Tool::Codex),
            role: "Desenvolvedor".into(),
            model: "gpt-5-codex".into(),
            permission: PermissionMode::Auto,
            ..Agent::new(nome)
        }
    }

    fn papel(nome: &str) -> Role {
        Role {
            name: nome.into(),
            skills: Vec::new(),
        }
    }

    fn arestas(visao: &WorkflowPreviewDto) -> Vec<(&str, &str, &str)> {
        visao
            .edges
            .iter()
            .map(|aresta| {
                (
                    aresta.from.as_str(),
                    aresta.to.as_str(),
                    aresta.label.as_str(),
                )
            })
            .collect()
    }

    #[test]
    fn com_papeis_um_no_por_agente_na_ordem_e_papel_sem_agente_marcado() {
        let planejador = Agent {
            role: "Planner".into(),
            ..agente_completo("Planejador")
        };
        let dev = agente_completo("Dev");
        let papeis = [papel("Desenvolvedor"), papel("Planner"), papel("Reviewer")];
        let ordem = [
            "Planner".to_string(),
            "Desenvolvedor".into(),
            "Reviewer".into(),
        ];

        let visao = previa(&[dev.clone(), planejador.clone()], &papeis, &ordem, None);

        let nos: Vec<(&str, &str, Option<&str>, bool)> = visao
            .nodes
            .iter()
            .map(|no| {
                (
                    no.id.as_str(),
                    no.label.as_str(),
                    no.role.as_deref(),
                    no.issue.is_some(),
                )
            })
            .collect();
        assert_eq!(
            nos,
            vec![
                (
                    format!("agente:{}", planejador.id.0).as_str(),
                    "Planejador",
                    Some("Planner"),
                    false
                ),
                ("aprovacao", "Aprovação do plano", None, false),
                (ID_TAREFAS, "Planejador", Some("Planner"), false),
                (
                    format!("agente:{}", dev.id.0).as_str(),
                    "Dev",
                    Some("Desenvolvedor"),
                    false
                ),
                ("papel:reviewer", "Sem agente", Some("Reviewer"), true),
                (ID_FECHAMENTO, "Planejador", Some("Planner"), false),
            ]
        );
        assert_eq!(visao.nodes[0].agent_id, Some(planejador.id.0.clone()));
        assert_eq!(visao.nodes[4].agent_id, None);
        assert_eq!(
            arestas(&visao),
            vec![
                (
                    format!("agente:{}", planejador.id.0).as_str(),
                    "aprovacao",
                    "Sempre"
                ),
                (
                    "aprovacao",
                    format!("agente:{}", planejador.id.0).as_str(),
                    "Reprovado"
                ),
                ("aprovacao", ID_TAREFAS, "Aprovado"),
                (
                    ID_TAREFAS,
                    format!("agente:{}", dev.id.0).as_str(),
                    "Sempre"
                ),
                (
                    format!("agente:{}", dev.id.0).as_str(),
                    "papel:reviewer",
                    "Sempre"
                ),
                ("papel:reviewer", ID_FECHAMENTO, "Sempre"),
            ]
        );
    }

    #[test]
    fn agentes_com_role_repetida_geram_etapas_distintas() {
        let agentes = [
            Agent {
                role: "Dev".into(),
                ..agente_completo("Dev A")
            },
            Agent {
                role: "Dev".into(),
                ..agente_completo("Dev B")
            },
        ];
        let papeis = [papel("Dev")];
        let ordem = ["Dev".to_string()];
        let visao = previa(&agentes, &papeis, &ordem, None);
        assert_eq!(visao.nodes[0].label, "Dev A");
        assert_eq!(visao.nodes[3].label, "Dev B");
        assert_ne!(visao.nodes[0].id, visao.nodes[3].id);
    }

    #[test]
    fn sem_papeis_um_no_por_agente_com_pendencias() {
        let gerente = agente_completo("Gerente");
        let rascunho = Agent::new("Rascunho");

        let visao = previa(&[gerente.clone(), rascunho.clone()], &[], &[], None);

        assert_eq!(visao.nodes[0].id, format!("agente:{}", gerente.id.0));
        assert_eq!(visao.nodes[0].issue, None);
        assert_eq!(visao.nodes[1].id, "aprovacao");
        assert_eq!(visao.nodes[3].label, "Rascunho");
        let pendencia = visao.nodes[3].issue.as_deref().expect("incompleto");
        assert!(
            pendencia.contains("falta o papel"),
            "pendência: {pendencia}"
        );
    }

    #[test]
    fn sem_agentes_nem_papeis_a_previa_fica_vazia() {
        let visao = previa(&[], &[], &[], None);
        assert!(visao.nodes.is_empty());
        assert!(visao.edges.is_empty());
    }

    #[test]
    fn pendencias_viram_texto_em_portugues() {
        let incompleto = Agent::new("Rascunho");
        let pendencias = vec![WorkflowIssue::IncompleteAgent {
            agent: incompleto.id.clone(),
            missing: incompleto.issues(),
        }];
        let texto = descrever_pendencias(&pendencias, std::slice::from_ref(&incompleto));
        assert!(texto.contains("'Rascunho' incompleto"), "texto: {texto}");
        assert!(texto.contains("falta o papel"), "texto: {texto}");
        assert!(texto.contains("falta a ferramenta"), "texto: {texto}");
    }

    #[test]
    fn com_um_agente_o_executor_tem_id_proprio_no_canvas() {
        let dev = agente_completo("Solo");
        let visao = previa(std::slice::from_ref(&dev), &[], &[], None);
        let ids: Vec<&str> = visao.nodes.iter().map(|n| n.id.as_str()).collect();
        let inicio = format!("agente:{}", dev.id.0);
        assert_eq!(ids, vec![inicio.as_str(), ID_APROVACAO, ID_EXECUTOR]);
        assert_eq!(
            arestas(&visao),
            vec![
                (inicio.as_str(), ID_APROVACAO, "Sempre"),
                (ID_APROVACAO, inicio.as_str(), "Reprovado"),
                (ID_APROVACAO, ID_EXECUTOR, "Aprovado"),
            ]
        );
    }
}
