//! Adaptador da ferramenta codex (ver o contrato em agork_core::runner).
//!
//! Executa `codex exec --json` e traduz cada linha JSONL da saída em `AgentEvent`.
//!
//! Opções confirmadas com `codex --help`, `codex exec --help` e `codex exec resume --help`
//! (codex-cli 0.163.0, sem executar prompts reais):
//! - nova execução: `codex exec --json [--model M] [--sandbox MODO] -- PROMPT`
//! - retomada: `codex exec resume --json [--model M] [-c sandbox_mode="MODO"] SESSION_ID -- PROMPT`.
//!   O `resume` não aceita `--sandbox`, então o modo entra pela chave de configuração
//!   `sandbox_mode` (presente no binário).
//! - modos de sandbox: `read-only` (Plan), `workspace-write` (AcceptEdits e Auto).
//! - Auto, em nova execução: `--approve-for-me` (ativa aprovações por revisão automática e sandbox
//!   de escrita no workspace; não pode ser combinado com `--sandbox`). Na retomada,
//!   `-c approval_policy="never"` com sandbox de escrita;
//!   o valor `never` não foi validado com execução real.
//! - O bypass total (`--dangerously-bypass-approvals-and-sandbox`) não é usado.
//!
//! Formato dos eventos: o binário local confirma os tipos internos (ThreadStarted com
//! `thread_id`, TurnCompleted com `usage`, ItemCompleted com `item` do tipo `agent_message`),
//! mas o envelope JSON exato não aparece como texto literal. As fixtures dos testes foram
//! escritas a partir desse formato esperado e precisam ser validadas com uma execução real.
//!
//! Papel e skills: o Codex não tem o mecanismo de skills do Claude Code. Por enquanto só o
//! papel e os nomes das skills entram no prompt, antes da tarefa. O conteúdo completo das
//! skills (arquivos SKILL.md) deve ser anexado ao prompt numa etapa futura.

use crate::tool_sanitize::{
    format_sanitized_input, redact_common_secrets, sanitize_tool_output, summarize_tool_args,
    truncate_summary,
};
use agork_core::{
    AgentEvent, AgentRunner, PermissionMode, RunError, RunOutcome, RunRequest, Tool,
    ToolCallStatus, Usage,
};
use agork_core::{FileEdit, FileEditKind};
use serde_json::Value;
use std::path::Path;

use crate::process::{check_status, command_for_agent, run_streaming_with_env};

/// Adaptador do Codex CLI.
pub struct CodexRunner;

impl AgentRunner for CodexRunner {
    fn tool(&self) -> Tool {
        Tool::Codex
    }

    fn run(
        &self,
        request: &RunRequest,
        on_event: &mut dyn FnMut(AgentEvent),
    ) -> Result<RunOutcome, RunError> {
        let (programa, args) = command_for_agent("codex", &build_args(request), Tool::Codex)?;
        let mut acumulador = Accumulator::default();

        let tokens: Vec<(String, &str)> = request
            .mcp_servers
            .iter()
            .enumerate()
            .filter_map(|(i, server)| Some((variavel_do_token(i), bearer(server)?)))
            .collect();
        let env_pairs: Vec<(&str, &str)> = request
            .env_vars
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .chain(tokens.iter().map(|(k, v)| (k.as_str(), *v)))
            .collect();
        let processo = run_streaming_with_env(
            &programa,
            &args,
            &request.working_dir,
            &request.cancel,
            &env_pairs,
            |linha| {
                for evento in parse_line(linha) {
                    acumulador.registrar(&evento);
                    on_event(evento);
                }
            },
        )?;

        // Com saída de erro, a mensagem vinda do stream é mais útil que um stderr vazio.
        let processo = match check_status(processo) {
            Ok(processo) => processo,
            Err(RunError::Failed { code, stderr }) if stderr.trim().is_empty() => {
                return Err(RunError::Failed {
                    code,
                    stderr: acumulador.ultimo_erro().unwrap_or_default(),
                });
            }
            Err(erro) => return Err(erro),
        };

        let mut resultado = acumulador.concluir(processo.status.code(), processo.stderr)?;
        resultado.session_id = resultado.session_id.or_else(|| request.session_id.clone());
        Ok(resultado)
    }
}

