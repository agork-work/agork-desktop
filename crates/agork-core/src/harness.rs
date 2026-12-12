//! Harness genérico de execução para qualquer modelo/adaptador.
//!
//! Mantém o contrato de instruções mínimo, agnóstico de provedor e econômico em tokens,
//! além do contrato de handoff entre etapas e do `VerificationGate` determinístico.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use crate::runner::RunRequest;

const MAX_VERIFY_OUTPUT_CHARS: usize = 3_000;

/// Diretriz base enxuta aplicada a qualquer modelo.
pub const BASE_HARNESS_PROMPT: &str = "\
Diretrizes:
- Seja direto, objetivo e econômico em tokens; sem introduções ou rodeios.
- Leia apenas os arquivos estritamente necessários antes de editar.
- Faça alterações mínimas e focadas no pedido; não modifique o que não foi solicitado.
- Se houver dúvida crítica ou bloqueio, pergunte de forma curta e objetiva.
- Ao concluir uma tarefa de alteração ou operação, feche com um resumo objetivo contendo: o que foi feito, arquivos/recursos alterados, validações executadas e pendências (se houver).";

/// Resumo estruturado de passagem de bastão (handoff) entre etapas de um fluxo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StepHandoff {
    pub summary: String,
    pub files_changed: Vec<String>,
    pub validations: Vec<String>,
    pub pending: Vec<String>,
}

/// Extrai um `StepHandoff` da saída do modelo.
///
/// Suporta um bloco opcional `---HANDOFF--- ... ---END_HANDOFF---` ou seções simples,
/// mantendo fallback seguro para texto livre.
pub fn parse_handoff(text: &str) -> StepHandoff {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return StepHandoff::default();
    }

    let block = if let Some(start) = trimmed.find("---HANDOFF---") {
        let rest = &trimmed[start + "---HANDOFF---".len()..];
        match rest.find("---END_HANDOFF---") {
            Some(end) => rest[..end].trim(),
            None => rest.trim(),
        }
    } else {
        trimmed
    };

    let mut handoff = StepHandoff::default();
    let mut section = "summary";
    let mut summary_lines = Vec::new();

    for raw_line in block.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_lowercase();
        if let Some(rest) = strip_prefix_ci(line, &lower, &["resumo:", "summary:"]) {
            section = "summary";
            if !rest.is_empty() {
                summary_lines.push(rest.to_string());
            }
            continue;
        }
        if let Some(rest) = strip_prefix_ci(
            line,
            &lower,
            &["arquivos:", "arquivos alterados:", "files:", "files changed:"],
        ) {
            section = "files";
            push_csv_or_item(&mut handoff.files_changed, rest);
            continue;
        }
        if let Some(rest) = strip_prefix_ci(
            line,
            &lower,
            &["validações:", "validacoes:", "validations:", "testes:"],
        ) {
            section = "validations";
            push_csv_or_item(&mut handoff.validations, rest);
            continue;
        }
        if let Some(rest) = strip_prefix_ci(line, &lower, &["pendências:", "pendencias:", "pending:"]) {
            section = "pending";
            push_csv_or_item(&mut handoff.pending, rest);
            continue;
        }

        let item = line.trim_start_matches(['-', '*', '•']).trim();
        match section {
            "files" => push_csv_or_item(&mut handoff.files_changed, item),
            "validations" => push_csv_or_item(&mut handoff.validations, item),
            "pending" => push_csv_or_item(&mut handoff.pending, item),
            _ => summary_lines.push(line.to_string()),
        }
    }

    handoff.summary = if summary_lines.is_empty() {
        trimmed.to_string()
    } else {
        summary_lines.join("\n")
    };
    handoff
}

fn strip_prefix_ci<'a>(original: &'a str, lower: &str, prefixes: &[&str]) -> Option<&'a str> {
    for prefix in prefixes {
        if lower.starts_with(prefix) {
            return Some(original[prefix.len()..].trim());
        }
    }
    None
}

