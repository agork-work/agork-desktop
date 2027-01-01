//! Descoberta e importação ("take over") de sessões locais do Claude Code e Codex.

use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::Serialize;
use serde_json::Value;

use crate::erro::ErroApp;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalCliSessionSummary {
    pub id: String,
    pub source: String,
    pub path: String,
    pub title: String,
    pub updated_at_ms: u64,
    pub message_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedCliMessage {
    pub role: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedCliSession {
    pub id: String,
    pub source: String,
    pub title: String,
    pub messages: Vec<ImportedCliMessage>,
}

fn home_dir() -> Option<PathBuf> {
    env::var("HOME")
        .or_else(|_| env::var("USERPROFILE"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
}

fn collect_jsonl_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_jsonl_files(&path, depth - 1, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("jsonl") {
            out.push(path);
        }
    }
}

fn extract_text_from_content(content: &Value) -> String {
    if let Some(s) = content.as_str() {
        return s.trim().to_string();
    }
    if let Some(arr) = content.as_array() {
        let parts: Vec<String> = arr
            .iter()
            .filter_map(|item| {
                let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
                if kind == "text"
                    || kind == "input_text"
                    || kind == "output_text"
                    || kind.is_empty()
                {
                    item.get("text")
                        .and_then(Value::as_str)
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                } else {
                    None
                }
            })
            .collect();
        return parts.join("\n");
    }
    String::new()
}

fn parse_session_jsonl(path: &Path) -> Vec<ImportedCliMessage> {
    parse_session_jsonl_limited(path, None, None)
}

fn parse_session_jsonl_head(path: &Path) -> Vec<ImportedCliMessage> {
    // Lê apenas o início do arquivo (até 64 KB ou 80 linhas) para montar a lista sem travar.
    parse_session_jsonl_limited(path, Some(64 * 1024), Some(80))
}

fn parse_session_jsonl_limited(
    path: &Path,
    max_bytes: Option<usize>,
    max_lines: Option<usize>,
) -> Vec<ImportedCliMessage> {
    let Ok(file) = fs::File::open(path) else {
        return Vec::new();
    };
    parse_session_jsonl_reader(file, max_bytes, max_lines)
}

fn parse_session_jsonl_reader(
    reader: impl Read,
    max_bytes: Option<usize>,
    max_lines: Option<usize>,
) -> Vec<ImportedCliMessage> {
    // Limita também uma única linha muito grande antes de alocá-la.
    let reader = BufReader::new(reader.take(max_bytes.map_or(u64::MAX, |n| n as u64)));
    let mut messages = Vec::new();
    let mut bytes_read = 0usize;

    for (idx, line) in reader.lines().map_while(Result::ok).enumerate() {
        let lines_read = idx + 1;
        bytes_read += line.len() + 1;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if max_bytes.is_some_and(|limit| bytes_read >= limit)
                || max_lines.is_some_and(|limit| lines_read >= limit)
            {
                break;
            }
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            if max_bytes.is_some_and(|limit| bytes_read >= limit)
                || max_lines.is_some_and(|limit| lines_read >= limit)
            {
                break;
            }
            continue;
        };

        // Formato Claude Code: { "type": "user"|"assistant", "message": { "role": ..., "content": ... } }
        if let Some(msg) = val.get("message") {
            let role = msg
                .get("role")
                .and_then(Value::as_str)
                .or_else(|| val.get("type").and_then(Value::as_str))
                .unwrap_or("");
            if role == "user" || role == "assistant" {
                let text = msg
                    .get("content")
                    .map(extract_text_from_content)
                    .unwrap_or_default();
                if !text.is_empty() {
                    messages.push(ImportedCliMessage {
                        role: role.to_string(),
                        text,
                    });
                }
                if max_bytes.is_some_and(|limit| bytes_read >= limit)
                    || max_lines.is_some_and(|limit| lines_read >= limit)
                {
                    break;
                }
                continue;
            }
        }

        // Formato Codex: { "type": "response_item", "payload": { "role": "user"|"assistant", "content": [...] } }
        if let Some(payload) = val.get("payload") {
            let role = payload.get("role").and_then(Value::as_str).unwrap_or("");
            if role == "user" || role == "assistant" {
                let text = payload
                    .get("content")
                    .map(extract_text_from_content)
                    .unwrap_or_default();
                if !text.is_empty() {
                    messages.push(ImportedCliMessage {
                        role: role.to_string(),
                        text,
                    });
                }
            }
        }

        if max_bytes.is_some_and(|limit| bytes_read >= limit)
            || max_lines.is_some_and(|limit| lines_read >= limit)
        {
            break;
        }
    }

    messages
}

fn derive_title(path: &Path, messages: &[ImportedCliMessage]) -> String {
    if let Some(first_user) = messages.iter().find(|m| m.role == "user") {
        let first_line = first_user.text.lines().next().unwrap_or("").trim();
        if !first_line.is_empty() {
            let mut title: String = first_line.chars().take(72).collect();
            if first_line.chars().count() > 72 {
                title.push('…');
            }
            return title;
        }
    }
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Sessão local")
        .to_string()
}

fn mtime_ms(path: &Path) -> u64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[tauri::command]
pub async fn list_local_cli_sessions(
    limit: Option<usize>,
) -> Result<Vec<LocalCliSessionSummary>, ErroApp> {
    tauri::async_runtime::spawn_blocking(move || list_local_cli_sessions_sync(limit))
        .await
        .map_err(|e| ErroApp::new("local_sessions.list_failed", e.to_string()))?
}

fn list_local_cli_sessions_sync(
    limit: Option<usize>,
) -> Result<Vec<LocalCliSessionSummary>, ErroApp> {
    let Some(home) = home_dir() else {
        return Ok(Vec::new());
    };
    let max_items = limit.unwrap_or(30).clamp(1, 100);
    let mut candidates: Vec<(String, PathBuf, u64)> = Vec::new();

    let claude_dir = home.join(".claude").join("projects");
    if claude_dir.is_dir() {
        let mut files = Vec::new();
        collect_jsonl_files(&claude_dir, 3, &mut files);
        for f in files {
            let ts = mtime_ms(&f);
            candidates.push(("claude".to_string(), f, ts));
        }
    }

    let codex_dir = home.join(".codex").join("sessions");
    if codex_dir.is_dir() {
        let mut files = Vec::new();
        collect_jsonl_files(&codex_dir, 4, &mut files);
        for f in files {
            let ts = mtime_ms(&f);
            candidates.push(("codex".to_string(), f, ts));
        }
    }

    candidates.sort_by_key(|a| std::cmp::Reverse(a.2));
    candidates.truncate(max_items);

    let mut out = Vec::new();
    for (source, path, updated_at_ms) in candidates {
        let messages = parse_session_jsonl_head(&path);
        if messages.is_empty() {
            continue;
        }
        let id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("session")
            .to_string();
        let title = derive_title(&path, &messages);
        out.push(LocalCliSessionSummary {
            id,
            source,
            path: path.to_string_lossy().to_string(),
            title,
            updated_at_ms,
            message_count: messages.len(),
        });
    }

    Ok(out)
}

#[tauri::command]
pub async fn import_local_cli_session(path: String) -> Result<ImportedCliSession, ErroApp> {
    tauri::async_runtime::spawn_blocking(move || import_local_cli_session_sync(path))
        .await
        .map_err(|e| ErroApp::new("sessions.import_failed", e.to_string()))?
}

fn import_local_cli_session_sync(path: String) -> Result<ImportedCliSession, ErroApp> {
    let Some(home) = home_dir() else {
        return Err(ErroApp::new(
            "sessions.home_unavailable",
            "não foi possível localizar o diretório home do usuário",
        ));
    };
    let target = fs::canonicalize(&path).map_err(|_| {
        ErroApp::new(
            "sessions.not_found",
            "arquivo de sessão local não encontrado",
        )
    })?;
    let claude_root = home.join(".claude").join("projects");
    let codex_root = home.join(".codex").join("sessions");

    let source = if claude_root.is_dir()
        && fs::canonicalize(&claude_root)
            .map(|r| target.starts_with(r))
            .unwrap_or(false)
    {
        "claude"
    } else if codex_root.is_dir()
        && fs::canonicalize(&codex_root)
            .map(|r| target.starts_with(r))
            .unwrap_or(false)
    {
        "codex"
    } else {
        return Err(ErroApp::new(
            "sessions.path_not_allowed",
            "o arquivo informado não pertence às pastas de sessões do Claude Code ou Codex",
        ));
    };

    let messages = parse_session_jsonl(&target);
    if messages.is_empty() {
        return Err(ErroApp::new(
            "sessions.empty",
            "nenhuma mensagem de usuário/assistente encontrada nesta sessão",
        ));
    }

    let id = target
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("session")
        .to_string();
    let title = derive_title(&target, &messages);

    Ok(ImportedCliSession {
        id,
        source: source.to_string(),
        title,
        messages,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::io::Write;

    #[test]
    fn session_preview_never_reads_past_byte_limit_for_a_large_line() {
        let mut input = Cursor::new(vec![b'x'; 1_000_000]);
        let messages = parse_session_jsonl_reader(&mut input, Some(64 * 1024), Some(80));
        assert!(messages.is_empty());
        assert_eq!(input.position(), 64 * 1024);
    }

    #[test]
    fn parses_claude_and_codex_jsonl_lines() {
        let dir = env::temp_dir();
        let file_path = dir.join(format!("agork_test_session_{}.jsonl", std::process::id()));
        let mut f = fs::File::create(&file_path).expect("cria arquivo temporário");
        writeln!(
            f,
            r#"{{"type":"user","message":{{"role":"user","content":"Olá Claude"}}}}"#
        )
        .unwrap();
        writeln!(
            f,
            r#"{{"type":"assistant","message":{{"role":"assistant","content":[{{"type":"text","text":"Oi! Como posso ajudar?"}}]}}}}"#
        )
        .unwrap();
        writeln!(
            f,
            r#"{{"type":"response_item","payload":{{"role":"user","content":[{{"type":"input_text","text":"Mensagem Codex"}}]}}}}"#
        )
        .unwrap();
        drop(f);

        let msgs = parse_session_jsonl(&file_path);
        let _ = fs::remove_file(&file_path);

        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[0].role, "user");
        assert_eq!(msgs[0].text, "Olá Claude");
        assert_eq!(msgs[1].role, "assistant");
        assert_eq!(msgs[1].text, "Oi! Como posso ajudar?");
        assert_eq!(msgs[2].role, "user");
        assert_eq!(msgs[2].text, "Mensagem Codex");
    }
}
