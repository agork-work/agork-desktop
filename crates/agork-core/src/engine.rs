//! Motor de execução de workflows: percorre os nós, passa o contexto entre agentes, trata
//! aprovações humanas e laços com limite de voltas. Fala com as ferramentas só pelo `AgentRunner`.
//!
//! Fluxo de uma execução:
//! 1. Valida o workflow com `Workflow::issues`. Se houver pendências, recusa sem rodar nada.
//! 2. Confere se há adaptador (`AgentRunner`) para toda ferramenta usada pelos agentes.
//! 3. Começa no primeiro nó sem arestas de entrada. Se o grafo tiver ciclos, usa o primeiro
//!    agente na ordem do workflow como início.
//! 4. Em cada nó:
//!    - Agente: monta o prompt com o pedido original, a saída do agente anterior e, se houver,
//!      o comentário de reprovação. Se o agente já rodou neste workflow, passa a sessão anterior
//!      para retomá-la. Guarda a saída e a sessão.
//!    - Aprovação humana: pede a decisão ao `ApprovalGate`, usando a última saída de agente como
//!      plano. Aprovado segue pela aresta `Condition::Approved`; reprovado pela `Condition::Rejected`,
//!      levando o comentário para o próximo agente.
//! 5. Escolhe a aresta de saída: primeiro as da condição do resultado do nó; se não houver, as
//!    `Condition::Always`. Se o nó não tem saída aplicável, a execução termina como `Completed`.
//! 6. Arestas com `max_loops` contam cada passagem. Ao atingir o limite, a execução falha com
//!    `LimitReached`. Arestas sem limite são protegidas pelo teto total de `MAX_PASSOS`.
//!
//! O cancelamento é checado antes de cada nó e logo após cada execução; o motor não interrompe
//! um processo em andamento, apenas repassa a flag ao `RunRequest`.

use std::collections::HashMap;
use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::domain::{
    Agent, AgentId, Condition, Edge, Node, NodeId, NodeKind, Tool, Workflow, WorkflowIssue,
};
use crate::runner::{AgentEvent, AgentRunner, McpServerConfig, RunError, RunOutcome, RunRequest};

/// Teto de nós executados numa mesma execução. Protege contra laços sem `max_loops`.
pub const MAX_PASSOS: usize = 200;

/// Decisão do usuário num nó de aprovação humana.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalDecision {
    Approved,
    /// Reprovado. O comentário segue para o próximo agente.
    Rejected {
        feedback: String,
    },
}

/// Contrato da aprovação humana. A implementação real (interface) virá depois.
pub trait ApprovalGate {
    /// Bloqueia até o usuário decidir. `plan` é a última saída de agente (vazio se não houver).
    fn ask(&mut self, node: &NodeId, plan: &str) -> ApprovalDecision;
}

/// Progresso emitido durante a execução.
#[derive(Debug, Clone, PartialEq)]
pub enum EngineEvent {
    NodeStarted(NodeId),
    /// Evento repassado do adaptador da ferramenta.
    Agent(AgentEvent),
    NodeFinished(NodeId),
    /// O motor está aguardando decisão humana neste nó.
    WaitingApproval(NodeId),
    /// Uma tarefa do plano mudou de estado durante a execução.
    TaskUpdated {
        batch_id: String,
        task_id: String,
        title: String,
        description: String,
        context: String,
        agent_id: String,
        agent_name: String,
        status: String,
        progress: u8,
        closing_log: Option<String>,
    },
    /// Execução concluída.
    Finished,
    /// Execução cancelada pelo usuário.
    Cancelled,
    /// Execução encerrada por erro. Texto pronto para exibir.
    Failed(String),
}

/// Motivo de falha da execução.
#[derive(Debug)]
pub enum EngineError {
    /// O workflow tem pendências; nenhum agente foi executado.
    Invalid(Vec<WorkflowIssue>),
    /// Todo nó tem aresta de entrada, então não há por onde começar.
    NoStartNode,
    /// Há agente que usa uma ferramenta sem adaptador disponível.
    RunnerMissing(Tool),
    /// O adaptador falhou durante a execução de um agente.
    Run { node: NodeId, error: RunError },
    /// Aresta com `max_loops` já foi percorrida o número máximo de vezes.
    LimitReached {
        from: NodeId,
        to: NodeId,
        max_loops: u32,
    },
    /// Passou de `limit` nós sem terminar. Costuma ser laço sem `max_loops`.
    TooManySteps { limit: usize },
    /// Mais de uma aresta de saída aplicável no mesmo nó. Execução paralela não é suportada.
    AmbiguousEdge { from: NodeId },
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EngineError::Invalid(issues) => {
                write!(
                    f,
                    "o workflow tem {} pendência(s) e não pode rodar",
                    issues.len()
                )
            }
            EngineError::NoStartNode => {
                f.write_str("nenhum nó inicial: todo nó tem aresta de entrada")
            }
            EngineError::RunnerMissing(tool) => {
                write!(f, "não há adaptador para a ferramenta {tool}")
            }
            EngineError::Run { node, error } => {
                write!(f, "o agente do nó '{}' falhou: {error}", node.0)
            }
            EngineError::LimitReached {
                from,
                to,
                max_loops,
            } => write!(
                f,
                "a aresta '{}' -> '{}' já foi percorrida {max_loops} vez(es), o limite do laço",
                from.0, to.0
            ),
            EngineError::TooManySteps { limit } => write!(
                f,
                "o workflow passou de {limit} passos; provável laço sem limite de voltas"
            ),
            EngineError::AmbiguousEdge { from } => write!(
                f,
                "o nó '{}' tem mais de uma aresta de saída aplicável",
                from.0
            ),
        }
    }
}

impl std::error::Error for EngineError {}

/// Estado final de uma execução.
#[derive(Debug)]
pub enum RunState {
    Completed,
    Cancelled,
    Failed(EngineError),
}

/// Limite de voltas do laço de reprovação do plano no workflow padrão.
pub const VOLTAS_DO_PLANO: u32 = 3;

