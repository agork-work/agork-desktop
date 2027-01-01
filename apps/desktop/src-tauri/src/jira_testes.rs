//! Testa o login, a renovação e a leitura dos tickets contra um Atlassian simulado.

use super::*;
use std::io::Read;
use std::sync::{Arc, Mutex as StdMutex};

/// Servidor HTTP mínimo que faz o papel do login e do MCP.
fn simulado(pedidos: Arc<StdMutex<Vec<String>>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let endereco = base.clone();
    std::thread::spawn(move || {
        for conexao in listener.incoming() {
            let mut conexao = conexao.unwrap();
            let mut leitor = BufReader::new(conexao.try_clone().unwrap());
            let mut primeira = String::new();
            leitor.read_line(&mut primeira).unwrap();
            let mut tamanho = 0;
            let mut autorizacao = String::new();
            loop {
                let mut linha = String::new();
                leitor.read_line(&mut linha).unwrap();
                let minuscula = linha.to_lowercase();
                if let Some(v) = minuscula.strip_prefix("content-length:") {
                    tamanho = v.trim().parse().unwrap();
                }
                if minuscula.starts_with("authorization:") {
                    autorizacao = linha.trim().to_string();
                }
                if linha.trim().is_empty() {
                    break;
                }
            }
            let mut corpo = vec![0; tamanho];
            leitor.read_exact(&mut corpo).unwrap();
            let corpo = String::from_utf8(corpo).unwrap();
            let caminho = primeira
                .split_whitespace()
                .nth(1)
                .unwrap_or_default()
                .to_string();
            pedidos
                .lock()
                .unwrap()
                .push(format!("{caminho} {autorizacao} {corpo}"));
            let pedido: Value = serde_json::from_str(&corpo).unwrap_or_default();
            let mut tipo = "application/json";
            let (status, resposta) = if caminho.starts_with("/.well-known/oauth-protected-resource")
            {
                (
                    "200 OK",
                    json!({ "authorization_servers": [endereco] }).to_string(),
                )
            } else if caminho.starts_with("/.well-known/oauth-authorization-server") {
                (
                    "200 OK",
                    json!({
                        "authorization_endpoint": format!("{endereco}/authorize"),
                        "token_endpoint": format!("{endereco}/token"),
                        "registration_endpoint": format!("{endereco}/register"),
                    })
                    .to_string(),
                )
            } else if caminho == "/register" {
                ("201 Created", json!({ "client_id": "cli-1" }).to_string())
            } else if caminho == "/token" && corpo.contains("grant_type=refresh_token") {
                (
                    "200 OK",
                    json!({ "access_token": "novo", "expires_in": 3600 }).to_string(),
                )
            } else if caminho == "/token" {
                (
                    "200 OK",
                    json!({ "access_token": "a1", "refresh_token": "r1", "expires_in": 10 })
                        .to_string(),
                )
            } else if pedido.get("id").is_none() {
                ("202 Accepted", String::new())
            } else {
                let texto = match pedido["params"]["name"].as_str() {
                    Some("getAccessibleAtlassianResources") => json!([
                        { "id": "nuvem", "url": "https://acme.atlassian.net" }
                    ]),
                    _ => json!({ "issues": { "nodes": [
                        { "key": "OPS-7", "fields": { "summary": "Trocar segredo", "status": { "name": "Em andamento" } } }
                    ] } }),
                };
                let resultado = json!({ "jsonrpc": "2.0", "id": pedido["id"],
                    "result": { "content": [{ "type": "text", "text": texto.to_string() }] } });
                tipo = "text/event-stream";
                ("200 OK", format!("event: message\ndata: {resultado}\n\n"))
            };
            write!(
                conexao,
                "HTTP/1.1 {status}\r\nContent-Type: {tipo}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resposta}",
                resposta.len()
            )
            .unwrap();
        }
    });
    base
}

#[test]
fn login_renovacao_e_tickets() {
    let _segredos = crate::github::SEGREDOS_DE_TESTE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let arquivo = std::env::temp_dir().join(format!("agork-jira-{}.json", std::process::id()));
    std::env::set_var("AGORK_SECRETS_PATH", &arquivo);
    let pedidos = Arc::new(StdMutex::new(Vec::new()));
    let base = simulado(Arc::clone(&pedidos));
    let servidor = format!("{base}/v2/mcp");

    // O "navegador" confere o pedido e volta para o endereço local com o código.
    entrar(&servidor, |url| {
        let url = Url::parse(url).unwrap();
        let p: BTreeMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(p["client_id"], "cli-1");
        assert_eq!(p["code_challenge_method"], "S256");
        let retorno = format!("{}?code=abc&state={}", p["redirect_uri"], p["state"]);
        std::thread::spawn(move || reqwest::blocking::get(retorno).unwrap());
        Ok(())
    })
    .unwrap();

    // O primeiro token vence em 10 s: a próxima leitura já renova e guarda o refresh antigo.
    let sessao = sessao_valida().unwrap();
    assert_eq!(sessao.access_token, "novo");
    assert_eq!(sessao.refresh_token.as_deref(), Some("r1"));

    let tickets = listar(&sessao).unwrap();
    assert_eq!(
        tickets,
        vec![JiraTicketDto {
            key: "OPS-7".into(),
            summary: "Trocar segredo".into(),
            status: "Em andamento".into(),
            url: "https://acme.atlassian.net/browse/OPS-7".into(),
        }]
    );
    let pedidos = pedidos.lock().unwrap();
    assert!(pedidos.iter().any(|p| p.contains("code_verifier=")));
    assert!(pedidos
        .iter()
        .any(|p| p.starts_with("/v2/mcp") && p.to_lowercase().contains("bearer novo")));

    delete_api_key(CONTA).unwrap();
    assert!(servidor_para_agentes().is_none());
    let _ = std::fs::remove_file(arquivo);
    std::env::remove_var("AGORK_SECRETS_PATH");
}

#[test]
fn pkce_e_sha256_em_base64url() {
    assert_eq!(
        desafio_pkce("dBjftJeZ4CVP-mB92K27uhbnxIfixvIUGWBYXzS9qOs"),
        "tOKmMB0AQkOY7gEBjmcPUVUUIXpccplvmRre9w3SjqU"
    );
}

#[test]
fn login_so_por_https() {
    assert!(endereco_seguro("http://jira.exemplo.com/token").is_err());
    assert!(endereco_seguro("https://auth.atlassian.com/token").is_ok());
}
