//! Adaptadores das ferramentas de IA. Cada ferramenta implementa `agork_core::AgentRunner`.
//! Este crate só executa os CLIs e traduz a saída; a regra do workflow fica no `agork-core`.

pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod mcp_client;
pub mod openai_compatible;
pub mod opencode;
pub mod process;
pub mod tool_sanitize;
