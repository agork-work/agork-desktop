//! Execução de workflows pela interface. O workflow roda numa thread separada, para a janela não
//! travar. Progresso e aprovações saem pelo evento `run-event`; a decisão do usuário volta por
//! canal e destrava a thread (ver `ChannelGate`).

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;

use agork_adapters::antigravity::AntigravityRunner;
use agork_adapters::claude::ClaudeCodeRunner;
use agork_adapters::codex::CodexRunner;
use agork_adapters::opencode::OpenCodeRunner;
use agork_core::engine::{
    run_workflow, ApprovalDecision, ApprovalGate, EngineError, EngineEvent, RunState, WorkflowRun,
};
use agork_core::{Agent, AgentEvent, AgentRunner, McpServerConfig, NodeId, Tool, Workflow};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::erro::{erro_das_pendencias, ErroApp};
use crate::state::AppState;

/// Evento com progresso, aprovação pendente e fim da execução.
pub const EVENTO_EXECUCAO: &str = "run-event";

/// Payload de `run-event`. Ex.: `{ "kind": "log", "text": "..." }`.
///
/// `log` é só texto do modelo, que não se traduz. Mensagens do próprio Agork vão em `notice` e
/// `done` com código, como os erros dos comandos, e o frontend traduz.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum RunEvent {
    Log {
        text: String,
    },
    /// Pedaço do texto do modelo enquanto ele é gerado; o frontend junta sem quebra de linha.
    TextDelta {
        text: String,
    },
    NodeStarted {
        node_id: String,
        agent_id: Option<String>,
    },
    NodeFinished {
        node_id: String,
    },
    Agent {
        id: String,
        name: String,
        avatar: String,
        model: String,
        tool: Option<Tool>,
        role: String,
    },
    ToolUse {
        name: String,
        summary: String,
    },
    Approval {
        plan: String,
    },
    TaskUpdate {
        #[serde(rename = "batchId")]
        batch_id: String,
        #[serde(rename = "threadId")]
        thread_id: String,
        #[serde(rename = "taskId")]
        task_id: String,
        title: String,
        description: String,
        context: String,
        #[serde(rename = "agentId")]
        agent_id: String,
        #[serde(rename = "agentName")]
        agent_name: String,
        status: String,
        progress: u8,
        #[serde(rename = "closingLog")]
        closing_log: Option<String>,
    },
    /// Aviso do Agork durante a execução (ex.: plano aguardando aprovação).
    Notice {
        code: String,
        params: BTreeMap<String, String>,
        message: String,
    },
    /// Fim da execução. `text` é o resumo em português, reserva do frontend.
    Done {
        status: StatusFinal,
        error: Option<ErroApp>,
        warnings: Vec<String>,
        text: String,
        changes: Vec<FileChange>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    pub path: String,
    pub original: Option<String>,
    pub updated: Option<String>,
    pub additions: usize,
    pub deletions: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum StatusFinal {
    Completed,
    Cancelled,
    Failed,
}

impl RunEvent {
    fn aviso(code: &str, message: impl Into<String>, params: &[(&str, &str)]) -> RunEvent {
        RunEvent::Notice {
            code: code.to_string(),
            params: params
                .iter()
                .map(|(nome, valor)| (nome.to_string(), valor.to_string()))
                .collect(),
            message: message.into(),
        }
    }
}

/// Lado do comando de uma execução em andamento. Guardado em `AppState::run`.
pub struct RunSession {
    decisoes: mpsc::Sender<ApprovalDecision>,
    cancelar_flag: Arc<AtomicBool>,
    /// `true` enquanto a thread espera a decisão sobre um plano.
    esperando: Arc<AtomicBool>,
}

impl RunSession {
    /// Responde à aprovação pendente. Erro se nenhum plano estiver aguardando.
    pub fn decidir(&self, decisao: ApprovalDecision) -> Result<(), ErroApp> {
        if !self.esperando.swap(false, Ordering::SeqCst) {
            return Err(ErroApp::new(
                "run.no_pending_approval",
                "não há plano aguardando aprovação",
            ));
        }
        self.decisoes
            .send(decisao)
            .map_err(|_| ErroApp::new("run.finished", "a execução já terminou"))
    }

    /// Pede o cancelamento. Se o plano estiver aguardando, reprova para destravar a thread.
    pub fn cancelar(&self) {
        self.cancelar_flag.store(true, Ordering::SeqCst);
        if self.esperando.swap(false, Ordering::SeqCst) {
            let _ = self.decisoes.send(ApprovalDecision::Rejected {
                feedback: "cancelado".into(),
            });
        }
    }
}

/// Gate de aprovação: envia o plano ao frontend e bloqueia a thread até a decisão chegar.
/// Se o canal for fechado sem decisão, reprova com uma mensagem clara.
struct ChannelGate {
    app: AppHandle,
    decisoes: mpsc::Receiver<ApprovalDecision>,
    esperando: Arc<AtomicBool>,
}

impl ApprovalGate for ChannelGate {
    fn ask(&mut self, _node: &NodeId, plan: &str) -> ApprovalDecision {
        self.esperando.store(true, Ordering::SeqCst);
        emitir(
            &self.app,
            RunEvent::Approval {
                plan: plan.to_string(),
            },
        );
        self.decisoes.recv().unwrap_or(ApprovalDecision::Rejected {
            feedback: "sem resposta da interface".into(),
        })
    }
}

/// Adaptadores disponíveis. DeepSeek ainda aguarda a integração de provedor prevista no plano.
fn adaptadores() -> HashMap<Tool, Arc<dyn AgentRunner>> {
    let mut mapa: HashMap<Tool, Arc<dyn AgentRunner>> = HashMap::new();
    mapa.insert(Tool::ClaudeCode, Arc::new(ClaudeCodeRunner));
    mapa.insert(Tool::Codex, Arc::new(CodexRunner));
    mapa.insert(Tool::Antigravity, Arc::new(AntigravityRunner));
    mapa.insert(Tool::OpenCode, Arc::new(OpenCodeRunner));
    mapa
}

/// Inicia a execução numa thread e devolve o lado do comando.
///
/// Quem chama deve segurar o lock de `AppState::run` até guardar a sessão devolvida: assim a
/// thread, ao terminar, só limpa o estado depois que a sessão foi registrada.
pub fn iniciar(
    app: AppHandle,
    pedido: String,
    workflow: Workflow,
    agentes: Vec<Agent>,
    pasta_de_trabalho: PathBuf,
    thread_id: String,
    mcp_servers: Vec<McpServerConfig>,
    remover_pasta_de_trabalho: bool,
) -> RunSession {
    let (decisoes_tx, decisoes_rx) = mpsc::channel::<ApprovalDecision>();
    let cancelar_flag = Arc::new(AtomicBool::new(false));
    let esperando = Arc::new(AtomicBool::new(false));

    let sessao = RunSession {
        decisoes: decisoes_tx,
        cancelar_flag: cancelar_flag.clone(),
        esperando: esperando.clone(),
    };

    thread::spawn(move || {
        let thread_id = thread_id;
        let before = snapshot_files(&pasta_de_trabalho);
        let mapa = adaptadores();
        let mut gate = ChannelGate {
            app: app.clone(),
            decisoes: decisoes_rx,
            esperando,
        };
        let mut ao_evento = |evento: EngineEvent| {
            match &evento {
                EngineEvent::TaskUpdated {
                    batch_id,
                    task_id,
                    title,
                    description,
                    context,
                    agent_id,
                    agent_name,
                    status,
                    progress,
                    closing_log,
                } => emitir(
                    &app,
                    RunEvent::TaskUpdate {
                        batch_id: batch_id.clone(),
                        thread_id: thread_id.clone(),
                        task_id: task_id.clone(),
                        title: title.clone(),
                        description: description.clone(),
                        context: context.clone(),
                        agent_id: agent_id.clone(),
                        agent_name: agent_name.clone(),
                        status: status.clone(),
                        progress: *progress,
                        closing_log: closing_log.clone(),
                    },
                ),
                EngineEvent::NodeStarted(id) => {
                    let agent = agente_do_no(id, &agentes);
                    emitir(
                        &app,
                        RunEvent::NodeStarted {
                            node_id: id.0.clone(),
                            agent_id: agent.map(|agent| agent.id.0.clone()),
                        },
                    );
                    if let Some(agent) = agent {
                        let avatar = app
                            .state::<AppState>()
                            .store
                            .lock()
                            .ok()
                            .and_then(|store| {
                                store
                                    .setting(&format!("agent.avatar.{}", agent.id.0))
                                    .ok()
                                    .flatten()
                            })
                            .unwrap_or_default();
                        emitir(
                            &app,
                            RunEvent::Agent {
                                id: agent.id.0.clone(),
                                name: agent.name.clone(),
                                avatar,
                                model: agent.model.clone(),
                                tool: agent.tool,
                                role: agent.role.clone(),
                            },
                        );
                    }
                }
                EngineEvent::NodeFinished(id) => emitir(
                    &app,
                    RunEvent::NodeFinished {
                        node_id: id.0.clone(),
                    },
                ),
                _ => {}
            }
            match &evento {
                EngineEvent::Agent(AgentEvent::ToolUse { name, summary }) => emitir(
                    &app,
                    RunEvent::ToolUse {
                        name: name.clone(),
                        summary: summary.clone(),
                    },
                ),
                EngineEvent::Agent(AgentEvent::TextDelta(text)) => {
                    emitir(&app, RunEvent::TextDelta { text: text.clone() })
                }
                _ => {
                    if let Some(evento) = evento_do_historico(&evento) {
                        emitir(&app, evento);
                    }
                }
            }
        };
        let resultado = run_workflow(
            &workflow,
            &agentes,
            &pedido,
            &pasta_de_trabalho,
            &mcp_servers,
            &mapa,
            &mut gate,
            cancelar_flag,
            &mut ao_evento,
        );
        let mut fim = evento_de_fim(&resultado, &agentes);
        if let RunEvent::Done { changes, .. } = &mut fim {
            *changes = comparar_arquivos(before, snapshot_files(&pasta_de_trabalho));
        }

        // Conversas diretas guardam imagens geradas no workspace persistente do agente.

        if remover_pasta_de_trabalho {
            let _ = fs::remove_dir_all(&pasta_de_trabalho);
        }

        // Limpa a sessão antes de avisar o fim, para que um novo pedido já seja aceito.
        if let Ok(mut slot) = app.state::<AppState>().run.lock() {
            *slot = None;
        }
        emitir(&app, fim);
    });

    sessao
}

fn snapshot_files(root: &PathBuf) -> BTreeMap<String, String> {
    fn visit(root: &PathBuf, folder: &PathBuf, result: &mut BTreeMap<String, String>) {
        let Ok(entries) = fs::read_dir(folder) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if matches!(
                name.as_str(),
                ".git" | ".agork" | "node_modules" | "target" | "dist"
            ) {
                continue;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                visit(root, &path, result);
            } else if meta.is_file() && meta.len() <= 1_000_000 {
                if let Ok(contents) = fs::read_to_string(&path) {
                    if let Ok(relative) = path.strip_prefix(root) {
                        result.insert(relative.to_string_lossy().replace('\\', "/"), contents);
                    }
                }
            }
        }
    }
    let mut result = BTreeMap::new();
    visit(root, root, &mut result);
    result
}

