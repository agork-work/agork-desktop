//! Adaptador da ferramenta claude (ver o contrato em agork_core::runner).
//!
//! Executa `claude -p` com `--output-format stream-json`, traduz cada linha da saída em
//! `AgentEvent` e monta o `RunOutcome` a partir do evento final `result`.

use std::collections::HashMap;
use std::path::PathBuf;

use agork_core::diff_patch::{build_file_edit, build_snippet_edit};
use agork_core::{
    AgentEvent, AgentRunner, FileEdit, PermissionMode, RunError, RunOutcome, RunRequest, Tool,
    ToolCallStatus, Usage,
};
use serde_json::Value;

use crate::process::{check_status, command_for_agent, run_streaming_with_env};
use crate::tool_sanitize::{
    format_sanitized_input, relativize_path, sanitize_tool_output, summarize_tool_args,
};

/// Tamanho máximo, em caracteres, do resumo de uma chamada de ferramenta.
const LIMITE_RESUMO: usize = 120;

/// Campos do input de uma ferramenta que melhor descrevem a ação, em ordem de preferência.
const CAMPOS_RESUMO: [&str; 7] = [
    "command",
    "file_path",
    "path",
    "pattern",
    "query",
    "url",
    "description",
];

/// Trechos, em minúsculas, que indicam limite de uso ou expiração de token. É uma heurística
/// baseada em texto: a ferramenta não envia um código de erro estruturado nesses casos.
const SINAIS_LIMITE: [&str; 10] = [
    "usage limit",
    "rate limit",
    "limit reached",
    "limit will reset",
    "limite de uso",
    "limite atingido",
    "atingiu o limite",
    "token expired",
    "token expirado",
    "sessão expirou",
];

/// Adaptador do Claude Code. Usa o CLI `claude` instalado na máquina.
pub struct ClaudeCodeRunner;

impl AgentRunner for ClaudeCodeRunner {
    fn tool(&self) -> Tool {
        Tool::ClaudeCode
    }

    fn run(
        &self,
        request: &RunRequest,
        on_event: &mut dyn FnMut(AgentEvent),
    ) -> Result<RunOutcome, RunError> {
        let mut args = build_args(request);
        let _mcp_config = McpConfigFile::mover_para_arquivo(request, &mut args)?;
        let (programa, args) = command_for_agent("claude", &args, Tool::ClaudeCode)?;
        let mut acumulador = Acumulador::with_working_dir(request.working_dir.clone());
        let env_pairs: Vec<(&str, &str)> = request
            .env_vars
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let processo = run_streaming_with_env(
            &programa,
            &args,
            &request.working_dir,
            &request.cancel,
            &env_pairs,
            |linha| {
                for evento in acumulador.receber(linha) {
                    // O texto sai em `TextDelta` conforme é gerado. O evento `assistant` repete
                    // o texto completo e o acumulador o descarta quando os deltas já foram
                    // entregues. O `result` é consumido como metadado final.
                    on_event(evento);
                }
            },
        )?;

        // Um evento `result` com `is_error` é falha da execução, mesmo que o processo tenha
        // terminado com código 0.
        if let Some(texto) = acumulador.erro_final() {
            return Err(RunError::Failed {
                code: Some(processo.status.code().filter(|c| *c != 0).unwrap_or(1)),
                stderr: texto.to_string(),
            });
        }
        check_status(processo)?;

        let outcome = acumulador.into_outcome().ok_or_else(|| {
            RunError::Protocol("a ferramenta terminou sem o evento final `result`".into())
        })?;
        Ok(outcome)
    }
}

/// Arquivo temporário com a configuração MCP, apagado ao fim da execução.
struct McpConfigFile(std::path::PathBuf);

impl McpConfigFile {
    /// Cabeçalhos HTTP costumam levar tokens, e a linha de comando é visível a outros
    /// processos: com cabeçalhos, o `--mcp-config` passa a apontar para um arquivo 0600.
    fn mover_para_arquivo(
        request: &RunRequest,
        args: &mut [String],
    ) -> Result<Option<Self>, RunError> {
        if request.mcp_servers.iter().all(|s| s.headers.is_empty()) {
            return Ok(None);
        }
        let Some(valor) = args
            .iter()
            .position(|arg| arg == "--mcp-config")
            .and_then(|posicao| args.get_mut(posicao + 1))
        else {
            return Ok(None);
        };
        let caminho = std::env::temp_dir().join(format!("agork-mcp-{}.json", uuid::Uuid::new_v4()));
        let mut opcoes = std::fs::OpenOptions::new();
        opcoes.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opcoes, 0o600);
        opcoes
            .open(&caminho)
            .and_then(|mut arquivo| std::io::Write::write_all(&mut arquivo, valor.as_bytes()))
            .map_err(RunError::Spawn)?;
        *valor = caminho.display().to_string();
        Ok(Some(Self(caminho)))
    }
}