/// Monta os argumentos de `codex` para a tarefa. Função pura, sem efeitos colaterais.
pub fn build_args(request: &RunRequest) -> Vec<String> {
    let retomada = request
        .session_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty());

    let mut args: Vec<String> = vec!["exec".to_owned()];
    if retomada.is_some() {
        args.push("resume".to_owned());
    }
    args.push("--json".to_owned());
    // Projetos abertos pelo Agork podem não ser repositórios Git; a execução não interativa
    // ainda deve poder usar o sandbox configurado sem pedir confirmação interativa.
    args.push("--skip-git-repo-check".to_owned());
    // A confiança é limitada ao projeto desta execução e não altera a configuração global.
    args.push("-c".to_owned());
    args.push(format!(
        "projects.{:?}.trust_level=\"trusted\"",
        request.working_dir.to_string_lossy()
    ));

    for diretorio in crate::process::context_dirs(request) {
        args.push("--add-dir".to_owned());
        args.push(diretorio);
    }
    for marcador in [
        "Pasta temporária dos anexos:",
        "Pasta temporária para resultados de imagem:",
    ] {
        if let Some(pasta) = pasta_temporaria(&request.prompt, marcador) {
            args.push("--add-dir".to_owned());
            args.push(pasta);
        }
    }
    let imagens = imagens_no_prompt(&request.prompt);
    if !imagens.is_empty() {
        // Codex precisa receber as imagens como conteúdo multimodal, não apenas como caminhos
        // em texto. A ferramenta nativa de imagem permite criar edições sem sobrescrever originais.
        args.push("--enable".to_owned());
        args.push("image_generation".to_owned());
        for imagem in imagens {
            args.push("--image".to_owned());
            args.push(imagem);
        }
    }

    // Aceita o apelido curto que costuma ser usado para GPT-6 Luna, mas passa ao Codex
    // CLI o ID canônico esperado pelo catálogo da OpenAI.
    let modelo = match request.model.trim() {
        "gpt-luna" => "gpt-6-luna",
        modelo => modelo,
    };
    if !modelo.is_empty() {
        args.push("--model".to_owned());
        args.push(modelo.to_owned());
    }
    for (indice, server) in request.mcp_servers.iter().enumerate() {
        let id = serde_json::to_string(&server.name).unwrap_or_else(|_| "\"mcp\"".into());
        let prefix = format!("mcp_servers.{id}");
        if server.transport == "http" {
            if let Some(url) = server.url.as_deref() {
                args.push("-c".into());
                args.push(format!(
                    "{prefix}.url={}",
                    serde_json::to_string(url).unwrap_or_default()
                ));
            }
            // O token vai por variável de ambiente: a linha de comando é visível a outros
            // processos.
            let mut headers = server.headers.clone();
            if bearer(server).is_some() {
                headers.remove("Authorization");
                args.push("-c".into());
                args.push(format!(
                    "{prefix}.bearer_token_env_var=\"{}\"",
                    variavel_do_token(indice)
                ));
            }
            if !headers.is_empty() {
                args.push("-c".into());
                args.push(format!(
                    "{prefix}.http_headers={}",
                    toml_inline_map(&headers)
                ));
            }
        } else {
            if let Some(command) = server.command.as_deref() {
                args.push("-c".into());
                args.push(format!(
                    "{prefix}.command={}",
                    serde_json::to_string(command).unwrap_or_default()
                ));
            }
            if !server.args.is_empty() {
                args.push("-c".into());
                args.push(format!(
                    "{prefix}.args={}",
                    serde_json::to_string(&server.args).unwrap_or_default()
                ));
            }
            if !server.env.is_empty() {
                args.push("-c".into());
                args.push(format!("{prefix}.env={}", toml_inline_map(&server.env)));
            }
        }
    }
    args.push("-c".to_owned());
    args.push(format!(
        "model_reasoning_effort=\"{}\"",
        request.effort.as_str()
    ));

    match (request.permission, retomada.is_some()) {
        // "auto" ativa revisão automática e o sandbox workspace-write; o CLI não permite
        // combinar `--approve-for-me` com `--sandbox`.
        (PermissionMode::Auto, false) => {
            args.push("--approve-for-me".to_owned());
        }
        // `resume` não tem `--approve-for-me`. Usa a chave de configuração `approval_policy`
        // (presente no binário). O valor "never" NÃO foi validado com execução real.
        (PermissionMode::Auto, true) => {
            args.push("-c".to_owned());
            args.push("sandbox_mode=\"workspace-write\"".to_owned());
            args.push("-c".to_owned());
            args.push("approval_policy=\"never\"".to_owned());
        }
        (modo, false) => {
            args.push("--sandbox".to_owned());
            args.push(sandbox_de(modo).to_owned());
        }
        (modo, true) => {
            args.push("-c".to_owned());
            args.push(format!("sandbox_mode=\"{}\"", sandbox_de(modo)));
        }
    }

    if let Some(id) = retomada {
        args.push(id.to_owned());
    }
    // `--` impede que um prompt que comece com `-` seja lido como opção.
    args.push("--".to_owned());
    args.push(build_prompt(request));
    args
}