fn comparar_arquivos(
    before: BTreeMap<String, String>,
    after: BTreeMap<String, String>,
) -> Vec<FileChange> {
    let paths: std::collections::BTreeSet<_> = before.keys().chain(after.keys()).cloned().collect();
    paths
        .into_iter()
        .filter_map(|path| {
            let original = before.get(&path).cloned();
            let updated = after.get(&path).cloned();
            if original == updated {
                return None;
            }
            let old_lines: Vec<_> = original.as_deref().unwrap_or_default().lines().collect();
            let new_lines: Vec<_> = updated.as_deref().unwrap_or_default().lines().collect();
            let mut prefix = 0;
            while prefix < old_lines.len().min(new_lines.len())
                && old_lines[prefix] == new_lines[prefix]
            {
                prefix += 1;
            }
            let mut suffix = 0;
            while suffix
                < old_lines
                    .len()
                    .saturating_sub(prefix)
                    .min(new_lines.len().saturating_sub(prefix))
                && old_lines[old_lines.len() - 1 - suffix]
                    == new_lines[new_lines.len() - 1 - suffix]
            {
                suffix += 1;
            }
            let additions = new_lines.len() - prefix - suffix;
            let deletions = old_lines.len() - prefix - suffix;
            drop(old_lines);
            drop(new_lines);
            Some(FileChange {
                path,
                original,
                updated,
                additions,
                deletions,
            })
        })
        .collect()
}

