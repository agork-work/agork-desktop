//! Backend Tauri do Agork: comandos chamados pelo frontend, estado da aplicação e as
//! execuções de workflow e de terminal. A especificação está em `apps/desktop/CONTRATO.md`.
//! As regras de domínio ficam em `agork-core`; este crate só traduz e expõe.

pub mod artifact_run;
pub mod aws_sso;
pub mod cloud;
pub mod commands;
pub mod data_management;
pub mod dev_harness;
pub mod dto;
pub mod erro;
pub mod files;
pub mod github;
pub mod jira;
pub mod local_sessions;
pub mod messages_db;
pub mod os_notify;
pub mod project_setup;
pub mod quality_fix;
pub mod quality_gate;
pub mod quality_rules;
pub mod run;
pub mod skills_marketplace;
pub mod skills_security;
pub mod state;
pub mod sudo_prompt;
pub mod terminal;
pub mod thread_manager;
pub mod vault_env;
pub mod workflow;