fn variavel_do_token(indice: usize) -> String {
    format!("AGORK_MCP_TOKEN_{indice}")
}

fn bearer(server: &agork_core::McpServerConfig) -> Option<&str> {
    server
        .headers
        .get("Authorization")
        .filter(|_| server.transport == "http")?
        .strip_prefix("Bearer ")
}

fn toml_inline_map(values: &std::collections::BTreeMap<String, String>) -> String {
    let entries = values
        .iter()
        .map(|(key, value)| {
            format!(
                "{} = {}",
                serde_json::to_string(key).unwrap_or_else(|_| "\"\"".into()),
                serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into()),
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("{{ {entries} }}")
}

fn pasta_temporaria(prompt: &str, marcador: &str) -> Option<String> {
    prompt.lines().find_map(|linha| {
        let caminho = linha.trim().strip_prefix(marcador)?.trim();
        let path = Path::new(caminho);
        (path.is_absolute() && path.is_dir()).then(|| caminho.to_owned())
    })
}

/// Extrai imagens das listas de anexos/imagens no prompt montado pelo desktop.
fn imagens_no_prompt(prompt: &str) -> Vec<String> {
    let mut imagens = Vec::new();
    let mut lendo_anexos = false;
    for linha in prompt.lines() {
        if linha.contains("Arquivos anexados e imagens anteriores desta conversa") {
            lendo_anexos = true;
            continue;
        }
        if !lendo_anexos {
            continue;
        }
        let Some(candidato) = linha.trim().strip_prefix("- ") else {
            continue;
        };
        let caminho = candidato.trim();
        let arquivo = Path::new(caminho);
        let imagem = arquivo
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif"
                )
            });
        if imagem && arquivo.is_absolute() && !imagens.iter().any(|existente| existente == caminho)
        {
            imagens.push(caminho.to_owned());
        }
    }
    imagens
}

/// Monta o prompt enviado ao Codex usando o harness genérico do agork-core.
pub fn build_prompt(request: &RunRequest) -> String {
    agork_core::harness::compose_prompt(request)
}

/// Modo de sandbox do Codex para cada permissão. Nenhum modo usa acesso total ao sistema.
fn sandbox_de(modo: PermissionMode) -> &'static str {
    match modo {
        PermissionMode::Plan => "read-only",
        PermissionMode::AcceptEdits | PermissionMode::Auto => "workspace-write",
    }
}

