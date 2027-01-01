//! Núcleo do agork: domínio, skills e regras que não dependem de interface nem de banco.

pub mod diff_patch;
pub mod domain;
pub mod engine;
pub mod environments;
pub mod harness;
pub mod orchestrator;
pub mod project;
pub mod roles;
pub mod runner;
pub mod settings;
pub mod skills;

pub use domain::*;
pub use environments::{
    normalize_project_environments, CloudAccount, CloudAuthMode, CloudProvider, EnvironmentError,
    EnvironmentProfile, EnvironmentSafetyPolicy, ProjectEnvironments,
};
pub use project::{
    load_project_settings, Project, ProjectAppearance, ProjectError, ProjectGitConfig,
    ProjectSettings,
};
pub use roles::{Role, RoleError};
pub use runner::{
    AgentEvent, AgentRunner, FileEdit, FileEditKind, McpSecretBindings, McpServerConfig, RunError,
    RunOutcome, RunRequest, ToolCallStatus, Usage,
};
pub use settings::{AgentDefaults, AgentLimit, Profile, SettingsError};