/// Workflow padrão a partir dos agentes configurados, na ordem em que foram cadastrados:
/// o primeiro gera o plano; a aprovação humana vem em seguida; depois os demais executam em
/// sequência. Reprovar o plano volta ao primeiro agente, até `VOLTAS_DO_PLANO` vezes.
pub fn sequential_workflow(agents: &[Agent], nome: &str) -> Workflow {
    let mut workflow = Workflow::new(nome);
    if agents.is_empty() {
        // Sem agentes não há o que executar: o workflow fica vazio e `issues` aponta isso.
        return workflow;
    }
    let agente_id = |indice: usize| NodeId(format!("agente-{indice}"));
    let aprovacao = NodeId("aprovacao".to_string());

    for (indice, agent) in agents.iter().enumerate() {
        workflow.nodes.push(Node {
            id: agente_id(indice),
            kind: NodeKind::Agent {
                agent: agent.id.clone(),
            },
            position: (60.0 + indice as f32 * 220.0, 120.0),
        });
    }
    workflow.nodes.push(Node {
        id: aprovacao.clone(),
        kind: NodeKind::HumanApproval,
        position: (60.0 + agents.len() as f32 * 220.0, 120.0),
    });

    if agents.len() == 1 {
        let executor = NodeId("agente-executor".to_string());
        workflow.nodes.push(Node {
            id: executor.clone(),
            kind: NodeKind::Agent {
                agent: agents[0].id.clone(),
            },
            position: (500.0, 120.0),
        });
        workflow.edges.push(Edge {
            from: agente_id(0),
            to: aprovacao.clone(),
            condition: Condition::Always,
            max_loops: None,
            when_contains: None,
        });
        workflow.edges.push(Edge {
            from: aprovacao.clone(),
            to: agente_id(0),
            condition: Condition::Rejected,
            max_loops: Some(VOLTAS_DO_PLANO),
            when_contains: None,
        });
        workflow.edges.push(Edge {
            from: aprovacao,
            to: executor,
            condition: Condition::Approved,
            max_loops: None,
            when_contains: None,
        });
        return workflow;
    }

    workflow.edges.push(Edge {
        from: agente_id(0),
        to: aprovacao.clone(),
        condition: Condition::Always,
        max_loops: None,
        when_contains: None,
    });
    workflow.edges.push(Edge {
        from: aprovacao.clone(),
        to: agente_id(0),
        condition: Condition::Rejected,
        max_loops: Some(VOLTAS_DO_PLANO),
        when_contains: None,
    });

    if agents.len() > 1 {
        workflow.edges.push(Edge {
            from: aprovacao.clone(),
            to: agente_id(1),
            condition: Condition::Approved,
            max_loops: None,
            when_contains: None,
        });
        for indice in 1..agents.len() - 1 {
            workflow.edges.push(Edge {
                from: agente_id(indice),
                to: agente_id(indice + 1),
                condition: Condition::Always,
                max_loops: None,
                when_contains: None,
            });
        }
    }

    workflow
}

/// Resultado de `run_workflow`.
#[derive(Debug)]
pub struct WorkflowRun {
    pub outcome: RunState,
    /// Sessão de cada agente que rodou, para retomada.
    pub sessions: HashMap<AgentId, String>,
    /// Quantidade de nós executados (inclui aprovações).
    pub steps: usize,
    /// Avisos que não param a execução (ex.: mais de um nó inicial).
    pub warnings: Vec<String>,
}

/// Executa um workflow completo.
///
/// `request_text` é o pedido original do usuário; ele entra no prompt de todo agente.
/// Não há panic nem `Result` externo: todo resultado, inclusive erro, vem em `WorkflowRun::outcome`.
// A assinatura é a pedida no contrato da UI (dependências injetadas), então os 8 parâmetros ficam.
#[allow(clippy::too_many_arguments)]
pub fn run_workflow(
    workflow: &Workflow,
    agents: &[Agent],
    request_text: &str,
    working_dir: &Path,
    mcp_servers: &[McpServerConfig],
    runners: &HashMap<Tool, Arc<dyn AgentRunner>>,
    gate: &mut dyn ApprovalGate,
    cancel: Arc<AtomicBool>,
    on_event: &mut dyn FnMut(EngineEvent),
) -> WorkflowRun {
    let mut motor = Motor {
        workflow,
        agents,
        runners,
        working_dir,
        mcp_servers,
        request_text,
        cancel,
        gate,
        on_event,
        sessions: HashMap::new(),
        edge_uses: HashMap::new(),
        last_output: None,
        outputs: Vec::new(),
        feedback: None,
        handoff_pending: false,
        tasks: Vec::new(),
        task_batch_id: None,
        steps: 0,
        warnings: Vec::new(),
    };

    let outcome = match motor.percorrer() {
        Ok(()) => RunState::Completed,
        Err(state) => state,
    };

    let evento = match &outcome {
        RunState::Completed => EngineEvent::Finished,
        RunState::Cancelled => EngineEvent::Cancelled,
        RunState::Failed(error) => EngineEvent::Failed(error.to_string()),
    };
    (motor.on_event)(evento);

    WorkflowRun {
        outcome,
        sessions: motor.sessions,
        steps: motor.steps,
        warnings: motor.warnings,
    }
}

/// Estado de uma execução em andamento. Vive só dentro de `run_workflow`.
struct Motor<'a> {
    workflow: &'a Workflow,
    agents: &'a [Agent],
    runners: &'a HashMap<Tool, Arc<dyn AgentRunner>>,
    working_dir: &'a Path,
    mcp_servers: &'a [McpServerConfig],
    request_text: &'a str,
    cancel: Arc<AtomicBool>,
    gate: &'a mut dyn ApprovalGate,
    on_event: &'a mut dyn FnMut(EngineEvent),
    sessions: HashMap<AgentId, String>,
    /// Quantas vezes cada aresta (pelo índice em `workflow.edges`) já foi percorrida.
    edge_uses: HashMap<usize, u32>,
    /// Saída do último agente executado.
    last_output: Option<String>,
    outputs: Vec<(String, String)>,
    /// Comentário de reprovação aguardando o próximo agente.
    feedback: Option<String>,
    /// A próxima etapa de agente deve executar o plano aprovado.
    handoff_pending: bool,
    tasks: Vec<WorkflowTask>,
    task_batch_id: Option<String>,
    steps: usize,
    warnings: Vec<String>,
}

