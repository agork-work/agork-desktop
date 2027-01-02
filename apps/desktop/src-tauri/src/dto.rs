//! Tipos trocados com o frontend (JSON em camelCase, conforme `CONTRATO.md`).
//!
//! Os tipos de `agork-core` que não são serializáveis (`Profile`, `AgentDefaults`) ganham
//! um espelho aqui; a conversão é feita nas duas direções.

use agork_core::{
    Agent, AgentDefaults, Condition, PermissionMode, Profile, ProjectAppearance, ProjectGitConfig,
    ReasoningEffort, Tool,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileDto {
    pub name: String,
    #[serde(default)]
    pub avatar: String,
}

impl From<Profile> for ProfileDto {
    fn from(profile: Profile) -> Self {
        ProfileDto {
            name: profile.name,
            avatar: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentDefaultsDto {
    pub tool: Option<Tool>,
    pub permission: PermissionMode,
    #[serde(default)]
    pub chat_agent_id: Option<String>,
}

impl From<AgentDefaults> for AgentDefaultsDto {
    fn from(defaults: AgentDefaults) -> Self {
        AgentDefaultsDto {
            tool: defaults.tool,
            permission: defaults.permission,
            chat_agent_id: defaults.chat_agent_id,
        }
    }
}

impl From<AgentDefaultsDto> for AgentDefaults {
    fn from(dto: AgentDefaultsDto) -> Self {
        AgentDefaults {
            tool: dto.tool,
            permission: dto.permission,
            chat_agent_id: dto.chat_agent_id,
        }
    }
}

/// Agente como o frontend o vê. `issues` é calculado pelo backend e ignorado ao gravar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentDto {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub avatar: String,
    pub role: String,
    pub tool: Option<Tool>,
    pub model: String,
    #[serde(default)]
    pub effort: ReasoningEffort,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub allowed_environment_ids: Vec<String>,
    #[serde(default)]
    pub parent_id: Option<String>,
    pub permission: PermissionMode,
    #[serde(default)]
    pub issues: Vec<String>,
}

impl From<&Agent> for AgentDto {
    fn from(agent: &Agent) -> Self {
        AgentDto {
            id: agent.id.0.clone(),
            name: agent.name.clone(),
            avatar: String::new(),
            role: agent.role.clone(),
            tool: agent.tool,
            model: agent.model.clone(),
            effort: agent.effort,
            skills: agent.skills.clone(),
            allowed_environment_ids: Vec::new(),
            parent_id: None,
            permission: agent.permission,
            issues: agent.issues().iter().map(ToString::to_string).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfoDto {
    pub name: String,
    pub root: String,
    #[serde(default = "tipo_projeto_local")]
    pub kind: String,
    #[serde(default)]
    pub git_config: Option<ProjectGitConfig>,
    #[serde(default)]
    pub appearance: Option<ProjectAppearance>,
    #[serde(default)]
    pub allow_local_disk_search: bool,
    #[serde(default)]
    pub agent_thread_creation: agork_core::project::AgentThreadCreationPolicy,
    #[serde(default)]
    pub description: Option<String>,
    /// Pastas do contexto fora da raiz.
    #[serde(default)]
    pub directories: Vec<String>,
}

fn tipo_projeto_local() -> String {
    "local".to_owned()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntryDto {
    pub name: String,
    /// Caminho relativo à raiz do projeto.
    pub path: String,
    pub is_dir: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatusDto {
    pub tool: Tool,
    pub installed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunRecordDto {
    pub id: String,
    pub workflow_id: String,
    pub workflow_name: String,
    pub project_root: String,
    pub request_text: String,
    pub status: String,
    pub steps: usize,
    pub sessions: std::collections::HashMap<String, String>,
    pub warnings: Vec<String>,
    pub error: Option<String>,
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowSummaryDto {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowListDto {
    pub active_id: Option<String>,
    pub workflows: Vec<WorkflowSummaryDto>,
    pub migration_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowPreviewDto {
    pub nodes: Vec<WorkflowNodeDto>,
    pub edges: Vec<WorkflowEdgeDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowNodeDto {
    pub id: String,
    pub label: String,
    /// `"agent"` ou `"approval"`.
    pub kind: String,
    pub agent_id: Option<String>,
    /// Papel do nó quando há papéis configurados.
    pub role: Option<String>,
    /// Papel configurado do agente na etapa, quando disponível.
    pub agent_role: Option<String>,
    /// Identificador do modelo escolhido para o agente.
    pub model: Option<String>,
    /// Avatar do agente ou do perfil associado à aprovação humana.
    #[serde(default)]
    pub avatar: String,
    /// O que impede o nó de rodar (ex.: papel sem agente completo).
    pub issue: Option<String>,
    #[serde(default)]
    pub require_approval: bool,
    #[serde(default)]
    pub only_if_assigned: bool,
}

/// Posição de um nó no canvas.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PositionDto {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowEdgeDto {
    pub from: String,
    pub to: String,
    pub label: String,
    pub condition: Condition,
    pub max_loops: Option<u32>,
    pub when_contains: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowEdgeRuleDto {
    pub from: String,
    pub to: String,
    pub condition: Condition,
    pub max_loops: Option<u32>,
    pub when_contains: Option<String>,
}

/// Payload de `terminal-data`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TerminalDataDto {
    pub id: String,
    pub data: String,
}