impl Drop for McpConfigFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Monta os argumentos de `claude` para uma execução não interativa.
pub fn build_args(request: &RunRequest) -> Vec<String> {
    let mut args = vec![
        String::from("-p"),
        request.prompt.clone(),
        String::from("--output-format"),
        String::from("stream-json"),
        // Exigido pelo claude quando a saída é stream-json (confirmado no --help como
        // sobrescrita do modo verbose; o requisito em si vem da documentação do formato).
        String::from("--verbose"),
        // Envia o texto em pedaços enquanto o modelo escreve (`stream_event`), em vez de só
        // quando o bloco inteiro está pronto.
        String::from("--include-partial-messages"),
    ];
    // Declara explicitamente o workspace como diretório acessível pela ferramenta de arquivos.
    args.push(String::from("--add-dir"));
    args.push(request.working_dir.display().to_string());
    for diretorio in crate::process::context_dirs(request) {
        args.push(String::from("--add-dir"));
        args.push(diretorio);
    }
    for marcador in [
        "Pasta temporária dos anexos:",
        "Pasta temporária para resultados de imagem:",
    ] {
        if let Some(diretorio) = request.prompt.lines().find_map(|linha| {
            let caminho = linha.trim().strip_prefix(marcador)?.trim();
            let path = std::path::Path::new(caminho);
            (path.is_absolute() && path.is_dir()).then(|| caminho.to_owned())
        }) {
            args.push(String::from("--add-dir"));
            args.push(diretorio);
        }
    }
    if !request.model.trim().is_empty() {
        args.push(String::from("--model"));
        args.push(request.model.clone());
    }
    args.push(String::from("--effort"));
    args.push(request.effort.as_str().to_owned());
    if let Some(sessao) = &request.session_id {
        args.push(String::from("--resume"));
        args.push(sessao.clone());
    }
    let sistema = texto_de_sistema(request);
    if !sistema.is_empty() {
        args.push(String::from("--append-system-prompt"));
        args.push(sistema);
    }
    args.push(String::from("--permission-mode"));
    args.push(modo_de_permissao(request.permission).to_string());
    if !request.mcp_servers.is_empty() {
        let servers = request.mcp_servers.iter().map(|server| {
            let value = if server.transport == "http" {
                serde_json::json!({ "type": "http", "url": server.url, "headers": server.headers })
            } else {
                serde_json::json!({ "command": server.command, "args": server.args, "env": server.env })
            };
            (server.name.clone(), value)
        }).collect::<serde_json::Map<_, _>>();
        args.extend([
            "--mcp-config".into(),
            serde_json::json!({ "mcpServers": servers }).to_string(),
        ]);
    }
    args
}

/// Converte o modo de permissão do agork no valor de `--permission-mode`.
fn modo_de_permissao(modo: PermissionMode) -> &'static str {
    match modo {
        PermissionMode::Plan => "plan",
        PermissionMode::AcceptEdits => "acceptEdits",
        // "auto" do agork: aprova ações sem perguntar. Usa o modo `auto` do próprio claude, que
        // tem esse comportamento. `bypassPermissions` não é usado: o help do claude indica que ele
        // exige a flag `--allow-dangerously-skip-permissions`, e não foi possível validar isso sem
        // executar o claude.
        PermissionMode::Auto => "auto",
    }
}

/// Texto de `--append-system-prompt`: harness genérico, papel e skills (sem duplicação).
fn texto_de_sistema(request: &RunRequest) -> String {
    agork_core::harness::system_instructions(request)
}

/// Dados lembrados de uma chamada `tool_use` em andamento para casar com o `tool_result` (#139).
#[derive(Debug, Clone)]
struct PendingClaudeTool {
    name: String,
    summary: String,
    input: Option<String>,
    raw_input: Option<Value>,
}

/// Acumula o estado da execução enquanto as linhas chegam: id da sessão, último texto do
/// assistente, se o texto já foi entregue em partes, ferramentas em andamento e o evento final.
#[derive(Debug, Default)]
pub struct Acumulador {
    modelo_principal: Option<String>,
    sessao: Option<String>,
    ultimo_texto: String,
    transmitiu_texto: bool,
    final_: Option<Final>,
    working_dir: Option<PathBuf>,
    pending_tools: HashMap<String, PendingClaudeTool>,
}

impl Acumulador {
    pub fn with_working_dir(working_dir: PathBuf) -> Self {
        Self {
            working_dir: Some(working_dir),
            ..Self::default()
        }
    }
}

/// Evento `result` recebido, já interpretado.
#[derive(Debug)]
enum Final {
    Sucesso {
        texto: String,
        session_id: Option<String>,
        usage: Usage,
    },
    Erro {
        texto: String,
    },
}

