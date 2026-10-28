//! Adaptador da ferramenta antigravity, o CLI `agy` (ver o contrato em agork_core::runner).
//!
//! # Formato de saída: NÃO VALIDADO
//!
//! O formato de `agy -p ... --output-format stream-json` não foi documentado nem observado. Só
//! foram lidos `agy --help`, `agy models` e `agy changelog`, e nenhum prompt real foi executado
//! para não consumir a cota do usuário. Por isso `parse_line` é um parser tolerante: procura
//! campos comuns (id de conversa, texto, uso de tokens, erro, limite) e ignora o resto sem pânico.
//! As fixtures dos testes são SUPOSIÇÕES. O formato real precisa ser validado com uma execução
//! real do usuário, e então o parser deve ser ajustado a ele.
//!
//! # Papel e skills
//!
//! O mecanismo nativo do agy para skills não foi confirmado. Por isso o papel e os nomes das
//! skills são enviados no próprio prompt, e o conteúdo das skills não é carregado aqui.
//!
//! # Permissões
//!
//! `Plan` vira `--mode plan`, `AcceptEdits` vira `--mode accept-edits` e `Auto` vira `--mode auto`.
//! ATENÇÃO: `auto` aprova edições e comandos que o agy considera seguros, sem perguntar. É o modo
//! mais perigoso, e só deve ser usado quando o usuário escolher explicitamente. Este adaptador nunca
//! usa `--dangerously-skip-permissions`.

use agork_core::{
    AgentEvent, AgentRunner, PermissionMode, RunError, RunOutcome, RunRequest, Tool, Usage,
};
use serde_json::Value;

use crate::process::{
    check_status, command_for_agent, run_streaming_with_env, ProcessResult,
    ScopedAntigravityMcpConfig,
};

/// Nome do executável do Antigravity no PATH.
const PROGRAMA: &str = "agy";

/// Adaptador que executa o `agy` em modo não interativo (`-p`).
pub struct AntigravityRunner;

impl AgentRunner for AntigravityRunner {
    fn tool(&self) -> Tool {
        Tool::Antigravity
    }

    fn run(
        &self,
        request: &RunRequest,
        on_event: &mut dyn FnMut(AgentEvent),
    ) -> Result<RunOutcome, RunError> {
        let _mcp_config = if request.mcp_servers.is_empty() {
            None
        } else {
            Some(ScopedAntigravityMcpConfig::install(
                &request.working_dir,
                &request.mcp_servers,
            )?)
        };
        let mcp_env = _mcp_config
            .as_ref()
            .map(ScopedAntigravityMcpConfig::environment)
            .unwrap_or_default();
        let (programa, args) =
            command_for_agent(PROGRAMA, &build_args(request), Tool::Antigravity)?;
        let mut acumulador = Acumulador::default();

        let resultado = run_streaming_with_env(
            &programa,
            &args,
            &request.working_dir,
            &request.cancel,
            &mcp_env,
            |linha| {
                for evento in parse_line(linha) {
                    if acumulador.registrar(&evento) {
                        on_event(evento);
                    }
                }
            },
        )?;

        finalizar(acumulador, resultado)
    }
}

/// Monta os argumentos do `agy` para a execução. Função pura, para teste.
pub fn build_args(request: &RunRequest) -> Vec<String> {
    let mut args = vec![
        "-p".to_owned(),
        montar_prompt(request),
        "--output-format".to_owned(),
        "stream-json".to_owned(),
        "--mode".to_owned(),
        modo(request.permission).to_owned(),
    ];
    // Inclui a raiz ativa na lista de diretórios que o Antigravity pode editar.
    args.push("--add-dir".to_owned());
    args.push(request.working_dir.display().to_string());

    for marcador in [
        "Pasta temporária dos anexos:",
        "Pasta temporária para resultados de imagem:",
    ] {
        if let Some(diretorio) = request.prompt.lines().find_map(|linha| {
            let caminho = linha.trim().strip_prefix(marcador)?.trim();
            let path = std::path::Path::new(caminho);
            (path.is_absolute() && path.is_dir()).then(|| caminho.to_owned())
        }) {
            args.push("--add-dir".to_owned());
            args.push(diretorio);
        }
    }

    if !request.model.trim().is_empty() {
        args.push("--model".to_owned());
        args.push(request.model.clone());
    }
    args.push("--effort".to_owned());
    args.push(request.effort.as_str().to_owned());

    if let Some(sessao) = request
        .session_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        args.push("--conversation".to_owned());
        args.push(sessao.to_owned());
    }

    args
}

