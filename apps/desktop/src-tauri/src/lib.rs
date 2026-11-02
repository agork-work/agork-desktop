//! Backend Tauri do Agork: comandos chamados pelo frontend, estado da aplicação e as
//! execuções de workflow e de terminal. A especificação está em `apps/desktop/CONTRATO.md`.
//! As regras de domínio ficam em `agork-core`; este crate só traduz e expõe.

pub mod commands;
pub mod dto;
pub mod editor_bridge;
pub mod erro;
pub mod files;
pub mod google_docs;
pub mod run;
pub mod state;
pub mod terminal;
pub mod workflow;