impl Motor<'_> {
    fn percorrer(&mut self) -> Result<(), RunState> {
        let pendencias = self.workflow.issues(self.agents);
        if !pendencias.is_empty() {
            return Err(RunState::Failed(EngineError::Invalid(pendencias)));
        }
        self.conferir_runners()?;
        if self.cancelado() {
            return Err(RunState::Cancelled);
        }

        let workflow = self.workflow;
        let mut atual = self.escolher_inicio()?;

        loop {
            if self.cancelado() {
                return Err(RunState::Cancelled);
            }
            self.steps += 1;
            if self.steps > MAX_PASSOS {
                return Err(RunState::Failed(EngineError::TooManySteps {
                    limit: MAX_PASSOS,
                }));
            }

            let no = node_at(workflow, atual)?;
            (self.on_event)(EngineEvent::NodeStarted(no.id.clone()));

            let condicao = match &no.kind {
                NodeKind::Agent { agent } => {
                    self.executar_agente(&no.id, agent)?;
                    None
                }
                NodeKind::HumanApproval => Some(self.aprovar(&no.id)),
            };

            (self.on_event)(EngineEvent::NodeFinished(no.id.clone()));
            if self.cancelado() {
                return Err(RunState::Cancelled);
            }

            let Some(indice_aresta) = self.escolher_aresta(atual, condicao)? else {
                return Ok(());
            };
            // Índice vindo de `enumerate` sobre `workflow.edges`, então sempre é válido.
            let aresta = &workflow.edges[indice_aresta];

            if let Some(max_loops) = aresta.max_loops {
                let usos = self.edge_uses.entry(indice_aresta).or_insert(0);
                if *usos >= max_loops {
                    return Err(RunState::Failed(EngineError::LimitReached {
                        from: aresta.from.clone(),
                        to: aresta.to.clone(),
                        max_loops,
                    }));
                }
                *usos += 1;
            }

            atual = self.indice_do_no(&aresta.to)?;
        }
    }

    fn cancelado(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    /// Confere, antes de qualquer execução, que cada ferramenta usada tem adaptador.
    fn conferir_runners(&self) -> Result<(), RunState> {
        for no in &self.workflow.nodes {
            if let NodeKind::Agent { agent } = &no.kind {
                let tool = self
                    .agents
                    .iter()
                    .find(|candidate| &candidate.id == agent)
                    .and_then(|found| found.tool);
                if let Some(tool) = tool {
                    if !self.runners.contains_key(&tool) {
                        return Err(RunState::Failed(EngineError::RunnerMissing(tool)));
                    }
                }
            }
        }
        Ok(())
    }

    /// Primeiro nó sem entrada. Workflows cíclicos usam o primeiro agente como ponto de entrada,
    /// pois um ciclo não tem nós de grau de entrada zero.
    fn escolher_inicio(&mut self) -> Result<usize, RunState> {
        let workflow = self.workflow;
        let sem_entrada: Vec<usize> = workflow
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, no)| !workflow.edges.iter().any(|aresta| aresta.to == no.id))
            .map(|(indice, _)| indice)
            .collect();

        match sem_entrada.as_slice() {
            [] => workflow
                .nodes
                .iter()
                .position(|node| node.id.0 == "agente-0")
                .ok_or(RunState::Failed(EngineError::NoStartNode)),
            [unico] => Ok(*unico),
            [primeiro, demais @ ..] => {
                let escolhido = node_at(workflow, *primeiro)?;
                self.warnings.push(format!(
                    "{} nós sem aresta de entrada; o início é '{}' (primeiro na ordem), os demais são ignorados",
                    demais.len() + 1,
                    escolhido.id.0
                ));
                Ok(*primeiro)
            }
        }
    }

    fn indice_do_no(&self, id: &NodeId) -> Result<usize, RunState> {
        self.workflow
            .nodes
            .iter()
            .position(|no| &no.id == id)
            .ok_or_else(|| {
                RunState::Failed(EngineError::Invalid(vec![WorkflowIssue::UnknownNode(
                    id.clone(),
                )]))
            })
    }

    /// Executa um nó de agente e guarda a saída e a sessão.
    fn executar_agente(&mut self, node: &NodeId, agent_id: &AgentId) -> Result<(), RunState> {
        let agente = self
            .agents
            .iter()
            .find(|candidate| &candidate.id == agent_id)
            .cloned()
            .ok_or_else(|| {
                RunState::Failed(EngineError::Invalid(vec![WorkflowIssue::UnknownAgent(
                    agent_id.clone(),
                )]))
            })?;

        let Some(tool) = agente.tool else {
            return Err(RunState::Failed(EngineError::Invalid(vec![
                WorkflowIssue::IncompleteAgent {
                    agent: agent_id.clone(),
                    missing: agente.issues(),
                },
            ])));
        };
        let runner = self
            .runners
            .get(&tool)
            .cloned()
            .ok_or(RunState::Failed(EngineError::RunnerMissing(tool)))?;

        let assigned_tasks = self
            .tasks
            .iter()
            .filter(|task| task.agent_id.as_str() == agent_id.0.as_str())
            .cloned()
            .collect::<Vec<_>>();
        if self.task_batch_id.is_some() && assigned_tasks.is_empty() && !self.tasks.is_empty() {
            return Ok(());
        }
        let comentario = self.feedback.take();
        let handoff = std::mem::take(&mut self.handoff_pending);
        let roster = if node.0 == "agente-0" {
            self.agents
                .iter()
                .skip(1)
                .map(|agent| (agent.name.clone(), agent.role.clone()))
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let request = RunRequest {
            tool,
            model: agente.model.clone(),
            effort: agente.effort,
            role: format!(
                "Seu nome é {}. Seu papel é: {}",
                agente.name.trim(),
                agente.role.trim()
            ),
            skills: agente.skills.clone(),
            permission: agente.permission,
            prompt: montar_prompt(self.request_text, &self.outputs, comentario.as_deref(), handoff, &assigned_tasks, &roster),
            working_dir: self.working_dir.to_path_buf(),
            session_id: self.sessions.get(agent_id).cloned(),
            mcp_servers: self.mcp_servers.to_vec(),
            cancel: Arc::clone(&self.cancel),
        };

        if !assigned_tasks.is_empty() {
            self.update_tasks(agent_id, "in-progress", None);
        }
        let on_event = &mut *self.on_event;
        let mut progresso = 5_u8;
        let mut progresso_emitido = 0_u8;
        let resultado = runner.run(&request, &mut |evento| {
            match &evento {
                AgentEvent::TextDelta(text) if !text.trim().is_empty() => progresso = (progresso + 1).min(90),
                AgentEvent::ToolUse { .. } => progresso = (progresso + 8).min(90),
                _ => {}
            }
            if !assigned_tasks.is_empty() && (progresso >= progresso_emitido.saturating_add(5) || progresso == 90) {
                progresso_emitido = progresso;
                for task in &assigned_tasks {
                    on_event(EngineEvent::TaskUpdated {
                        batch_id: task.batch_id.clone(), task_id: task.id.clone(), title: task.title.clone(),
                        description: task.description.clone(), context: task.context.clone(), agent_id: task.agent_id.clone(),
                        agent_name: task.agent_name.clone(), status: "in-progress".into(), progress: progresso,
                        closing_log: None,
                    });
                }
            }
            on_event(EngineEvent::Agent(evento));
        });
        for task in &mut self.tasks {
            if task.agent_id.as_str() == agent_id.0.as_str() {
                task.progress = progresso;
            }
        }

        match resultado {
            Ok(RunOutcome {
                session_id,
                final_text,
                ..
            }) => {
                if !assigned_tasks.is_empty() {
                    for task in &mut self.tasks {
                        if task.agent_id.as_str() == agent_id.0.as_str() {
                            task.progress = 100;
                            task.closing_log = Some(final_text.clone());
                        }
                    }
                    self.update_tasks(agent_id, "completed", Some(final_text.clone()));
                }
                if let Some(sessao) = session_id {
                    self.sessions.insert(agent_id.clone(), sessao);
                }
                self.last_output = Some(final_text.clone());
                self.outputs.push((agente.name.clone(), final_text));
                Ok(())
            }
            Err(RunError::Cancelled) => {
                if !assigned_tasks.is_empty() {
                    self.update_tasks(agent_id, "failed", None);
                }
                Err(RunState::Cancelled)
            }
            Err(error) => {
                if !assigned_tasks.is_empty() {
                    self.update_tasks(agent_id, "failed", Some(format!("Falha ao executar a tarefa: {error}")));
                }
                Err(RunState::Failed(EngineError::Run {
                    node: node.clone(),
                    error,
                }))
            }
        }
    }

    /// Pede a decisão humana e devolve a condição correspondente para escolher a aresta.
    fn aprovar(&mut self, node: &NodeId) -> Condition {
        (self.on_event)(EngineEvent::WaitingApproval(node.clone()));
        let plano = self.last_output.clone().unwrap_or_default();
        match self.gate.ask(node, &plano) {
            ApprovalDecision::Approved => {
                self.feedback = None;
                self.handoff_pending = true;
                self.criar_tarefas(&plano);
                Condition::Approved
            }
            ApprovalDecision::Rejected { feedback } => {
                self.feedback = Some(feedback);
                self.tasks.clear();
                self.task_batch_id = None;
                Condition::Rejected
            }
        }
    }

    fn criar_tarefas(&mut self, plano: &str) {
        let executores = if self.agents.len() > 1 {
            self.agents.iter().skip(1).map(|agent| (agent.id.0.clone(), agent.name.clone())).collect::<Vec<_>>()
        } else {
            self.agents.iter().map(|agent| (agent.id.0.clone(), agent.name.clone())).collect::<Vec<_>>()
        };
        if executores.is_empty() {
            return;
        }
        let tarefas = extrair_tarefas(plano);
        let batch_id = uuid::Uuid::new_v4().to_string();
        self.task_batch_id = Some(batch_id.clone());
        self.tasks = tarefas
            .into_iter()
            .enumerate()
            .map(|(index, (title, description, assignee))| {
                let executor_index = assignee
                    .as_deref()
                    .and_then(|name| executores.iter().position(|(_, candidate)| candidate.eq_ignore_ascii_case(name)))
                    .unwrap_or(index % executores.len());
                let (agent_id, agent_name) = &executores[executor_index];
                WorkflowTask {
                    id: format!("{}-{index}", batch_id),
                    batch_id: batch_id.clone(),
                    title,
                    description,
                    context: self.request_text.to_string(),
                    agent_id: agent_id.as_str().to_string(),
                    agent_name: agent_name.as_str().to_string(),
                    status: "pending".into(),
                    progress: 0,
                    closing_log: None,
                }
            })
            .collect();
        self.emit_tasks();
    }

    fn update_tasks(&mut self, agent_id: &AgentId, status: &str, closing_log: Option<String>) {
        let mut changed = false;
        for task in &mut self.tasks {
            if task.agent_id.as_str() == agent_id.0.as_str() && task.status != status {
                task.status = status.into();
                if status == "in-progress" { task.progress = task.progress.max(5); }
                if status == "completed" { task.progress = 100; }
                if closing_log.is_some() { task.closing_log = closing_log.clone(); }
                changed = true;
            }
        }
        if changed {
            self.emit_tasks();
        }
    }

    fn emit_tasks(&mut self) {
        let Some(batch_id) = self.task_batch_id.clone() else {
            return;
        };
        for task in self.tasks.clone() {
            (self.on_event)(EngineEvent::TaskUpdated {
                batch_id: batch_id.clone(),
                task_id: task.id,
                title: task.title,
                description: task.description,
                context: task.context,
                agent_id: task.agent_id,
                agent_name: task.agent_name,
                status: task.status,
                progress: task.progress,
                closing_log: task.closing_log,
            });
        }
    }

    /// Escolhe a aresta de saída do nó `atual`. `None` significa que não há próximo nó.
    fn escolher_aresta(
        &self,
        atual: usize,
        condicao: Option<Condition>,
    ) -> Result<Option<usize>, RunState> {
        let no = node_at(self.workflow, atual)?;
        let saidas: Vec<(usize, &Edge)> = self
            .workflow
            .edges
            .iter()
            .enumerate()
            .filter(|(_, aresta)| aresta.from == no.id)
            .collect();
        let texto = self.last_output.as_deref().unwrap_or("").to_lowercase();
        let escolher = |condition: Condition| -> Vec<usize> {
            let grupo: Vec<_> = saidas
                .iter()
                .filter(|(_, edge)| edge.condition == condition)
                .collect();
            let casadas: Vec<usize> = grupo
                .iter()
                .filter(|(_, edge)| {
                    edge.when_contains
                        .as_ref()
                        .is_some_and(|needle| texto.contains(&needle.to_lowercase()))
                })
                .map(|(index, _)| *index)
                .collect();
            if casadas.is_empty() {
                grupo
                    .iter()
                    .filter(|(_, edge)| edge.when_contains.is_none())
                    .map(|(index, _)| *index)
                    .collect()
            } else {
                casadas
            }
        };
        let especificas = condicao.map(escolher).unwrap_or_default();
        let pedido = escolher(Condition::Request);
        let grupo = if !especificas.is_empty() {
            especificas
        } else if self.steps == 1 && !pedido.is_empty() {
            pedido
        } else {
            escolher(Condition::Always)
        };

        match grupo.as_slice() {
            [] => Ok(None),
            [unica] => Ok(Some(*unica)),
            _ => Err(RunState::Failed(EngineError::AmbiguousEdge {
                from: no.id.clone(),
            })),
        }
    }
}