fn push_csv_or_item(target: &mut Vec<String>, raw: &str) {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("nenhum") || trimmed.eq_ignore_ascii_case("nenhuma") || trimmed.eq_ignore_ascii_case("none") {
        return;
    }
    target.push(trimmed.to_string());
}

/// Resultado de um comando determinístico executado pelo `VerificationGate`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerificationResult {
    pub command: String,
    pub passed: bool,
    pub exit_code: Option<i32>,
    pub output: String,
}

/// Executa comandos de verificação/dry-run do ambiente no diretório do projeto.
pub fn run_verification_commands(
    working_dir: &Path,
    commands: &[String],
    env_vars: &BTreeMap<String, String>,
) -> Vec<VerificationResult> {
    let mut results = Vec::with_capacity(commands.len());
    for raw_cmd in commands {
        let cmd = raw_cmd.trim();
        if cmd.is_empty() {
            continue;
        }
        #[cfg(target_os = "windows")]
        let mut command = {
            let mut c = Command::new("cmd");
            c.args(["/C", cmd]);
            c
        };
        #[cfg(not(target_os = "windows"))]
        let mut command = {
            let mut c = Command::new("sh");
            c.args(["-c", cmd]);
            c
        };

        command.current_dir(working_dir);
        for (k, v) in env_vars {
            command.env(k, v);
        }

        match command.output() {
            Ok(out) => {
                let mut combined = String::from_utf8_lossy(&out.stdout).to_string();
                let stderr = String::from_utf8_lossy(&out.stderr);
                if !stderr.trim().is_empty() {
                    if !combined.is_empty() && !combined.ends_with('\n') {
                        combined.push('\n');
                    }
                    combined.push_str(&stderr);
                }
                results.push(VerificationResult {
                    command: cmd.to_string(),
                    passed: out.status.success(),
                    exit_code: out.status.code(),
                    output: truncate_output(&combined, MAX_VERIFY_OUTPUT_CHARS),
                });
            }
            Err(err) => {
                results.push(VerificationResult {
                    command: cmd.to_string(),
                    passed: false,
                    exit_code: None,
                    output: format!("falha ao iniciar comando de verificação: {err}"),
                });
            }
        }
    }
    results
}

/// Monta o feedback enxuto para auto-correção quando pelo menos um gate falhar.
pub fn format_verification_feedback(results: &[VerificationResult]) -> Option<String> {
    let failed: Vec<&VerificationResult> = results.iter().filter(|r| !r.passed).collect();
    if failed.is_empty() {
        return None;
    }
    let mut lines = vec![
        "Os comandos de verificação do ambiente falharam após sua alteração. Corrija os erros abaixo e tente novamente:".to_string(),
    ];
    for item in failed {
        let code = item
            .exit_code
            .map(|c| format!("exit {c}"))
            .unwrap_or_else(|| "falha".to_string());
        lines.push(format!("\nComando: `{}` ({code})", item.command));
        if !item.output.trim().is_empty() {
            lines.push(item.output.trim().to_string());
        }
    }
    Some(lines.join("\n"))
}

fn truncate_output(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let tail: String = trimmed
        .chars()
        .rev()
        .take(max_chars)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("...[saída truncada]...\n{tail}")
}

/// Monta o bloco de instruções de sistema (harness base + ambiente + papel + skills, sem duplicação).
pub fn system_instructions(request: &RunRequest) -> String {
    let mut parts = Vec::with_capacity(4);
    parts.push(BASE_HARNESS_PROMPT.to_string());

    if let Some(env_ctx) = request.environment_context.as_deref() {
        let trimmed = env_ctx.trim();
        if !trimmed.is_empty() {
            parts.push(trimmed.to_string());
        }
    }

    let role = request.role.trim();
    if !role.is_empty() {
        parts.push(role.to_string());
    }

    if !request.skills.is_empty() && !skills_already_in_role(role) {
        parts.push(format!("Skills: {}", request.skills.join(", ")));
    }

    parts.join("\n\n")
}

