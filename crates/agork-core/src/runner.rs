//! Contrato entre o agork e as ferramentas de IA (Claude Code, Codex, Antigravity, OpenCode, DeepSeek).
//!
//! Cada ferramenta implementa `AgentRunner` num crate de adaptadores. O motor de workflow só fala
//! com este contrato, então não depende de nenhuma ferramenta específica.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use crate::domain::{PermissionMode, ReasoningEffort, Tool};

/// Configuração de um MCP habilitado para uma execução.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerConfig {
    pub id: String,
    pub name: String,
    /// `stdio` ou `http`.
    pub transport: String,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub env_secret_bindings: BTreeMap<String, String>,
    #[serde(default)]
    pub header_secret_bindings: BTreeMap<String, String>,
    #[serde(default)]
    pub project_secret_bindings: BTreeMap<String, McpSecretBindings>,
    pub url: Option<String>,
    pub enabled_globally: bool,
    pub project_roots: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpSecretBindings {
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
}

/// Uma tarefa enviada a um agente.
#[derive(Debug, Clone)]
pub struct RunRequest {
    pub tool: Tool,
    /// Modelo na ferramenta (ex.: `claude-opus-5-5`).
    pub model: String,
    pub effort: ReasoningEffort,
    /// Papel do agente, usado como prompt base.
    pub role: String,
    /// Nomes das skills do agente. Cada adaptador decide se entrega pelo mecanismo nativo
    /// da ferramenta ou inclui o conteúdo no prompt.
    pub skills: Vec<String>,
    pub permission: PermissionMode,
    /// Tarefa em si (pedido do usuário ou entrada vinda do nó anterior).
    pub prompt: String,
    /// Pasta de trabalho do projeto.
    pub working_dir: PathBuf,
    /// Sessão anterior a retomar, se o agente já trabalhou nesta tarefa.
    pub session_id: Option<String>,
    /// Servidores MCP habilitados globalmente ou para a pasta desta execução.
    pub mcp_servers: Vec<McpServerConfig>,
    /// Variáveis de ambiente (contexto + segredos do Vault) injetadas apenas no processo da CLI.
    pub env_vars: BTreeMap<String, String>,
    /// Resumo seguro do ambiente ativo e sua política de segurança (sem valores de segredos).
    pub environment_context: Option<String>,
    /// Quando `false` (padrão), restringe o agente ao diretório do projeto (`working_dir`),
    /// proibindo pesquisar no disco local fora dele.
    pub allow_local_disk_search: bool,
    /// Sinalizado pelo usuário para cancelar a execução. Adaptadores devem verificar e encerrar
    /// o processo filho quando estiver `true`.
    pub cancel: Arc<AtomicBool>,
}

/// Uso de tokens informado pela ferramenta. Ausente quando a ferramenta não informa.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

use serde::{Deserialize, Serialize};

/// Estado de uma chamada de ferramenta durante a execução.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolCallStatus {
    Running,
    Completed,
    Failed,
}

impl ToolCallStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }
}

/// Tipo de alteração realizada em um arquivo durante uma chamada de ferramenta (#141).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum FileEditKind {
    Created,
    Modified,
    Deleted,
    Renamed { from: String },
}

/// Registro enxuto de uma edição de arquivo com contagens e patch unificado (#141).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEdit {
    pub path: String,
    #[serde(flatten)]
    pub kind: FileEditKind,
    pub additions: Option<usize>,
    pub deletions: Option<usize>,
    pub patch: Option<String>,
}

/// Evento normalizado emitido durante a execução, independente da ferramenta.
#[derive(Debug, Clone, PartialEq)]
pub enum AgentEvent {
    /// Sessão criada ou retomada; guarde o id para retomar depois.
    SessionStarted(String),
    /// Texto gerado pelo modelo, já completo (pode chegar em várias partes).
    Text(String),
    /// Pedaço de texto assim que o modelo o gera. Concatenados, formam o mesmo texto de `Text`.
    TextDelta(String),
    /// Chamada de ferramenta feita pelo agente (ler arquivo, rodar comando, editar).
    ToolUse { name: String, summary: String },
    /// Chamada de ferramenta detalhada com ciclo de vida (`running` -> `completed`/`failed`), entrada, saída e edições.
    ToolActivity {
        call_id: String,
        name: String,
        summary: String,
        status: ToolCallStatus,
        input: Option<String>,
        output: Option<String>,
        edits: Vec<FileEdit>,
    },
    /// Uso de tokens parcial ou final (consumo).
    Usage(Usage),
    /// Ocupação da janela na chamada mais recente ao modelo (#140).
    ContextWindow {
        used_tokens: u64,
        limit_tokens: Option<u64>,
    },
    /// Aviso de limite ou expiração de token, para notificar o usuário.
    Limit { message: String },
    /// Erro reportado pela ferramenta durante a execução.
    Error(String),
}

/// Resultado final de uma execução.
#[derive(Debug, Clone, PartialEq)]
pub struct RunOutcome {
    pub session_id: Option<String>,
    /// Texto final do agente (última resposta).
    pub final_text: String,
    pub usage: Usage,
}

