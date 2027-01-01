//! Harness genérico de execução para qualquer modelo/adaptador.
//!
//! Mantém o contrato de instruções mínimo, agnóstico de provedor e econômico em tokens,
//! além do contrato de handoff entre etapas e do `VerificationGate` determinístico.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::runner::{AgentEvent, RunRequest};

const MAX_VERIFY_OUTPUT_CHARS: usize = 3_000;
/// Tempo limite padrão para cada comando do `VerificationGate`.
pub const DEFAULT_VERIFY_TIMEOUT: Duration = Duration::from_secs(120);
/// Número padrão de eventos idênticos consecutivos para disparar detecção de *doom loop*.
pub const DEFAULT_MAX_REPEATED_EVENTS: usize = 5;

/// Detector de *doom loop* para o stream de eventos de um agente.
///
/// Observa chamadas de ferramenta (`AgentEvent::ToolUse`) e erros (`AgentEvent::Error`).
/// Quando a mesma assinatura se repete consecutivamente `max_repeats` vezes, retorna o motivo
/// do bloqueio para que o harness interrompa a execução.
#[derive(Debug, Clone)]
pub struct LoopGuard {
    max_repeats: usize,
    last_signature: Option<String>,
    consecutive: usize,
}

impl LoopGuard {
    pub fn new(max_repeats: usize) -> Self {
        Self {
            max_repeats: max_repeats.max(2),
            last_signature: None,
            consecutive: 0,
        }
    }

    /// Observa um evento do agente e retorna `Some(motivo)` se um loop for detectado.
    pub fn observe(&mut self, event: &AgentEvent) -> Option<String> {
        let (signature, label) = match event {
            AgentEvent::ToolUse { name, summary }
            | AgentEvent::ToolActivity {
                name,
                summary,
                status: crate::runner::ToolCallStatus::Running,
                ..
            } => {
                let norm_name = name.trim().to_lowercase();
                let norm_summary = normalize_loop_text(summary);
                let sig = format!("tool:{norm_name}:{norm_summary}");
                let desc = if summary.trim().is_empty() {
                    format!("ferramenta '{name}'")
                } else {
                    format!("ferramenta '{name}' ({})", truncate_output(summary, 120))
                };
                (sig, desc)
            }
            AgentEvent::ToolActivity { .. } => return None,
            AgentEvent::Error(msg) => {
                let norm = normalize_loop_text(msg);
                let sig = format!("error:{norm}");
                let desc = format!("erro '{}'", truncate_output(msg, 120));
                (sig, desc)
            }
            // Streaming de texto, uso de tokens e início de sessão não resetam o contador de
            // chamadas repetitivas, pois modelos costumam emitir breves frases entre tentativas
            // idênticas de ferramenta.
            AgentEvent::SessionStarted(_)
            | AgentEvent::Text(_)
            | AgentEvent::TextDelta(_)
            | AgentEvent::Usage(_)
            | AgentEvent::ContextWindow { .. }
            | AgentEvent::Limit { .. } => return None,
        };

        if self.last_signature.as_deref() == Some(signature.as_str()) {
            self.consecutive += 1;
        } else {
            self.last_signature = Some(signature);
            self.consecutive = 1;
        }

        if self.consecutive >= self.max_repeats {
            Some(format!(
                "loop detectado: {label} repetiu {} vezes seguidas sem progresso",
                self.consecutive
            ))
        } else {
            None
        }
    }
}