impl Acumulador {
    /// Interpreta uma linha da saída, guarda o estado necessário e devolve os eventos dela.
    pub fn receber(&mut self, linha: &str) -> Vec<AgentEvent> {
        if let Ok(valor) = serde_json::from_str::<Value>(linha) {
            if valor.get("type").and_then(Value::as_str) == Some("assistant")
                && valor.get("parent_tool_use_id").is_none_or(Value::is_null)
            {
                if let Some(modelo) = valor.pointer("/message/model").and_then(Value::as_str) {
                    self.modelo_principal = Some(modelo.to_owned());
                }
            } else if self.modelo_principal.is_none()
                && valor.get("type").and_then(Value::as_str) == Some("system")
            {
                self.modelo_principal = valor
                    .get("model")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
            }
        }
        let analise = analisar_com_estado(
            linha,
            self.working_dir.as_deref(),
            Some(&mut self.pending_tools),
            self.modelo_principal.as_deref(),
        );
        let mut eventos = Vec::with_capacity(analise.eventos.len() + 1);
        // Um bloco de texto novo depois de outro texto entra com quebra de linha, como os logs.
        if analise.novo_bloco_texto && self.transmitiu_texto {
            eventos.push(AgentEvent::TextDelta("\n".into()));
        }
        for evento in analise.eventos {
            match &evento {
                AgentEvent::SessionStarted(id) => self.sessao = Some(id.clone()),
                AgentEvent::Text(texto) => {
                    self.ultimo_texto = texto.clone();
                    // Texto já entregue pelos deltas: não é repetido.
                    if self.transmitiu_texto {
                        continue;
                    }
                }
                AgentEvent::TextDelta(_) => self.transmitiu_texto = true,
                _ => {}
            }
            eventos.push(evento);
        }
        if let Some(final_) = analise.final_ {
            self.final_ = Some(final_);
        }
        eventos
    }

    /// Texto do erro reportado pelo evento final, se a execução falhou.
    pub fn erro_final(&self) -> Option<&str> {
        match &self.final_ {
            Some(Final::Erro { texto }) => Some(texto.as_str()),
            _ => None,
        }
    }

    /// Resultado final quando houve evento `result` de sucesso.
    pub fn into_outcome(self) -> Option<RunOutcome> {
        match self.final_ {
            Some(Final::Sucesso {
                texto,
                session_id,
                usage,
            }) => Some(RunOutcome {
                session_id: session_id.or(self.sessao),
                final_text: if texto.is_empty() {
                    self.ultimo_texto
                } else {
                    texto
                },
                usage,
            }),
            _ => None,
        }
    }
}

/// Eventos de uma linha e, se ela for o `result`, o evento final.
#[derive(Default)]
struct Analise {
    eventos: Vec<AgentEvent>,
    final_: Option<Final>,
    /// `true` quando a linha abre um bloco de texto (`content_block_start`).
    novo_bloco_texto: bool,
}

/// Converte uma linha de `stream-json` em eventos normalizados. Não entra em pânico: linhas
/// inválidas ou de tipo desconhecido são ignoradas.
pub fn parse_line(line: &str) -> Vec<AgentEvent> {
    analisar(line).eventos
}

fn analisar(linha: &str) -> Analise {
    analisar_com_estado(linha, None, None, None)
}

fn analisar_com_estado(
    linha: &str,
    working_dir: Option<&std::path::Path>,
    mut pending_tools: Option<&mut HashMap<String, PendingClaudeTool>>,
    modelo_principal: Option<&str>,
) -> Analise {
    let mut analise = Analise::default();
    let Ok(valor) = serde_json::from_str::<Value>(linha) else {
        return analise;
    };
    match valor.get("type").and_then(Value::as_str) {
        Some("system") => {
            if let Some(sessao) = texto_campo(&valor, "session_id") {
                analise
                    .eventos
                    .push(AgentEvent::SessionStarted(sessao.to_string()));
            }
        }
        Some("stream_event") => analisar_evento_parcial(&valor, &mut analise),
        Some("assistant") => analisar_assistente(
            &valor,
            working_dir,
            pending_tools.as_deref_mut(),
            &mut analise.eventos,
        ),
        Some("user") => analisar_usuario(&valor, working_dir, pending_tools, &mut analise.eventos),
        Some("result") => analisar_resultado(&valor, &mut analise, modelo_principal),
        _ => {}
    }
    analise
}

/// Evento parcial (`--include-partial-messages`): o texto chega em `text_delta` enquanto o modelo
/// escreve, antes do evento `assistant` com o bloco completo.
fn analisar_evento_parcial(valor: &Value, analise: &mut Analise) {
    let Some(evento) = valor.get("event") else {
        return;
    };
    match evento.get("type").and_then(Value::as_str) {
        Some("content_block_start") => {
            let tipo = evento
                .get("content_block")
                .and_then(|bloco| bloco.get("type"))
                .and_then(Value::as_str);
            analise.novo_bloco_texto = tipo == Some("text");
        }
        Some("content_block_delta") => {
            let Some(delta) = evento.get("delta") else {
                return;
            };
            if delta.get("type").and_then(Value::as_str) != Some("text_delta") {
                return;
            }
            // Não usa `texto_campo`: um delta pode ser só um espaço entre duas palavras.
            if let Some(texto) = delta
                .get("text")
                .and_then(Value::as_str)
                .filter(|texto| !texto.is_empty())
            {
                analise
                    .eventos
                    .push(AgentEvent::TextDelta(texto.to_string()));
            }
        }
        _ => {}
    }
}

