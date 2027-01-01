//! Plugin do Jira Cloud pelo servidor MCP da Atlassian: login OAuth 2.1 no navegador,
//! tickets do usuário e o servidor MCP entregue aos agentes.
//!
//! O login segue a descoberta do MCP (metadados do recurso e do servidor de autorização),
//! com registro dinâmico do cliente e PKCE num endereço de retorno local. O token fica no
//! mesmo arquivo 0600 das chaves de API.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agork_adapters::mcp_client::HttpMcpConnection;
use agork_core::McpServerConfig;
use agork_store::{delete_api_key, get_api_key, set_api_key};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::erro::ErroApp;

const CONTA: &str = "jira-oauth";
const URL_MCP: &str = "https://mcp.atlassian.com/v2/mcp";
const ESPERA_DO_LOGIN: Duration = Duration::from_secs(300);
/// Renova o token quando faltar menos que isto, para durar uma execução de agente.
const FOLGA_SEGUNDOS: u64 = 30 * 60;

static CANCELAR: AtomicBool = AtomicBool::new(false);
/// O refresh token é de uso único em alguns servidores: uma renovação por vez.
static RENOVACAO: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Sessao {
    server_url: String,
    access_token: String,
    refresh_token: Option<String>,
    /// Segundos desde 1970.
    expires_at: u64,
    client_id: String,
    client_secret: Option<String>,
    token_endpoint: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JiraTicketDto {
    pub key: String,
    pub summary: String,
    pub status: String,
    pub url: String,
}

fn erro(mensagem: impl Into<String>) -> ErroApp {
    ErroApp::new("jira", mensagem)
}

fn url_do_servidor() -> String {
    std::env::var("AGORK_JIRA_MCP_URL").unwrap_or_else(|_| URL_MCP.to_string())
}

fn agora() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

fn ler_sessao() -> Option<Sessao> {
    serde_json::from_str(&get_api_key(CONTA).ok()?).ok()
}

fn gravar_sessao(sessao: &Sessao) -> Result<(), ErroApp> {
    let json = serde_json::to_string(sessao).map_err(ErroApp::interno)?;
    set_api_key(CONTA, &json).map_err(ErroApp::interno)
}

fn aleatorio() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

fn desafio_pkce(verificador: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verificador.as_bytes()))
}

fn cliente() -> Result<reqwest::blocking::Client, ErroApp> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(ErroApp::interno)
}

/// O endereço usado no login tem de ser HTTPS (ou local, nos testes).
fn endereco_seguro(endereco: &str) -> Result<Url, ErroApp> {
    let url = Url::parse(endereco).map_err(|_| erro("endereço de login inválido"))?;
    let local = matches!(url.host_str(), Some("127.0.0.1" | "localhost"));
    if url.scheme() == "https" || (url.scheme() == "http" && local) {
        Ok(url)
    } else {
        Err(erro("o servidor de login do Jira não usa HTTPS"))
    }
}

fn buscar_json(client: &reqwest::blocking::Client, url: &str) -> Option<Value> {
    let resposta = client.get(url).send().ok()?;
    if !resposta.status().is_success() {
        return None;
    }
    serde_json::from_str(&resposta.text().ok()?).ok()
}

/// `https://host/caminho` vira `https://host/.well-known/<nome>/caminho` e, sem o caminho,
/// `https://host/.well-known/<nome>`.
fn enderecos_bem_conhecidos(base: &Url, nome: &str) -> Vec<String> {
    let origem = base.origin().ascii_serialization();
    let caminho = base.path().trim_end_matches('/');
    let raiz = format!("{origem}/.well-known/{nome}");
    if caminho.is_empty() {
        vec![raiz]
    } else {
        vec![format!("{raiz}{caminho}"), raiz]
    }
}

struct Autorizacao {
    authorization_endpoint: String,
    token_endpoint: String,
    registration_endpoint: String,
}

fn descobrir(client: &reqwest::blocking::Client, servidor: &str) -> Result<Autorizacao, ErroApp> {
    let servidor = endereco_seguro(servidor)?;
    let emissor = enderecos_bem_conhecidos(&servidor, "oauth-protected-resource")
        .iter()
        .find_map(|url| buscar_json(client, url))
        .and_then(|meta| {
            meta["authorization_servers"][0]
                .as_str()
                .map(str::to_string)
        })
        .unwrap_or_else(|| servidor.origin().ascii_serialization());
    let emissor = endereco_seguro(&emissor)?;
    let meta = ["oauth-authorization-server", "openid-configuration"]
        .iter()
        .flat_map(|nome| enderecos_bem_conhecidos(&emissor, nome))
        .find_map(|url| buscar_json(client, &url))
        .ok_or_else(|| erro("o servidor do Jira não informou como fazer o login"))?;
    let campo = |nome: &str| -> Result<String, ErroApp> {
        let valor = meta[nome]
            .as_str()
            .ok_or_else(|| erro(format!("o servidor de login não informou {nome}")))?;
        endereco_seguro(valor)?;
        Ok(valor.to_string())
    };
    Ok(Autorizacao {
        authorization_endpoint: campo("authorization_endpoint")?,
        token_endpoint: campo("token_endpoint")?,
        registration_endpoint: campo("registration_endpoint")?,
    })
}