/// Monta o prompt completo para adaptadores sem canal separado de system prompt.
pub fn compose_prompt(request: &RunRequest) -> String {
    let system = system_instructions(request);
    let task = request.prompt.trim();
    if task.is_empty() {
        system
    } else {
        format!("{system}\n\n{task}")
    }
}

fn skills_already_in_role(role: &str) -> bool {
    role.contains("## Skill:") || role.contains("Skills disponíveis")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    use crate::domain::{PermissionMode, ReasoningEffort, Tool};

    use super::*;

    fn sample_request() -> RunRequest {
        RunRequest {
            tool: Tool::Codex,
            model: "gpt-5".to_string(),
            effort: ReasoningEffort::Medium,
            role: String::new(),
            skills: Vec::new(),
            permission: PermissionMode::Plan,
            prompt: "Corrija o bug no parser.".to_string(),
            working_dir: PathBuf::from("/tmp/proj"),
            session_id: None,
            mcp_servers: Vec::new(),
            env_vars: std::collections::BTreeMap::new(),
            environment_context: None,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    #[test]
    fn system_instructions_sempre_inclui_harness_base_compacto() {
        let req = sample_request();
        let sys = system_instructions(&req);
        assert_eq!(sys, BASE_HARNESS_PROMPT);
    }

    #[test]
    fn system_instructions_inclui_papel_e_skills_sem_duplicar() {
        let mut req = sample_request();
        req.role = "Você é um revisor.".to_string();
        req.skills = vec!["revisao".to_string(), "testes".to_string()];

        let sys = system_instructions(&req);
        assert!(sys.starts_with(BASE_HARNESS_PROMPT));
        assert!(sys.contains("Você é um revisor."));
        assert!(sys.contains("Skills: revisao, testes"));

        req.role = "Revisor\n\n## Skill: revisao\nInstrução".to_string();
        let sys_dedup = system_instructions(&req);
        assert!(!sys_dedup.contains("Skills: revisao, testes"));
    }

    #[test]
    fn compose_prompt_coloca_instrucoes_antes_da_tarefa() {
        let mut req = sample_request();
        req.role = "Desenvolvedor Rust".to_string();
        let prompt = compose_prompt(&req);
        let pos_base = prompt.find(BASE_HARNESS_PROMPT).expect("base");
        let pos_role = prompt.find("Desenvolvedor Rust").expect("role");
        let pos_task = prompt.find("Corrija o bug no parser.").expect("task");
        assert!(pos_base < pos_role && pos_role < pos_task);
    }

    #[test]
    fn parse_handoff_extrai_secoes_e_suporta_fallback() {
        let structured = "\
---HANDOFF---
Resumo: Corrigido parser de variáveis
Arquivos:
- src/harness.rs
Validações:
- cargo test passou
Pendências: nenhuma
---END_HANDOFF---";
        let h = parse_handoff(structured);
        assert_eq!(h.summary, "Corrigido parser de variáveis");
        assert_eq!(h.files_changed, vec!["src/harness.rs"]);
        assert_eq!(h.validations, vec!["cargo test passou"]);
        assert!(h.pending.is_empty());

        let free = parse_handoff("Tudo certo, alterado o arquivo principal.");
        assert_eq!(free.summary, "Tudo certo, alterado o arquivo principal.");
    }

    #[test]
    fn verification_gate_executa_comando_e_gera_feedback_em_falha() {
        let dir = std::env::temp_dir();
        let env = BTreeMap::new();
        let ok = run_verification_commands(&dir, &["echo ok".to_string()], &env);
        assert_eq!(ok.len(), 1);
        assert!(ok[0].passed);
        assert!(format_verification_feedback(&ok).is_none());

        let fail = run_verification_commands(&dir, &["echo erro-gate >&2; exit 2".to_string()], &env);
        assert_eq!(fail.len(), 1);
        assert!(!fail[0].passed);
        let fb = format_verification_feedback(&fail).expect("feedback");
        assert!(fb.contains("erro-gate"));
        assert!(fb.contains("exit 2"));
    }
}