/// Traduz a permissão do agork para o valor de `--mode` do agy.
fn modo(permissao: PermissionMode) -> &'static str {
    match permissao {
        PermissionMode::Plan => "plan",
        PermissionMode::AcceptEdits => "accept-edits",
        // Perigoso: aprova sem perguntar (ver a documentação do módulo).
        PermissionMode::Auto => "auto",
    }
}

/// Junta papel, nomes das skills e tarefa num único prompt.
fn montar_prompt(request: &RunRequest) -> String {
    let mut partes: Vec<String> = Vec::new();
    if !request.role.trim().is_empty() {
        partes.push(request.role.trim().to_owned());
    }
    if !request.skills.is_empty() {
        partes.push(format!(
            "Skills deste agente (siga as instruções delas quando forem relevantes): {}.",
            request.skills.join(", ")
        ));
    }
    partes.push(request.prompt.clone());
    partes.join("\n\n")
}

/// Interpreta uma linha do stdout do agy. Linhas inválidas ou desconhecidas viram lista vazia.
///
/// SUPOSIÇÃO: o formato real não foi validado (ver a documentação do módulo).
pub fn parse_line(line: &str) -> Vec<AgentEvent> {
    let linha = line.trim();
    if linha.is_empty() {
        return Vec::new();
    }
    let Ok(valor) = serde_json::from_str::<Value>(linha) else {
        return Vec::new();
    };
    if !valor.is_object() {
        return Vec::new();
    }

    let tipo = valor
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase();

    // Formato observado do agy 1.4.4: sessão, uso e texto ficam dentro de `step_update` ou
    // `result`. Procura nesses objetos antes de olhar o nível de cima.
    let nucleo = ["step_update", "result"]
        .into_iter()
        .find_map(|chave| valor.get(chave).filter(|objeto| objeto.is_object()))
        .unwrap_or(&valor);

    let mut eventos = Vec::new();

    if let Some(id) = encontrar_sessao(nucleo).or_else(|| encontrar_sessao(&valor)) {
        eventos.push(AgentEvent::SessionStarted(id));
    }

    // Limite tem prioridade sobre erro, para não reportar a mesma falha duas vezes.
    let limite = encontrar_limite(&valor, &tipo);
    let erro = if limite.is_none() {
        encontrar_erro(&valor, &tipo)
    } else {
        None
    };
    if let Some(message) = &limite {
        eventos.push(AgentEvent::Limit {
            message: message.clone(),
        });
    } else if let Some(mensagem) = erro {
        eventos.push(AgentEvent::Error(mensagem));
    }

    // `result` com status diferente de sucesso é erro reportado pela ferramenta.
    if limite.is_none() && !eventos.iter().any(is_erro) {
        if let Some(status) = erro_nao_ok(nucleo) {
            eventos.push(AgentEvent::Error(status));
        }
    }

    if let Some(uso) = encontrar_uso(nucleo).or_else(|| encontrar_uso(&valor)) {
        eventos.push(AgentEvent::Usage(uso));
    }

    // Linhas de erro ou limite não contam como texto da resposta. O `result` final repete o texto
    // já enviado em `text_delta`, então só os deltas viram texto.
    if limite.is_none() && !tipo.contains("error") {
        if let Some(texto) = encontrar_texto(nucleo) {
            eventos.push(AgentEvent::Text(texto));
        }
    }

    eventos
}

/// Status de `result` quando não é sucesso (ex.: "FAILED"). `None` quando não há status ou é sucesso.
fn erro_nao_ok(valor: &Value) -> Option<String> {
    let status = texto_em(valor, "status")?;
    if status.eq_ignore_ascii_case("success") {
        None
    } else {
        Some(format!("agy terminou com status {status}"))
    }
}

fn is_erro(evento: &AgentEvent) -> bool {
    matches!(evento, AgentEvent::Error(_))
}

/// Procura o id da conversa em chaves comuns. SUPOSIÇÃO.
fn encontrar_sessao(valor: &Value) -> Option<String> {
    const CHAVES: [&str; 4] = [
        "conversation_id",
        "conversationId",
        "session_id",
        "sessionId",
    ];
    for chave in CHAVES {
        if let Some(id) = texto_em(valor, chave) {
            return Some(id.to_owned());
        }
    }
    match valor.get("conversation") {
        Some(Value::String(id)) if !id.trim().is_empty() => Some(id.clone()),
        Some(objeto @ Value::Object(_)) => texto_em(objeto, "id").map(str::to_owned),
        _ => None,
    }
}