fn pedir_token(
    client: &reqwest::blocking::Client,
    endpoint: &str,
    campos: &[(&str, &str)],
) -> Result<Value, ErroApp> {
    let resposta = client
        .post(endpoint)
        .header("Accept", "application/json")
        .form(campos)
        .send()
        .map_err(|e| erro(format!("erro ao falar com o login do Jira: {e}")))?;
    let status = resposta.status();
    let corpo: Value =
        serde_json::from_str(&resposta.text().unwrap_or_default()).unwrap_or_default();
    if !status.is_success() || corpo["access_token"].as_str().is_none() {
        let detalhe = corpo["error_description"]
            .as_str()
            .or_else(|| corpo["error"].as_str())
            .unwrap_or("resposta sem token");
        return Err(erro(format!(
            "o Jira recusou o login (HTTP {}): {detalhe}",
            status.as_u16()
        )));
    }
    Ok(corpo)
}

fn aplicar_token(sessao: &mut Sessao, token: &Value) {
    sessao.access_token = token["access_token"].as_str().unwrap_or_default().into();
    if let Some(refresh) = token["refresh_token"].as_str() {
        sessao.refresh_token = Some(refresh.into());
    }
    sessao.expires_at = agora() + token["expires_in"].as_u64().unwrap_or(3600);
}

const PAGINA_DE_RETORNO: &str = "<!doctype html><meta charset=utf-8><title>Agork</title>\
<p style=\"font-family:sans-serif;margin:3em\">Login recebido. Pode fechar esta aba e voltar ao Agork.</p>";

/// Espera o navegador voltar em `/callback` e devolve o código de autorização.
fn esperar_retorno(listener: &TcpListener, estado: &str) -> Result<String, ErroApp> {
    listener.set_nonblocking(true).map_err(ErroApp::interno)?;
    let limite = Instant::now() + ESPERA_DO_LOGIN;
    while Instant::now() < limite {
        if CANCELAR.load(Ordering::SeqCst) {
            return Err(erro("login cancelado"));
        }
        let Ok((mut conexao, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(150));
            continue;
        };
        conexao.set_nonblocking(false).map_err(ErroApp::interno)?;
        let _ = conexao.set_read_timeout(Some(Duration::from_secs(5)));
        let mut linha = String::new();
        if BufReader::new(&conexao).read_line(&mut linha).is_err() {
            continue;
        }
        let alvo = linha.split_whitespace().nth(1).unwrap_or_default();
        let Ok(url) = Url::parse(&format!("http://127.0.0.1{alvo}")) else {
            continue;
        };
        let parametros: BTreeMap<_, _> = url.query_pairs().into_owned().collect();
        // Só aceita o retorno deste login; outros pedidos (favicon, outra aba) são ignorados.
        if url.path() != "/callback" || parametros.get("state").map(String::as_str) != Some(estado)
        {
            let _ = conexao.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
            continue;
        }
        let _ = write!(
            conexao,
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{PAGINA_DE_RETORNO}",
            PAGINA_DE_RETORNO.len()
        );
        return parametros.get("code").cloned().ok_or_else(|| {
            erro(format!(
                "o login não foi autorizado: {}",
                parametros
                    .get("error")
                    .map(String::as_str)
                    .unwrap_or("sem código")
            ))
        });
    }
    Err(erro("o login não foi concluído em 5 minutos"))
}