fn node_at(workflow: &Workflow, indice: usize) -> Result<&crate::domain::Node, RunState> {
    workflow
        .nodes
        .get(indice)
        .ok_or_else(|| RunState::Failed(EngineError::Invalid(vec![WorkflowIssue::Empty])))
}

/// Monta o prompt do agente: pedido original, saída do agente anterior e comentário de reprovação.
/// Não inclui histórico completo; cada seção só aparece quando há conteúdo para ela.
#[derive(Clone)]
struct WorkflowTask {
    batch_id: String,
    id: String,
    title: String,
    description: String,
    context: String,
    agent_id: String,
    agent_name: String,
    status: String,
    progress: u8,
    closing_log: Option<String>,
}

fn extrair_tarefas(plano: &str) -> Vec<(String, String, Option<String>)> {
    let mut na_secao = false;
    let mut tarefas = Vec::new();
    for linha in plano.lines() {
        let linha_trim = linha.trim();
        if linha_trim.starts_with('#') {
            let titulo = linha_trim.trim_start_matches('#').trim().to_lowercase();
            let nivel = linha_trim.chars().take_while(|char| *char == '#').count();
            if nivel <= 2 || titulo.contains("tarefas") || titulo.contains("tasks") {
                na_secao = titulo.contains("tarefas") || titulo.contains("tasks");
            }
            continue;
        }
        if !na_secao {
            continue;
        }
        let Some((prefixo, restante)) = linha_trim.split_once(' ') else {
            continue;
        };
        if prefixo == "-" || prefixo == "*" || prefixo.ends_with('.') {
            let restante = restante.trim();
            let titulo = restante
                .strip_prefix("[ ]")
                .or_else(|| restante.strip_prefix("[x]"))
                .or_else(|| restante.strip_prefix("[X]"))
                .unwrap_or(restante)
                .trim();
            if !titulo.is_empty() {
                let (assignee, item) = if let Some(item) = titulo.strip_prefix('@') {
                    if let Some((name, title)) = item.split_once(':') {
                        (Some(name.trim().to_string()), title.trim())
                    } else {
                        (None, titulo)
                    }
                } else {
                    (None, titulo)
                };
                if !item.is_empty() {
                    let (title, description) = item.split_once(" — ").or_else(|| item.split_once(" - ")).unwrap_or((item, item));
                    tarefas.push((title.trim().chars().take(100).collect(), description.trim().chars().take(500).collect(), assignee));
                }
            }
        }
    }
    if tarefas.is_empty() {
        tarefas.push(("Executar o plano aprovado".into(), "Executar as etapas correspondentes do plano aprovado.".into(), None));
    }
    tarefas
}