fn analisar_assistente(
    valor: &Value,
    working_dir: Option<&std::path::Path>,
    mut pending_tools: Option<&mut HashMap<String, PendingClaudeTool>>,
    eventos: &mut Vec<AgentEvent>,
) {
    let Some(mensagem) = valor.get("message") else {
        return;
    };
    // Ignora ferramentas internas de subagentes (`parent_tool_use_id`) para não misturar com o agente principal (#139).
    let eh_subagente = valor
        .get("parent_tool_use_id")
        .is_some_and(|v| !v.is_null());

    if let Some(blocos) = mensagem.get("content").and_then(Value::as_array) {
        for bloco in blocos {
            match bloco.get("type").and_then(Value::as_str) {
                Some("text") => {
                    if let Some(texto) = texto_campo(bloco, "text") {
                        eventos.push(AgentEvent::Text(texto.to_string()));
                        if parece_limite(texto) {
                            eventos.push(AgentEvent::Limit {
                                message: texto.to_string(),
                            });
                        }
                    }
                }
                Some("tool_use") => {
                    if eh_subagente {
                        continue;
                    }
                    let name = texto_campo(bloco, "name").unwrap_or("ferramenta");
                    let raw_input = bloco.get("input");
                    let summary = resumir_entrada(raw_input);
                    if let Some(call_id) = texto_campo(bloco, "id") {
                        let formatted_input = format_sanitized_input(raw_input);
                        if let Some(map) = pending_tools.as_deref_mut() {
                            map.insert(
                                call_id.to_string(),
                                PendingClaudeTool {
                                    name: name.to_string(),
                                    summary: summary.clone(),
                                    input: formatted_input.clone(),
                                    raw_input: raw_input.cloned(),
                                },
                            );
                        }
                        eventos.push(AgentEvent::ToolActivity {
                            call_id: call_id.to_string(),
                            name: name.to_string(),
                            summary: if summary.is_empty() {
                                summarize_tool_args(raw_input, working_dir)
                            } else {
                                summary
                            },
                            status: ToolCallStatus::Running,
                            input: formatted_input,
                            output: None,
                            edits: Vec::new(),
                        });
                    } else {
                        eventos.push(AgentEvent::ToolUse {
                            name: name.to_string(),
                            summary,
                        });
                    }
                }
                _ => {}
            }
        }
    }
    // Ocupação da janela na chamada atual (#140): ignora mensagens de subagentes (`parent_tool_use_id`)
    // e não usa `output_tokens` parcial (provisório); o consumo total sai apenas no `result`.
    if !eh_subagente {
        if let Some(uso) = mensagem.get("usage").and_then(ler_uso) {
            if uso.input_tokens > 0 {
                eventos.push(AgentEvent::ContextWindow {
                    used_tokens: uso.input_tokens,
                    limit_tokens: None,
                });
            }
        }
    }
}

fn extrair_texto_tool_result(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => {
            let mut parts = Vec::new();
            for item in items {
                match item.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(t) = item.get("text").and_then(Value::as_str) {
                            parts.push(t.to_string());
                        }
                    }
                    Some("image") => parts.push("[imagem]".to_string()),
                    _ => {
                        if let Some(t) = item.get("text").and_then(Value::as_str) {
                            parts.push(t.to_string());
                        }
                    }
                }
            }
            parts.join("\n")
        }
        _ => String::new(),
    }
}

fn extrair_edicoes_claude(
    name: &str,
    raw_input: Option<&Value>,
    working_dir: Option<&std::path::Path>,
) -> Vec<FileEdit> {
    let Some(obj) = raw_input.and_then(Value::as_object) else {
        return Vec::new();
    };
    let lower = name.trim().to_ascii_lowercase();
    let Some(raw_path) = obj
        .get("file_path")
        .or_else(|| obj.get("path"))
        .and_then(Value::as_str)
    else {
        return Vec::new();
    };
    let rel_path = relativize_path(raw_path, working_dir);
    let file_after = working_dir
        .map(|wd| {
            let p = std::path::Path::new(raw_path);
            if p.is_absolute() {
                p.to_path_buf()
            } else {
                wd.join(p)
            }
        })
        .and_then(|p| std::fs::read_to_string(p).ok());

    match lower.as_str() {
        "edit" => {
            let old_s = obj.get("old_string").and_then(Value::as_str).unwrap_or("");
            let new_s = obj.get("new_string").and_then(Value::as_str).unwrap_or("");
            vec![build_snippet_edit(
                &rel_path,
                old_s,
                new_s,
                file_after.as_deref(),
            )]
        }
        "multiedit" => {
            let Some(edits) = obj.get("edits").and_then(Value::as_array) else {
                return Vec::new();
            };
            edits
                .iter()
                .map(|item| {
                    let old_s = item.get("old_string").and_then(Value::as_str).unwrap_or("");
                    let new_s = item.get("new_string").and_then(Value::as_str).unwrap_or("");
                    build_snippet_edit(&rel_path, old_s, new_s, file_after.as_deref())
                })
                .collect()
        }
        "write" => {
            let content = obj.get("content").and_then(Value::as_str).unwrap_or("");
            build_file_edit(&rel_path, None, Some(content))
                .into_iter()
                .collect()
        }
        _ => Vec::new(),
    }
}

