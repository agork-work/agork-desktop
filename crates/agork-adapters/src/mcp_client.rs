//! Cliente MCP (JSON-RPC 2.0 por `stdio` ou HTTP) do `OpenAiCompatibleRunner` e do app.
//!
//! Sobe os servidores MCP configurados, descobre ferramentas via `tools/list`,
//! converte os schemas para o formato `tools` do OpenAI Chat Completions e
//! encaminha `tools/call` durante o loop do agente.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Mutex, OnceLock};

use agork_core::McpServerConfig;
use serde_json::{json, Value};

struct StdioMcpConnection {
    server_name: String,
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    stderr: Option<ChildStderr>,
    next_id: u64,
}

impl StdioMcpConnection {
    fn spawn(
        server: &McpServerConfig,
        working_dir: &Path,
        extra_env: &BTreeMap<String, String>,
    ) -> Result<Self, String> {
        let program = server
            .command
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("servidor MCP '{}' sem comando", server.name))?;

        let resolved_program =
            crate::process::find_executable(program, agork_core::Tool::OpenAiCompatible)
                .unwrap_or_else(|_| std::path::PathBuf::from(program));

        let mut cmd = Command::new(&resolved_program);
        cmd.args(&server.args)
            .current_dir(working_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        if let Some(parent) = resolved_program.parent() {
            let current_path = std::env::var_os("PATH").unwrap_or_default();
            let mut paths = vec![parent.to_path_buf()];
            paths.extend(std::env::split_paths(&current_path));
            #[cfg(unix)]
            for sys_dir in ["/usr/local/bin", "/opt/homebrew/bin", "/usr/bin", "/bin"] {
                let p = std::path::PathBuf::from(sys_dir);
                if !paths.contains(&p) {
                    paths.push(p);
                }
            }
            if let Ok(joined) = std::env::join_paths(paths) {
                cmd.env("PATH", joined);
            }
        }

        for (k, v) in extra_env {
            cmd.env(k, v);
        }
        for (k, v) in &server.env {
            cmd.env(k, v);
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("falha ao iniciar MCP '{}' ({program}): {e}", server.name))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| format!("stdin indisponível no MCP '{}'", server.name))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| format!("stdout indisponível no MCP '{}'", server.name))?;
        let stderr = child.stderr.take();

        let mut conn = Self {
            server_name: server.name.clone(),
            child,
            stdin,
            stdout: BufReader::new(stdout),
            stderr,
            next_id: 1,
        };
        conn.initialize()?;
        Ok(conn)
    }

    fn send_json(&mut self, msg: &Value) -> Result<(), String> {
        let line = serde_json::to_string(msg).map_err(|e| e.to_string())?;
        self.stdin
            .write_all(line.as_bytes())
            .and_then(|_| self.stdin.write_all(b"\n"))
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("erro ao escrever no MCP '{}': {e}", self.server_name))
    }

    fn rpc_call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        self.send_json(&req)?;

        let mut line = String::new();
        loop {
            line.clear();
            let n = self
                .stdout
                .read_line(&mut line)
                .map_err(|e| format!("erro ao ler do MCP '{}': {e}", self.server_name))?;
            if n == 0 {
                let mut err_text = String::new();
                if let Some(mut se) = self.stderr.take() {
                    let _ = se.read_to_string(&mut err_text);
                }
                let detail = err_text.trim();
                return Err(if detail.is_empty() {
                    format!(
                        "conexão encerrada pelo MCP '{}' aguardando '{method}'",
                        self.server_name
                    )
                } else {
                    format!(
                        "conexão encerrada pelo MCP '{}' aguardando '{method}': {}",
                        self.server_name,
                        detail.chars().take(400).collect::<String>()
                    )
                });
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(parsed) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            if parsed.get("id").and_then(Value::as_u64) != Some(id) {
                continue;
            }
            if let Some(err) = parsed.get("error") {
                return Err(format!("erro MCP '{}': {err}", self.server_name));
            }
            return Ok(parsed.get("result").cloned().unwrap_or(Value::Null));
        }
    }

    fn initialize(&mut self) -> Result<(), String> {
        let _ = self.rpc_call(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {
                    "name": "agork",
                    "version": "0.1.0"
                }
            }),
        )?;
        let _ = self.send_json(&json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized",
        }));
        Ok(())
    }

    fn list_tools(&mut self) -> Result<Vec<Value>, String> {
        let result = self.rpc_call("tools/list", json!({}))?;
        Ok(result
            .get("tools")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default())
    }

    fn call_tool(&mut self, tool_name: &str, arguments: &Value) -> Result<String, String> {
        let result = self.rpc_call(
            "tools/call",
            json!({
                "name": tool_name,
                "arguments": arguments,
            }),
        )?;
        Ok(texto_do_resultado(result))
    }
}

