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

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::Duration;

use crate::domain::{
    Agent, AgentId, Condition, Edge, Node, NodeId, NodeKind, Tool, Workflow, WorkflowIssue,
};
use crate::runner::{
    AgentEvent, AgentRunner, McpServerConfig, RunError, RunOutcome, RunRequest, Usage,
};

/// Teto de nós executados numa mesma execução. Protege contra laços sem `max_loops`.
pub const MAX_PASSOS: usize = 200;
/// Limite de chamadas simultâneas de CLI dentro de uma árvore de execução.
pub const MAX_RUNNERS_CONCURRENTES: usize = 4;
/// Limite de chamadas concorrentes à mesma ferramenta.
pub const MAX_RUNNERS_POR_FERRAMENTA: usize = 2;

struct RunnerLimiter {
    disponiveis: Mutex<usize>,
    mudou: Condvar,
}

impl RunnerLimiter {
    fn novo(limite: usize) -> Self {
        Self {
            disponiveis: Mutex::new(limite.max(1)),
            mudou: Condvar::new(),
        }
    }

    fn adquirir(self: &Arc<Self>, cancelar: &AtomicBool) -> Option<RunnerPermit> {
        let mut disponiveis = self.disponiveis.lock().ok()?;
        while *disponiveis == 0 && !cancelar.load(Ordering::SeqCst) {
            let espera = self
                .mudou
                .wait_timeout(disponiveis, Duration::from_millis(50))
                .ok()?;
            disponiveis = espera.0;
        }
        if cancelar.load(Ordering::SeqCst) {
            return None;
        }
        *disponiveis -= 1;
        Some(RunnerPermit(Arc::clone(self)))
    }
}

struct RunnerPermit(Arc<RunnerLimiter>);

impl Drop for RunnerPermit {
    fn drop(&mut self) {
        if let Ok(mut disponiveis) = self.0.disponiveis.lock() {
            *disponiveis += 1;
            self.0.mudou.notify_one();
        }
    }
}

struct RunnerLimits {
    global: Arc<RunnerLimiter>,
    por_ferramenta: HashMap<Tool, Arc<RunnerLimiter>>,
}

impl RunnerLimits {
    fn novo() -> Self {
        let ferramentas = [
            Tool::ClaudeCode,
            Tool::Codex,
            Tool::Antigravity,
            Tool::OpenCode,
            Tool::DeepSeek,
            Tool::OpenAiCompatible,
        ];
        Self {
            global: Arc::new(RunnerLimiter::novo(MAX_RUNNERS_CONCURRENTES)),
            por_ferramenta: ferramentas
                .into_iter()
                .map(|tool| {
                    (
                        tool,
                        Arc::new(RunnerLimiter::novo(MAX_RUNNERS_POR_FERRAMENTA)),
                    )
                })
                .collect(),
        }
    }

    fn admitir(&self, tool: Tool, cancelar: &AtomicBool) -> Option<RunnerAdmission> {
        let ferramenta = self.por_ferramenta.get(&tool)?.adquirir(cancelar)?;
        let global = self.global.adquirir(cancelar)?;
        Some(RunnerAdmission {
            _global: global,
            _ferramenta: ferramenta,
        })
    }
}

struct RunnerAdmission {
    _global: RunnerPermit,
    _ferramenta: RunnerPermit,
}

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
    /// Uso de tokens com a ferramenta de origem para distinguir incrementos de snapshots.
    Usage {
        tool: Tool,
        usage: Usage,
    },
    NodeFinished(NodeId),
    /// O motor está aguardando decisão humana neste nó.
    WaitingApproval(NodeId),
    /// Tarefas prontas e bloqueadas até o usuário liberar a execução.
    WaitingTasksRelease,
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

/// Limite de voltas do laço de reprovação/entrevista do plano no workflow padrão.
pub const VOLTAS_DO_PLANO: u32 = 10;
pub const ID_TAREFAS: &str = "agente-tarefas";
pub const ID_FECHAMENTO: &str = "agente-fechamento";