/// Login completo. `abrir` recebe o endereço a mostrar no navegador.
fn entrar(servidor: &str, abrir: impl FnOnce(&str) -> Result<(), ErroApp>) -> Result<(), ErroApp> {
    CANCELAR.store(false, Ordering::SeqCst);
    let client = cliente()?;
    let autorizacao = descobrir(&client, servidor)?;
    let listener = TcpListener::bind("127.0.0.1:0").map_err(ErroApp::interno)?;
    let porta = listener.local_addr().map_err(ErroApp::interno)?.port();
    let retorno = format!("http://127.0.0.1:{porta}/callback");

    let registro = client
        .post(&autorizacao.registration_endpoint)
        .header("Content-Type", "application/json")
        .body(
            json!({
                "client_name": "Agork",
                "redirect_uris": [retorno],
                "grant_types": ["authorization_code", "refresh_token"],
                "response_types": ["code"],
                "token_endpoint_auth_method": "none",
            })
            .to_string(),
        )
        .send()
        .map_err(|e| erro(format!("erro ao registrar o Agork no Jira: {e}")))?;
    let status = registro.status().as_u16();
    let registro: Value =
        serde_json::from_str(&registro.text().unwrap_or_default()).unwrap_or_default();
    let client_id = registro["client_id"].as_str().ok_or_else(|| {
        erro(format!(
            "o Jira não aceitou registrar o Agork (HTTP {status}). Um administrador da Atlassian pode precisar liberar o endereço http://127.0.0.1 no MCP da organização."
        ))
    })?;
    let client_secret = registro["client_secret"].as_str().map(str::to_string);

    let verificador = aleatorio();
    let estado = aleatorio();
    let mut url = endereco_seguro(&autorizacao.authorization_endpoint)?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", &retorno)
        .append_pair("state", &estado)
        .append_pair("code_challenge", &desafio_pkce(&verificador))
        .append_pair("code_challenge_method", "S256")
        .append_pair("resource", servidor);
    abrir(url.as_str())?;
    let codigo = esperar_retorno(&listener, &estado)?;

    let mut campos = vec![
        ("grant_type", "authorization_code"),
        ("code", codigo.as_str()),
        ("redirect_uri", retorno.as_str()),
        ("client_id", client_id),
        ("code_verifier", verificador.as_str()),
        ("resource", servidor),
    ];
    if let Some(segredo) = client_secret.as_deref() {
        campos.push(("client_secret", segredo));
    }
    let token = pedir_token(&client, &autorizacao.token_endpoint, &campos)?;
    let mut sessao = Sessao {
        server_url: servidor.to_string(),
        access_token: String::new(),
        refresh_token: None,
        expires_at: 0,
        client_id: client_id.to_string(),
        client_secret,
        token_endpoint: autorizacao.token_endpoint,
    };
    aplicar_token(&mut sessao, &token);
    gravar_sessao(&sessao)
}

/// Sessão com token válido, renovando se preciso.
fn sessao_valida() -> Result<Sessao, ErroApp> {
    let _renovando = RENOVACAO
        .lock()
        .map_err(|_| erro("login do Jira ocupado"))?;
    let mut sessao = ler_sessao().ok_or_else(|| erro("o Jira não está conectado"))?;
    if sessao.expires_at > agora() + FOLGA_SEGUNDOS {
        return Ok(sessao);
    }
    let Some(refresh) = sessao.refresh_token.clone() else {
        if sessao.expires_at > agora() + 60 {
            return Ok(sessao);
        }
        return Err(erro("o login do Jira expirou; conecte novamente"));
    };
    let mut campos = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh.as_str()),
        ("client_id", sessao.client_id.as_str()),
        ("resource", sessao.server_url.as_str()),
    ];
    if let Some(segredo) = sessao.client_secret.as_deref() {
        campos.push(("client_secret", segredo));
    }
    match pedir_token(&cliente()?, &sessao.token_endpoint, &campos) {
        Ok(token) => {
            aplicar_token(&mut sessao, &token);
            gravar_sessao(&sessao)?;
            Ok(sessao)
        }
        // Sem rede, o token atual ainda serve enquanto não vencer.
        Err(_) if sessao.expires_at > agora() + 60 => Ok(sessao),
        Err(falha) => Err(falha),
    }
}

fn servidor_mcp(sessao: &Sessao) -> McpServerConfig {
    McpServerConfig {
        id: "agork-jira".into(),
        name: "jira".into(),
        transport: "http".into(),
        command: None,
        args: Vec::new(),
        env: BTreeMap::new(),
        headers: BTreeMap::from([(
            "Authorization".to_string(),
            format!("Bearer {}", sessao.access_token),
        )]),
        env_secret_bindings: BTreeMap::new(),
        header_secret_bindings: BTreeMap::new(),
        project_secret_bindings: BTreeMap::new(),
        url: Some(sessao.server_url.clone()),
        enabled_globally: true,
        project_roots: Vec::new(),
    }
}

/// Servidor MCP do Jira para uma execução de agente, com o token. `None` sem login válido.
///
/// Chamado na thread da janela: só usa a rede se o token já venceu. Em uso normal a
/// atualização dos tickets renova antes disso.
pub fn servidor_para_agentes() -> Option<McpServerConfig> {
    let sessao = ler_sessao()?;
    if sessao.expires_at > agora() + 60 {
        return Some(servidor_mcp(&sessao));
    }
    // Thread à parte: o cliente HTTP bloqueante não roda dentro de um runtime assíncrono.
    std::thread::spawn(sessao_valida)
        .join()
        .ok()?
        .ok()
        .map(|sessao| servidor_mcp(&sessao))
}