impl Drop for StdioMcpConnection {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Texto de um resultado de `tools/call`.
fn texto_do_resultado(result: Value) -> String {
    if let Some(content) = result.get("content").and_then(Value::as_array) {
        let texts: Vec<String> = content
            .iter()
            .filter_map(|item| {
                item.get("text")
                    .and_then(Value::as_str)
                    .map(ToString::to_string)
                    .or_else(|| Some(item.to_string()))
            })
            .collect();
        if !texts.is_empty() {
            return texts.join("\n");
        }
    }
    result.to_string()
}

const VERSAO_HTTP: &str = "2025-06-18";

/// Conexão MCP por HTTP (transporte "streamable HTTP"): cada chamada é um POST, respondido
/// em JSON ou num fluxo SSE.
pub struct HttpMcpConnection {
    server_name: String,
    url: String,
    headers: BTreeMap<String, String>,
    client: reqwest::blocking::Client,
    session: Option<String>,
    next_id: u64,
}

impl HttpMcpConnection {
    pub fn connect(server: &McpServerConfig) -> Result<Self, String> {
        let url = server
            .url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("servidor MCP '{}' sem URL", server.name))?;
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(90))
            .build()
            .map_err(|e| e.to_string())?;
        let mut conn = Self {
            server_name: server.name.clone(),
            url: url.to_string(),
            headers: server.headers.clone(),
            client,
            session: None,
            next_id: 1,
        };
        conn.rpc_call(
            "initialize",
            json!({
                "protocolVersion": VERSAO_HTTP,
                "capabilities": {},
                "clientInfo": { "name": "agork", "version": "0.1.0" }
            }),
        )?;
        conn.post(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))?;
        Ok(conn)
    }

    fn post(&mut self, body: &Value) -> Result<reqwest::blocking::Response, String> {
        let mut request = self
            .client
            .post(&self.url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", VERSAO_HTTP);
        for (key, value) in &self.headers {
            request = request.header(key, value);
        }
        if let Some(session) = &self.session {
            request = request.header("Mcp-Session-Id", session);
        }
        let response = request
            .body(body.to_string())
            .send()
            .map_err(|e| format!("erro ao chamar o MCP '{}': {e}", self.server_name))?;
        if !response.status().is_success() {
            return Err(format!(
                "o MCP '{}' respondeu HTTP {}",
                self.server_name,
                response.status().as_u16()
            ));
        }
        if let Some(session) = response
            .headers()
            .get("mcp-session-id")
            .and_then(|value| value.to_str().ok())
        {
            self.session = Some(session.to_string());
        }
        Ok(response)
    }

    fn rpc_call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let response =
            self.post(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        let sse = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("text/event-stream"));
        let mensagem = if sse {
            // O servidor pode manter o fluxo aberto: para na resposta deste pedido.
            BufReader::new(response)
                .lines()
                .map_while(Result::ok)
                .filter_map(|line| serde_json::from_str(line.strip_prefix("data:")?.trim()).ok())
                .find(|value: &Value| value.get("id").and_then(Value::as_u64) == Some(id))
        } else {
            response
                .text()
                .ok()
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        };
        let mensagem = mensagem
            .ok_or_else(|| format!("o MCP '{}' não respondeu a '{method}'", self.server_name))?;
        if let Some(err) = mensagem.get("error") {
            return Err(format!("erro MCP '{}': {err}", self.server_name));
        }
        Ok(mensagem.get("result").cloned().unwrap_or(Value::Null))
    }

    pub fn list_tools(&mut self) -> Result<Vec<Value>, String> {
        let result = self.rpc_call("tools/list", json!({}))?;
        Ok(result
            .get("tools")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default())
    }

    pub fn call_tool(&mut self, tool_name: &str, arguments: &Value) -> Result<String, String> {
        let result = self.rpc_call(
            "tools/call",
            json!({ "name": tool_name, "arguments": arguments }),
        )?;
        let falhou = result.get("isError").and_then(Value::as_bool) == Some(true);
        let texto = texto_do_resultado(result);
        if falhou {
            return Err(texto);
        }
        Ok(texto)
    }
}

