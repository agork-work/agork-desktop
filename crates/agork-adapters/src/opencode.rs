//! Adaptador do OpenCode CLI para execuções não interativas (`opencode run --format json`).

use agork_core::{
    AgentEvent, AgentRunner, PermissionMode, RunError, RunOutcome, RunRequest, Tool, Usage,
};
use agork_store::get_api_key;
use serde_json::{json, Value};

use crate::process::{check_status, command_for_agent, run_streaming_with_env};

pub struct OpenCodeRunner;

impl AgentRunner for OpenCodeRunner {
    fn tool(&self) -> Tool {
        Tool::OpenCode
    }

    fn run(
        &self,
        request: &RunRequest,
        on_event: &mut dyn FnMut(AgentEvent),
    ) -> Result<RunOutcome, RunError> {
        let (program, args) = command_for_agent("opencode", &build_args(request), Tool::OpenCode)?;
        let mut permissions = permission_config(request.permission);
        let contexto = crate::process::context_dirs(request);
        if request.permission != PermissionMode::Auto && !contexto.is_empty() {
            permissions["external_directory"] = contexto
                .iter()
                .map(|dir| (format!("{dir}/**"), json!("allow")))
                .collect::<serde_json::Map<_, _>>()
                .into();
        }
        let permission_json = permissions.to_string();
        let mut env = vec![("OPENCODE_PERMISSION", permission_json.as_str())];
        let mcp_config =
            if request.mcp_servers.is_empty() {
                None
            } else {
                let servers = request.mcp_servers.iter().map(|server| {
                let value = if server.transport == "http" {
                    json!({ "type": "remote", "url": server.url, "headers": server.headers })
                } else {
                    let mut command = vec![server.command.clone().unwrap_or_default()];
                    command.extend(server.args.iter().cloned());
                    json!({ "type": "local", "command": command, "environment": server.env })
                };
                (server.name.clone(), value)
            }).collect::<serde_json::Map<_, _>>();
                Some(json!({ "mcp": { "servers": servers } }).to_string())
            };
        if let Some(config) = mcp_config.as_deref() {
            env.push(("OPENCODE_CONFIG_CONTENT", config));
        }
        let openrouter_key = if request.model.starts_with("openrouter/") {
            Some(get_api_key("openrouter").map_err(|error| RunError::Failed {
                code: Some(1),
                stderr: format!("OpenRouter não está conectado: {error}"),
            })?)
        } else {
            None
        };
        if let Some(key) = openrouter_key.as_deref() {
            env.push(("OPENROUTER_API_KEY", key));
        }
        for (k, v) in &request.env_vars {
            env.push((k.as_str(), v.as_str()));
        }
        let mut result = StreamResult::default();

        let process = run_streaming_with_env(
            &program,
            &args,
            &request.working_dir,
            &request.cancel,
            &env,
            |line| {
                for event in parse_line(line) {
                    result.record(&event);
                    on_event(event);
                }
            },
        )?;

        if let Some(message) = result.error.take() {
            return Err(RunError::Failed {
                code: process.status.code().filter(|code| *code != 0).or(Some(1)),
                stderr: message,
            });
        }
        check_status(process)?;

        if result.final_text.is_empty() {
            return Err(RunError::Protocol(
                "OpenCode terminou sem emitir texto de resposta".into(),
            ));
        }

        Ok(RunOutcome {
            session_id: result.session_id.or_else(|| request.session_id.clone()),
            final_text: result.final_text,
            usage: result.usage,
        })
    }
}

/// Monta o comando headless. O prompt inclui o papel e as skills pois são gerenciados pelo Agork.
pub fn build_args(request: &RunRequest) -> Vec<String> {
    let mut args = vec!["run".into(), "--format".into(), "json".into()];
    if !request.model.trim().is_empty() {
        args.extend(["--model".into(), request.model.trim().into()]);
    }
    // Variants são específicas por modelo no OpenCode. Enviar `low`/`medium`/`high`
    // incondicionalmente falha para modelos sem essas variantes; o seletor explícito
    // usa `provider/model#variant` e só então deve substituir a variante declarada.
    if let Some((model, _)) = request.model.rsplit_once('#') {
        if !model.trim().is_empty() {
            args.extend(["--model".into(), model.trim().into()]);
            args.extend(["--variant".into(), request.effort.as_str().into()]);
        }
    }
    if let Some(session) = request
        .session_id
        .as_deref()
        .map(str::trim)
        .filter(|session| !session.is_empty())
    {
        args.extend(["--session".into(), session.into()]);
    }
    if request.permission == PermissionMode::Auto {
        args.push("--auto".into());
    }
    args.push(prompt_for(request));
    args
}

