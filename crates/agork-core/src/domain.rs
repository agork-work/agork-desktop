//! Modelos de domínio do agork: agentes, workflows e validações.
//!
//! Regra de ordem (Gilson, 2026-10-21): um agente precisa estar completo (papel, ferramenta,
//! modelo e modo) antes de entrar num workflow.

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Ferramenta de IA que executa o agente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tool {
    ClaudeCode,
    Codex,
    Antigravity,
    #[serde(rename = "opencode")]
    OpenCode,
    #[serde(rename = "deepseek")]
    DeepSeek,
    #[serde(rename = "openai-compatible")]
    OpenAiCompatible,
}

impl Tool {
    pub const ALL: [Tool; 6] = [
        Tool::ClaudeCode,
        Tool::Codex,
        Tool::Antigravity,
        Tool::OpenCode,
        Tool::DeepSeek,
        Tool::OpenAiCompatible,
    ];

    /// Identificador estável usado no banco e na configuração.
    pub fn as_str(self) -> &'static str {
        match self {
            Tool::ClaudeCode => "claude-code",
            Tool::Codex => "codex",
            Tool::Antigravity => "antigravity",
            Tool::OpenCode => "opencode",
            Tool::DeepSeek => "deepseek",
            Tool::OpenAiCompatible => "openai-compatible",
        }
    }

    pub fn parse(value: &str) -> Option<Tool> {
        Tool::ALL.into_iter().find(|tool| tool.as_str() == value)
    }
}

impl fmt::Display for Tool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Nível de esforço de raciocínio, passado ao CLI como opção do próprio harness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReasoningEffort {
    Low,
    #[default]
    Medium,
    High,
}

impl ReasoningEffort {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            _ => None,
        }
    }
}

/// Modo de permissão de um agente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionMode {
    Plan,
    #[default]
    AcceptEdits,
    /// Aprova ações sem perguntar. Marcado como perigoso na interface.
    Auto,
}

impl PermissionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            PermissionMode::Plan => "plan",
            PermissionMode::AcceptEdits => "accept-edits",
            PermissionMode::Auto => "auto",
        }
    }

    pub fn parse(value: &str) -> Option<PermissionMode> {
        [
            PermissionMode::Plan,
            PermissionMode::AcceptEdits,
            PermissionMode::Auto,
        ]
        .into_iter()
        .find(|mode| mode.as_str() == value)
    }
}

/// Identificador de agente.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AgentId(pub String);

impl AgentId {
    pub fn new() -> Self {
        AgentId(Uuid::new_v4().to_string())
    }
}

impl Default for AgentId {
    fn default() -> Self {
        Self::new()
    }
}

/// Agente configurado pelo usuário.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Agent {
    pub id: AgentId,
    pub name: String,
    /// Papel do agente (ex.: Manager, Developer, Revisor). Obrigatório.
    /// Também serve como prompt base do agente.
    pub role: String,
    pub tool: Option<Tool>,
    /// Modelo escolhido na ferramenta (ex.: `claude-opus-5-5`). Obrigatório.
    pub model: String,
    #[serde(default)]
    pub effort: ReasoningEffort,
    /// Nomes das skills carregadas pelo agente.
    pub skills: Vec<String>,
    pub permission: PermissionMode,
}

/// Problema que impede um agente de entrar num workflow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentIssue {
    MissingName,
    MissingRole,
    MissingTool,
    MissingModel,
}

impl fmt::Display for AgentIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            AgentIssue::MissingName => "falta o nome",
            AgentIssue::MissingRole => "falta o papel",
            AgentIssue::MissingTool => "falta a ferramenta",
            AgentIssue::MissingModel => "falta o modelo",
        })
    }
}

impl Agent {
    /// Cria um agente novo, ainda incompleto (sem ferramenta nem modelo).
    pub fn new(name: impl Into<String>) -> Self {
        Agent {
            id: AgentId::new(),
            name: name.into(),
            role: String::new(),
            tool: None,
            model: String::new(),
            effort: ReasoningEffort::default(),
            skills: Vec::new(),
            permission: PermissionMode::default(),
        }
    }