enum Connection {
    Stdio(StdioMcpConnection),
    Http(HttpMcpConnection),
}

impl Connection {
    fn open(
        server: &McpServerConfig,
        working_dir: &Path,
        extra_env: &BTreeMap<String, String>,
    ) -> Result<Self, String> {
        if server.transport == "http" {
            HttpMcpConnection::connect(server).map(Self::Http)
        } else {
            StdioMcpConnection::spawn(server, working_dir, extra_env).map(Self::Stdio)
        }
    }

    fn list_tools(&mut self) -> Result<Vec<Value>, String> {
        match self {
            Self::Stdio(conn) => conn.list_tools(),
            Self::Http(conn) => conn.list_tools(),
        }
    }

    fn call_tool(&mut self, tool_name: &str, arguments: &Value) -> Result<String, String> {
        match self {
            Self::Stdio(conn) => conn.call_tool(tool_name, arguments),
            Self::Http(conn) => conn.call_tool(tool_name, arguments),
        }
    }
}

static MCP_TOOLS_CACHE: OnceLock<Mutex<HashMap<String, Vec<Value>>>> = OnceLock::new();

fn tools_cache() -> &'static Mutex<HashMap<String, Vec<Value>>> {
    MCP_TOOLS_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn server_cache_key(server: &McpServerConfig, working_dir: &Path) -> String {
    format!(
        "{}|{}|{:?}|{:?}|{:?}|{:?}",
        server.name,
        server.transport,
        server.command,
        server.args,
        server.url,
        working_dir.to_string_lossy()
    )
}

struct LazyMcpServer {
    config: McpServerConfig,
    cache_key: String,
    connection: Option<Connection>,
}

struct RegisteredMcpTool {
    server_idx: usize,
    server_name: String,
    tool_name: String,
    openai_def: Value,
}

pub struct McpSessionPool {
    servers: Vec<LazyMcpServer>,
    working_dir: PathBuf,
    extra_env: BTreeMap<String, String>,
    tools: HashMap<String, RegisteredMcpTool>,
    tool_order: Vec<String>,
}

impl McpSessionPool {
    pub fn connect(
        servers: &[McpServerConfig],
        working_dir: &Path,
        extra_env: &BTreeMap<String, String>,
        on_status: &mut dyn FnMut(String),
    ) -> Self {
        let mut pool = Self {
            servers: Vec::new(),
            working_dir: working_dir.to_path_buf(),
            extra_env: extra_env.clone(),
            tools: HashMap::new(),
            tool_order: Vec::new(),
        };

        for server in servers {
            if server.transport != "stdio" && server.transport != "http" {
                continue;
            }
            if server.transport == "http" {
                on_status(format!(
                    "MCP '{}' não é suportado pelo provedor de API (transporte HTTP)",
                    server.name
                ));
                continue;
            }
            let cache_key = server_cache_key(server, working_dir);
            let cached = tools_cache()
                .lock()
                .ok()
                .and_then(|map| map.get(&cache_key).cloned());

            let (listed, active_conn) = if let Some(cached_tools) = cached {
                (cached_tools, None)
            } else {
                let mut conn = match Connection::open(server, working_dir, extra_env) {
                    Ok(c) => c,
                    Err(err) => {
                        on_status(format!("MCP '{}' falhou ao iniciar: {err}", server.name));
                        continue;
                    }
                };
                let listed = match conn.list_tools() {
                    Ok(l) => l,
                    Err(err) => {
                        on_status(format!("MCP '{}' falhou em tools/list: {err}", server.name));
                        continue;
                    }
                };
                let count = listed.len();
                on_status(format!(
                    "MCP '{}' catalogado ({count} ferramentas em cache)",
                    server.name
                ));
                if let Ok(mut map) = tools_cache().lock() {
                    map.insert(cache_key.clone(), listed.clone());
                }
                (listed, Some(conn))
            };

            let server_idx = pool.servers.len();
            let server_name = server.name.clone();
            pool.servers.push(LazyMcpServer {
                config: server.clone(),
                cache_key,
                connection: active_conn,
            });

            for tool in listed {
                let Some(tool_name) = tool.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let description = tool
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let mut parameters = tool
                    .get("inputSchema")
                    .cloned()
                    .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
                if !parameters.is_object() {
                    parameters = json!({ "type": "object", "properties": {} });
                }

                let exposed = sanitize_tool_name(&server_name, tool_name, &pool.tools);
                let openai_def = json!({
                    "type": "function",
                    "function": {
                        "name": exposed,
                        "description": if description.is_empty() {
                            format!("[MCP {server_name}] {tool_name}")
                        } else {
                            format!("[MCP {server_name}] {description}")
                        },
                        "parameters": parameters,
                    }
                });
                pool.tool_order.push(exposed.clone());
                pool.tools.insert(
                    exposed,
                    RegisteredMcpTool {
                        server_idx,
                        server_name: server_name.clone(),
                        tool_name: tool_name.to_string(),
                        openai_def,
                    },
                );
            }
        }

        pool
    }