/// Procura texto da resposta. A ordem de busca é: `text`, `result`, `content` como string e
/// `content` como lista de blocos com `text`. SUPOSIÇÃO.
fn encontrar_texto(valor: &Value) -> Option<String> {
    for chave in ["text", "text_delta", "result"] {
        if let Some(texto) = texto_em(valor, chave) {
            return Some(texto.to_owned());
        }
    }
    match valor.get("content") {
        Some(Value::String(texto)) if !texto.trim().is_empty() => Some(texto.clone()),
        Some(Value::Array(blocos)) => {
            let partes: Vec<&str> = blocos
                .iter()
                .filter_map(|bloco| texto_em(bloco, "text"))
                .collect();
            if partes.is_empty() {
                None
            } else {
                Some(partes.concat())
            }
        }
        _ => None,
    }
}

/// Procura uso de tokens em `usage` ou `token_usage`, com os nomes de campo mais comuns. SUPOSIÇÃO.
fn encontrar_uso(valor: &Value) -> Option<Usage> {
    let uso = valor.get("usage").or_else(|| valor.get("token_usage"))?;
    const PARES: [(&str, &str); 3] = [
        ("input_tokens", "output_tokens"),
        ("prompt_tokens", "completion_tokens"),
        ("promptTokenCount", "candidatesTokenCount"),
    ];
    for (entrada, saida) in PARES {
        let entrada = uso.get(entrada).and_then(Value::as_u64);
        let saida = uso.get(saida).and_then(Value::as_u64);
        if let (Some(input_tokens), Some(output_tokens)) = (entrada, saida) {
            return Some(Usage {
                input_tokens,
                output_tokens,
            });
        }
    }
    None
}

/// Procura mensagem de erro. SUPOSIÇÃO.
fn encontrar_erro(valor: &Value, tipo: &str) -> Option<String> {
    match valor.get("error") {
        Some(Value::String(mensagem)) if !mensagem.trim().is_empty() => Some(mensagem.clone()),
        Some(objeto @ Value::Object(_)) => {
            Some(texto_em(objeto, "message").map_or_else(|| objeto.to_string(), str::to_owned))
        }
        _ if tipo == "error" => Some(
            texto_em(valor, "message")
                .unwrap_or("erro reportado pelo agy")
                .to_owned(),
        ),
        _ => None,
    }
}

/// Detecta aviso de limite de uso ou de cota pelo tipo da linha ou por campos conhecidos. SUPOSIÇÃO.
fn encontrar_limite(valor: &Value, tipo: &str) -> Option<String> {
    let indica_limite = tipo.contains("limit")
        || tipo.contains("quota")
        || valor.get("rate_limit").is_some_and(|v| !v.is_null())
        || valor.get("quota").is_some_and(|v| !v.is_null());
    if !indica_limite {
        return None;
    }
    Some(
        texto_em(valor, "message")
            .or_else(|| texto_em(valor, "error"))
            .unwrap_or("limite de uso atingido")
            .to_owned(),
    )
}

/// Lê uma chave como string não vazia.
fn texto_em<'a>(valor: &'a Value, chave: &str) -> Option<&'a str> {
    valor
        .get(chave)
        .and_then(Value::as_str)
        .filter(|texto| !texto.trim().is_empty())
}

/// Estado acumulado durante a execução, usado para montar o `RunOutcome`.
#[derive(Default)]
struct Acumulador {
    session_id: Option<String>,
    texto: String,
    usage: Usage,
    erro: Option<String>,
    /// Verdadeiro quando chegou ao menos um evento de sessão, texto ou uso.
    recebeu_resultado: bool,
}

impl Acumulador {
    /// Registra o evento. Devolve `false` quando ele não deve ser repassado (sessão repetida).
    fn registrar(&mut self, evento: &AgentEvent) -> bool {
        match evento {
            AgentEvent::SessionStarted(id) => {
                if self.session_id.as_deref() == Some(id.as_str()) {
                    return false;
                }
                self.session_id = Some(id.clone());
                self.recebeu_resultado = true;
            }
            AgentEvent::Text(parte) => {
                // Partes de texto são concatenadas, na ordem em que chegam.
                self.texto.push_str(parte);
                self.recebeu_resultado = true;
            }
            AgentEvent::Usage(uso) => {
                // Uso é parcial ou final: vale sempre o último informado.
                self.usage = *uso;
                self.recebeu_resultado = true;
            }
            AgentEvent::Error(mensagem) => self.erro = Some(mensagem.clone()),
            AgentEvent::Limit { .. } | AgentEvent::ToolUse { .. } => {}
        }
        true
    }