fn analisar_usuario(
    valor: &Value,
    working_dir: Option<&std::path::Path>,
    mut pending_tools: Option<&mut HashMap<String, PendingClaudeTool>>,
    eventos: &mut Vec<AgentEvent>,
) {
    if valor
        .get("parent_tool_use_id")
        .is_some_and(|v| !v.is_null())
    {
        return;
    }
    let Some(blocos) = valor
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(Value::as_array)
    else {
        return;
    };
    for bloco in blocos {
        if bloco.get("type").and_then(Value::as_str) != Some("tool_result") {
            continue;
        }
        let Some(call_id) = texto_campo(bloco, "tool_use_id") else {
            continue;
        };
        let is_error = bloco
            .get("is_error")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let raw_output = extrair_texto_tool_result(bloco.get("content"));
        let raw_output = if pending_tools
            .as_deref()
            .and_then(|m| m.get(call_id))
            .is_some_and(|p| crate::tool_sanitize::input_is_env(p.raw_input.as_ref()))
        {
            crate::tool_sanitize::mask_env_output(&raw_output)
        } else {
            raw_output
        };
        let sanitized_output = if raw_output.is_empty() {
            None
        } else {
            Some(sanitize_tool_output(&raw_output))
        };
        let prev = pending_tools.as_deref_mut().and_then(|m| m.remove(call_id));
        let (name, summary, input, edits) = if let Some(p) = prev {
            let edits = if is_error {
                Vec::new()
            } else {
                extrair_edicoes_claude(&p.name, p.raw_input.as_ref(), working_dir)
            };
            (
                p.name,
                p.summary,
                p.input,
                edits
                    .into_iter()
                    .map(crate::tool_sanitize::sanitize_file_edit)
                    .collect(),
            )
        } else {
            (String::new(), String::new(), None, Vec::new())
        };
        eventos.push(AgentEvent::ToolActivity {
            call_id: call_id.to_string(),
            name,
            summary,
            status: if is_error {
                ToolCallStatus::Failed
            } else {
                ToolCallStatus::Completed
            },
            input,
            output: sanitized_output,
            edits,
        });
    }
}

fn extrair_context_window(valor: &Value, modelo: Option<&str>) -> Option<u64> {
    let mapa = valor.get("modelUsage")?.as_object()?;
    let info = modelo
        .and_then(|modelo| {
            mapa.get(modelo).or_else(|| {
                mapa.values()
                    .find(|info| info.get("canonicalModel").and_then(Value::as_str) == Some(modelo))
            })
        })
        .or_else(|| (mapa.len() == 1).then(|| mapa.values().next()).flatten())?;
    info.get("contextWindow")
        .and_then(Value::as_u64)
        .filter(|&cw| cw > 0)
}

fn analisar_resultado(valor: &Value, analise: &mut Analise, modelo_principal: Option<&str>) {
    let session_id = texto_campo(valor, "session_id").map(str::to_string);
    let uso = valor.get("usage").and_then(ler_uso);
    if let Some(uso) = uso {
        analise.eventos.push(AgentEvent::Usage(uso));
    }
    if let Some(limit) = extrair_context_window(valor, modelo_principal) {
        analise.eventos.push(AgentEvent::ContextWindow {
            used_tokens: 0,
            limit_tokens: Some(limit),
        });
    }

    let subtipo = valor.get("subtype").and_then(Value::as_str).unwrap_or("");
    let erro = valor
        .get("is_error")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || subtipo.starts_with("error");
    let texto = texto_campo(valor, "result").map(str::to_string);

    if erro {
        let motivo =
            texto.unwrap_or_else(|| String::from("a ferramenta reportou erro na execução"));
        if parece_limite(&motivo) {
            analise.eventos.push(AgentEvent::Limit {
                message: motivo.clone(),
            });
        }
        analise.final_ = Some(Final::Erro { texto: motivo });
    } else {
        analise.final_ = Some(Final::Sucesso {
            texto: texto.unwrap_or_default(),
            session_id,
            usage: uso.unwrap_or_default(),
        });
    }
}

/// Lê `input_tokens`, `output_tokens` e os campos de cache. Os tokens de cache entram como
/// entrada, porque também são cobrados como tal.
fn ler_uso(valor: &Value) -> Option<Usage> {
    let objeto = valor.as_object()?;
    let numero = |campo: &str| objeto.get(campo).and_then(Value::as_u64).unwrap_or(0);
    let entrada = numero("input_tokens")
        .saturating_add(numero("cache_creation_input_tokens"))
        .saturating_add(numero("cache_read_input_tokens"));
    Some(Usage {
        input_tokens: entrada,
        output_tokens: numero("output_tokens"),
    })
}

fn texto_campo<'a>(valor: &'a Value, campo: &str) -> Option<&'a str> {
    valor
        .get(campo)
        .and_then(Value::as_str)
        .filter(|texto| !texto.trim().is_empty())
}

/// Resumo curto do input de uma chamada de ferramenta, para mostrar ao usuário.
fn resumir_entrada(entrada: Option<&Value>) -> String {
    let Some(objeto) = entrada.and_then(Value::as_object) else {
        return String::new();
    };
    let texto = CAMPOS_RESUMO
        .iter()
        .find_map(|campo| objeto.get(*campo).and_then(Value::as_str))
        .unwrap_or("");
    let limpo = texto.replace('\n', " ");
    if limpo.chars().count() > LIMITE_RESUMO {
        let corte: String = limpo.chars().take(LIMITE_RESUMO).collect();
        format!("{corte}…")
    } else {
        limpo
    }
}