/// Primeiro objeto (em profundidade) que satisfaz o filtro, e todos os irmãos dele.
fn coletar<'a>(valor: &'a Value, serve: &dyn Fn(&Value) -> bool, saida: &mut Vec<&'a Value>) {
    if serve(valor) {
        saida.push(valor);
        return;
    }
    match valor {
        Value::Array(itens) => itens.iter().for_each(|item| coletar(item, serve, saida)),
        Value::Object(campos) => campos.values().for_each(|item| coletar(item, serve, saida)),
        _ => {}
    }
}

/// Sites Atlassian acessíveis: `(cloudId, endereço)`.
fn ler_sites(resposta: &str) -> Vec<(String, String)> {
    let valor: Value = serde_json::from_str(resposta).unwrap_or_default();
    let mut achados = Vec::new();
    coletar(
        &valor,
        &|v| v["id"].is_string() && v["url"].is_string(),
        &mut achados,
    );
    let mut sites: Vec<(String, String)> = achados
        .iter()
        .map(|v| {
            (
                v["id"].as_str().unwrap_or_default().to_string(),
                v["url"]
                    .as_str()
                    .unwrap_or_default()
                    .trim_end_matches('/')
                    .to_string(),
            )
        })
        .collect();
    // O mesmo site aparece uma vez por produto (Jira, Confluence).
    sites.sort();
    sites.dedup_by(|a, b| a.0 == b.0);
    sites
}

fn ler_tickets(resposta: &str, site: &str) -> Vec<JiraTicketDto> {
    let valor: Value = serde_json::from_str(resposta).unwrap_or_default();
    let mut achados = Vec::new();
    coletar(
        &valor,
        &|v| {
            v["key"].as_str().is_some_and(|k| k.contains('-'))
                && (v["fields"]["summary"].is_string() || v["summary"].is_string())
        },
        &mut achados,
    );
    achados
        .iter()
        .map(|issue| {
            let campos = if issue["fields"].is_object() {
                &issue["fields"]
            } else {
                issue
            };
            let key = issue["key"].as_str().unwrap_or_default().to_string();
            JiraTicketDto {
                summary: campos["summary"].as_str().unwrap_or_default().to_string(),
                status: campos["status"]["name"]
                    .as_str()
                    .or_else(|| campos["status"].as_str())
                    .unwrap_or_default()
                    .to_string(),
                url: format!("{site}/browse/{key}"),
                key,
            }
        })
        .collect()
}

fn listar(sessao: &Sessao) -> Result<Vec<JiraTicketDto>, ErroApp> {
    let mut mcp = HttpMcpConnection::connect(&servidor_mcp(sessao)).map_err(erro)?;
    let sites = ler_sites(
        &mcp.call_tool("getAccessibleAtlassianResources", &json!({}))
            .map_err(erro)?,
    );
    if sites.is_empty() {
        return Err(erro("a conta não tem acesso a nenhum site do Jira"));
    }
    let mut tickets = Vec::new();
    let mut falha = None;
    for (cloud_id, site) in &sites {
        let resposta = mcp.call_tool(
            "searchJiraIssuesUsingJql",
            &json!({
                "cloudId": cloud_id,
                "jql": "assignee = currentUser() AND statusCategory != Done ORDER BY updated DESC",
                "maxResults": 30,
            }),
        );
        match resposta {
            Ok(texto) => tickets.extend(ler_tickets(&texto, site)),
            // Um site só com Confluence não pode esconder os tickets dos outros.
            Err(e) => falha = Some(e),
        }
    }
    match falha {
        Some(e) if tickets.is_empty() => Err(erro(e)),
        _ => Ok(tickets),
    }
}

async fn fora_da_janela<T: Send + 'static>(
    tarefa: impl FnOnce() -> Result<T, ErroApp> + Send + 'static,
) -> Result<T, ErroApp> {
    tauri::async_runtime::spawn_blocking(tarefa)
        .await
        .map_err(ErroApp::interno)?
}

#[tauri::command]
pub fn jira_connected() -> bool {
    ler_sessao().is_some()
}

#[tauri::command]
pub async fn jira_connect() -> Result<(), ErroApp> {
    fora_da_janela(|| {
        entrar(&url_do_servidor(), |url| {
            tauri::async_runtime::block_on(crate::commands::open_external_url(url.to_string()))
        })
    })
    .await
}

#[tauri::command]
pub fn jira_cancel_connect() {
    CANCELAR.store(true, Ordering::SeqCst);
}

#[tauri::command]
pub fn jira_disconnect() -> Result<(), ErroApp> {
    delete_api_key(CONTA).map_err(ErroApp::interno)
}

#[tauri::command]
pub async fn jira_tickets() -> Result<Vec<JiraTicketDto>, ErroApp> {
    fora_da_janela(|| listar(&sessao_valida()?)).await
}

#[cfg(test)]
#[path = "jira_testes.rs"]
mod testes;