    fn into_outcome(self) -> RunOutcome {
        RunOutcome {
            session_id: self.session_id,
            final_text: self.texto,
            usage: self.usage,
        }
    }
}

/// Decide o resultado final a partir do acumulador e do término do processo.
///
/// - Com resultado reconhecido: devolve o `RunOutcome`, mesmo se o processo terminou com erro.
/// - Sem resultado e com término com erro: `RunError::Failed`.
/// - Sem resultado e com término limpo: `RunError::Protocol`, porque a saída não foi reconhecida.
fn finalizar(acumulador: Acumulador, resultado: ProcessResult) -> Result<RunOutcome, RunError> {
    if acumulador.recebeu_resultado {
        return Ok(acumulador.into_outcome());
    }
    check_status(resultado)?;
    let motivo = acumulador.erro.unwrap_or_else(|| {
        "nenhum resultado reconhecido na saída do agy; o formato stream-json precisa ser validado"
            .to_owned()
    });
    Err(RunError::Protocol(motivo))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    use super::*;

    // FIXTURES ABAIXO SÃO SUPOSIÇÕES sobre o formato do stream-json do agy, não observações reais.

    fn pedido(permissao: PermissionMode, sessao: Option<&str>) -> RunRequest {
        RunRequest {
            tool: Tool::Antigravity,
            model: "claude-sonnet-5-5-medium".to_owned(),
            effort: agork_core::ReasoningEffort::Medium,
            role: "Você é um revisor.".to_owned(),
            skills: vec!["revisao-codigo".to_owned(), "testes".to_owned()],
            permission: permissao,
            prompt: "Revise o módulo".to_owned(),
            working_dir: PathBuf::from("/tmp/projeto"),
            session_id: sessao.map(str::to_owned),
            mcp_servers: Vec::new(),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    fn argumento_apos<'a>(args: &'a [String], nome: &str) -> Option<&'a str> {
        let posicao = args.iter().position(|a| a == nome)?;
        args.get(posicao + 1).map(String::as_str)
    }

    #[test]
    fn modo_de_permissao_e_mapeado() {
        let plano = build_args(&pedido(PermissionMode::Plan, None));
        assert_eq!(argumento_apos(&plano, "--mode"), Some("plan"));

        let edicoes = build_args(&pedido(PermissionMode::AcceptEdits, None));
        assert_eq!(argumento_apos(&edicoes, "--mode"), Some("accept-edits"));

        let auto = build_args(&pedido(PermissionMode::Auto, None));
        assert_eq!(argumento_apos(&auto, "--mode"), Some("auto"));
    }

    #[test]
    fn argumentos_base_sem_permissao_perigosa() {
        let args = build_args(&pedido(PermissionMode::AcceptEdits, None));
        assert_eq!(
            argumento_apos(&args, "--output-format"),
            Some("stream-json")
        );
        assert_eq!(
            argumento_apos(&args, "--model"),
            Some("claude-sonnet-5-5-medium")
        );
        assert!(!args.iter().any(|a| a == "--dangerously-skip-permissions"));
        assert!(!args.iter().any(|a| a == "--conversation"));
    }

    #[test]
    fn retoma_conversa_quando_ha_session_id() {
        let args = build_args(&pedido(PermissionMode::Plan, Some("conv-123")));
        assert_eq!(argumento_apos(&args, "--conversation"), Some("conv-123"));
    }

    #[test]
    fn sessao_vazia_nao_gera_conversation() {
        let args = build_args(&pedido(PermissionMode::Plan, Some("  ")));
        assert!(!args.iter().any(|a| a == "--conversation"));
    }

    #[test]
    fn modelo_vazio_nao_gera_model() {
        let mut req = pedido(PermissionMode::Plan, None);
        req.model = String::new();
        let args = build_args(&req);
        assert!(!args.iter().any(|a| a == "--model"));
    }

    #[test]
    fn prompt_leva_papel_skills_e_tarefa() {
        let args = build_args(&pedido(PermissionMode::Plan, None));
        let prompt = argumento_apos(&args, "-p").unwrap_or_default();
        assert!(prompt.contains("Você é um revisor."));
        assert!(prompt.contains("revisao-codigo, testes"));
        assert!(prompt.ends_with("Revise o módulo"));
    }

    #[test]
    fn linha_de_sessao_e_texto() {
        let eventos = parse_line(r#"{"type":"message","conversation_id":"conv-123","text":"Olá"}"#);
        assert_eq!(
            eventos,
            vec![
                AgentEvent::SessionStarted("conv-123".to_owned()),
                AgentEvent::Text("Olá".to_owned()),
            ]
        );
    }

    #[test]
    fn linha_de_uso_de_tokens() {
        let eventos =
            parse_line(r#"{"type":"usage","usage":{"input_tokens":10,"output_tokens":5}}"#);
        assert_eq!(
            eventos,
            vec![AgentEvent::Usage(Usage {
                input_tokens: 10,
                output_tokens: 5
            })]
        );
    }

    #[test]
    fn linha_de_erro() {
        let eventos = parse_line(r#"{"type":"error","error":"falhou"}"#);
        assert_eq!(eventos, vec![AgentEvent::Error("falhou".to_owned())]);
    }

    #[test]
    fn linha_de_limite_nao_vira_erro_nem_texto() {
        let eventos = parse_line(r#"{"type":"rate_limit","message":"cota diária esgotada"}"#);
        assert_eq!(
            eventos,
            vec![AgentEvent::Limit {
                message: "cota diária esgotada".to_owned()
            }]
        );
    }

    #[test]
    fn blocos_de_conteudo_concatenam_so_os_textos() {
        let linha = r#"{"type":"assistant","content":[{"type":"text","text":"parte 1"},{"type":"tool_use","name":"ler"},{"type":"text","text":" parte 2"}]}"#;
        assert_eq!(
            parse_line(linha),
            vec![AgentEvent::Text("parte 1 parte 2".to_owned())]
        );
    }

    #[test]
    fn linha_desconhecida_e_ignorada() {
        assert!(parse_line(r#"{"type":"heartbeat","seq":3}"#).is_empty());
    }

    #[test]
    fn linhas_invalidas_nao_causam_panico() {
        for linha in [
            "",
            "   ",
            "não é json",
            "{\"text\":",
            "[1,2]",
            "null",
            "42",
            "\"só string\"",
        ] {
            assert!(parse_line(linha).is_empty(), "linha: {linha:?}");
        }
    }

    #[test]
    fn sessao_repetida_nao_e_repassada() {
        let mut acumulador = Acumulador::default();
        let primeira = AgentEvent::SessionStarted("conv-1".to_owned());
        assert!(acumulador.registrar(&primeira));
        assert!(!acumulador.registrar(&primeira));
    }

    #[cfg(unix)]
    fn status(codigo_bruto: i32) -> std::process::ExitStatus {
        std::os::unix::process::ExitStatusExt::from_raw(codigo_bruto)
    }

    #[cfg(unix)]
    #[test]
    fn sem_resultado_e_com_erro_vira_failed() {
        let resultado = ProcessResult {
            status: status(1 << 8),
            stderr: "boom".to_owned(),
        };
        let erro = finalizar(Acumulador::default(), resultado);
        assert!(matches!(erro, Err(RunError::Failed { code: Some(1), .. })));
    }

    #[cfg(unix)]
    #[test]
    fn sem_resultado_e_com_termino_limpo_vira_protocol() {
        let resultado = ProcessResult {
            status: status(0),
            stderr: String::new(),
        };
        let erro = finalizar(Acumulador::default(), resultado);
        assert!(matches!(erro, Err(RunError::Protocol(_))));
    }

    #[cfg(unix)]
    #[test]
    fn com_resultado_devolve_outcome_mesmo_com_erro_de_processo() {
        let mut acumulador = Acumulador::default();
        acumulador.registrar(&AgentEvent::SessionStarted("conv-9".to_owned()));
        acumulador.registrar(&AgentEvent::Text("resposta".to_owned()));
        acumulador.registrar(&AgentEvent::Usage(Usage {
            input_tokens: 3,
            output_tokens: 4,
        }));
        let resultado = ProcessResult {
            status: status(1 << 8),
            stderr: String::new(),
        };

        let outcome = finalizar(acumulador, resultado);
        assert_eq!(
            outcome.ok(),
            Some(RunOutcome {
                session_id: Some("conv-9".to_owned()),
                final_text: "resposta".to_owned(),
                usage: Usage {
                    input_tokens: 3,
                    output_tokens: 4
                },
            })
        );
    }

    #[test]
    fn saida_real_do_agy_vira_resultado() {
        // Fixture capturada de `agy -p "Responda apenas: ok" --output-format stream-json --mode plan`.
        let saida = include_str!("../tests/fixtures/antigravity_real_ok.jsonl");
        let mut acumulador = Acumulador::default();
        for linha in saida.lines() {
            for evento in parse_line(linha) {
                acumulador.registrar(&evento);
            }
        }
        let resultado = acumulador.into_outcome();
        assert_eq!(resultado.final_text.trim(), "ok");
        assert!(resultado.session_id.is_some());
    }
}