fn parece_limite(texto: &str) -> bool {
    let minusculo = texto.to_lowercase();
    SINAIS_LIMITE.iter().any(|sinal| minusculo.contains(sinal))
}

#[cfg(test)]
mod tests {
    // Fixtures escritas à mão a partir do formato documentado de `--output-format stream-json`.
    // Não foram capturadas de uma execução real do claude: os testes não executam `claude -p`
    // para não consumir a cota do usuário.

    use std::path::PathBuf;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    use super::*;

    const LINHA_INIT: &str = r#"{"type":"system","subtype":"init","cwd":"/projeto","session_id":"3f2c9a1e-0000-4000-8000-000000000001","model":"claude-opus-5-5","tools":["Bash","Read"]}"#;

    const LINHA_TEXTO: &str = r#"{"type":"assistant","message":{"id":"msg_1","role":"assistant","content":[{"type":"text","text":"Vou rodar os testes."}],"usage":{"input_tokens":120,"output_tokens":14}},"session_id":"3f2c9a1e-0000-4000-8000-000000000001"}"#;

    const LINHA_TOOL_USE: &str = r#"{"type":"assistant","message":{"id":"msg_2","role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"Bash","input":{"command":"cargo test","description":"Roda os testes"}}]},"session_id":"3f2c9a1e-0000-4000-8000-000000000001"}"#;

    const LINHA_RESULTADO: &str = r#"{"type":"result","subtype":"success","is_error":false,"duration_ms":4200,"num_turns":2,"result":"Pronto, os testes passaram.","session_id":"3f2c9a1e-0000-4000-8000-000000000001","total_cost_usd":0.01,"usage":{"input_tokens":300,"cache_creation_input_tokens":50,"cache_read_input_tokens":1000,"output_tokens":80}}"#;

    const LINHA_ERRO: &str = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":"Falha ao aplicar a edição","session_id":"3f2c9a1e-0000-4000-8000-000000000001","usage":{"input_tokens":10,"output_tokens":2}}"#;

    const LINHA_LIMITE: &str = r#"{"type":"assistant","message":{"id":"msg_3","role":"assistant","content":[{"type":"text","text":"Você atingiu o limite de uso da sua conta. Tente novamente depois."}]},"session_id":"3f2c9a1e-0000-4000-8000-000000000001"}"#;