/// Traduz uma linha do `--json` em eventos normalizados. Linhas inválidas ou desconhecidas
/// viram lista vazia; esta função nunca entra em pânico.
pub fn parse_line(line: &str) -> Vec<AgentEvent> {
    let Ok(valor) = serde_json::from_str::<Value>(line.trim()) else {
        return Vec::new();
    };
    let Some(tipo) = campo_str(&valor, "type") else {
        return Vec::new();
    };

    match tipo {
        "thread.started" => campo_str(&valor, "thread_id")
            .filter(|id| !id.is_empty())
            .map_or_else(Vec::new, |id| {
                vec![AgentEvent::SessionStarted(id.to_owned())]
            }),
        "item.started" | "item.completed" => {
            let Some(item) = valor.get("item") else {
                return Vec::new();
            };
            let completed = tipo == "item.completed";
            if campo_str(item, "type") == Some("agent_message") {
                return if completed {
                    campo_str(item, "text")
                        .filter(|text| !text.is_empty())
                        .map_or_else(Vec::new, |text| vec![AgentEvent::Text(text.to_owned())])
                } else {
                    Vec::new()
                };
            }
            codex_tool_events(item, completed)
        }
        "turn.completed" => valor
            .get("usage")
            .map(usage_de)
            .map_or_else(Vec::new, |uso| vec![AgentEvent::Usage(uso)]),
        "turn.failed" | "error" => {
            eventos_de_erro(mensagem_de(&valor).unwrap_or("erro reportado pelo codex sem mensagem"))
        }
        _ => Vec::new(),
    }
}

fn codex_tool_events(item: &Value, completed: bool) -> Vec<AgentEvent> {
    let Some(id) = campo_str(item, "id").filter(|id| !id.is_empty()) else {
        return Vec::new();
    };
    let kind = campo_str(item, "type").unwrap_or_default();
    if !matches!(
        kind,
        "command_execution" | "file_change" | "mcp_tool_call" | "web_search" | "todo_list"
    ) {
        return Vec::new();
    }
    let failed = item
        .get("exit_code")
        .and_then(Value::as_i64)
        .is_some_and(|code| code != 0)
        || matches!(campo_str(item, "status"), Some("failed" | "error"))
        || item.get("error").is_some_and(|e| !e.is_null());
    let status = if !completed {
        ToolCallStatus::Running
    } else if failed {
        ToolCallStatus::Failed
    } else {
        ToolCallStatus::Completed
    };
    if kind == "file_change" {
        let Some(changes) = item.get("changes").and_then(Value::as_array) else {
            return Vec::new();
        };
        return changes
            .iter()
            .enumerate()
            .filter_map(|(index, change)| {
                let path = campo_str(change, "path")?;
                Some(AgentEvent::ToolActivity {
                    call_id: format!("{id}:{index}"),
                    name: kind.into(),
                    summary: truncate_summary(&redact_common_secrets(path)),
                    status,
                    input: format_sanitized_input(Some(change)),
                    output: None,
                    edits: vec![FileEdit {
                        path: path.replace('\\', "/"),
                        kind: match campo_str(change, "kind") {
                            Some("add") => FileEditKind::Created,
                            Some("delete") => FileEditKind::Deleted,
                            _ => FileEditKind::Modified,
                        },
                        additions: None,
                        deletions: None,
                        patch: None,
                    }],
                })
            })
            .collect();
    }
    let command = campo_str(item, "command");
    let name = if kind == "mcp_tool_call" {
        match (campo_str(item, "server"), campo_str(item, "tool")) {
            (Some(server), Some(tool)) => format!("mcp:{server}/{tool}"),
            (_, Some(tool)) => format!("mcp:{tool}"),
            _ => kind.to_owned(),
        }
    } else {
        kind.to_owned()
    };
    let input_value = item
        .get("arguments")
        .or_else(|| item.get("query"))
        .or_else(|| item.get("items"));
    let summary = command
        .or_else(|| campo_str(item, "query"))
        .map(|s| truncate_summary(&redact_common_secrets(s)))
        .unwrap_or_else(|| summarize_tool_args(input_value, None));
    let input = if let Some(command) = command {
        Some(sanitize_tool_output(command))
    } else {
        format_sanitized_input(input_value)
    };
    let output = ["aggregated_output", "result", "error"]
        .iter()
        .find_map(|key| item.get(key).filter(|v| !v.is_null()))
        .map(|v| {
            sanitize_tool_output(
                &v.as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| v.to_string()),
            )
        });
    vec![AgentEvent::ToolActivity {
        call_id: id.to_owned(),
        name,
        summary,
        status,
        input,
        output,
        edits: Vec::new(),
    }]
}

