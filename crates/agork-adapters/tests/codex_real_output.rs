//! Valida o parser do Codex contra uma saída real (`codex exec --json --sandbox read-only -- "Responda
//! apenas: ok"`). A saída traz avisos de configuração como itens do tipo `error`, que não são falha.

use agork_adapters::codex::{parse_line, Accumulator};

#[test]
fn saida_real_do_codex_vira_resultado_mesmo_com_avisos() {
    let saida = include_str!("fixtures/codex_real_ok.jsonl");
    let mut acumulador = Accumulator::default();
    for linha in saida.lines() {
        for evento in parse_line(linha) {
            acumulador.registrar(&evento);
        }
    }
    let resultado = acumulador
        .concluir(Some(0), String::new())
        .expect("resultado presente apesar dos avisos");
    assert_eq!(resultado.final_text, "ok");
    assert!(resultado.session_id.is_some());
}