/// Workflow padrão a partir dos agentes configurados, na ordem em que foram cadastrados:
/// o primeiro gera o plano; a aprovação humana vem em seguida; depois o primeiro agente cria
/// `## Tarefas`, os especialistas executam com autorização e o primeiro agente atualiza o plano
/// ao final. Reprovar o plano volta ao primeiro agente, até `VOLTAS_DO_PLANO` vezes.
pub fn sequential_workflow(agents: &[Agent], nome: &str) -> Workflow {
    let mut workflow = Workflow::new(nome);
    if agents.is_empty() {
        // Sem agentes não há o que executar: o workflow fica vazio e `issues` aponta isso.
        return workflow;
    }
    let agente_id = |indice: usize| NodeId(format!("agente-{indice}"));
    let aprovacao = NodeId("aprovacao".to_string());

    workflow.nodes.push(Node {
        id: agente_id(0),
        kind: NodeKind::agent(agents[0].id.clone()),
        position: (60.0, 120.0),
    });
    workflow.nodes.push(Node {
        id: aprovacao.clone(),
        kind: NodeKind::HumanApproval,
        position: (280.0, 120.0),
    });

    if agents.len() == 1 {
        let executor = NodeId("agente-executor".to_string());
        workflow.nodes.push(Node {
            id: executor.clone(),
            kind: NodeKind::Agent {
                agent: agents[0].id.clone(),
                require_approval: true,
                only_if_assigned: false,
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

    let tarefas = NodeId(ID_TAREFAS.to_string());
    workflow.nodes.push(Node {
        id: tarefas.clone(),
        kind: NodeKind::agent(agents[0].id.clone()),
        position: (500.0, 120.0),
    });

    for (indice, agent) in agents.iter().enumerate().skip(1) {
        let ultimo_com_testes = agents.len() >= 3 && indice == agents.len() - 1;
        let somente_se_atribuido = agents.len() >= 3 && !ultimo_com_testes;
        workflow.nodes.push(Node {
            id: agente_id(indice),
            kind: NodeKind::Agent {
                agent: agent.id.clone(),
                require_approval: !ultimo_com_testes,
                only_if_assigned: somente_se_atribuido,
            },
            position: (500.0 + indice as f32 * 220.0, 120.0),
        });
    }

    let fechamento = NodeId(ID_FECHAMENTO.to_string());
    workflow.nodes.push(Node {
        id: fechamento.clone(),
        kind: NodeKind::agent(agents[0].id.clone()),
        position: (500.0 + agents.len() as f32 * 220.0, 120.0),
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
        to: tarefas.clone(),
        condition: Condition::Approved,
        max_loops: None,
        when_contains: None,
    });
    if agents.len() >= 4 {
        let ultimo_indice = agents.len() - 1;
        for indice in 1..ultimo_indice {
            workflow.edges.push(Edge {
                from: tarefas.clone(),
                to: agente_id(indice),
                condition: Condition::Always,
                max_loops: None,
                when_contains: None,
            });
            workflow.edges.push(Edge {
                from: agente_id(indice),
                to: agente_id(ultimo_indice),
                condition: Condition::Always,
                max_loops: None,
                when_contains: None,
            });
        }
    } else {
        workflow.edges.push(Edge {
            from: tarefas,
            to: agente_id(1),
            condition: Condition::Always,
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
    workflow.edges.push(Edge {
        from: agente_id(agents.len() - 1),
        to: fechamento,
        condition: Condition::Always,
        max_loops: None,
        when_contains: None,
    });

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
        approved_plan: None,
        feedback: None,
        handoff_pending: false,
        tasks: Vec::new(),
        task_batch_id: None,
        runner_limits: Arc::new(RunnerLimits::novo()),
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
    /// Plano aprovado pelo usuário, preservado para todos os executores subsequentes.
    approved_plan: Option<String>,
    /// Comentário de reprovação aguardando o próximo agente.
    feedback: Option<String>,
    /// A próxima etapa de agente deve executar o plano aprovado.
    handoff_pending: bool,
    tasks: Vec<WorkflowTask>,
    task_batch_id: Option<String>,
    runner_limits: Arc<RunnerLimits>,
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

        let inicio = self.escolher_inicio()?;
        self.percorrer_de(inicio, None)
    }

    fn percorrer_de(&mut self, inicio: usize, stop_at: Option<usize>) -> Result<(), RunState> {
        let workflow = self.workflow;
        let mut atual = inicio;

        loop {
            if Some(atual) == stop_at {
                return Ok(());
            }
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
                NodeKind::Agent {
                    agent,
                    require_approval,
                    only_if_assigned,
                } => self.executar_agente(&no.id, agent, *require_approval, *only_if_assigned)?,
                NodeKind::HumanApproval => Some(self.aprovar(&no.id)),
            };

            (self.on_event)(EngineEvent::NodeFinished(no.id.clone()));
            if self.cancelado() {
                return Err(RunState::Cancelled);
            }
            if condicao == Some(Condition::Rejected)
                && !workflow
                    .edges
                    .iter()
                    .any(|aresta| aresta.from == no.id && aresta.condition == Condition::Rejected)
            {
                return Err(RunState::Cancelled);
            }

            let arestas = self.escolher_arestas(atual, condicao)?;
            if arestas.is_empty() {
                return Ok(());
            }
            for &indice_aresta in &arestas {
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
            }

            if arestas.len() == 1 {
                let aresta = &workflow.edges[arestas[0]];
                atual = self.indice_do_no(&aresta.to)?;
                continue;
            }

            let destinos: Vec<usize> = arestas
                .iter()
                .map(|&idx| self.indice_do_no(&workflow.edges[idx].to))
                .collect::<Result<Vec<_>, _>>()?;
            let join = self.encontrar_juncao(&destinos);
            self.executar_ramos_paralelos(&destinos, join)?;
            match join {
                Some(join_idx) => atual = join_idx,
                None => return Ok(()),
            }
        }
    }

    fn encontrar_juncao(&self, inicios: &[usize]) -> Option<usize> {
        let mut conjuntos: Vec<HashMap<usize, usize>> = Vec::with_capacity(inicios.len());
        for &inicio in inicios {
            let mut dist: HashMap<usize, usize> = HashMap::new();
            let mut fila = VecDeque::new();
            dist.insert(inicio, 0);
            fila.push_back(inicio);
            while let Some(no_idx) = fila.pop_front() {
                let d = dist[&no_idx];
                let no_id = &self.workflow.nodes[no_idx].id;
                for edge in &self.workflow.edges {
                    if &edge.from == no_id {
                        if let Ok(prox) = self.indice_do_no(&edge.to) {
                            if let std::collections::hash_map::Entry::Vacant(entrada) =
                                dist.entry(prox)
                            {
                                entrada.insert(d + 1);
                                fila.push_back(prox);
                            }
                        }
                    }
                }
            }
            conjuntos.push(dist);
        }
        let primeiro = conjuntos.first()?;
        let mut melhor: Option<(usize, usize)> = None;
        for &cand in primeiro.keys() {
            if conjuntos.iter().all(|m| m.contains_key(&cand)) {
                let soma: usize = conjuntos.iter().map(|m| m[&cand]).sum();
                if melhor.is_none_or(|(_, best_sum)| soma < best_sum) {
                    melhor = Some((cand, soma));
                }
            }
        }
        melhor.map(|(idx, _)| idx)
    }

    fn executar_ramos_paralelos(
        &mut self,
        destinos: &[usize],
        join: Option<usize>,
    ) -> Result<(), RunState> {
        enum Msg {
            Event(EngineEvent),
            Ask {
                node: NodeId,
                plan: String,
                reply: mpsc::Sender<ApprovalDecision>,
            },
        }
        struct BranchGate {
            tx: mpsc::Sender<Msg>,
        }
        impl ApprovalGate for BranchGate {
            fn ask(&mut self, node: &NodeId, plan: &str) -> ApprovalDecision {
                let (reply_tx, reply_rx) = mpsc::channel();
                let _ = self.tx.send(Msg::Ask {
                    node: node.clone(),
                    plan: plan.to_string(),
                    reply: reply_tx,
                });
                reply_rx.recv().unwrap_or(ApprovalDecision::Rejected {
                    feedback: "canal fechado".into(),
                })
            }
        }
        struct BranchResult {
            outcome: Result<(), RunState>,
            sessions: HashMap<AgentId, String>,
            outputs: Vec<(String, String)>,
            last_output: Option<String>,
            tasks: Vec<WorkflowTask>,
            steps: usize,
            warnings: Vec<String>,
        }

        let base_sessions = self.sessions.clone();
        let base_edge_uses = self.edge_uses.clone();
        let base_outputs = self.outputs.clone();
        let base_approved_plan = self.approved_plan.clone();
        let base_last_output = self.last_output.clone();
        let base_feedback = self.feedback.clone();
        let base_handoff = self.handoff_pending;
        let base_tasks = self.tasks.clone();
        let base_batch_id = self.task_batch_id.clone();

        let resultados = std::thread::scope(|scope| {
            let (tx, rx) = mpsc::channel::<Msg>();
            let mut handles = Vec::with_capacity(destinos.len());
            for &inicio in destinos {
                let tx_ramo = tx.clone();
                let wf = self.workflow;
                let agents = self.agents;
                let runners = self.runners;
                let working_dir = self.working_dir;
                let mcp_servers = self.mcp_servers;
                let request_text = self.request_text;
                let cancel = Arc::clone(&self.cancel);
                let sessions = base_sessions.clone();
                let edge_uses = base_edge_uses.clone();
                let outputs = base_outputs.clone();
                let approved_plan = base_approved_plan.clone();
                let last_output = base_last_output.clone();
                let feedback = base_feedback.clone();
                let tasks = base_tasks.clone();
                let task_batch_id = base_batch_id.clone();
                let runner_limits = Arc::clone(&self.runner_limits);

                handles.push(scope.spawn(move || {
                    let mut gate = BranchGate {
                        tx: tx_ramo.clone(),
                    };
                    let mut emit = |ev: EngineEvent| {
                        let _ = tx_ramo.send(Msg::Event(ev));
                    };
                    let mut sub = Motor {
                        workflow: wf,
                        agents,
                        runners,
                        working_dir,
                        mcp_servers,
                        request_text,
                        cancel,
                        gate: &mut gate,
                        on_event: &mut emit,
                        sessions,
                        edge_uses,
                        last_output,
                        outputs,
                        approved_plan,
                        feedback,
                        handoff_pending: base_handoff,
                        tasks,
                        task_batch_id,
                        runner_limits,
                        steps: 0,
                        warnings: Vec::new(),
                    };
                    let outcome = sub.percorrer_de(inicio, join);
                    BranchResult {
                        outcome,
                        sessions: sub.sessions,
                        outputs: sub.outputs,
                        last_output: sub.last_output,
                        tasks: sub.tasks,
                        steps: sub.steps,
                        warnings: sub.warnings,
                    }
                }));
            }
            drop(tx);

            while let Ok(msg) = rx.recv() {
                match msg {
                    Msg::Event(ev) => (self.on_event)(ev),
                    Msg::Ask { node, plan, reply } => {
                        let decision = self.gate.ask(&node, &plan);
                        let _ = reply.send(decision);
                    }
                }
            }

            handles
                .into_iter()
                .map(|h| h.join().expect("thread do ramo paralelo"))
                .collect::<Vec<_>>()
        });

        let base_out_len = base_outputs.len();
        for res in resultados {
            self.steps += res.steps;
            self.warnings.extend(res.warnings);
            self.sessions.extend(res.sessions);
            if res.outputs.len() > base_out_len {
                self.outputs
                    .extend(res.outputs.into_iter().skip(base_out_len));
            }
            if res.last_output.is_some() {
                self.last_output = res.last_output;
            }
            for branch_task in res.tasks {
                if let Some(existing) = self.tasks.iter_mut().find(|t| t.id == branch_task.id) {
                    if branch_task.status != "pending" {
                        existing.status = branch_task.status;
                        existing.progress = branch_task.progress;
                        if branch_task.closing_log.is_some() {
                            existing.closing_log = branch_task.closing_log;
                        }
                    }
                }
            }
            res.outcome?;
        }
        Ok(())
    }

    fn cancelado(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    /// Confere, antes de qualquer execução, que cada ferramenta usada tem adaptador.
    fn conferir_runners(&self) -> Result<(), RunState> {
        for no in &self.workflow.nodes {
            if let NodeKind::Agent { agent, .. } = &no.kind {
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

        if let Some(idx_agente_0) = workflow
            .nodes
            .iter()
            .position(|node| node.id.0 == "agente-0")
        {
            let tem_entrada_nao_rejeitada = workflow
                .edges
                .iter()
                .any(|aresta| aresta.to.0 == "agente-0" && aresta.condition != Condition::Rejected);
            if !tem_entrada_nao_rejeitada {
                return Ok(idx_agente_0);
            }
        }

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
    fn executar_agente(
        &mut self,
        node: &NodeId,
        agent_id: &AgentId,
        require_approval: bool,
        only_if_assigned: bool,
    ) -> Result<Option<Condition>, RunState> {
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
        if only_if_assigned
            && self.task_batch_id.is_some()
            && assigned_tasks.is_empty()
            && !self.tasks.is_empty()
        {
            return Ok(None);
        }
        if require_approval {
            let papel = papel_curto(&agente.role);
            let resumo = if assigned_tasks.is_empty() {
                format!(
                    "Autorizar {} ({}) a iniciar esta etapa?",
                    agente.name, papel
                )
            } else {
                let lista = assigned_tasks
                    .iter()
                    .map(|task| format!("- **{}**: {}", task.title, task.description))
                    .collect::<Vec<_>>()
                    .join("\n");
                format!(
                    "Autorizar {} ({}) a iniciar:\n\n{}",
                    agente.name, papel, lista
                )
            };
            (self.on_event)(EngineEvent::WaitingApproval(node.clone()));
            match self.gate.ask(node, &resumo) {
                ApprovalDecision::Approved => {}
                ApprovalDecision::Rejected { feedback } => {
                    if !assigned_tasks.is_empty() {
                        self.update_tasks(
                            agent_id,
                            "failed",
                            Some(format!("Não autorizado: {feedback}")),
                        );
                    }
                    self.feedback = Some(feedback);
                    return Ok(Some(Condition::Rejected));
                }
            }
        }
        let comentario = self.feedback.take();
        let etapa = if node.0 == ID_TAREFAS {
            EtapaPrompt::CriarTarefas
        } else if node.0 == ID_FECHAMENTO {
            EtapaPrompt::AtualizarPlano
        } else if self.handoff_pending {
            EtapaPrompt::ExecutarAprovado
        } else {
            EtapaPrompt::Normal
        };
        let tem_etapa_tarefas = self.workflow.nodes.iter().any(|no| no.id.0 == ID_TAREFAS);
        let roster = if node.0 == ID_TAREFAS || (node.0 == "agente-0" && !tem_etapa_tarefas) {
            self.agents
                .iter()
                .skip(1)
                .map(|agent| (agent.name.clone(), papel_curto(&agent.role).to_string()))
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let session_id = if node.0 == ID_TAREFAS || node.0 == ID_FECHAMENTO {
            None
        } else {
            self.sessions.get(agent_id).cloned()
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
            prompt: montar_prompt(
                self.request_text,
                &self.outputs,
                self.approved_plan.as_deref(),
                comentario.as_deref(),
                etapa,
                if etapa == EtapaPrompt::AtualizarPlano {
                    &self.tasks
                } else {
                    &assigned_tasks
                },
                &roster,
                session_id.is_some(),
            ),
            working_dir: self.working_dir.to_path_buf(),
            session_id,
            mcp_servers: if node.0 == ID_TAREFAS || node.0 == ID_FECHAMENTO {
                Vec::new()
            } else {
                self.mcp_servers.to_vec()
            },
            env_vars: std::collections::BTreeMap::new(),
            environment_context: None,
            allow_local_disk_search: crate::project::load_project_settings(self.working_dir)
                .allow_local_disk_search,
            cancel: Arc::clone(&self.cancel),
        };

        let permit = self
            .runner_limits
            .admitir(tool, &self.cancel)
            .ok_or(RunState::Cancelled)?;

        if !assigned_tasks.is_empty() {
            self.update_tasks(agent_id, "in-progress", None);
        }
        let on_event = &mut *self.on_event;
        let mut progresso = 5_u8;
        let mut progresso_emitido = 0_u8;
        let resultado = runner.run(&request, &mut |evento| {
            match &evento {
                AgentEvent::TextDelta(text) if !text.trim().is_empty() => {
                    progresso = (progresso + 1).min(90)
                }
                AgentEvent::ToolUse { .. } | AgentEvent::ToolActivity { .. } => {
                    progresso = (progresso + 8).min(90)
                }
                _ => {}
            }
            if !assigned_tasks.is_empty()
                && (progresso >= progresso_emitido.saturating_add(5) || progresso == 90)
            {
                progresso_emitido = progresso;
                for task in &assigned_tasks {
                    on_event(EngineEvent::TaskUpdated {
                        batch_id: task.batch_id.clone(),
                        task_id: task.id.clone(),
                        title: task.title.clone(),
                        description: task.description.clone(),
                        context: task.context.clone(),
                        agent_id: task.agent_id.clone(),
                        agent_name: task.agent_name.clone(),
                        status: "in-progress".into(),
                        progress: progresso,
                        closing_log: None,
                    });
                }
            }
            match evento {
                AgentEvent::Usage(usage) => on_event(EngineEvent::Usage { tool, usage }),
                other => on_event(EngineEvent::Agent(other)),
            }
        });
        drop(permit);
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
                if self.task_batch_id.is_none() && tem_secao_de_tarefas(&final_text) {
                    self.criar_tarefas(&final_text);
                }
                self.last_output = Some(final_text.clone());
                self.outputs.push((agente.name.clone(), final_text));
                Ok(None)
            }
            Err(RunError::Cancelled) => {
                if !assigned_tasks.is_empty() {
                    self.update_tasks(agent_id, "failed", None);
                }
                Err(RunState::Cancelled)
            }
            Err(error) => {
                if !assigned_tasks.is_empty() {
                    self.update_tasks(
                        agent_id,
                        "failed",
                        Some(format!("Falha ao executar a tarefa: {error}")),
                    );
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
                self.approved_plan = if plano.trim().is_empty() {
                    None
                } else {
                    Some(plano.clone())
                };
                let tem_etapa_tarefas = self.workflow.nodes.iter().any(|no| no.id.0 == ID_TAREFAS);
                if !tem_etapa_tarefas && tem_secao_de_tarefas(&plano) {
                    self.criar_tarefas(&plano);
                    if !self.tasks.is_empty() {
                        (self.on_event)(EngineEvent::WaitingTasksRelease);
                        match self.gate.ask(&NodeId("task-release".into()), "") {
                            ApprovalDecision::Approved => {}
                            ApprovalDecision::Rejected { feedback } => {
                                self.feedback = Some(if feedback.trim().is_empty() {
                                    "Liberação de tarefas cancelada pelo usuário.".into()
                                } else {
                                    feedback
                                });
                                self.tasks.clear();
                                self.task_batch_id = None;
                                return Condition::Rejected;
                            }
                        }
                    }
                }
                Condition::Approved
            }
            ApprovalDecision::Rejected { feedback } => {
                self.feedback = Some(feedback);
                self.approved_plan = None;
                self.handoff_pending = false;
                self.tasks.clear();
                self.task_batch_id = None;
                Condition::Rejected
            }
        }
    }

    fn criar_tarefas(&mut self, plano: &str) {
        let todos = self
            .agents
            .iter()
            .map(|agent| (agent.id.0.clone(), agent.name.clone(), agent.role.clone()))
            .collect::<Vec<_>>();
        let executores = if self.agents.len() > 1 {
            todos[1..].to_vec()
        } else {
            todos.clone()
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
                let (agent_id, agent_name, _) = assignee
                    .as_deref()
                    .and_then(|name| {
                        todos
                            .iter()
                            .find(|(_, candidate, _)| candidate.eq_ignore_ascii_case(name))
                            .or_else(|| {
                                todos
                                    .iter()
                                    .find(|(_, _, role)| role.eq_ignore_ascii_case(name))
                            })
                    })
                    .unwrap_or_else(|| &executores[index % executores.len()]);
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
                if status == "in-progress" {
                    task.progress = task.progress.max(5);
                }
                if status == "completed" {
                    task.progress = 100;
                }
                if closing_log.is_some() {
                    task.closing_log = closing_log.clone();
                }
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

    /// Escolhe as arestas de saída aplicáveis do nó `atual`. Vazio significa que não há próximo nó.
    fn escolher_arestas(
        &mut self,
        atual: usize,
        condicao: Option<Condition>,
    ) -> Result<Vec<usize>, RunState> {
        let no = node_at(self.workflow, atual)?;
        let saidas: Vec<(usize, &Edge)> = self
            .workflow
            .edges
            .iter()
            .enumerate()
            .filter(|(_, aresta)| aresta.from == no.id)
            .collect();
        let texto_saida = self.last_output.as_deref().unwrap_or("").to_lowercase();
        let texto_pedido = self.request_text.to_lowercase();
        let escolher = |condition: Condition| -> Vec<usize> {
            let alvo = if condition == Condition::Request {
                &texto_pedido
            } else {
                &texto_saida
            };
            let grupo: Vec<_> = saidas
                .iter()
                .filter(|(_, edge)| edge.condition == condition)
                .collect();
            let casadas: Vec<usize> = grupo
                .iter()
                .filter(|(_, edge)| {
                    edge.when_contains
                        .as_ref()
                        .is_some_and(|needle| alvo.contains(&needle.to_lowercase()))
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

        if grupo.is_empty() && saidas.iter().any(|(_, edge)| edge.when_contains.is_some()) {
            self.warnings.push(format!(
                "o nó '{}' tem transições condicionais sem correspondência e nenhuma rota padrão; a execução foi encerrada",
                no.id.0
            ));
        }

        Ok(grupo)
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

fn tem_secao_de_tarefas(plano: &str) -> bool {
    plano.lines().any(|linha| {
        let linha_trim = linha.trim();
        if !linha_trim.starts_with('#') {
            return false;
        }
        let titulo = linha_trim.trim_start_matches('#').trim().to_lowercase();
        titulo.contains("tarefas") || titulo.contains("tasks")
    })
}

fn extrair_atribuicao(titulo: &str) -> (Option<String>, &str) {
    let limpa = titulo.trim_start_matches(['*', '`']).trim_start();
    let Some(sem_arroba) = limpa.strip_prefix('@') else {
        return (None, titulo);
    };
    let Some((bruto_nome, restante)) = sem_arroba.split_once(':') else {
        return (None, titulo);
    };
    let nome = bruto_nome.trim_matches(['*', '`', ' ']).trim();
    if nome.is_empty() {
        (None, titulo)
    } else {
        (Some(nome.to_string()), restante.trim())
    }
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
                let (assignee, item) = extrair_atribuicao(titulo);
                if !item.is_empty() {
                    let (title, description) = item
                        .split_once(" — ")
                        .or_else(|| item.split_once(" - "))
                        .unwrap_or((item, item));
                    tarefas.push((
                        title.trim().chars().take(100).collect(),
                        description.trim().chars().take(500).collect(),
                        assignee,
                    ));
                }
            }
        }
    }
    if tarefas.is_empty() {
        tarefas.push((
            "Executar o plano aprovado".into(),
            "Executar as etapas correspondentes do plano aprovado.".into(),
            None,
        ));
    }
    tarefas
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EtapaPrompt {
    Normal,
    ExecutarAprovado,
    CriarTarefas,
    AtualizarPlano,
}

/// Retorna apenas o nome curto do papel, sem o bloco de skills injetado no runtime.
fn papel_curto(role: &str) -> &str {
    role.split("\n\nSiga estas instruções de skill")
        .next()
        .unwrap_or(role)
        .trim()
}

fn limitar_texto(texto: &str, max_chars: usize) -> std::borrow::Cow<'_, str> {
    let total = texto.chars().count();
    if total <= max_chars {
        return std::borrow::Cow::Borrowed(texto);
    }
    let ponta = max_chars.saturating_sub(60) / 2;
    let inicio: String = texto.chars().take(ponta).collect();
    let fim: String = texto.chars().skip(total.saturating_sub(ponta)).collect();
    std::borrow::Cow::Owned(format!(
        "{inicio}\n…[conteúdo omitido para economizar contexto]…\n{fim}"
    ))
}

#[allow(clippy::too_many_arguments)]
fn montar_prompt(
    pedido: &str,
    saidas: &[(String, String)],
    approved_plan: Option<&str>,
    comentario: Option<&str>,
    etapa: EtapaPrompt,
    tarefas: &[WorkflowTask],
    roster: &[(String, String)],
    tem_sessao: bool,
) -> String {
    let mut secoes = Vec::new();
    if !(tem_sessao && etapa == EtapaPrompt::Normal && comentario.is_some()) {
        secoes.push(format!(
            "## Pedido original\n{}",
            limitar_texto(pedido, 12_000)
        ));
    }
    match etapa {
        EtapaPrompt::Normal => {}
        EtapaPrompt::ExecutarAprovado => {
            secoes.push(
                "## Tarefa aprovada para execução\nO plano abaixo foi aprovado pelo usuário. Você é o agente responsável pelo desenvolvimento: execute a tarefa seguindo esse plano, faça as alterações necessárias no workspace e informe o resultado. Não peça ao usuário para repassar a tarefa.".to_string(),
            );
        }
        EtapaPrompt::CriarTarefas => {
            secoes.push(
                "## Criação de tarefas após aprovação\nO plano acima foi aprovado pelo usuário. NÃO repita nem reescreva o plano novamente, e não execute alterações no código nesta etapa. Apenas quebre o plano aprovado em ações independentes e responda com a seção `## Tarefas` no formato `- [ ] @Nome do agente: Título — descrição detalhada`, usando os nomes exatos dos agentes disponíveis abaixo.".to_string(),
            );
        }
        EtapaPrompt::AtualizarPlano => {
            secoes.push(
                "## Atualização final do plano\nAs etapas de execução e testes foram concluídas (veja as saídas dos agentes abaixo). Atualize o plano com o status final do que foi implementado e testado, destacando eventuais pendências, e apresente o resumo claro ao usuário.".to_string(),
            );
        }
    }
    if !roster.is_empty() {
        secoes.push(format!(
            "## Agentes disponíveis para receber tarefas\n{}",
            roster
                .iter()
                .map(|(name, role)| format!("- @{name}: {role}"))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }
    if !tarefas.is_empty() {
        if etapa == EtapaPrompt::AtualizarPlano {
            secoes.push(format!(
                "## Status das tarefas executadas\n{}",
                tarefas
                    .iter()
                    .map(|tarefa| {
                        let marca = if tarefa.status == "completed" {
                            "x"
                        } else {
                            " "
                        };
                        format!(
                            "- [{marca}] {} (@{} — {})",
                            tarefa.title, tarefa.agent_name, tarefa.status
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            ));
        } else {
            secoes.push(format!(
                "## Tarefas atribuídas a você\nExecute estas tarefas, distribuídas pelo workflow, sem assumir tarefas atribuídas aos outros agentes:\n{}",
                tarefas.iter().map(|tarefa| format!("- [ ] {} — {}", tarefa.title, tarefa.description)).collect::<Vec<_>>().join("\n")
            ));
        }
    }
    let saidas_relevantes: &[(String, String)] = if etapa == EtapaPrompt::CriarTarefas
        || (tem_sessao && comentario.is_some())
        || (!tarefas.is_empty() && etapa != EtapaPrompt::AtualizarPlano)
    {
        saidas.last().map(std::slice::from_ref).unwrap_or(&[])
    } else if saidas.len() > 4 {
        &saidas[saidas.len() - 4..]
    } else {
        saidas
    };
    let limite_saida = if etapa == EtapaPrompt::AtualizarPlano {
        3_000
    } else {
        6_000
    };
    if let Some(plan) = approved_plan {
        let ja_incluido = saidas_relevantes
            .iter()
            .any(|(_, s)| s.trim() == plan.trim());
        if etapa != EtapaPrompt::CriarTarefas
            && etapa != EtapaPrompt::AtualizarPlano
            && !ja_incluido
        {
            secoes.push(format!(
                "## Plano aprovado\n{}",
                limitar_texto(plan, limite_saida)
            ));
        }
    }
    for (agente, saida) in saidas_relevantes {
        let contexto = crate::harness::format_handoff_context(saida);
        secoes.push(format!(
            "## Saída de {agente}\n{}",
            limitar_texto(&contexto, limite_saida)
        ));
    }
    if let Some(comentario) = comentario {
        secoes.push(format!(
            "## Comentário de reprovação do usuário\n{comentario}"
        ));
    }
    secoes.push(
        "## Recursos disponíveis\nVocê tem acesso completo aos recursos do workspace e do app: ler e editar arquivos, executar comandos no terminal, consultar navegador/web quando disponível e utilizar todas as ferramentas configuradas. Para build e execução do app, prefira scripts do próprio projeto (ex.: `./scripts/build-e-rodar.sh` no macOS) em vez de apenas subir servidores dev.".to_string(),
    );
    secoes.push(
        "## Formato de resposta\nResponda de forma objetiva e útil com o que foi feito, arquivos alterados e eventuais pendências. Nunca responda apenas 'tarefa terminada'.".to_string(),
    );
    secoes.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Edge, Node, PermissionMode};
    use crate::runner::Usage;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    #[test]
    fn limiter_compartilhado_respeita_concorrencia_maxima() {
        let limiter = Arc::new(RunnerLimiter::novo(2));
        let ativos = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let pico = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        std::thread::scope(|scope| {
            for _ in 0..8 {
                let limiter = Arc::clone(&limiter);
                let ativos = Arc::clone(&ativos);
                let pico = Arc::clone(&pico);
                scope.spawn(move || {
                    let cancel = AtomicBool::new(false);
                    let _permit = limiter.adquirir(&cancel).expect("adquire vaga");
                    let agora = ativos.fetch_add(1, Ordering::SeqCst) + 1;
                    pico.fetch_max(agora, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(10));
                    ativos.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        assert_eq!(pico.load(Ordering::SeqCst), 2);
        assert_eq!(ativos.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn limites_por_ferramenta_sao_independentes_e_compartilhados() {
        let limits = Arc::new(RunnerLimits::novo());
        let picos = Arc::new([
            std::sync::atomic::AtomicUsize::new(0),
            std::sync::atomic::AtomicUsize::new(0),
        ]);
        let ativos = Arc::new([
            std::sync::atomic::AtomicUsize::new(0),
            std::sync::atomic::AtomicUsize::new(0),
        ]);
        std::thread::scope(|scope| {
            for indice in 0..8 {
                let limits = Arc::clone(&limits);
                let picos = Arc::clone(&picos);
                let ativos = Arc::clone(&ativos);
                scope.spawn(move || {
                    let faixa = indice % 2;
                    let tool = if faixa == 0 {
                        Tool::ClaudeCode
                    } else {
                        Tool::Codex
                    };
                    let cancel = AtomicBool::new(false);
                    let _admission = limits.admitir(tool, &cancel).expect("admite runner");
                    let agora = ativos[faixa].fetch_add(1, Ordering::SeqCst) + 1;
                    picos[faixa].fetch_max(agora, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(10));
                    ativos[faixa].fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        assert_eq!(picos[0].load(Ordering::SeqCst), MAX_RUNNERS_POR_FERRAMENTA);
        assert_eq!(picos[1].load(Ordering::SeqCst), MAX_RUNNERS_POR_FERRAMENTA);
    }

    #[test]
    fn limiter_interrompe_espera_quando_execucao_e_cancelada() {
        let limiter = Arc::new(RunnerLimiter::novo(1));
        let _permit = limiter
            .adquirir(&AtomicBool::new(false))
            .expect("ocupa vaga");
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_wait = Arc::clone(&cancel);
        let limiter_wait = Arc::clone(&limiter);
        let (started_tx, started_rx) = mpsc::channel();
        let waiter = std::thread::spawn(move || {
            started_tx.send(()).expect("sinaliza início");
            limiter_wait.adquirir(&cancel_wait)
        });
        started_rx.recv().expect("espera iniciar");
        cancel.store(true, Ordering::SeqCst);
        assert!(waiter.join().expect("thread conclui").is_none());
    }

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
            kind: NodeKind::agent(agente.id.clone()),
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
        // Gerente (plano) + aprovação + Gerente (tarefas) + Dev + Revisor + Gerente (fechamento).
        assert_eq!(workflow.nodes.len(), 6);
        assert!(workflow
            .edges
            .iter()
            .any(|e| e.condition == Condition::Rejected && e.max_loops == Some(VOLTAS_DO_PLANO)));
        assert!(workflow
            .edges
            .iter()
            .any(|e| e.from == NodeId(ID_TAREFAS.into()) && e.to == NodeId("agente-1".into())));
        assert!(workflow
            .edges
            .iter()
            .any(|e| e.from == NodeId("agente-1".into()) && e.to == NodeId("agente-2".into())));
        assert!(workflow
            .edges
            .iter()
            .any(|e| e.from == NodeId("agente-2".into()) && e.to == NodeId(ID_FECHAMENTO.into())));
    }

    #[test]
    fn workflow_padrao_sem_agentes_nao_e_valido() {
        let workflow = sequential_workflow(&[], "vazio");
        assert!(!workflow.is_valid(&[]));
    }

    #[test]
    fn extrair_tarefas_aceita_formatacao_markdown_no_arroba() {
        let plano = "\
## Plano
Resumo.

## Tarefas
- [ ] **@Dev**: Criar endpoint — implementar rota POST /items
- [ ] `@Revisor`: Revisar testes — validar cobertura
";
        let tarefas = extrair_tarefas(plano);
        assert_eq!(tarefas.len(), 2);
        assert_eq!(tarefas[0].2.as_deref(), Some("Dev"));
        assert_eq!(tarefas[0].0, "Criar endpoint");
        assert_eq!(tarefas[1].2.as_deref(), Some("Revisor"));
        assert_eq!(tarefas[1].0, "Revisar testes");
    }

    #[test]
    fn segunda_aprovacao_sem_secao_de_tarefas_nao_pede_nova_liberacao() {
        use crate::domain::PermissionMode;
        let agente = |nome: &str, tool: Tool| Agent {
            tool: Some(tool),
            model: "modelo".into(),
            role: "papel".into(),
            permission: PermissionMode::AcceptEdits,
            ..Agent::new(nome)
        };
        let gerente = agente("Gerente", Tool::ClaudeCode);
        let dev = agente("Dev", Tool::Codex);
        let mut wf = Workflow::new("Duas aprovações");
        wf.nodes = vec![
            Node {
                id: NodeId("plan".into()),
                kind: NodeKind::agent(gerente.id.clone()),
                position: (0.0, 0.0),
            },
            Node {
                id: NodeId("aprov-1".into()),
                kind: NodeKind::HumanApproval,
                position: (100.0, 0.0),
            },
            Node {
                id: NodeId("dev".into()),
                kind: NodeKind::agent(dev.id.clone()),
                position: (200.0, 0.0),
            },
            Node {
                id: NodeId("aprov-2".into()),
                kind: NodeKind::HumanApproval,
                position: (300.0, 0.0),
            },
        ];
        wf.edges = vec![
            Edge {
                from: NodeId("plan".into()),
                to: NodeId("aprov-1".into()),
                condition: Condition::Always,
                max_loops: None,
                when_contains: None,
            },
            Edge {
                from: NodeId("aprov-1".into()),
                to: NodeId("dev".into()),
                condition: Condition::Approved,
                max_loops: None,
                when_contains: None,
            },
            Edge {
                from: NodeId("dev".into()),
                to: NodeId("aprov-2".into()),
                condition: Condition::Always,
                max_loops: None,
                when_contains: None,
            },
        ];

        let r_claude: Arc<dyn AgentRunner> = FakeRunner::com_respostas(vec![Ok(
            "## Tarefas\n- [ ] @Dev: Implementar — fazer o código".into(),
        )]);
        let r_codex: Arc<dyn AgentRunner> =
            FakeRunner::com_respostas(vec![Ok("Código implementado.".into())]);
        let mut runners = HashMap::new();
        runners.insert(Tool::ClaudeCode, r_claude);
        runners.insert(Tool::Codex, r_codex);

        let mut gate = GateFalso::com(vec![
            ApprovalDecision::Approved, // aprov-1
            ApprovalDecision::Approved, // task-release
            ApprovalDecision::Approved, // aprov-2 (sem WaitingTasksRelease extra!)
        ]);
        let mut releases = 0usize;
        let resultado = run_workflow(
            &wf,
            &[gerente, dev],
            "Fazer feature",
            Path::new("/tmp"),
            &[],
            &runners,
            &mut gate,
            Arc::new(AtomicBool::new(false)),
            &mut |ev| {
                if matches!(ev, EngineEvent::WaitingTasksRelease) {
                    releases += 1;
                }
            },
        );
        assert!(matches!(resultado.outcome, RunState::Completed));
        assert_eq!(releases, 1);
    }

    #[test]
    fn aresta_request_verifica_pedido_original() {
        let gerente = agente_completo("Gerente", "Manager");
        let backend = agente_completo("Backend", "Backend");
        let frontend = agente_completo("Frontend", "Frontend");
        let workflow = Workflow {
            id: "wf-req".into(),
            name: "Roteamento".into(),
            nodes: vec![
                no_agente("gerente", &gerente),
                no_agente("backend", &backend),
                no_agente("frontend", &frontend),
            ],
            edges: vec![
                Edge {
                    from: NodeId("gerente".into()),
                    to: NodeId("backend".into()),
                    condition: Condition::Request,
                    max_loops: None,
                    when_contains: Some("API".into()),
                },
                Edge {
                    from: NodeId("gerente".into()),
                    to: NodeId("frontend".into()),
                    condition: Condition::Request,
                    max_loops: None,
                    when_contains: Some("tela".into()),
                },
            ],
        };
        let runner = FakeRunner::com_respostas(vec![
            Ok("análise genérica".into()),
            Ok("rota criada".into()),
        ]);
        let mut gate = GateFalso::com(vec![]);
        let (run, _) = executar(
            &workflow,
            &[gerente.clone(), backend.clone(), frontend.clone()],
            &runners_com(&runner),
            &mut gate,
            nova_flag(),
        );
        // `executar` usa `request_text = "criar login"` (não contém "API" nem "tela"),
        // então testamos diretamente com `run_workflow` usando "corrigir API".
        assert!(matches!(run.outcome, RunState::Completed));
        assert_eq!(run.steps, 1);
        assert!(
            run.warnings
                .iter()
                .any(|w| w.contains("transições condicionais sem correspondência")),
            "warnings: {:?}",
            run.warnings
        );

        let runner2 = FakeRunner::com_respostas(vec![
            Ok("análise genérica sem palavra chave".into()),
            Ok("backend pronto".into()),
        ]);
        let mut gate2 = GateFalso::com(vec![]);
        let run2 = run_workflow(
            &workflow,
            &[gerente, backend, frontend],
            "corrigir API de login",
            Path::new("/tmp"),
            &[],
            &runners_com(&runner2),
            &mut gate2,
            nova_flag(),
            &mut |_| {},
        );
        assert!(matches!(run2.outcome, RunState::Completed));
        assert_eq!(run2.steps, 2);
    }

    #[test]
    fn fluxo_com_tarefas_pos_aprovacao_autorizacao_especialista_e_testes() {
        let planejador = agente_completo("Planejador", "Manager");
        let dev = agente_completo("Dev", "Developer");
        let tester = agente_completo("Tester", "QA");
        let wf = Workflow {
            id: "wf-completo".into(),
            name: "Fluxo completo".into(),
            nodes: vec![
                no_agente("plan", &planejador),
                no_aprovacao("aprov-plano"),
                no_agente("quebrar-tarefas", &planejador),
                Node {
                    id: NodeId("dev".into()),
                    kind: NodeKind::Agent {
                        agent: dev.id.clone(),
                        require_approval: true,
                        only_if_assigned: true,
                    },
                    position: (0.0, 0.0),
                },
                no_agente("testes", &tester),
                no_agente("atualizar-plano", &planejador),
            ],
            edges: vec![
                aresta("plan", "aprov-plano", Condition::Always, None),
                aresta("aprov-plano", "quebrar-tarefas", Condition::Approved, None),
                aresta("quebrar-tarefas", "dev", Condition::Always, None),
                aresta("dev", "testes", Condition::Always, None),
                aresta("testes", "atualizar-plano", Condition::Always, None),
            ],
        };

        let runner = FakeRunner::com_respostas(vec![
            Ok("Plano inicial sem tarefas.".into()),
            Ok("## Tarefas\n- [ ] @Dev: Implementar login — criar rota e tela".into()),
            Ok("Login implementado.".into()),
            Ok("Testes passaram.".into()),
            Ok("Plano atualizado com os resultados.".into()),
        ]);
        let mut gate = GateFalso::com(vec![
            ApprovalDecision::Approved, // aprov-plano
            ApprovalDecision::Approved, // autorização do Dev
        ]);

        let run = run_workflow(
            &wf,
            &[planejador, dev, tester],
            "Criar login",
            Path::new("/tmp"),
            &[],
            &runners_com(&runner),
            &mut gate,
            nova_flag(),
            &mut |_| {},
        );

        assert!(matches!(run.outcome, RunState::Completed));
        // 5 execuções de agente + 1 nó HumanApproval = 6 passos.
        assert_eq!(run.steps, 6);
        // Gate recebeu 2 pedidos: aprovação do plano e autorização do Dev com a tarefa.
        assert_eq!(gate.pedidos.len(), 2);
        assert_eq!(gate.pedidos[1].0, NodeId("dev".into()));
        assert!(gate.pedidos[1].1.contains("Implementar login"));
        // Tester e Planejador final rodaram mesmo sem tarefas atribuídas a eles.
        assert_eq!(runner.pedidos().len(), 5);
    }

    #[test]
    fn execucao_paralela_fan_out_e_fan_in() {
        let gerente = agente_completo("Gerente", "Manager");
        let backend = agente_completo("Backend", "Backend");
        let frontend = agente_completo("Frontend", "Frontend");
        let revisor = agente_completo("Revisor", "Reviewer");

        let wf = Workflow {
            id: "wf-paralelo".into(),
            name: "Paralelo".into(),
            nodes: vec![
                no_agente("plan", &gerente),
                no_agente("back", &backend),
                no_agente("front", &frontend),
                no_agente("rev", &revisor),
            ],
            edges: vec![
                aresta("plan", "back", Condition::Always, None),
                aresta("plan", "front", Condition::Always, None),
                aresta("back", "rev", Condition::Always, None),
                aresta("front", "rev", Condition::Always, None),
            ],
        };

        let runner = FakeRunner::com_respostas(vec![
            Ok("plano".into()),
            Ok("api".into()),
            Ok("tela".into()),
            Ok("tudo certo".into()),
        ]);
        let mut gate = GateFalso::com(vec![]);
        let run = run_workflow(
            &wf,
            &[gerente, backend, frontend, revisor],
            "Construir feature",
            Path::new("/tmp"),
            &[],
            &runners_com(&runner),
            &mut gate,
            nova_flag(),
            &mut |_| {},
        );

        assert!(matches!(run.outcome, RunState::Completed));
        // plan (1) + back (1) + front (1) + rev (1) = 4 passos, com `rev` rodando só 1 vez após o join.
        assert_eq!(run.steps, 4);
        assert_eq!(runner.pedidos().len(), 4);
    }

    #[test]
    fn workflow_padrao_com_quatro_agentes_executa_executores_em_paralelo_e_preserva_plano_aprovado()
    {
        let planejador = agente_completo("Planejador", "Planejamento");
        let backend = agente_completo("Backend", "API");
        let frontend = agente_completo("Frontend", "UI");
        let qa = agente_completo("QA", "Testes");
        let agentes = vec![planejador, backend, frontend, qa];

        let wf = sequential_workflow(&agentes, "Paralelo Padrão");
        assert!(wf.issues(&agentes).is_empty());

        // `tarefas` deve abrir fork paralelo para `agente-1` e `agente-2`, convergindo em `agente-3`.
        let saidas_tarefas: Vec<&str> = wf
            .edges
            .iter()
            .filter(|e| e.from.0 == ID_TAREFAS)
            .map(|e| e.to.0.as_str())
            .collect();
        assert_eq!(saidas_tarefas, vec!["agente-1", "agente-2"]);
        assert!(wf
            .edges
            .iter()
            .any(|e| e.from.0 == "agente-1" && e.to.0 == "agente-3"));
        assert!(wf
            .edges
            .iter()
            .any(|e| e.from.0 == "agente-2" && e.to.0 == "agente-3"));

        let runner = FakeRunner::com_respostas(vec![
            Ok("Plano detalhado: criar API /items e tela de listagem.".into()),
            Ok(
                "## Tarefas\n- [ ] @Backend: Criar API — rota GET /items\n- [ ] @Frontend: Criar tela — listar items"
                    .into(),
            ),
            Ok("API implementada".into()),
            Ok("Tela implementada".into()),
            Ok("Testes ok".into()),
            Ok("Resumo final".into()),
        ]);
        let mut gate = GateFalso::com(vec![
            ApprovalDecision::Approved,
            ApprovalDecision::Approved,
            ApprovalDecision::Approved,
        ]);
        let run = run_workflow(
            &wf,
            &agentes,
            "Entregar listagem de itens",
            Path::new("/tmp"),
            &[],
            &runners_com(&runner),
            &mut gate,
            nova_flag(),
            &mut |_| {},
        );

        assert!(matches!(run.outcome, RunState::Completed));
        let pedidos = runner.pedidos();
        // agente-0 (plano), tarefas, agente-1, agente-2, agente-3 (QA), fechamento = 6 execuções.
        assert_eq!(pedidos.len(), 6);

        // Tanto Backend quanto Frontend (rodando em paralelo) devem receber o plano aprovado
        // e a instrução de execução aprovada.
        let back_req = pedidos
            .iter()
            .find(|r| r.role.contains("Backend"))
            .expect("Backend executou");
        assert!(back_req.prompt.contains("## Plano aprovado"));
        assert!(back_req
            .prompt
            .contains("Plano detalhado: criar API /items"));
        assert!(back_req.prompt.contains("## Tarefa aprovada para execução"));

        let front_req = pedidos
            .iter()
            .find(|r| r.role.contains("Frontend"))
            .expect("Frontend executou");
        assert!(front_req.prompt.contains("## Plano aprovado"));
        assert!(front_req
            .prompt
            .contains("Plano detalhado: criar API /items"));
        assert!(front_req
            .prompt
            .contains("## Tarefa aprovada para execução"));

        // Fechamento deve enxergar as tarefas concluídas nos ramos paralelos como `[x]`.
        let fechamento_req = pedidos.last().expect("fechamento executou");
        assert!(fechamento_req.prompt.contains("- [x] Criar API"));
        assert!(fechamento_req.prompt.contains("- [x] Criar tela"));
    }
}