fn emitir(app: &AppHandle, evento: RunEvent) {
    let _ = app.emit(EVENTO_EXECUCAO, evento);
}

/// Agente de um nó do workflow montado pela interface: `agente-<n>` no fluxo sequencial,
/// `chat-agent` na conversa com um agente.
fn agente_do_no<'a>(id: &NodeId, agentes: &'a [Agent]) -> Option<&'a Agent> {
    id.0.strip_prefix("agente-")
        .and_then(|valor| valor.parse::<usize>().ok())
        .and_then(|indice| agentes.get(indice))
        .or_else(|| (id.0 == "agente-executor").then(|| agentes.first()).flatten())
        .or_else(|| (id.0 == "chat-agent").then(|| agentes.first()).flatten())
}

/// Linha do histórico, ou `None` quando o evento não precisa aparecer.
fn evento_do_historico(evento: &EngineEvent) -> Option<RunEvent> {
    match evento {
        EngineEvent::WaitingApproval(_) => Some(RunEvent::aviso(
            "run.waiting_approval",
            "Plano aguardando sua aprovação",
            &[],
        )),
        EngineEvent::Agent(AgentEvent::Text(texto)) => Some(RunEvent::Log {
            text: texto.clone(),
        }),
        // Limite e erro vêm da ferramenta, no idioma dela; só a moldura é do Agork.
        EngineEvent::Agent(AgentEvent::Limit { message }) => Some(RunEvent::aviso(
            "run.agent_limit",
            format!("⚠ {message}"),
            &[("message", message)],
        )),
        EngineEvent::Agent(AgentEvent::Error(erro)) => Some(RunEvent::aviso(
            "run.agent_error",
            format!("✖ {erro}"),
            &[("message", erro)],
        )),
        EngineEvent::NodeStarted(_)
        | EngineEvent::Agent(_)
        | EngineEvent::TaskUpdated { .. }
        | EngineEvent::NodeFinished(_)
        | EngineEvent::Finished
        | EngineEvent::Cancelled
        | EngineEvent::Failed(_) => None,
    }
}