    pub fn openai_tool_definitions(&self) -> Vec<Value> {
        self.tool_order
            .iter()
            .filter_map(|name| self.tools.get(name).map(|t| t.openai_def.clone()))
            .collect()
    }

    pub fn is_mcp_tool(&self, name: &str) -> bool {
        self.tools.contains_key(name)
    }

    pub fn call_tool(&mut self, exposed_name: &str, arguments: &Value) -> (String, String) {
        let Some(entry) = self.tools.get(exposed_name) else {
            return (
                format!("MCP tool desconhecida: {exposed_name}"),
                format!("erro: ferramenta MCP '{exposed_name}' não encontrada"),
            );
        };
        let server_idx = entry.server_idx;
        let server_name = entry.server_name.clone();
        let tool_name = entry.tool_name.clone();
        let summary = format!("MCP {server_name}: {tool_name}");

        let entry_server = &mut self.servers[server_idx];
        if entry_server.connection.is_none() {
            match Connection::open(&entry_server.config, &self.working_dir, &self.extra_env) {
                Ok(conn) => entry_server.connection = Some(conn),
                Err(err) => {
                    if let Ok(mut map) = tools_cache().lock() {
                        map.remove(&entry_server.cache_key);
                    }
                    return (summary, format!("erro ao conectar MCP sob demanda: {err}"));
                }
            }
        }

        match entry_server
            .connection
            .as_mut()
            .expect("conexão inicializada")
            .call_tool(&tool_name, arguments)
        {
            Ok(output) => (summary, output),
            Err(err) => {
                entry_server.connection = None;
                if let Ok(mut map) = tools_cache().lock() {
                    map.remove(&entry_server.cache_key);
                }
                (summary, format!("erro ao executar MCP: {err}"))
            }
        }
    }
}

fn sanitize_tool_name(
    server_name: &str,
    tool_name: &str,
    existing: &HashMap<String, RegisteredMcpTool>,
) -> String {
    let raw = format!("mcp__{server_name}__{tool_name}");
    let mut base: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(60)
        .collect();
    if base.is_empty() {
        base = "mcp_tool".to_string();
    }
    if !existing.contains_key(&base) {
        return base;
    }
    for i in 2..=99 {
        let candidate = format!("{base}_{i}");
        if !existing.contains_key(&candidate) {
            return candidate;
        }
    }
    base
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_mcp_server_emits_unsupported_warning_for_api_providers() {
        let server = McpServerConfig {
            id: "srv-http".to_string(),
            name: "docs-http".to_string(),
            transport: "http".to_string(),
            command: None,
            args: Vec::new(),
            env: BTreeMap::new(),
            headers: BTreeMap::new(),
            env_secret_bindings: BTreeMap::new(),
            header_secret_bindings: BTreeMap::new(),
            project_secret_bindings: BTreeMap::new(),
            url: Some("https://example.com/mcp".to_string()),
            enabled_globally: true,
            project_roots: Vec::new(),
        };
        let mut statuses = Vec::new();
        let pool =
            McpSessionPool::connect(&[server], Path::new("/tmp"), &BTreeMap::new(), &mut |msg| {
                statuses.push(msg)
            });

        assert!(pool.openai_tool_definitions().is_empty());
        assert_eq!(statuses.len(), 1);
        assert!(
            statuses[0].contains("docs-http") && statuses[0].contains("não é suportado"),
            "status inesperado: {}",
            statuses[0]
        );
    }
}