    /// Lista tudo que falta para o agente ser usado em workflow. Vazio = completo.
    pub fn issues(&self) -> Vec<AgentIssue> {
        let mut issues = Vec::new();
        if self.name.trim().is_empty() {
            issues.push(AgentIssue::MissingName);
        }
        if self.role.trim().is_empty() {
            issues.push(AgentIssue::MissingRole);
        }
        if self.tool.is_none() {
            issues.push(AgentIssue::MissingTool);
        }
        if self.model.trim().is_empty() {
            issues.push(AgentIssue::MissingModel);
        }
        issues
    }

    pub fn is_complete(&self) -> bool {
        self.issues().is_empty()
    }
}

/// Identificador de nó num workflow.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NodeId(pub String);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum NodeKind {
    /// Executa um agente configurado.
    Agent {
        agent: AgentId,
        /// Se `true`, pausa antes de executar para pedir autorização humana com o resumo da tarefa.
        #[serde(default)]
        require_approval: bool,
        /// Se `true` e houver tarefas extraídas, pula este nó quando não houver tarefa atribuída a ele.
        #[serde(default)]
        only_if_assigned: bool,
    },
    /// Pausa a execução até o usuário aprovar, comentar ou pedir alterações.
    HumanApproval,
}

impl NodeKind {
    /// Cria um nó de agente com as opções padrão (`require_approval = false`, `only_if_assigned = false`).
    pub fn agent(agent: AgentId) -> Self {
        Self::Agent {
            agent,
            require_approval: false,
            only_if_assigned: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    pub kind: NodeKind,
    /// Posição no canvas, em pixels.
    pub position: (f32, f32),
}

/// Condição de uma aresta. `Always` segue sempre; as outras dependem do resultado do nó de origem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Condition {
    Always,
    Request,
    Approved,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edge {
    pub from: NodeId,
    pub to: NodeId,
    pub condition: Condition,
    /// Limite de voltas para laços (ex.: revisor devolve ao desenvolvedor). `None` = sem laço.
    pub max_loops: Option<u32>,
    /// Palavra ou trecho que deve aparecer na saída mais recente para esta rota ser escolhida.
    #[serde(default)]
    pub when_contains: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workflow {
    pub id: String,
    pub name: String,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

/// Problema que impede um workflow de ser salvo ou executado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkflowIssue {
    Empty,
    DuplicateNode(NodeId),
    UnknownNode(NodeId),
    /// O agente referenciado não existe.
    UnknownAgent(AgentId),
    /// O agente existe mas está incompleto.
    IncompleteAgent {
        agent: AgentId,
        missing: Vec<AgentIssue>,
    },
}

impl Workflow {
    pub fn new(name: impl Into<String>) -> Self {
        Workflow {
            id: Uuid::new_v4().to_string(),
            name: name.into(),
            nodes: Vec::new(),
            edges: Vec::new(),
        }
    }

    /// Valida o workflow contra os agentes configurados. Vazio = pode ser salvo e executado.
    pub fn issues(&self, agents: &[Agent]) -> Vec<WorkflowIssue> {
        let mut issues = Vec::new();

        if self.nodes.is_empty() {
            issues.push(WorkflowIssue::Empty);
        }

        let mut seen = HashSet::new();
        for node in &self.nodes {
            if !seen.insert(node.id.clone()) {
                issues.push(WorkflowIssue::DuplicateNode(node.id.clone()));
            }
        }

        for edge in &self.edges {
            for id in [&edge.from, &edge.to] {
                if !seen.contains(id) {
                    issues.push(WorkflowIssue::UnknownNode(id.clone()));
                }
            }
        }

        for node in &self.nodes {
            if let NodeKind::Agent { agent, .. } = &node.kind {
                match agents.iter().find(|candidate| &candidate.id == agent) {
                    None => issues.push(WorkflowIssue::UnknownAgent(agent.clone())),
                    Some(found) => {
                        let missing = found.issues();
                        if !missing.is_empty() {
                            issues.push(WorkflowIssue::IncompleteAgent {
                                agent: agent.clone(),
                                missing,
                            });
                        }
                    }
                }
            }
        }

        issues
    }

    pub fn is_valid(&self, agents: &[Agent]) -> bool {
        self.issues(agents).is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn complete_agent(name: &str) -> Agent {
        Agent {
            tool: Some(Tool::ClaudeCode),
            model: "claude-opus-5-5".into(),
            role: "Manager".into(),
            ..Agent::new(name)
        }
    }

    #[test]
    fn agente_novo_lista_todas_as_pendencias() {
        let agent = Agent::new("Gerente");
        assert_eq!(
            agent.issues(),
            vec![
                AgentIssue::MissingRole,
                AgentIssue::MissingTool,
                AgentIssue::MissingModel
            ]
        );
        assert!(!agent.is_complete());
    }

    #[test]
    fn agente_sem_papel_nao_e_completo() {
        let agent = Agent {
            role: "  ".into(),
            ..complete_agent("Gerente")
        };
        assert_eq!(agent.issues(), vec![AgentIssue::MissingRole]);
    }

    #[test]
    fn agente_completo_passa() {
        assert!(complete_agent("Gerente").is_complete());
    }

    #[test]
    fn workflow_vazio_nao_e_valido() {
        let workflow = Workflow::new("Vazio");
        assert_eq!(workflow.issues(&[]), vec![WorkflowIssue::Empty]);
    }

    #[test]
    fn workflow_com_agente_incompleto_nao_e_valido() {
        let agent = Agent::new("Dev");
        let mut workflow = Workflow::new("Fluxo");
        workflow.nodes.push(Node {
            id: NodeId("n1".into()),
            kind: NodeKind::agent(agent.id.clone()),
            position: (0.0, 0.0),
        });
        let issues = workflow.issues(std::slice::from_ref(&agent));
        assert!(matches!(
            issues.as_slice(),
            [WorkflowIssue::IncompleteAgent { .. }]
        ));
    }

    #[test]
    fn workflow_com_agente_inexistente_nao_e_valido() {
        let mut workflow = Workflow::new("Fluxo");
        let missing = AgentId("nao-existe".into());
        workflow.nodes.push(Node {
            id: NodeId("n1".into()),
            kind: NodeKind::agent(missing.clone()),
            position: (0.0, 0.0),
        });
        assert_eq!(
            workflow.issues(&[]),
            vec![WorkflowIssue::UnknownAgent(missing)]
        );
    }

    #[test]
    fn workflow_com_agentes_completos_e_aprovacao_passa() {
        let manager = complete_agent("Gerente");
        let mut workflow = Workflow::new("Fluxo");
        workflow.nodes.push(Node {
            id: NodeId("manager".into()),
            kind: NodeKind::agent(manager.id.clone()),
            position: (0.0, 0.0),
        });
        workflow.nodes.push(Node {
            id: NodeId("aprovacao".into()),
            kind: NodeKind::HumanApproval,
            position: (200.0, 0.0),
        });
        workflow.edges.push(Edge {
            from: NodeId("manager".into()),
            to: NodeId("aprovacao".into()),
            condition: Condition::Always,
            max_loops: None,
            when_contains: None,
        });
        assert!(workflow.is_valid(std::slice::from_ref(&manager)));
    }

    #[test]
    fn aresta_para_no_inexistente_e_invalida() {
        let manager = complete_agent("Gerente");
        let mut workflow = Workflow::new("Fluxo");
        workflow.nodes.push(Node {
            id: NodeId("manager".into()),
            kind: NodeKind::agent(manager.id.clone()),
            position: (0.0, 0.0),
        });
        workflow.edges.push(Edge {
            from: NodeId("manager".into()),
            to: NodeId("fantasma".into()),
            condition: Condition::Always,
            max_loops: None,
            when_contains: None,
        });
        assert_eq!(
            workflow.issues(std::slice::from_ref(&manager)),
            vec![WorkflowIssue::UnknownNode(NodeId("fantasma".into()))]
        );
    }

    #[test]
    fn ferramenta_e_modo_fazem_ida_e_volta() {
        for tool in Tool::ALL {
            assert_eq!(Tool::parse(tool.as_str()), Some(tool));
            assert_eq!(
                serde_json::to_string(&tool).expect("serializa ferramenta"),
                format!("\"{}\"", tool.as_str())
            );
        }
        for mode in [
            PermissionMode::Plan,
            PermissionMode::AcceptEdits,
            PermissionMode::Auto,
        ] {
            assert_eq!(PermissionMode::parse(mode.as_str()), Some(mode));
        }
        assert_eq!(Tool::parse("gpt"), None);
    }
}