    fn pedido(permission: PermissionMode) -> RunRequest {
        RunRequest {
            tool: Tool::ClaudeCode,
            model: String::from("claude-opus-5-5"),
            effort: agork_core::ReasoningEffort::Medium,
            role: String::new(),
            skills: Vec::new(),
            permission,
            prompt: String::from("Corrija o teste quebrado"),
            working_dir: PathBuf::from("/projeto"),
            session_id: None,
            mcp_servers: Vec::new(),
            env_vars: std::collections::BTreeMap::new(),
            environment_context: None,
            allow_local_disk_search: false,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    #[test]
    fn informa_a_ferramenta_claude_code() {
        assert_eq!(ClaudeCodeRunner.tool(), Tool::ClaudeCode);
    }

    #[test]
    fn linha_de_sessao_vira_session_started() {
        assert_eq!(
            parse_line(LINHA_INIT),
            vec![AgentEvent::SessionStarted(
                "3f2c9a1e-0000-4000-8000-000000000001".into()
            )]
        );
    }

    #[test]
    fn texto_do_assistente_vira_text_e_context_window() {
        assert_eq!(
            parse_line(LINHA_TEXTO),
            vec![
                AgentEvent::Text("Vou rodar os testes.".into()),
                AgentEvent::ContextWindow {
                    used_tokens: 120,
                    limit_tokens: None,
                },
            ]
        );
    }

    #[test]
    fn tool_use_vira_atividade_com_resumo_do_comando() {
        assert_eq!(
            parse_line(LINHA_TOOL_USE),
            vec![AgentEvent::ToolActivity {
                call_id: "toolu_1".into(),
                name: "Bash".into(),
                summary: "cargo test".into(),
                status: ToolCallStatus::Running,
                input: Some("cargo test".into()),
                output: None,
                edits: Vec::new(),
            }]
        );
    }

    #[test]
    fn resultados_concorrentes_sao_correlacionados_por_id() {
        let mut acumulador = Acumulador::default();
        acumulador.receber(r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"a","name":"Bash","input":{"command":"ls"}},{"type":"tool_use","id":"b","name":"Read","input":{"file_path":"a.rs"}}]}}"#);
        let eventos = acumulador.receber(r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"b","is_error":true,"content":"falha"},{"type":"tool_result","tool_use_id":"a","content":[{"type":"text","text":"ok"}]}]}}"#);
        assert!(matches!(&eventos[..], [
            AgentEvent::ToolActivity { call_id: b, name: read, status: ToolCallStatus::Failed, .. },
            AgentEvent::ToolActivity { call_id: a, name: bash, status: ToolCallStatus::Completed, output: Some(output), .. }
        ] if b == "b" && read == "Read" && a == "a" && bash == "Bash" && output == "ok"));
    }

    #[test]
    fn resumo_de_entrada_longa_e_truncado() {
        let longo = "a".repeat(LIMITE_RESUMO + 50);
        let entrada = serde_json::json!({ "command": longo });
        let resumo = resumir_entrada(Some(&entrada));
        assert_eq!(resumo.chars().count(), LIMITE_RESUMO + 1);
        assert!(resumo.ends_with('…'));
    }

    #[test]
    fn resultado_final_monta_run_outcome() {
        let mut acumulador = Acumulador::default();
        for linha in [LINHA_INIT, LINHA_TEXTO, LINHA_TOOL_USE, LINHA_RESULTADO] {
            acumulador.receber(linha);
        }
        assert_eq!(acumulador.erro_final(), None);
        assert_eq!(
            acumulador.into_outcome(),
            Some(RunOutcome {
                session_id: Some("3f2c9a1e-0000-4000-8000-000000000001".into()),
                final_text: "Pronto, os testes passaram.".into(),
                usage: Usage {
                    input_tokens: 1350,
                    output_tokens: 80
                },
            })
        );
    }

    #[test]
    fn runner_emite_texto_incremental_e_mantem_eventos_de_ferramenta() {
        let mut exibidos = Vec::new();
        let mut acumulador = Acumulador::default();
        // Os eventos de texto chegam durante o stream; o resultado final fica no outcome.
        for linha in [LINHA_INIT, LINHA_TEXTO, LINHA_TOOL_USE, LINHA_RESULTADO] {
            for evento in acumulador.receber(linha) {
                exibidos.push(evento);
            }
        }
        let outcome = acumulador.into_outcome().expect("resultado final");
        assert_eq!(
            exibidos
                .iter()
                .filter(|evento| matches!(evento, AgentEvent::Text(_)))
                .count(),
            1
        );
        assert_eq!(outcome.final_text, "Pronto, os testes passaram.");
        assert!(exibidos.iter().any(|evento| matches!(
            evento,
            AgentEvent::ToolActivity {
                status: ToolCallStatus::Running,
                ..
            }
        )));
    }

    #[test]
    fn resultado_final_sem_texto_usa_ultima_resposta_do_assistente() {
        let sem_texto =
            r#"{"type":"result","subtype":"success","is_error":false,"session_id":"s-1"}"#;
        let mut acumulador = Acumulador::default();
        acumulador.receber(LINHA_TEXTO);
        acumulador.receber(sem_texto);
        let resultado = acumulador.into_outcome();
        assert_eq!(
            resultado.map(|r| r.final_text),
            Some(String::from("Vou rodar os testes."))
        );
    }

    #[test]
    fn resultado_com_erro_vira_falha_e_nao_gera_outcome() {
        let mut acumulador = Acumulador::default();
        acumulador.receber(LINHA_INIT);
        let eventos = acumulador.receber(LINHA_ERRO);
        assert_eq!(
            eventos,
            vec![AgentEvent::Usage(Usage {
                input_tokens: 10,
                output_tokens: 2
            })]
        );
        assert_eq!(acumulador.erro_final(), Some("Falha ao aplicar a edição"));
        assert_eq!(acumulador.into_outcome(), None);
    }

    #[test]
    fn mensagem_de_limite_vira_limit_alem_do_texto() {
        assert_eq!(
            parse_line(LINHA_LIMITE),
            vec![
                AgentEvent::Text(
                    "Você atingiu o limite de uso da sua conta. Tente novamente depois.".into()
                ),
                AgentEvent::Limit {
                    message: "Você atingiu o limite de uso da sua conta. Tente novamente depois."
                        .into()
                },
            ]
        );
    }

    #[test]
    fn linhas_invalidas_ou_desconhecidas_sao_ignoradas() {
        assert!(parse_line("{isto não é json").is_empty());
        assert!(parse_line("").is_empty());
        assert!(parse_line("[1,2,3]").is_empty());
        assert!(parse_line(r#"{"type":"stream_event","event":{}}"#).is_empty());
        assert!(parse_line(r#"{"type":"assistant"}"#).is_empty());
    }

    const LINHA_INICIO_TEXTO: &str = r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}"#;

    const LINHA_DELTA: &str = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":" "}}}"#;

    #[test]
    fn delta_de_texto_vira_text_delta_mesmo_quando_e_so_espaco() {
        assert_eq!(
            parse_line(LINHA_DELTA),
            vec![AgentEvent::TextDelta(" ".into())]
        );
    }

    #[test]
    fn delta_que_nao_e_texto_e_ignorado() {
        let thinking = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hmm"}}}"#;
        assert!(parse_line(thinking).is_empty());
    }

    #[test]
    fn texto_completo_nao_repete_o_que_ja_veio_em_deltas() {
        let mut exibidos = Vec::new();
        let mut acumulador = Acumulador::default();
        let linhas = [
            LINHA_INICIO_TEXTO,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Vou "}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"rodar."}}}"#,
            LINHA_TEXTO,
            LINHA_RESULTADO,
        ];
        for linha in linhas {
            exibidos.extend(acumulador.receber(linha));
        }
        let texto: String = exibidos
            .iter()
            .filter_map(|evento| match evento {
                AgentEvent::TextDelta(parte) => Some(parte.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(texto, "Vou rodar.");
        assert!(!exibidos
            .iter()
            .any(|evento| matches!(evento, AgentEvent::Text(_))));
        let outcome = acumulador.into_outcome().expect("resultado final");
        assert_eq!(outcome.final_text, "Pronto, os testes passaram.");
    }

    #[test]
    fn blocos_de_texto_separados_por_quebra_de_linha() {
        let mut exibidos = Vec::new();
        let mut acumulador = Acumulador::default();
        for linha in [
            LINHA_INICIO_TEXTO,
            LINHA_DELTA,
            LINHA_TOOL_USE,
            LINHA_INICIO_TEXTO,
            LINHA_DELTA,
        ] {
            exibidos.extend(acumulador.receber(linha));
        }
        let partes: Vec<&str> = exibidos
            .iter()
            .filter_map(|evento| match evento {
                AgentEvent::TextDelta(parte) => Some(parte.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(partes, vec![" ", "\n", " "]);
    }

    #[test]
    fn sem_deltas_o_texto_completo_continua_sendo_entregue() {
        let mut acumulador = Acumulador::default();
        assert_eq!(
            acumulador.receber(LINHA_TEXTO),
            vec![
                AgentEvent::Text("Vou rodar os testes.".into()),
                AgentEvent::ContextWindow {
                    used_tokens: 120,
                    limit_tokens: None,
                },
            ]
        );
    }

    #[test]
    fn subagente_nao_altera_context_window_e_result_traz_limite() {
        let sub_line = r#"{"type":"assistant","parent_tool_use_id":"toolu_1","message":{"content":[{"type":"text","text":"sub"}],"usage":{"input_tokens":9999,"output_tokens":5}}}"#;
        let sub_events = parse_line(sub_line);
        assert!(
            !sub_events
                .iter()
                .any(|e| matches!(e, AgentEvent::ContextWindow { .. })),
            "subagente não deve emitir ContextWindow"
        );

        let res_line = r#"{"type":"result","subtype":"success","result":"ok","session_id":"s1","usage":{"input_tokens":210000,"output_tokens":500},"modelUsage":{"claude-opus-5-5":{"contextWindow":1000000}}}"#;
        let mut acc = Acumulador::default();
        let res_events = acc.receber(res_line);
        assert!(res_events.contains(&AgentEvent::Usage(Usage {
            input_tokens: 210000,
            output_tokens: 500,
        })));
        assert!(res_events.contains(&AgentEvent::ContextWindow {
            used_tokens: 0,
            limit_tokens: Some(1_000_000),
        }));
    }

    #[test]
    fn janela_resultado_usa_modelo_principal_entre_varios_modelos() {
        let mut acc = Acumulador::default();
        let principal = r#"{"type":"assistant","message":{"model":"principal","usage":{"input_tokens":20,"cache_read_input_tokens":80}}}"#;
        let subagente = r#"{"type":"assistant","parent_tool_use_id":"sub","message":{"model":"secundario","usage":{"input_tokens":900}}}"#;
        let eventos = acc.receber(principal);
        assert!(eventos.contains(&AgentEvent::ContextWindow {
            used_tokens: 100,
            limit_tokens: None,
        }));
        assert!(acc.receber(subagente).is_empty());
        let resultado = r#"{"type":"result","result":"ok","usage":{"input_tokens":200},"modelUsage":{"secundario":{"contextWindow":200000},"principal":{"contextWindow":1000000}}}"#;
        assert!(acc.receber(resultado).contains(&AgentEvent::ContextWindow {
            used_tokens: 0,
            limit_tokens: Some(1_000_000),
        }));
    }

    #[test]
    fn argumentos_sem_sessao_nem_papel() {
        let request = pedido(PermissionMode::Plan);
        let args = build_args(&request);
        let sistema = agork_core::harness::system_instructions(&request);
        assert_eq!(
            args,
            vec![
                "-p",
                "Corrija o teste quebrado",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--add-dir",
                "/projeto",
                "--model",
                "claude-opus-5-5",
                "--effort",
                "medium",
                "--append-system-prompt",
                sistema.as_str(),
                "--permission-mode",
                "plan",
            ]
        );
    }

    #[test]
    fn argumentos_com_sessao_papel_e_skills() {
        let mut request = pedido(PermissionMode::AcceptEdits);
        request.session_id = Some(String::from("sessao-42"));
        request.role = String::from("Você é o revisor.");
        request.skills = vec![String::from("rust-code-review")];

        let args = build_args(&request);
        let sistema = agork_core::harness::system_instructions(&request);
        assert_eq!(
            args,
            vec![
                "-p",
                "Corrija o teste quebrado",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--add-dir",
                "/projeto",
                "--model",
                "claude-opus-5-5",
                "--effort",
                "medium",
                "--resume",
                "sessao-42",
                "--append-system-prompt",
                sistema.as_str(),
                "--permission-mode",
                "acceptEdits",
            ]
        );
    }

    #[test]
    fn modo_auto_vira_bypass_de_permissoes() {
        assert_eq!(modo_de_permissao(PermissionMode::Auto), "auto");
        assert_eq!(modo_de_permissao(PermissionMode::Plan), "plan");
        assert_eq!(
            modo_de_permissao(PermissionMode::AcceptEdits),
            "acceptEdits"
        );
    }

    #[test]
    fn pastas_do_contexto_sao_liberadas() {
        let mut request = pedido(PermissionMode::Auto);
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