fn normalize_loop_text(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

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
            &[
                "arquivos:",
                "arquivos alterados:",
                "files:",
                "files changed:",
            ],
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
        if let Some(rest) =
            strip_prefix_ci(line, &lower, &["pendências:", "pendencias:", "pending:"])
        {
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

/// Formata a saída de uma etapa para o próximo nó usando `StepHandoff` quando houver
/// seções estruturadas (`---HANDOFF---` ou campos de arquivos/validações/pendências),
/// mantendo o texto original como fallback seguro.
pub fn format_handoff_context(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let has_delimiters = trimmed.contains("---HANDOFF---");
    let handoff = parse_handoff(trimmed);
    let has_structured_fields = !handoff.files_changed.is_empty()
        || !handoff.validations.is_empty()
        || !handoff.pending.is_empty();
    if !has_delimiters && !has_structured_fields {
        return trimmed.to_string();
    }

    let mut sections = Vec::new();
    if !handoff.summary.trim().is_empty() {
        sections.push(format!("Resumo: {}", handoff.summary.trim()));
    }
    if !handoff.files_changed.is_empty() {
        sections.push(format!(
            "Arquivos alterados:\n{}",
            handoff
                .files_changed
                .iter()
                .map(|f| format!("- {f}"))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }
    if !handoff.validations.is_empty() {
        sections.push(format!(
            "Validações:\n{}",
            handoff
                .validations
                .iter()
                .map(|v| format!("- {v}"))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }
    if !handoff.pending.is_empty() {
        sections.push(format!(
            "Pendências:\n{}",
            handoff
                .pending
                .iter()
                .map(|p| format!("- {p}"))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }
    sections.join("\n\n")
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
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("nenhum")
        || trimmed.eq_ignore_ascii_case("nenhuma")
        || trimmed.eq_ignore_ascii_case("none")
    {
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

/// Executa comandos de verificação/dry-run do ambiente no diretório do projeto
/// com timeout padrão (`DEFAULT_VERIFY_TIMEOUT`).
pub fn run_verification_commands(
    working_dir: &Path,
    commands: &[String],
    env_vars: &BTreeMap<String, String>,
) -> Vec<VerificationResult> {
    let cancel = AtomicBool::new(false);
    run_verification_commands_with_options(
        working_dir,
        commands,
        env_vars,
        DEFAULT_VERIFY_TIMEOUT,
        &cancel,
    )
}

/// Executa comandos de verificação/dry-run com timeout por comando e suporte a cancelamento.
pub fn run_verification_commands_with_options(
    working_dir: &Path,
    commands: &[String],
    env_vars: &BTreeMap<String, String>,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Vec<VerificationResult> {
    let mut results = Vec::with_capacity(commands.len());
    for raw_cmd in commands {
        let cmd = raw_cmd.trim();
        if cmd.is_empty() {
            continue;
        }
        if cancel.load(Ordering::Relaxed) {
            results.push(VerificationResult {
                command: cmd.to_string(),
                passed: false,
                exit_code: None,
                output: "comando de verificação cancelado pelo usuário".to_string(),
            });
            break;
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

        command
            .current_dir(working_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in env_vars {
            command.env(k, v);
        }

        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(err) => {
                results.push(VerificationResult {
                    command: cmd.to_string(),
                    passed: false,
                    exit_code: None,
                    output: format!("falha ao iniciar comando de verificação: {err}"),
                });
                continue;
            }
        };

        let stdout_handle = child.stdout.take().map(|mut pipe| {
            thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = pipe.read_to_end(&mut buf);
                buf
            })
        });
        let stderr_handle = child.stderr.take().map(|mut pipe| {
            thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = pipe.read_to_end(&mut buf);
                buf
            })
        });

        let started = Instant::now();
        let mut cancelled = false;
        let mut timed_out = false;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => {
                    if cancel.load(Ordering::Relaxed) {
                        cancelled = true;
                        let _ = child.kill();
                        let _ = child.wait();
                        break None;
                    }
                    if started.elapsed() >= timeout {
                        timed_out = true;
                        let _ = child.kill();
                        let _ = child.wait();
                        break None;
                    }
                    thread::sleep(Duration::from_millis(25));
                }
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
            }
        };

        let stdout_bytes = stdout_handle
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        let stderr_bytes = stderr_handle
            .and_then(|h| h.join().ok())
            .unwrap_or_default();

        let mut combined = String::from_utf8_lossy(&stdout_bytes).to_string();
        let stderr = String::from_utf8_lossy(&stderr_bytes);
        if !stderr.trim().is_empty() {
            if !combined.is_empty() && !combined.ends_with('\n') {
                combined.push('\n');
            }
            combined.push_str(&stderr);
        }

        if cancelled {
            results.push(VerificationResult {
                command: cmd.to_string(),
                passed: false,
                exit_code: None,
                output: "comando de verificação cancelado pelo usuário".to_string(),
            });
            break;
        }
        if timed_out {
            let prefix = format!(
                "tempo limite excedido ({}s) ao executar comando de verificação",
                timeout.as_secs()
            );
            let output = if combined.trim().is_empty() {
                prefix
            } else {
                format!(
                    "{prefix}\n{}",
                    truncate_output(&combined, MAX_VERIFY_OUTPUT_CHARS)
                )
            };
            results.push(VerificationResult {
                command: cmd.to_string(),
                passed: false,
                exit_code: None,
                output,
            });
            continue;
        }

        match status {
            Some(st) => results.push(VerificationResult {
                command: cmd.to_string(),
                passed: st.success(),
                exit_code: st.code(),
                output: truncate_output(&combined, MAX_VERIFY_OUTPUT_CHARS),
            }),
            None => results.push(VerificationResult {
                command: cmd.to_string(),
                passed: false,
                exit_code: None,
                output: "falha ao aguardar conclusão do comando de verificação".to_string(),
            }),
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

/// Monta o bloco de instruções de sistema (harness base + escopo de diretório + ambiente + papel + skills, sem duplicação).
pub fn system_instructions(request: &RunRequest) -> String {
    let mut parts = Vec::with_capacity(5);
    parts.push(BASE_HARNESS_PROMPT.to_string());
    parts.push("Se precisar de uma resposta do usuário para continuar, comece a mensagem final com [PERGUNTAS] e apresente as perguntas necessárias.".to_string());

    let project_root = request.working_dir.display();
    if request.allow_local_disk_search {
        parts.push(format!(
            "## Acesso ao disco local\n\
            O diretório principal deste projeto é `{project_root}`.\n\
            A pesquisa no disco local fora do diretório do projeto está habilitada nas configurações deste projeto, \
            mas só deve ser usada quando o usuário solicitar explicitamente."
        ));
    } else {
        parts.push(format!(
            "## Restrição de diretório do projeto\n\
            Você está estritamente restrito ao diretório deste projeto: `{project_root}`.\n\
            - NÃO pesquise, liste, leia, inspecione ou execute comandos que acessem arquivos ou diretórios fora de `{project_root}` no disco local \
            (por exemplo, `..`, `/`, `~`, `$HOME`, outros projetos ou pastas do sistema), exceto arquivos temporários explicitamente anexados nesta conversa.\n\
            - Se o usuário pedir algo que exija pesquisar no disco local fora do projeto, não execute a busca: informe que o projeto está restrito ao seu diretório \
            e oriente o usuário a habilitar a opção \"Permitir pesquisa no disco local\" nas configurações do projeto."
        ));
    }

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
            allow_local_disk_search: false,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    #[test]
    fn system_instructions_sempre_inclui_harness_base_compacto() {
        let req = sample_request();
        let sys = system_instructions(&req);
        assert!(sys.starts_with(BASE_HARNESS_PROMPT));
        assert!(sys.contains("## Restrição de diretório do projeto"));
        assert!(sys.contains("/tmp/proj"));

        let mut req_allowed = sample_request();
        req_allowed.allow_local_disk_search = true;
        let sys_allowed = system_instructions(&req_allowed);
        assert!(sys_allowed.starts_with(BASE_HARNESS_PROMPT));
        assert!(sys_allowed.contains("## Acesso ao disco local"));
        assert!(!sys_allowed.contains("## Restrição de diretório do projeto"));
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

        #[cfg(windows)]
        let fail_cmd = "echo erro-gate 1>&2 & exit /b 2";
        #[cfg(not(windows))]
        let fail_cmd = "echo erro-gate >&2; exit 2";

        let fail = run_verification_commands(&dir, &[fail_cmd.to_string()], &env);
        assert_eq!(fail.len(), 1);
        assert!(!fail[0].passed);
        let fb = format_verification_feedback(&fail).expect("feedback");
        assert!(fb.contains("erro-gate"));
        assert!(fb.contains("exit 2"));
    }

    #[test]
    fn format_handoff_context_compacta_bloco_estruturado_e_preserva_texto_livre() {
        let structured = "Texto introdutório longo que não precisa ir adiante.\n\
---HANDOFF---
Resumo: Implementado cache
Arquivos:
- src/cache.rs
Validações:
- cargo test
Pendências: nenhuma
---END_HANDOFF---";
        let formatted = format_handoff_context(structured);
        assert!(formatted.contains("Resumo: Implementado cache"));
        assert!(formatted.contains("- src/cache.rs"));
        assert!(formatted.contains("- cargo test"));
        assert!(!formatted.contains("Texto introdutório longo"));

        let free = "Apenas uma resposta em texto livre.";
        assert_eq!(format_handoff_context(free), free);
    }

    #[test]
    fn verification_gate_respeita_timeout_e_cancelamento() {
        let dir = std::env::temp_dir();
        let env = BTreeMap::new();
        let cancel = AtomicBool::new(false);

        let timed_out = run_verification_commands_with_options(
            &dir,
            &["sleep 2".to_string()],
            &env,
            Duration::from_millis(100),
            &cancel,
        );
        assert_eq!(timed_out.len(), 1);
        assert!(!timed_out[0].passed);
        assert!(timed_out[0].output.contains("tempo limite excedido"));

        cancel.store(true, Ordering::Relaxed);
        let cancelled = run_verification_commands_with_options(
            &dir,
            &["echo nao-deve-rodar".to_string()],
            &env,
            Duration::from_secs(5),
            &cancel,
        );
        assert_eq!(cancelled.len(), 1);
        assert!(!cancelled[0].passed);
        assert!(cancelled[0].output.contains("cancelado"));
    }

    #[test]
    fn loop_guard_detecta_repeticao_consecutiva_e_ignora_texto_intermediario() {
        let mut guard = LoopGuard::new(3);
        let repeated = AgentEvent::ToolUse {
            name: "bash".to_string(),
            summary: "cargo test".to_string(),
        };

        assert!(guard.observe(&repeated).is_none());
        assert!(guard
            .observe(&AgentEvent::TextDelta("tentando de novo".into()))
            .is_none());
        assert!(guard.observe(&repeated).is_none());
        let reason = guard
            .observe(&repeated)
            .expect("deve detectar loop na 3a vez");
        assert!(reason.contains("loop detectado"));
        assert!(reason.contains("bash"));
    }

    #[test]
    fn loop_guard_reseta_quando_ferramenta_ou_resumo_muda() {
        let mut guard = LoopGuard::new(3);
        let a = AgentEvent::ToolUse {
            name: "read_file".to_string(),
            summary: "src/a.rs".to_string(),
        };
        let b = AgentEvent::ToolUse {
            name: "read_file".to_string(),
            summary: "src/b.rs".to_string(),
        };

        assert!(guard.observe(&a).is_none());
        assert!(guard.observe(&a).is_none());
        assert!(guard.observe(&b).is_none());
        assert!(guard.observe(&a).is_none());
        assert!(guard.observe(&a).is_none());
    }
}
