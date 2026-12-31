//! Execução de ponta a ponta com os CLIs reais. Consome a cota de cada ferramenta, por isso
//! fica `#[ignore]`. Rode com: `cargo test -p agork-adapters --test real_runners -- --ignored`.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use agork_adapters::antigravity::AntigravityRunner;
use agork_adapters::claude::ClaudeCodeRunner;
use agork_adapters::codex::CodexRunner;
use agork_core::{AgentRunner, PermissionMode, RunRequest, Tool};

fn pasta_temporaria(nome: &str) -> PathBuf {
    let pasta = std::env::temp_dir().join(format!("agork-real-{nome}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&pasta).expect("cria pasta temporária");
    // Codex exige repositório git. Os outros não se importam.
    let _ = Command::new("git")
        .arg("init")
        .arg("-q")
        .current_dir(&pasta)
        .status();
    pasta
}

fn pedido(tool: Tool, model: &str, pasta: PathBuf) -> RunRequest {
    RunRequest {
        tool,
        model: model.into(),
        effort: agork_core::ReasoningEffort::Medium,
        role: "Responda de forma objetiva.".into(),
        skills: Vec::new(),
        permission: PermissionMode::Plan,
        prompt: "Responda apenas: ok".into(),
        working_dir: pasta,
        session_id: None,
        mcp_servers: Vec::new(),
        env_vars: std::collections::BTreeMap::new(),
        environment_context: None,
        allow_local_disk_search: false,
        cancel: Arc::new(AtomicBool::new(false)),
    }
}

fn executar(runner: &dyn AgentRunner, request: &RunRequest) -> agork_core::RunOutcome {
    let resultado = runner.run(request, &mut |_| {});
    match resultado {
        Ok(outcome) => outcome,
        Err(erro) => panic!("execução real falhou: {erro}"),
    }
}

#[test]
#[ignore = "consome cota do Claude Code"]
fn claude_code_ponta_a_ponta() {
    let pasta = pasta_temporaria("claude");
    let outcome = executar(
        &ClaudeCodeRunner,
        &pedido(Tool::ClaudeCode, "claude-haiku-5-5", pasta),
    );
    assert!(outcome.final_text.to_lowercase().contains("ok"));
}

#[test]
#[ignore = "consome cota do Codex"]
fn codex_ponta_a_ponta() {
    let pasta = pasta_temporaria("codex");
    let outcome = executar(&CodexRunner, &pedido(Tool::Codex, "", pasta));
    assert!(outcome.final_text.to_lowercase().contains("ok"));
}

#[test]
#[ignore = "consome cota do Antigravity"]
fn antigravity_ponta_a_ponta() {
    let pasta = pasta_temporaria("agy");
    let outcome = executar(&AntigravityRunner, &pedido(Tool::Antigravity, "", pasta));
    assert!(outcome.final_text.to_lowercase().contains("ok"));
}