/// Evento de fim, com o motivo da falha em código.
fn evento_de_fim(resultado: &WorkflowRun, agentes: &[Agent]) -> RunEvent {
    let (status, error, base) = match &resultado.outcome {
        RunState::Completed => (
            StatusFinal::Completed,
            None,
            "Execução concluída".to_string(),
        ),
        RunState::Cancelled => (
            StatusFinal::Cancelled,
            None,
            "Execução cancelada".to_string(),
        ),
        RunState::Failed(erro) => (
            StatusFinal::Failed,
            Some(erro_da_execucao(erro, agentes)),
            format!("Execução falhou: {erro}"),
        ),
    };
    let text = if resultado.warnings.is_empty() {
        base
    } else {
        format!("{base} (avisos: {})", resultado.warnings.join("; "))
    };
    RunEvent::Done {
        status,
        error,
        warnings: resultado.warnings.clone(),
        text,
        changes: Vec::new(),
    }
}

/// Motivo da falha da execução em código. Nós aparecem pelo nome do agente quando possível.
fn erro_da_execucao(erro: &EngineError, agentes: &[Agent]) -> ErroApp {
    let mensagem = erro.to_string();
    let nome_do_no = |id: &NodeId| {
        agente_do_no(id, agentes).map_or_else(|| id.0.clone(), |agente| agente.name.clone())
    };
    match erro {
        EngineError::Invalid(pendencias) => erro_das_pendencias(pendencias, agentes),
        EngineError::NoStartNode => ErroApp::new("engine.no_start_node", mensagem),
        EngineError::RunnerMissing(tool) => {
            ErroApp::new("engine.runner_missing", mensagem).param("tool", tool)
        }
        EngineError::Run { node, error } => ErroApp::new("engine.agent_failed", mensagem)
            .param("name", nome_do_no(node))
            .causa(ErroApp::from(error)),
        // No fluxo sequencial, o laço com limite é a volta da reprovação do plano.
        EngineError::LimitReached {
            from, max_loops, ..
        } if from.0 == "aprovacao" => {
            ErroApp::new("engine.plan_rejected_limit", mensagem).param("max", max_loops)
        }
        EngineError::LimitReached {
            from,
            to,
            max_loops,
        } => ErroApp::new("engine.loop_limit", mensagem)
            .param("from", nome_do_no(from))
            .param("to", nome_do_no(to))
            .param("max", max_loops),
        EngineError::TooManySteps { limit } => {
            ErroApp::new("engine.too_many_steps", mensagem).param("limit", limit)
        }
        EngineError::AmbiguousEdge { from } => {
            ErroApp::new("engine.ambiguous_edge", mensagem).param("node", nome_do_no(from))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agork_core::RunError;

    fn resultado(outcome: RunState, warnings: Vec<String>) -> WorkflowRun {
        WorkflowRun {
            outcome,
            sessions: HashMap::new(),
            steps: 0,
            warnings,
        }
    }

    #[test]
    fn plano_aguardando_vira_aviso_com_codigo() {
        let evento = evento_do_historico(&EngineEvent::WaitingApproval(NodeId("aprovacao".into())))
            .expect("aparece no histórico");
        let json = serde_json::to_value(&evento).expect("serializa");
        assert_eq!(json["kind"], "notice");
        assert_eq!(json["code"], "run.waiting_approval");
    }

    #[test]
    fn texto_do_modelo_continua_como_log() {
        let evento = evento_do_historico(&EngineEvent::Agent(AgentEvent::Text("olá".into())));
        assert_eq!(
            evento,
            Some(RunEvent::Log {
                text: "olá".into()
            })
        );
    }

    #[test]
    fn falha_do_agente_leva_nome_e_causa_da_ferramenta() {
        let agente = Agent::new("Planejador");
        let falha = RunState::Failed(EngineError::Run {
            node: NodeId("agente-0".into()),
            error: RunError::Failed {
                code: Some(2),
                stderr: "boom".into(),
            },
        });

        let json = serde_json::to_value(evento_de_fim(&resultado(falha, Vec::new()), &[agente]))
            .expect("serializa");

        assert_eq!(json["kind"], "done");
        assert_eq!(json["status"], "failed");
        assert_eq!(json["error"]["code"], "engine.agent_failed");
        assert_eq!(json["error"]["params"]["name"], "Planejador");
        assert_eq!(json["error"]["cause"]["code"], "tool.exit_code");
        assert_eq!(json["error"]["cause"]["params"]["code"], "2");
        assert!(json["text"]
            .as_str()
            .unwrap_or("")
            .starts_with("Execução falhou"));
    }

    #[test]
    fn limite_de_reprovacoes_do_plano_tem_codigo_proprio() {
        let falha = RunState::Failed(EngineError::LimitReached {
            from: NodeId("aprovacao".into()),
            to: NodeId("agente-0".into()),
            max_loops: 3,
        });
        let RunEvent::Done {
            error: Some(erro), ..
        } = evento_de_fim(&resultado(falha, Vec::new()), &[])
        else {
            panic!("esperava fim com erro");
        };
        assert_eq!(erro.code, "engine.plan_rejected_limit");
        assert_eq!(erro.params["max"], "3");
    }

    #[test]
    fn conclusao_com_avisos_mantem_os_avisos() {
        let fim = evento_de_fim(
            &resultado(RunState::Completed, vec!["dois inícios".into()]),
            &[],
        );
        let RunEvent::Done {
            status,
            error,
            warnings,
            text,
            ..
        } = fim
        else {
            panic!("esperava fim");
        };
        assert_eq!(status, StatusFinal::Completed);
        assert_eq!(error, None);
        assert_eq!(warnings, vec!["dois inícios"]);
        assert!(text.contains("avisos: dois inícios"));
    }
}
