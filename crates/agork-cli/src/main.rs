//! CLI do Agork — inclui o servidor MCP stdio (`agork mcp serve`).

use std::env;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use agork_store::Store;
use serde_json::{json, Value};

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

fn default_db_path() -> PathBuf {
    if let Ok(custom) = env::var("AGORK_DB_PATH") {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom);
        }
    }
    let home = env::var("HOME")
        .or_else(|_| env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".agork").join("agork.db")
}

fn handle_mcp_request(store: &Store, req: &Value) -> Option<Value> {
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");

    // Notificações JSON-RPC não têm id e não devem receber resposta.
    if id.is_none() || method.starts_with("notifications/") {
        return None;
    }

    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {
                "tools": {}
            },
            "serverInfo": {
                "name": "agork",
                "version": env!("CARGO_PKG_VERSION")
            }
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({
            "tools": [
                {
                    "name": "agork_list_agents",
                    "description": "Lista os agentes configurados no Agork (nome, ferramenta, modelo e papel).",
                    "inputSchema": { "type": "object", "properties": {} }
                },
                {
                    "name": "agork_list_workflows",
                    "description": "Lista os workflows configurados no Agork.",
                    "inputSchema": { "type": "object", "properties": {} }
                },
                {
                    "name": "agork_list_runs",
                    "description": "Lista execuções recentes de workflows no Agork.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "workflow_id": { "type": "string", "description": "Filtra por ID do workflow (opcional)." },
                            "limit": { "type": "integer", "description": "Quantidade máxima de execuções (padrão 20)." }
                        }
                    }
                },
                {
                    "name": "agork_list_projects",
                    "description": "Lista os projetos recentes cadastrados no Agork.",
                    "inputSchema": { "type": "object", "properties": {} }
                }
            ]
        })),
        "tools/call" => {
            let params = req.get("params").cloned().unwrap_or_else(|| json!({}));
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            call_tool(store, name, &args)
        }
        _ => Err((-32601, format!("Método não suportado: {method}"))),
    };

    Some(match result {
        Ok(res) => json!({
            "jsonrpc": "2.0",
            "id": id.unwrap_or(Value::Null),
            "result": res
        }),
        Err((code, message)) => json!({
            "jsonrpc": "2.0",
            "id": id.unwrap_or(Value::Null),
            "error": { "code": code, "message": message }
        }),
    })
}

fn call_tool(store: &Store, name: &str, args: &Value) -> Result<Value, (i64, String)> {
    let payload = match name {
        "agork_list_agents" => {
            let agents = store
                .list_agents()
                .map_err(|e| (-32000, format!("Falha ao listar agentes: {e}")))?;
            let items: Vec<Value> = agents
                .into_iter()
                .map(|a| {
                    json!({
                        "id": a.id.0,
                        "name": a.name,
                        "tool": format!("{:?}", a.tool),
                        "model": a.model,
                        "role": a.role,
                    })
                })
                .collect();
            json!({ "agents": items })
        }
        "agork_list_workflows" => {
            let workflows = store
                .list_workflows()
                .map_err(|e| (-32000, format!("Falha ao listar workflows: {e}")))?;
            let items: Vec<Value> = workflows
                .into_iter()
                .map(|w| {
                    json!({
                        "id": w.id,
                        "name": w.name,
                        "nodes": w.nodes.len(),
                        "edges": w.edges.len(),
                    })
                })
                .collect();
            json!({ "workflows": items })
        }
        "agork_list_runs" => {
            let workflow_id = args.get("workflow_id").and_then(Value::as_str);
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(20)
                .min(100) as usize;
            let runs = store
                .list_runs(workflow_id, limit)
                .map_err(|e| (-32000, format!("Falha ao listar execuções: {e}")))?;
            let items: Vec<Value> = runs
                .into_iter()
                .map(|r| {
                    json!({
                        "id": r.id,
                        "workflow_id": r.workflow_id,
                        "status": r.status,
                        "started_at": r.started_at,
                        "finished_at": r.finished_at,
                    })
                })
                .collect();
            json!({ "runs": items })
        }
        "agork_list_projects" => {
            let raw = store
                .setting("recent_projects")
                .map_err(|e| (-32000, format!("Falha ao ler projetos: {e}")))?;
            let projects: Value = raw
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_else(|| json!([]));
            json!({ "projects": projects })
        }
        _ => return Err((-32602, format!("Ferramenta desconhecida: {name}"))),
    };

    let text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string());
    Ok(json!({
        "content": [{ "type": "text", "text": text }]
    }))
}

fn run_mcp_serve() -> io::Result<()> {
    let db_path = default_db_path();
    if let Some(parent) = db_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let store = Store::open(&db_path)
        .map_err(|e| io::Error::other(format!("Falha ao abrir banco {:?}: {e}", db_path)))?;

    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();

    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("JSON inválido: {e}") }
                });
                writeln!(stdout, "{err}")?;
                stdout.flush()?;
                continue;
            }
        };

        if let Some(resp) = handle_mcp_request(&store, &req) {
            writeln!(stdout, "{resp}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, sub] if cmd == "mcp" && sub == "serve" => {
            if let Err(e) = run_mcp_serve() {
                eprintln!("Erro no servidor MCP do Agork: {e}");
                std::process::exit(1);
            }
        }
        [flag] if flag == "--version" || flag == "-V" => {
            println!("agork {}", env!("CARGO_PKG_VERSION"));
        }
        _ => {
            println!("Agork CLI {}", env!("CARGO_PKG_VERSION"));
            println!("Uso:");
            println!("  agork mcp serve    Inicia o servidor MCP sobre stdio (JSON-RPC 2.0)");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_initialize_and_tools_list_work() {
        let store = Store::open_in_memory().expect("abre store em memória");
        let init_req = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} });
        let init_resp = handle_mcp_request(&store, &init_req).expect("responde initialize");
        assert_eq!(init_resp["result"]["serverInfo"]["name"], "agork");

        let list_req = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" });
        let list_resp = handle_mcp_request(&store, &list_req).expect("responde tools/list");
        let tools = list_resp["result"]["tools"]
            .as_array()
            .expect("lista tools");
        assert!(tools.iter().any(|t| t["name"] == "agork_list_agents"));
        assert!(tools.iter().any(|t| t["name"] == "agork_list_workflows"));
    }

    #[test]
    fn mcp_tools_call_returns_json_text() {
        let store = Store::open_in_memory().expect("abre store em memória");
        let call_req = json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "agork_list_agents", "arguments": {} }
        });
        let resp = handle_mcp_request(&store, &call_req).expect("responde tools/call");
        assert!(resp["result"]["content"][0]["text"].is_string());
    }
}