fn campo_str<'a>(valor: &'a Value, campo: &str) -> Option<&'a str> {
    valor.get(campo).and_then(Value::as_str)
}

/// Procura a mensagem de erro em `error.message`, `error` ou `message`.
fn mensagem_de(valor: &Value) -> Option<&str> {
    valor
        .pointer("/error/message")
        .and_then(Value::as_str)
        .or_else(|| campo_str(valor, "error"))
        .or_else(|| campo_str(valor, "message"))
        .filter(|mensagem| !mensagem.trim().is_empty())
}

fn usage_de(valor: &Value) -> Usage {
    Usage {
        input_tokens: valor
            .get("input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        output_tokens: valor
            .get("output_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
    }
}

/// Erro sempre gera `Error`. Se a mensagem indicar limite de uso, gera também `Limit`.
fn eventos_de_erro(mensagem: &str) -> Vec<AgentEvent> {
    let mut eventos = vec![AgentEvent::Error(mensagem.to_owned())];
    if indica_limite(mensagem) {
        eventos.push(AgentEvent::Limit {
            message: mensagem.to_owned(),
        });
    }
    eventos
}

fn indica_limite(mensagem: &str) -> bool {
    let minuscula = mensagem.to_lowercase();
    [
        "usage limit",
        "usage_limit",
        "rate limit",
        "rate_limit",
        "limit reached",
        "quota",
        "limite de uso",
        "limite de taxa",
    ]
    .iter()
    .any(|termo| minuscula.contains(termo))
}

/// Acumula os eventos de uma execução para montar o `RunOutcome` no fim.
#[derive(Debug, Default)]
pub struct Accumulator {
    session_id: Option<String>,
    texto_final: Option<String>,
    usage: Usage,
    erros: Vec<String>,
}

impl Accumulator {
    /// Atualiza o estado com um evento já emitido.
    pub fn registrar(&mut self, evento: &AgentEvent) {
        match evento {
            AgentEvent::SessionStarted(id) => self.session_id = Some(id.clone()),
            // A última mensagem do agente é a resposta final.
            AgentEvent::Text(texto) => self.texto_final = Some(texto.clone()),
            // Cada turno informa o próprio uso; somamos para o total da execução.
            AgentEvent::Usage(uso) => {
                self.usage.input_tokens = self.usage.input_tokens.saturating_add(uso.input_tokens);
                self.usage.output_tokens =
                    self.usage.output_tokens.saturating_add(uso.output_tokens);
            }
            AgentEvent::Error(mensagem) => self.erros.push(mensagem.clone()),
            AgentEvent::TextDelta(_)
            | AgentEvent::ToolUse { .. }
            | AgentEvent::ToolActivity { .. }
            | AgentEvent::ContextWindow { .. }
            | AgentEvent::Limit { .. } => {}
        }
    }

    /// Última mensagem de erro recebida pelo stream, se houver.
    pub fn ultimo_erro(&self) -> Option<String> {
        self.erros.last().cloned()
    }

    /// Fecha a execução. Sem resposta final vira `RunError::Failed`, usando o último erro do
    /// stream ou o stderr como motivo.
    pub fn concluir(self, code: Option<i32>, stderr: String) -> Result<RunOutcome, RunError> {
        let ultimo_erro = self.ultimo_erro();
        let Some(final_text) = self.texto_final.filter(|texto| !texto.is_empty()) else {
            let motivo = ultimo_erro
                .filter(|erro| !erro.trim().is_empty())
                .unwrap_or(stderr);
            let motivo = if motivo.trim().is_empty() {
                "a ferramenta terminou sem enviar resposta final".to_owned()
            } else {
                motivo
            };
            return Err(RunError::Failed {
                code,
                stderr: motivo,
            });
        };
        Ok(RunOutcome {
            session_id: self.session_id,
            final_text,
            usage: self.usage,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    use super::*;

    // Fixtures escritas a partir do formato esperado de `codex exec --json`. Não foram
    // capturadas de uma execução real: validar com uma execução de verdade antes de confiar.
    const FIXTURE_THREAD: &str =
        r#"{"type":"thread.started","thread_id":"0199a213-81c0-7b13-b3a7-1d2f3a4b5c6d"}"#;
    const FIXTURE_TEXTO: &str = r#"{"type":"item.completed","item":{"id":"item_1","type":"agent_message","text":"Pronto, arquivo criado."}}"#;
    const FIXTURE_RACIOCINIO: &str =
        r#"{"type":"item.completed","item":{"id":"item_0","type":"reasoning","text":"pensando"}}"#;
    const FIXTURE_USO: &str = r#"{"type":"turn.completed","usage":{"input_tokens":1200,"cached_input_tokens":300,"output_tokens":85,"reasoning_output_tokens":12}}"#;
    const FIXTURE_ERRO_LIMITE: &str = r#"{"type":"turn.failed","error":{"message":"You have hit your usage limit. Try again later."}}"#;
    const FIXTURE_ERRO: &str = r#"{"type":"error","message":"stream disconnected"}"#;

    fn pedido(permissao: PermissionMode, sessao: Option<&str>) -> RunRequest {
        RunRequest {
            tool: Tool::Codex,
            model: "gpt-5.5".to_owned(),
            effort: agork_core::ReasoningEffort::Medium,
            role: "Você é o revisor.".to_owned(),
            skills: vec!["revisar-codigo".to_owned(), "testes".to_owned()],
            permission: permissao,
            prompt: "Revise o módulo de login.".to_owned(),
            working_dir: PathBuf::from("."),
            session_id: sessao.map(str::to_owned),
            mcp_servers: Vec::new(),
            env_vars: std::collections::BTreeMap::new(),
            environment_context: None,
            allow_local_disk_search: false,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    fn contem(args: &[String], alvo: &str) -> bool {
        args.iter().any(|arg| arg == alvo)
    }

    #[test]
    fn sessao_iniciada_vira_session_started() {
        assert_eq!(
            parse_line(FIXTURE_THREAD),
            vec![AgentEvent::SessionStarted(
                "0199a213-81c0-7b13-b3a7-1d2f3a4b5c6d".to_owned()
            )]
        );
    }

    #[test]
    fn mensagem_do_agente_vira_texto() {
        assert_eq!(
            parse_line(FIXTURE_TEXTO),
            vec![AgentEvent::Text("Pronto, arquivo criado.".to_owned())]
        );
    }

    #[test]
    fn item_que_nao_e_mensagem_e_ignorado() {
        assert!(parse_line(FIXTURE_RACIOCINIO).is_empty());
    }

    #[test]
    fn ciclo_de_ferramentas_preserva_ids_e_falhas() {
        let inicio = parse_line(
            r#"{"type":"item.started","item":{"id":"c1","type":"command_execution","command":"cargo test"}}"#,
        );
        let fim = parse_line(
            r#"{"type":"item.completed","item":{"id":"c1","type":"command_execution","command":"cargo test","exit_code":1,"aggregated_output":"falhou"}}"#,
        );
        assert!(
            matches!(&inicio[..], [AgentEvent::ToolActivity { call_id, status: ToolCallStatus::Running, .. }] if call_id == "c1")
        );
        assert!(
            matches!(&fim[..], [AgentEvent::ToolActivity { call_id, status: ToolCallStatus::Failed, output: Some(output), .. }] if call_id == "c1" && output == "falhou")
        );
        let mcp = parse_line(
            r#"{"type":"item.completed","item":{"id":"m1","type":"mcp_tool_call","server":"github","tool":"search","result":null,"error":{"message":"falha"}}}"#,
        );
        assert!(
            matches!(&mcp[..], [AgentEvent::ToolActivity { name, status: ToolCallStatus::Failed, output: Some(output), .. }] if name == "mcp:github/search" && output.contains("falha"))
        );
    }

    #[test]
    fn alteracoes_de_arquivo_tem_ids_distintos() {
        let eventos = parse_line(
            r#"{"type":"item.completed","item":{"id":"f1","type":"file_change","changes":[{"path":"a.rs","kind":"update"},{"path":"b.rs","kind":"add"}]}}"#,
        );
        assert_eq!(eventos.len(), 2);
        assert!(
            matches!(&eventos[0], AgentEvent::ToolActivity { call_id, .. } if call_id == "f1:0")
        );
        assert!(
            matches!(&eventos[1], AgentEvent::ToolActivity { call_id, .. } if call_id == "f1:1")
        );
    }

    #[test]
    fn turno_concluido_vira_uso_de_tokens() {
        assert_eq!(
            parse_line(FIXTURE_USO),
            vec![AgentEvent::Usage(Usage {
                input_tokens: 1200,
                output_tokens: 85,
            })]
        );
    }

    #[test]
    fn erro_de_limite_gera_erro_e_limit() {
        let eventos = parse_line(FIXTURE_ERRO_LIMITE);
        assert_eq!(eventos.len(), 2);
        assert!(matches!(eventos[0], AgentEvent::Error(_)));
        assert!(matches!(eventos[1], AgentEvent::Limit { .. }));
    }

    #[test]
    fn erro_comum_gera_so_error() {
        assert_eq!(
            parse_line(FIXTURE_ERRO),
            vec![AgentEvent::Error("stream disconnected".to_owned())]
        );
    }

    #[test]
    fn erro_sem_mensagem_ainda_e_erro() {
        assert_eq!(
            parse_line(r#"{"type":"error"}"#),
            vec![AgentEvent::Error(
                "erro reportado pelo codex sem mensagem".to_owned()
            )]
        );
    }

    #[test]
    fn linhas_invalidas_sao_ignoradas() {
        for linha in [
            "",
            "   ",
            "não é json",
            "{",
            "[1,2,3]",
            "42",
            r#"{"tipo":"outro"}"#,
            r#"{"type":"thread.started"}"#,
            r#"{"type":"item.completed"}"#,
            r#"{"type":"turn.completed"}"#,
        ] {
            assert!(
                parse_line(linha).is_empty(),
                "linha deveria ser ignorada: {linha}"
            );
        }
    }

    #[test]
    fn argumentos_de_nova_execucao_em_plan() {
        let args = build_args(&pedido(PermissionMode::Plan, None));
        assert_eq!(args[0], "exec");
        assert!(contem(&args, "--json"));
        assert!(contem(&args, "--skip-git-repo-check"));
        assert!(!contem(&args, "resume"));
        assert!(contem(&args, "--model"));
        assert!(contem(&args, "gpt-5.5"));
        assert!(contem(&args, "--sandbox"));
        assert!(contem(&args, "read-only"));
        assert!(!contem(&args, "--dangerously-bypass-approvals-and-sandbox"));
        assert_eq!(args.iter().rev().nth(1).map(String::as_str), Some("--"));
        assert!(args
            .last()
            .is_some_and(|prompt| prompt.contains("Revise o módulo de login.")));
    }

    #[test]
    fn retomada_em_accept_edits_usa_config_de_sandbox() {
        let args = build_args(&pedido(PermissionMode::AcceptEdits, Some("sessao-123")));
        assert_eq!(args[0], "exec");
        assert_eq!(args[1], "resume");
        assert!(contem(&args, "--skip-git-repo-check"));
        assert!(contem(&args, "sessao-123"));
        assert!(contem(&args, "-c"));
        assert!(contem(&args, "sandbox_mode=\"workspace-write\""));
        assert!(!contem(&args, "--sandbox"));
        let posicao_id = args.iter().position(|arg| arg == "sessao-123");
        let posicao_sep = args.iter().position(|arg| arg == "--");
        assert!(
            posicao_id < posicao_sep,
            "o id da sessão deve vir antes do `--`"
        );
    }

    #[test]
    fn auto_usa_revisao_automatica_com_sandbox_de_escrita() {
        let args = build_args(&pedido(PermissionMode::Auto, None));
        assert!(contem(&args, "--approve-for-me"));
        assert!(!contem(&args, "--sandbox"));
        assert!(!contem(&args, "workspace-write"));
        assert!(!contem(&args, "--dangerously-bypass-approvals-and-sandbox"));
        assert!(contem(&args, "-c"));
        assert!(contem(&args, "projects.\".\".trust_level=\"trusted\""));
    }

    #[test]
    fn modelo_vazio_nao_gera_opcao_model() {
        let mut request = pedido(PermissionMode::Plan, None);
        request.model = "  ".to_owned();
        assert!(!contem(&build_args(&request), "--model"));
    }

    #[test]
    fn prompt_traz_papel_e_skills_antes_da_tarefa() {
        let prompt = build_prompt(&pedido(PermissionMode::Plan, None));
        let posicao_papel = prompt.find("Você é o revisor.");
        let posicao_skills = prompt.find("revisar-codigo, testes");
        let posicao_tarefa = prompt.find("Revise o módulo de login.");
        assert!(posicao_papel < posicao_skills);
        assert!(posicao_skills < posicao_tarefa);
    }

    #[test]
    fn acumulador_monta_resultado_com_ultima_mensagem_e_uso_somado() {
        let mut acumulador = Accumulator::default();
        let eventos = [
            FIXTURE_THREAD,
            FIXTURE_TEXTO,
            FIXTURE_USO,
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"Resposta final."}}"#,
            FIXTURE_USO,
        ];
        for linha in eventos {
            for evento in parse_line(linha) {
                acumulador.registrar(&evento);
            }
        }
        let resultado = acumulador.concluir(Some(0), String::new());
        assert_eq!(
            resultado.ok(),
            Some(RunOutcome {
                session_id: Some("0199a213-81c0-7b13-b3a7-1d2f3a4b5c6d".to_owned()),
                final_text: "Resposta final.".to_owned(),
                usage: Usage {
                    input_tokens: 2400,
                    output_tokens: 170,
                },
            })
        );
    }

    #[test]
    fn sem_resposta_final_vira_failed_com_ultimo_erro() {
        let mut acumulador = Accumulator::default();
        for evento in parse_line(FIXTURE_ERRO) {
            acumulador.registrar(&evento);
        }
        let resultado = acumulador.concluir(Some(1), "stderr".to_owned());
        assert!(matches!(
            resultado,
            Err(RunError::Failed { code: Some(1), ref stderr }) if stderr == "stream disconnected"
        ));
    }

    #[test]
    fn sem_resposta_e_sem_erro_usa_stderr() {
        let acumulador = Accumulator::default();
        let resultado = acumulador.concluir(Some(2), "falha de login".to_owned());
        assert!(matches!(
            resultado,
            Err(RunError::Failed { code: Some(2), ref stderr }) if stderr == "falha de login"
        ));
    }

    #[test]
    fn tool_retorna_codex() {
        assert_eq!(CodexRunner.tool(), Tool::Codex);
    }

    #[test]
    fn pastas_do_contexto_sao_liberadas() {
        let mut request = pedido(PermissionMode::Auto, None);
        let pasta = std::env::temp_dir().join("api").display().to_string();
        request.env_vars.insert(
            crate::process::ENV_CONTEXT_DIRS.to_owned(),
            serde_json::json!([pasta, "relativa"]).to_string(),
        );
        let args = build_args(&request);
        assert!(args
            .windows(2)
            .any(|par| par == ["--add-dir", pasta.as_str()]));
        assert!(!args.iter().any(|arg| arg == "relativa"));
    }
}