fn montar_prompt(
    pedido: &str,
    saidas: &[(String, String)],
    comentario: Option<&str>,
    handoff: bool,
    tarefas: &[WorkflowTask],
    roster: &[(String, String)],
) -> String {
    let mut secoes = vec![format!("## Pedido original\n{pedido}")];
    if handoff {
        secoes.push(
            "## Tarefa aprovada para execução\nO plano abaixo foi aprovado pelo usuário. Você é o agente responsável pelo desenvolvimento: execute a tarefa seguindo esse plano, faça as alterações necessárias no workspace e informe o resultado. Não peça ao usuário para repassar a tarefa.".to_string(),
        );
    }
    if !roster.is_empty() {
        secoes.push(format!(
            "## Agentes disponíveis para receber tarefas\n{}",
            roster.iter().map(|(name, role)| format!("- @{name}: {role}")).collect::<Vec<_>>().join("\n")
        ));
    }
    if !tarefas.is_empty() {
        secoes.push(format!(
            "## Tarefas atribuídas a você\nExecute estas tarefas, distribuídas pelo workflow, sem assumir tarefas atribuídas aos outros agentes:\n{}",
            tarefas.iter().map(|tarefa| format!("- [ ] {} — {}", tarefa.title, tarefa.description)).collect::<Vec<_>>().join("\n")
        ));
    }
    for (agente, saida) in saidas {
        secoes.push(format!("## Saída de {agente}\n{saida}"));
    }
    if let Some(comentario) = comentario {
        secoes.push(format!(
            "## Comentário de reprovação do usuário\n{comentario}"
        ));
    }
    secoes.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Edge, Node, PermissionMode};
    use crate::runner::Usage;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    fn travar<T>(valor: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        valor.lock().unwrap_or_else(|erro| erro.into_inner())
    }

    /// Runner falso: devolve respostas roteirizadas (texto vazio quando acabam) e registra
    /// cada `RunRequest` recebido. Pode sinalizar cancelamento durante a execução.
    struct FakeRunner {
        respostas: Mutex<VecDeque<Result<String, RunError>>>,
        chamadas: Mutex<Vec<RunRequest>>,
        cancelar_ao_rodar: Option<Arc<AtomicBool>>,
    }

    impl FakeRunner {
        fn com_respostas(respostas: Vec<Result<String, RunError>>) -> Arc<FakeRunner> {
            Arc::new(FakeRunner {
                respostas: Mutex::new(respostas.into()),
                chamadas: Mutex::new(Vec::new()),
                cancelar_ao_rodar: None,
            })
        }

        fn pedidos(&self) -> Vec<RunRequest> {
            travar(&self.chamadas).clone()
        }
    }

    impl AgentRunner for FakeRunner {
        fn tool(&self) -> Tool {
            Tool::ClaudeCode
        }

        fn run(
            &self,
            request: &RunRequest,
            on_event: &mut dyn FnMut(AgentEvent),
        ) -> Result<RunOutcome, RunError> {
            travar(&self.chamadas).push(request.clone());
            on_event(AgentEvent::Text("trabalhando".into()));
            if let Some(flag) = &self.cancelar_ao_rodar {
                flag.store(true, Ordering::SeqCst);
            }
            let resposta = travar(&self.respostas)
                .pop_front()
                .unwrap_or_else(|| Ok(String::new()));
            resposta.map(|texto| RunOutcome {
                session_id: Some("sessao-1".into()),
                final_text: texto,
                usage: Usage::default(),
            })
        }
    }

    /// Gate falso: devolve decisões roteirizadas (aprova quando acabam) e registra os planos.
    struct GateFalso {
        decisoes: VecDeque<ApprovalDecision>,
        pedidos: Vec<(NodeId, String)>,
    }

    impl GateFalso {
        fn com(decisoes: Vec<ApprovalDecision>) -> GateFalso {
            GateFalso {
                decisoes: decisoes.into(),
                pedidos: Vec::new(),
            }
        }
    }

    impl ApprovalGate for GateFalso {
        fn ask(&mut self, node: &NodeId, plan: &str) -> ApprovalDecision {
            self.pedidos.push((node.clone(), plan.to_string()));
            self.decisoes
                .pop_front()
                .unwrap_or(ApprovalDecision::Approved)
        }
    }

    fn reprovado(texto: &str) -> ApprovalDecision {
        ApprovalDecision::Rejected {
            feedback: texto.into(),
        }
    }

    fn agente_completo(nome: &str, papel: &str) -> Agent {
        Agent {
            tool: Some(Tool::ClaudeCode),
            model: "claude-opus-5-5".into(),
            role: papel.into(),
            skills: vec!["rust".into()],
            permission: PermissionMode::AcceptEdits,
            ..Agent::new(nome)
        }
    }

    fn no_agente(id: &str, agente: &Agent) -> Node {
        Node {
            id: NodeId(id.into()),
            kind: NodeKind::Agent {
                agent: agente.id.clone(),
            },
            position: (0.0, 0.0),
        }
    }

    fn no_aprovacao(id: &str) -> Node {
        Node {
            id: NodeId(id.into()),
            kind: NodeKind::HumanApproval,
            position: (0.0, 0.0),
        }
    }

    fn aresta(de: &str, para: &str, condicao: Condition, max_loops: Option<u32>) -> Edge {
        Edge {
            from: NodeId(de.into()),
            to: NodeId(para.into()),
            condition: condicao,
            max_loops,
            when_contains: None,
        }
    }

    fn fluxo(nodes: Vec<Node>, edges: Vec<Edge>) -> Workflow {
        Workflow {
            id: "teste".into(),
            name: "Teste".into(),
            nodes,
            edges,
        }
    }

    fn runners_com(runner: &Arc<FakeRunner>) -> HashMap<Tool, Arc<dyn AgentRunner>> {
        let mut mapa: HashMap<Tool, Arc<dyn AgentRunner>> = HashMap::new();
        let dyn_runner: Arc<dyn AgentRunner> = Arc::clone(runner) as Arc<dyn AgentRunner>;
        mapa.insert(Tool::ClaudeCode, dyn_runner);
        mapa
    }

    /// Executa e devolve o resultado junto com os eventos emitidos.
    fn executar(
        workflow: &Workflow,
        agentes: &[Agent],
        runners: &HashMap<Tool, Arc<dyn AgentRunner>>,
        gate: &mut GateFalso,
        cancel: Arc<AtomicBool>,
    ) -> (WorkflowRun, Vec<EngineEvent>) {
        let mut eventos = Vec::new();
        let mut registrar = |evento: EngineEvent| eventos.push(evento);
        let run = run_workflow(
            workflow,
            agentes,
            "criar login",
            Path::new("/projeto"),
            &[],
            runners,
            gate,
            cancel,
            &mut registrar,
        );
        (run, eventos)
    }

    fn nova_flag() -> Arc<AtomicBool> {
        Arc::new(AtomicBool::new(false))
    }

    #[test]
    fn fluxo_linear_com_aprovacao_completa() {
        let gerente = agente_completo("Gerente", "Manager");
        let dev = agente_completo("Dev", "Developer");
        let workflow = fluxo(
            vec![
                no_agente("gerente", &gerente),
                no_aprovacao("aprovacao"),
                no_agente("dev", &dev),
            ],
            vec![
                aresta("gerente", "aprovacao", Condition::Always, None),
                aresta("aprovacao", "dev", Condition::Approved, None),
            ],
        );
        let runner = FakeRunner::com_respostas(vec![Ok("plano".into()), Ok("codigo".into())]);
        let mut gate = GateFalso::com(vec![ApprovalDecision::Approved]);

        let (run, eventos) = executar(
            &workflow,
            &[gerente, dev],
            &runners_com(&runner),
            &mut gate,
            nova_flag(),
        );

        assert!(matches!(run.outcome, RunState::Completed));
        assert_eq!(run.steps, 3);
        assert_eq!(
            gate.pedidos,
            vec![(NodeId("aprovacao".into()), "plano".to_string())]
        );

        let pedidos = runner.pedidos();
        assert_eq!(pedidos.len(), 2);
        assert!(pedidos[1].prompt.contains("criar login"));
        assert!(pedidos[1].prompt.contains("plano"));
        assert!(!pedidos[1].prompt.contains("Comentário de reprovação"));
        assert_eq!(pedidos[1].session_id, None);

        assert!(eventos.contains(&EngineEvent::WaitingApproval(NodeId("aprovacao".into()))));
        assert!(eventos.contains(&EngineEvent::Agent(AgentEvent::Text("trabalhando".into()))));
        assert_eq!(eventos.last(), Some(&EngineEvent::Finished));
    }

    #[test]
    fn reprovacao_volta_ao_desenvolvedor_e_depois_aprovado_retoma_sessao() {
        let gerente = agente_completo("Gerente", "Manager");
        let dev = agente_completo("Dev", "Developer");
        let revisor = agente_completo("Revisor", "Reviewer");
        let workflow = fluxo(
            vec![
                no_agente("gerente", &gerente),
                no_aprovacao("aprovacao"),
                no_agente("dev", &dev),
                no_agente("entrega", &revisor),
            ],
            vec![
                aresta("gerente", "aprovacao", Condition::Always, None),
                aresta("aprovacao", "dev", Condition::Rejected, Some(3)),
                aresta("dev", "aprovacao", Condition::Always, None),
                aresta("aprovacao", "entrega", Condition::Approved, None),
            ],
        );
        let runner = FakeRunner::com_respostas(vec![
            Ok("plano".into()),
            Ok("codigo v1".into()),
            Ok("codigo v2".into()),
            Ok("ok".into()),
        ]);
        let mut gate = GateFalso::com(vec![
            reprovado("troque a lib"),
            reprovado("use serde"),
            ApprovalDecision::Approved,
        ]);

        let (run, _) = executar(
            &workflow,
            &[gerente, dev.clone(), revisor.clone()],
            &runners_com(&runner),
            &mut gate,
            nova_flag(),
        );

        assert!(matches!(run.outcome, RunState::Completed));
        assert_eq!(run.steps, 7);
        assert_eq!(gate.pedidos.len(), 3);
        assert_eq!(gate.pedidos[1].1, "codigo v1");

        let pedidos = runner.pedidos();
        assert_eq!(pedidos.len(), 4);

        // Primeira vez no dev: recebe o comentário da primeira reprovação e ainda não tem sessão.
        assert!(pedidos[1].prompt.contains("troque a lib"));
        assert_eq!(pedidos[1].session_id, None);

        // Segunda vez no dev: retoma a sessão e recebe só o comentário da segunda reprovação.
        assert!(pedidos[2].prompt.contains("use serde"));
        assert!(!pedidos[2].prompt.contains("troque a lib"));
        assert_eq!(pedidos[2].session_id.as_deref(), Some("sessao-1"));
        assert!(pedidos[2].prompt.contains("codigo v1"));

        // O revisor é outro agente: não herda a sessão do dev nem o comentário já consumido.
        assert_eq!(pedidos[3].session_id, None);
        assert!(pedidos[3].prompt.contains("codigo v2"));
        assert!(!pedidos[3].prompt.contains("use serde"));

        assert_eq!(
            run.sessions.get(&dev.id).map(String::as_str),
            Some("sessao-1")
        );
    }

    #[test]
    fn limite_de_laco_gera_limit_reached() {
        let gerente = agente_completo("Gerente", "Manager");
        let dev = agente_completo("Dev", "Developer");
        let workflow = fluxo(
            vec![
                no_agente("gerente", &gerente),
                no_aprovacao("aprovacao"),
                no_agente("dev", &dev),
            ],
            vec![
                aresta("gerente", "aprovacao", Condition::Always, None),
                aresta("aprovacao", "dev", Condition::Rejected, Some(2)),
                aresta("dev", "aprovacao", Condition::Always, None),
            ],
        );
        let runner = FakeRunner::com_respostas(vec![]);
        let mut gate = GateFalso::com(vec![reprovado("a"), reprovado("b"), reprovado("c")]);

        let (run, eventos) = executar(
            &workflow,
            &[gerente, dev],
            &runners_com(&runner),
            &mut gate,
            nova_flag(),
        );

        assert!(matches!(
            run.outcome,
            RunState::Failed(EngineError::LimitReached { max_loops: 2, .. })
        ));
        assert_eq!(gate.pedidos.len(), 3);
        assert_eq!(runner.pedidos().len(), 3);
        assert!(
            matches!(eventos.last(), Some(EngineEvent::Failed(texto)) if texto.contains("limite"))
        );
    }

    #[test]
    fn workflow_invalido_nao_executa_nenhum_agente() {
        let incompleto = Agent::new("Dev");
        let workflow = fluxo(vec![no_agente("dev", &incompleto)], vec![]);
        let runner = FakeRunner::com_respostas(vec![]);
        let mut gate = GateFalso::com(vec![]);

        let (run, _) = executar(
            &workflow,
            std::slice::from_ref(&incompleto),
            &runners_com(&runner),
            &mut gate,
            nova_flag(),
        );

        assert!(
            matches!(run.outcome, RunState::Failed(EngineError::Invalid(ref issues)) if !issues.is_empty())
        );
        assert_eq!(run.steps, 0);
        assert!(runner.pedidos().is_empty());
    }

    #[test]
    fn ferramenta_sem_runner_falha_antes_de_executar() {
        let mut agente = agente_completo("Dev", "Developer");
        agente.tool = Some(Tool::Codex);
        let workflow = fluxo(vec![no_agente("dev", &agente)], vec![]);
        let runner = FakeRunner::com_respostas(vec![]);
        let mut gate = GateFalso::com(vec![]);

        let (run, _) = executar(
            &workflow,
            std::slice::from_ref(&agente),
            &runners_com(&runner),
            &mut gate,
            nova_flag(),
        );

        assert!(matches!(
            run.outcome,
            RunState::Failed(EngineError::RunnerMissing(Tool::Codex))
        ));
        assert!(runner.pedidos().is_empty());
    }

    #[test]
    fn cancelamento_interrompe_antes_do_proximo_no() {
        let gerente = agente_completo("Gerente", "Manager");
        let dev = agente_completo("Dev", "Developer");
        let workflow = fluxo(
            vec![no_agente("gerente", &gerente), no_agente("dev", &dev)],
            vec![aresta("gerente", "dev", Condition::Always, None)],
        );
        let cancel = nova_flag();
        let runner = Arc::new(FakeRunner {
            respostas: Mutex::new(VecDeque::new()),
            chamadas: Mutex::new(Vec::new()),
            cancelar_ao_rodar: Some(Arc::clone(&cancel)),
        });
        let mut gate = GateFalso::com(vec![]);

        let (run, eventos) = executar(
            &workflow,
            &[gerente, dev],
            &runners_com(&runner),
            &mut gate,
            cancel,
        );

        assert!(matches!(run.outcome, RunState::Cancelled));
        assert_eq!(run.steps, 1);
        assert_eq!(runner.pedidos().len(), 1);
        assert_eq!(eventos.last(), Some(&EngineEvent::Cancelled));
    }

    #[test]
    fn no_de_agente_sem_saida_finaliza_completed() {
        let gerente = agente_completo("Gerente", "Manager");
        let workflow = fluxo(vec![no_agente("gerente", &gerente)], vec![]);
        let runner = FakeRunner::com_respostas(vec![Ok("feito".into())]);
        let mut gate = GateFalso::com(vec![]);

        let (run, _) = executar(
            &workflow,
            std::slice::from_ref(&gerente),
            &runners_com(&runner),
            &mut gate,
            nova_flag(),
        );

        assert!(matches!(run.outcome, RunState::Completed));
        assert_eq!(run.steps, 1);
        assert_eq!(runner.pedidos().len(), 1);
    }

    #[test]
    fn varios_inicios_usam_o_primeiro_e_registram_aviso() {
        let gerente = agente_completo("Gerente", "Manager");
        let workflow = fluxo(
            vec![
                no_agente("primeiro", &gerente),
                no_agente("segundo", &gerente),
            ],
            vec![],
        );
        let runner = FakeRunner::com_respostas(vec![]);
        let mut gate = GateFalso::com(vec![]);

        let (run, _) = executar(
            &workflow,
            std::slice::from_ref(&gerente),
            &runners_com(&runner),
            &mut gate,
            nova_flag(),
        );

        assert!(matches!(run.outcome, RunState::Completed));
        assert_eq!(run.warnings.len(), 1);
        assert!(run.warnings[0].contains("primeiro"));
        assert_eq!(run.steps, 1);
    }

    #[test]
    fn todo_no_com_entrada_gera_no_start_node() {
        let gerente = agente_completo("Gerente", "Manager");
        let workflow = fluxo(
            vec![no_agente("a", &gerente), no_agente("b", &gerente)],
            vec![
                aresta("a", "b", Condition::Always, None),
                aresta("b", "a", Condition::Always, None),
            ],
        );
        let runner = FakeRunner::com_respostas(vec![]);
        let mut gate = GateFalso::com(vec![]);

        let (run, _) = executar(
            &workflow,
            std::slice::from_ref(&gerente),
            &runners_com(&runner),
            &mut gate,
            nova_flag(),
        );

        assert!(matches!(
            run.outcome,
            RunState::Failed(EngineError::NoStartNode)
        ));
        assert!(runner.pedidos().is_empty());
    }

    #[test]
    fn laco_sem_limite_esbarra_no_teto_de_passos() {
        let gerente = agente_completo("Gerente", "Manager");
        let dev = agente_completo("Dev", "Developer");
        // "inicio" entra no laço; sem ele o laço não teria nó inicial.
        let workflow = fluxo(
            vec![
                no_agente("inicio", &dev),
                no_agente("gerente", &gerente),
                no_agente("dev", &dev),
            ],
            vec![
                aresta("inicio", "gerente", Condition::Always, None),
                aresta("gerente", "dev", Condition::Always, None),
                aresta("dev", "gerente", Condition::Always, None),
            ],
        );
        let runner = FakeRunner::com_respostas(vec![]);
        let mut gate = GateFalso::com(vec![]);

        let (run, _) = executar(
            &workflow,
            &[gerente, dev],
            &runners_com(&runner),
            &mut gate,
            nova_flag(),
        );

        assert!(matches!(
            run.outcome,
            RunState::Failed(EngineError::TooManySteps { limit: MAX_PASSOS })
        ));
        assert_eq!(runner.pedidos().len(), MAX_PASSOS);
    }

    #[test]
    fn workflow_padrao_e_valido_e_segue_a_ordem_dos_agentes() {
        use crate::domain::{Agent, PermissionMode, Tool};
        let agente = |nome: &str| Agent {
            tool: Some(Tool::ClaudeCode),
            model: "modelo".into(),
            role: "papel".into(),
            permission: PermissionMode::AcceptEdits,
            ..Agent::new(nome)
        };
        let agentes = vec![agente("Gerente"), agente("Dev"), agente("Revisor")];
        let workflow = sequential_workflow(&agentes, "padrão");

        assert!(workflow.is_valid(&agentes));
        // 3 agentes + aprovação; laço de reprovação com limite; sequência Dev -> Revisor.
        assert_eq!(workflow.nodes.len(), 4);
        assert!(workflow
            .edges
            .iter()
            .any(|e| e.condition == Condition::Rejected && e.max_loops == Some(VOLTAS_DO_PLANO)));
        assert!(workflow
            .edges
            .iter()
            .any(|e| e.from == NodeId("agente-1".into()) && e.to == NodeId("agente-2".into())));
    }

    #[test]
    fn workflow_padrao_sem_agentes_nao_e_valido() {
        let workflow = sequential_workflow(&[], "vazio");
        assert!(!workflow.is_valid(&[]));
    }
}
