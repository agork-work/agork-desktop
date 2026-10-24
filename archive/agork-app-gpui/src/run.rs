//! Execução de pedidos pela interface (Plano 5). O workflow roda numa thread separada, para a
//! janela não travar. Progresso e pedidos de aprovação voltam para a interface por canal.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;

use agork_adapters::antigravity::AntigravityRunner;
use agork_adapters::claude::ClaudeCodeRunner;
use agork_adapters::codex::CodexRunner;
use agork_core::engine::{
    run_workflow, ApprovalDecision, ApprovalGate, EngineEvent, RunState, WorkflowRun,
};
use agork_core::{Agent, AgentEvent, AgentRunner, NodeId, Tool, Workflow};

/// Mensagens da thread de execução para a interface.
pub enum UiMsg {
    /// Linha de progresso para o histórico.
    Log(String),
    /// O plano chegou e aguarda a decisão do usuário.
    Approval(String),
    /// Execução terminou; texto final para o histórico.
    Done(String),
}

/// Estado de uma execução em andamento, do lado da interface.
pub struct RunSession {
    pub rx: mpsc::Receiver<UiMsg>,
    pub decisions: mpsc::Sender<ApprovalDecision>,
    pub cancel: Arc<AtomicBool>,
}

/// Gate de aprovação que conversa com a interface: envia o plano e bloqueia a thread até a
/// decisão chegar. Se a interface sumir, reprova com uma mensagem clara.
struct ChannelGate {
    ui: mpsc::Sender<UiMsg>,
    decisions: mpsc::Receiver<ApprovalDecision>,
}

impl ApprovalGate for ChannelGate {
    fn ask(&mut self, _node: &NodeId, plan: &str) -> ApprovalDecision {
        let _ = self.ui.send(UiMsg::Approval(plan.to_string()));
        self.decisions.recv().unwrap_or(ApprovalDecision::Rejected {
            feedback: "sem resposta da interface".into(),
        })
    }
}

/// Adaptadores disponíveis nesta versão. OpenCode e DeepSeek entram na Fase 2.
fn runners() -> HashMap<Tool, Arc<dyn AgentRunner>> {
    let mut mapa: HashMap<Tool, Arc<dyn AgentRunner>> = HashMap::new();
    mapa.insert(Tool::ClaudeCode, Arc::new(ClaudeCodeRunner));
    mapa.insert(Tool::Codex, Arc::new(CodexRunner));
    mapa.insert(Tool::Antigravity, Arc::new(AntigravityRunner));
    mapa
}

/// Inicia a execução numa thread e devolve o lado da interface.
pub fn start(
    request: String,
    workflow: Workflow,
    agents: Vec<Agent>,
    working_dir: PathBuf,
) -> RunSession {
    let (ui_tx, ui_rx) = mpsc::channel::<UiMsg>();
    let (decision_tx, decision_rx) = mpsc::channel::<ApprovalDecision>();
    let cancel = Arc::new(AtomicBool::new(false));

    let thread_cancel = cancel.clone();
    thread::spawn(move || {
        let mapa = runners();
        let mut gate = ChannelGate {
            ui: ui_tx.clone(),
            decisions: decision_rx,
        };
        let mut on_event = |event: EngineEvent| {
            if let Some(linha) = format_event(&event, &agents) {
                let _ = ui_tx.send(UiMsg::Log(linha));
            }
        };
        let result = run_workflow(
            &workflow,
            &agents,
            &request,
            &working_dir,
            &mapa,
            &mut gate,
            thread_cancel,
            &mut on_event,
        );
        let _ = ui_tx.send(UiMsg::Done(format_outcome(&result)));
    });

    RunSession {
        rx: ui_rx,
        decisions: decision_tx,
        cancel,
    }
}

/// Nome legível de um nó: agentes pelo nome; a aprovação, como "aprovação do plano".
fn nome_do_no(id: &NodeId, agents: &[Agent]) -> String {
    id.0.strip_prefix("agente-")
        .and_then(|indice| indice.parse::<usize>().ok())
        .and_then(|indice| agents.get(indice))
        .map(|agent| agent.name.clone())
        .unwrap_or_else(|| "aprovação do plano".into())
}

/// Texto de uma linha do histórico, ou `None` quando o evento não precisa aparecer.
fn format_event(event: &EngineEvent, agents: &[Agent]) -> Option<String> {
    match event {
        EngineEvent::NodeStarted(id) => Some(format!("▶ {}", nome_do_no(id, agents))),
        EngineEvent::WaitingApproval(_) => Some("Plano aguardando sua aprovação".into()),
        EngineEvent::Agent(AgentEvent::Text(texto)) => Some(texto.clone()),
        EngineEvent::Agent(AgentEvent::ToolUse { name, summary }) => {
            Some(format!("  ▸ {name} {summary}"))
        }
        EngineEvent::Agent(AgentEvent::Limit { message }) => Some(format!("⚠ {message}")),
        EngineEvent::Agent(AgentEvent::Error(erro)) => Some(format!("✖ {erro}")),
        EngineEvent::Agent(_)
        | EngineEvent::NodeFinished(_)
        | EngineEvent::Finished
        | EngineEvent::Cancelled
        | EngineEvent::Failed(_) => None,
    }
}

/// Mensagem final da execução.
fn format_outcome(result: &WorkflowRun) -> String {
    let base = match &result.outcome {
        RunState::Completed => "Execução concluída".to_string(),
        RunState::Cancelled => "Execução cancelada".to_string(),
        RunState::Failed(erro) => format!("Execução falhou: {erro}"),
    };
    if result.warnings.is_empty() {
        base
    } else {
        format!("{base} (avisos: {})", result.warnings.join("; "))
    }
}

/// Pede o cancelamento. Quando a execução espera aprovação, reprova para destravar a thread.
pub fn cancel(session: &RunSession, esperando_aprovacao: bool) {
    session.cancel.store(true, Ordering::SeqCst);
    if esperando_aprovacao {
        let _ = session.decisions.send(ApprovalDecision::Rejected {
            feedback: "cancelado".into(),
        });
    }
}