/// Motivo de falha de uma execução.
#[derive(Debug)]
pub enum RunError {
    /// A ferramenta não está instalada ou não está no PATH.
    NotInstalled { tool: Tool },
    /// Falha ao iniciar o processo.
    Spawn(std::io::Error),
    /// O processo terminou com erro.
    Failed { code: Option<i32>, stderr: String },
    /// Cancelado pelo usuário.
    Cancelled,
    /// A saída da ferramenta não pôde ser interpretada.
    Protocol(String),
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RunError::NotInstalled { tool } => {
                write!(f, "{tool} não está instalado ou não está no PATH")
            }
            RunError::Spawn(error) => write!(f, "não foi possível iniciar a ferramenta: {error}"),
            RunError::Failed { code, stderr } => match code {
                Some(code) => write!(f, "a ferramenta terminou com código {code}: {stderr}"),
                None => write!(f, "a ferramenta terminou por sinal: {stderr}"),
            },
            RunError::Cancelled => f.write_str("execução cancelada"),
            RunError::Protocol(detail) => write!(f, "saída inesperada da ferramenta: {detail}"),
        }
    }
}

impl std::error::Error for RunError {}

/// Descrição de um subagente direto disponível para delegação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentSpec {
    pub id: String,
    pub name: String,
    pub role: String,
}

/// Uma subtarefa a ser delegada a um subagente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentTaskRequest {
    pub agent_ref: String,
    pub task: String,
    pub context: Option<String>,
    /// Quando `true` em um repositório Git, executa o subagente em uma `git worktree` isolada.
    pub isolate: bool,
}

/// Resultado consolidado de uma subtarefa delegada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentTaskResult {
    pub agent_ref: String,
    pub task: String,
    pub status: String,
    pub output: String,
}

/// Aprovação interativa de comandos com `sudo` (somente chat, Linux).
pub trait SudoApprover: fmt::Debug + Send + Sync {
    /// Pergunta ao usuário se `command` pode rodar com `sudo` e obtém a senha.
    /// `None` = negado, cancelado ou sem resposta.
    fn request_password(&self, command: &str) -> Option<String>;

    /// Descarta a senha guardada (ex.: sudo informou senha incorreta).
    fn invalidate(&self);
}

/// Executor de delegação para subagentes diretos no fluxo de trabalho.
pub trait SubagentDelegate: fmt::Debug + Send + Sync {
    /// Lista os subagentes diretos disponíveis para o agente pai informado (por id ou nome).
    fn subagents_for(&self, parent_role_or_name: &str) -> Vec<SubagentSpec>;

    /// Executa uma tarefa delegada em um subagente direto e devolve o texto final da entrega.
    fn delegate(
        &self,
        parent_role_or_name: &str,
        agent_ref: &str,
        task: &str,
        context: Option<&str>,
    ) -> Result<String, RunError>;

    /// Executa múltiplas subtarefas em paralelo (com limite de concorrência) e retorna os resultados.
    fn delegate_parallel(
        &self,
        parent_role_or_name: &str,
        tasks: &[SubagentTaskRequest],
    ) -> Result<Vec<SubagentTaskResult>, RunError> {
        let mut results = Vec::with_capacity(tasks.len());
        for item in tasks {
            match self.delegate(
                parent_role_or_name,
                &item.agent_ref,
                &item.task,
                item.context.as_deref(),
            ) {
                Ok(output) => results.push(SubagentTaskResult {
                    agent_ref: item.agent_ref.clone(),
                    task: item.task.clone(),
                    status: "completed".to_string(),
                    output,
                }),
                Err(RunError::Cancelled) => return Err(RunError::Cancelled),
                Err(err) => results.push(SubagentTaskResult {
                    agent_ref: item.agent_ref.clone(),
                    task: item.task.clone(),
                    status: "failed".to_string(),
                    output: err.to_string(),
                }),
            }
        }
        Ok(results)
    }

    /// Aplica (`"apply"`) ou descarta (`"discard"`) uma worktree temporária criada por subagente.
    fn manage_worktree(&self, _action: &str, _worktree_path: &str) -> Result<String, RunError> {
        Err(RunError::Protocol(
            "gerenciamento de worktree não suportado por este executor".to_string(),
        ))
    }
}

/// Pedido de criação de uma nova thread por um agente (#180).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewThreadRequest {
    pub title: String,
    pub task: String,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub acceptance: Vec<String>,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub isolate: Option<bool>,
    #[serde(default)]
    pub resume_when_done: bool,
    #[serde(default)]
    pub call_id: Option<String>,
}

/// Resposta imediata da criação de uma thread por um agente (#180).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedThread {
    pub thread_id: String,
    pub title: String,
    pub agent: String,
    /// `"running" | "queued" | "awaiting_approval"`
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Resumo de uma thread aberta do projeto para `list_threads` (#180).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSummary {
    pub thread_id: String,
    pub title: String,
    pub status: String,
    pub agent: Option<String>,
}

/// Relatório de uma thread criada pela execução atual para `read_thread` (#180).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadReport {
    pub thread_id: String,
    pub title: String,
    pub status: String,
    pub last_delivery: String,
    pub changed_files: Vec<String>,
}

/// Gerenciador de criação/consulta de threads por agentes (#180).
pub trait ThreadManager: fmt::Debug + Send + Sync {
    fn create(&self, request: NewThreadRequest) -> Result<CreatedThread, RunError>;
    fn list(&self) -> Result<Vec<ThreadSummary>, RunError>;
    fn read(&self, thread_id: &str) -> Result<ThreadReport, RunError>;
}

/// Implementado por cada adaptador de ferramenta.
pub trait AgentRunner: Send + Sync {
    /// Ferramenta que este adaptador executa.
    fn tool(&self) -> Tool;

    /// Executa a tarefa, bloqueando até o fim. Eventos são entregues por `on_event` enquanto a
    /// ferramenta roda.
    fn run(
        &self,
        request: &RunRequest,
        on_event: &mut dyn FnMut(AgentEvent),
    ) -> Result<RunOutcome, RunError>;
}
