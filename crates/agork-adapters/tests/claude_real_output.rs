//! Valida o parser do Claude Code contra uma saída real capturada (`claude -p ... --output-format
//! stream-json --verbose --permission-mode plan`, prompt "Responda apenas: ok").

use agork_adapters::claude::Acumulador;

#[test]
fn saida_real_do_claude_vira_resultado_com_sessao_e_texto() {
    let saida = include_str!("fixtures/claude_real_plan_ok.jsonl");
    let mut acumulador = Acumulador::default();
    for linha in saida.lines() {
        acumulador.receber(linha);
    }
    assert!(acumulador.erro_final().is_none());
    let resultado = acumulador.into_outcome().expect("evento result presente");
    assert_eq!(resultado.final_text, "ok");
    assert_eq!(
        resultado.session_id.as_deref(),
        Some("d17fd5e9-e164-44df-9490-d17b2087ca8c")
    );
}