fn prompt_for(request: &RunRequest) -> String {
    agork_core::harness::compose_prompt(request)
}

/// As permissões ficam limitadas pelo modo escolhido no Agork; Auto usa o modo explícito do CLI.
fn permission_config(mode: PermissionMode) -> Value {
    match mode {
        PermissionMode::Plan => json!({
            "*": "deny",
            "read": "allow",
            "glob": "allow",
            "grep": "allow",
        }),
        PermissionMode::AcceptEdits => json!({
            "*": "deny",
            "read": "allow",
            "glob": "allow",
            "grep": "allow",
            "edit": "allow",
        }),
        PermissionMode::Auto => json!({ "*": "allow" }),
    }
}

fn parse_line(line: &str) -> Vec<AgentEvent> {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return Vec::new();
    };
    let mut events = Vec::new();
    let event_type = value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();

    if event_type == "step_start" {
        if let Some(session_id) = value.get("sessionID").and_then(Value::as_str) {
            events.push(AgentEvent::SessionStarted(session_id.to_owned()));
        }
    }

    let part = value.get("part").unwrap_or(&Value::Null);
    match event_type {
        "text" => {
            if let Some(text) = part.get("text").and_then(Value::as_str) {
                if !text.is_empty() {
                    events.push(AgentEvent::Text(text.to_owned()));
                }
            }
        }
        "tool_use" => {
            let name = part
                .get("tool")
                .and_then(Value::as_str)
                .unwrap_or("tool")
                .to_owned();
            let summary = part
                .get("state")
                .and_then(|state| state.get("input"))
                .map(Value::to_string)
                .unwrap_or_default();
            events.push(AgentEvent::ToolUse { name, summary });
        }
        "step_finish" => {
            if let Some(tokens) = part.get("tokens") {
                let usage = Usage {
                    input_tokens: tokens.get("input").and_then(Value::as_u64).unwrap_or(0),
                    output_tokens: tokens.get("output").and_then(Value::as_u64).unwrap_or(0),
                };
                events.push(AgentEvent::ContextWindow {
                    used_tokens: usage.input_tokens.saturating_add(usage.output_tokens),
                    limit_tokens: None,
                });
                events.push(AgentEvent::Usage(usage));
            }
        }
        "error" => {
            let message = value
                .get("error")
                .and_then(|error| error.get("message").or(Some(error)))
                .and_then(Value::as_str)
                .unwrap_or("erro reportado pelo OpenCode")
                .to_owned();
            events.push(AgentEvent::Error(message));
        }
        _ => {}
    }
    events
}

#[derive(Default)]
struct StreamResult {
    session_id: Option<String>,
    final_text: String,
    usage: Usage,
    error: Option<String>,
}

impl StreamResult {
    fn record(&mut self, event: &AgentEvent) {
        match event {
            AgentEvent::SessionStarted(id) => self.session_id = Some(id.clone()),
            AgentEvent::Text(text) => self.final_text.push_str(text),
            AgentEvent::Usage(usage) => {
                self.usage.input_tokens =
                    self.usage.input_tokens.saturating_add(usage.input_tokens);
                self.usage.output_tokens =
                    self.usage.output_tokens.saturating_add(usage.output_tokens);
            }
            AgentEvent::Error(message) => self.error = Some(message.clone()),
            AgentEvent::TextDelta(_)
            | AgentEvent::ToolUse { .. }
            | AgentEvent::ToolActivity { .. }
            | AgentEvent::ContextWindow { .. }
            | AgentEvent::Limit { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::{atomic::AtomicBool, Arc};

    fn request(model: &str) -> RunRequest {
        RunRequest {
            tool: Tool::OpenCode,
            model: model.into(),
            effort: agork_core::ReasoningEffort::High,
            role: String::new(),
            skills: Vec::new(),
            permission: PermissionMode::Plan,
            prompt: "hello".into(),
            working_dir: PathBuf::from("/tmp/project"),
            session_id: None,
            mcp_servers: Vec::new(),
            env_vars: std::collections::BTreeMap::new(),
            environment_context: None,
            allow_local_disk_search: false,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    #[test]
    fn does_not_force_model_variant_for_unqualified_model() {
        let args = build_args(&request("anthropic/claude-sonnet-5-5"));
        assert!(!args.iter().any(|arg| arg == "--variant"));
    }

    #[test]
    fn applies_effort_to_explicit_model_variant() {
        let args = build_args(&request("openai/gpt-6.1-sol#medium"));
        let variant = args.iter().position(|arg| arg == "--variant").unwrap();
        assert_eq!(args[variant + 1], "high");
        assert!(args
            .windows(2)
            .any(|pair| pair == ["--model", "openai/gpt-6.1-sol"]));
    }
}
