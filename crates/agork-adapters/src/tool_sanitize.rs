//! Funções compartilhadas de truncamento UTF-8 e mascaramento de segredos em entradas e saídas de
//! ferramentas antes de emitir `AgentEvent::ToolActivity` (#139, #141).

use std::path::Path;

use serde_json::Value;

/// Limite padrão (em caracteres) da entrada ou saída de uma ferramenta enviada à interface.
pub const MAX_TOOL_TEXT_CHARS: usize = 8_000;

/// Limite curto para o resumo de uma linha de ferramenta.
pub const MAX_TOOL_SUMMARY_CHARS: usize = 120;

pub fn is_env_path(path: &str) -> bool {
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase();
    name == ".env" || name.starts_with(".env.")
}

/// Em conteúdo de arquivos de ambiente, conserva somente os nomes das variáveis.
pub fn mask_env_output(text: &str) -> String {
    let masked: Vec<String> = text
        .lines()
        .filter_map(|line| {
            let line = line.trim_start();
            let line = line
                .split_once(": ")
                .filter(|(n, _)| n.chars().all(|c| c.is_ascii_digit()))
                .map_or(line, |(_, rest)| rest);
            let (key, _) = line
                .strip_prefix("export ")
                .unwrap_or(line)
                .split_once('=')?;
            let key = key.trim();
            (!key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
                .then(|| format!("{key}=***"))
        })
        .collect();
    if masked.is_empty() {
        "[conteúdo oculto]".into()
    } else {
        masked.join("\n")
    }
}

pub fn input_is_env(args: Option<&Value>) -> bool {
    args.and_then(|v| {
        ["file_path", "filePath", "path"]
            .iter()
            .find_map(|key| v.get(key).and_then(Value::as_str))
    })
    .is_some_and(is_env_path)
}

pub fn sanitize_file_edit(mut edit: agork_core::FileEdit) -> agork_core::FileEdit {
    edit.path = redact_common_secrets(&edit.path);
    edit.patch = edit.patch.map(|patch| {
        patch
            .split('\n')
            .map(|line| {
                if let Some(rest) = line.strip_prefix('+').or_else(|| line.strip_prefix('-')) {
                    if !rest.starts_with(['+', '-']) {
                        return format!("{}{}", &line[..1], redact_common_secrets(rest));
                    }
                }
                redact_common_secrets(line)
            })
            .collect::<Vec<_>>()
            .join("\n")
    });
    if let agork_core::FileEditKind::Renamed { from } = &mut edit.kind {
        *from = redact_common_secrets(from);
    }
    edit
}

/// Corta `text` em `max_chars` caracteres UTF-8 sem quebrar acentos/multibyte, indicando o corte.
pub fn truncate_tool_text(text: &str, max_chars: usize) -> String {
    let total = text.chars().count();
    if total <= max_chars {
        return text.to_string();
    }
    let head: String = text.chars().take(max_chars).collect();
    let omitted = total.saturating_sub(max_chars);
    format!("{head}… [+{omitted} caracteres omitidos]")
}

/// Resumo curto de uma linha (substituindo quebras de linha por espaço).
pub fn truncate_summary(text: &str) -> String {
    let single = text.replace(['\r', '\n'], " ");
    let trimmed = single.trim();
    if trimmed.chars().count() <= MAX_TOOL_SUMMARY_CHARS {
        trimmed.to_string()
    } else {
        let head: String = trimmed.chars().take(MAX_TOOL_SUMMARY_CHARS).collect();
        format!("{head}…")
    }
}

/// Extrai o primeiro campo textual útil de um objeto JSON de argumentos de ferramenta.
pub fn summarize_tool_args(args: Option<&Value>, working_dir: Option<&Path>) -> String {
    let Some(obj) = args.and_then(Value::as_object) else {
        return String::new();
    };
    if let (Some(server), Some(tool)) = (
        obj.get("server").and_then(Value::as_str),
        obj.get("tool").and_then(Value::as_str),
    ) {
        if !server.trim().is_empty() && !tool.trim().is_empty() {
            return truncate_summary(&format!("{} · {}", server.trim(), tool.trim()));
        }
    }
    const FIELDS: [&str; 10] = [
        "file_path",
        "filePath",
        "path",
        "command",
        "cmd",
        "pattern",
        "query",
        "url",
        "skill",
        "description",
    ];
    for &field in &FIELDS {
        if let Some(val) = obj.get(field).and_then(Value::as_str) {
            let trimmed = val.trim();
            if trimmed.is_empty() {
                continue;
            }
            let first_line = trimmed.lines().next().unwrap_or(trimmed).trim();
            let cleaned = if matches!(field, "file_path" | "filePath" | "path") {
                relativize_path(first_line, working_dir)
            } else {
                first_line.to_string()
            };
            return truncate_summary(&redact_common_secrets(&cleaned));
        }
    }
    String::new()
}

/// Converte um caminho absoluto para relativo à pasta de trabalho quando pertencer a ela.
pub fn relativize_path(raw: &str, working_dir: Option<&Path>) -> String {
    let normalized = raw.trim().replace('\\', "/");
    if let Some(wd) = working_dir {
        let wd_norm = wd
            .to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_string();
        if !wd_norm.is_empty() {
            if normalized == wd_norm {
                return ".".to_string();
            }
            let prefix = format!("{wd_norm}/");
            if normalized.starts_with(&prefix) {
                return normalized[prefix.len()..].to_string();
            }
        }
    }
    normalized
}

/// Formata os argumentos JSON de uma ferramenta mascarando campos sensíveis e truncando com segurança.
pub fn format_sanitized_input(args: Option<&Value>) -> Option<String> {
    let val = args?;
    if let Some(obj) = val.as_object() {
        if obj.is_empty() {
            return None;
        }
        if let Some(cmd) = obj.get("command").and_then(Value::as_str) {
            let trimmed = cmd.trim();
            if !trimmed.is_empty() && obj.len() <= 2 {
                return Some(truncate_tool_text(
                    &redact_common_secrets(trimmed),
                    MAX_TOOL_TEXT_CHARS,
                ));
            }
        }
    }
    let mut masked = mask_secret_json_fields(val);
    if input_is_env(args) {
        if let Some(obj) = masked.as_object_mut() {
            for key in [
                "content",
                "old_string",
                "new_string",
                "oldString",
                "newString",
                "target",
                "replacement",
            ] {
                if obj.contains_key(key) {
                    obj.insert(key.into(), Value::String("***".into()));
                }
            }
            if obj.contains_key("edits") {
                obj.insert("edits".into(), Value::String("***".into()));
            }
        }
    }
    let pretty = serde_json::to_string_pretty(&masked).ok()?;
    Some(truncate_tool_text(
        &redact_common_secrets(&pretty),
        MAX_TOOL_TEXT_CHARS,
    ))
}

/// Sanitiza e trunca a saída textual de uma ferramenta.
pub fn sanitize_tool_output(raw: &str) -> String {
    let redacted = redact_common_secrets(raw);
    truncate_tool_text(&redacted, MAX_TOOL_TEXT_CHARS)
}

fn is_secret_key_name(key: &str) -> bool {
    let lower = key.trim().to_ascii_lowercase();
    [
        "token",
        "password",
        "passwd",
        "secret",
        "api_key",
        "apikey",
        "api-key",
        "authorization",
        "private_key",
        "client_secret",
        "access_key",
    ]
    .iter()
    .any(|needle| {
        lower == *needle
            || lower.ends_with(&format!("_{needle}"))
            || lower.ends_with(&format!("-{needle}"))
    })
}

fn mask_secret_json_fields(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = serde_json::Map::with_capacity(map.len());
            for (k, v) in map {
                if is_secret_key_name(k) {
                    out.insert(k.clone(), Value::String("***".to_string()));
                } else {
                    out.insert(k.clone(), mask_secret_json_fields(v));
                }
            }
            Value::Object(out)
        }
        Value::Array(arr) => Value::Array(arr.iter().map(mask_secret_json_fields).collect()),
        other => other.clone(),
    }
}

/// Mascara padrões conhecidos de tokens e chaves de API (GitHub PAT, OpenAI/Anthropic `sk-`,
/// AWS `AKIA`, Slack `xox`, Bearer headers e atribuições `PASSWORD=`/`TOKEN=`/`SECRET=`).
pub fn redact_common_secrets(input: &str) -> String {
    if input.is_empty() {
        return String::new();
    }
    let mut text = mask_prefixed_tokens(input);
    text = mask_bearer_tokens(&text);
    text = mask_key_value_secrets(&text);
    text
}

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')
}

fn mask_prefixed_tokens(input: &str) -> String {
    const PREFIXES: &[(&str, usize)] = &[
        ("ghp_", 16),
        ("gho_", 16),
        ("ghu_", 16),
        ("ghs_", 16),
        ("ghr_", 16),
        ("github_pat_", 20),
        ("sk-ant-", 16),
        ("sk-proj-", 16),
        ("sk-", 20),
        ("xoxb-", 14),
        ("xoxp-", 14),
        ("AKIA", 16),
        ("ASIA", 16),
        ("AIza", 20),
    ];

    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while !rest.is_empty() {
        let mut matched = false;
        for &(prefix, min_len) in PREFIXES {
            if rest.starts_with(prefix) {
                let token_len: usize = rest
                    .chars()
                    .take_while(|&c| is_token_char(c))
                    .map(char::len_utf8)
                    .sum();
                if token_len >= min_len {
                    out.push_str(prefix);
                    out.push_str("***");
                    rest = &rest[token_len..];
                    matched = true;
                    break;
                }
            }
        }
        if !matched {
            let ch = rest.chars().next().unwrap();
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    out
}

fn mask_bearer_tokens(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let needle = "bearer ";
    if !lower.contains(needle) {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    while let Some(rel) = lower[cursor..].find(needle) {
        let pos = cursor + rel;
        let after_prefix = pos + needle.len();
        out.push_str(&input[cursor..after_prefix]);
        let secret_part = &input[after_prefix..];
        let token_bytes: usize = secret_part
            .chars()
            .take_while(|&c| !c.is_whitespace() && !matches!(c, '"' | '\'' | ',' | ';'))
            .map(char::len_utf8)
            .sum();
        if token_bytes >= 8 {
            out.push_str("***");
            cursor = after_prefix + token_bytes;
        } else {
            cursor = after_prefix;
        }
    }
    out.push_str(&input[cursor..]);
    out
}

fn mask_key_value_secrets(input: &str) -> String {
    let mut lines_out = Vec::new();
    let ends_nl = input.ends_with('\n');
    let raw_lines: Vec<&str> = input.split('\n').collect();
    let slice = if ends_nl && raw_lines.last() == Some(&"") {
        &raw_lines[..raw_lines.len() - 1]
    } else {
        &raw_lines[..]
    };
    for line in slice {
        lines_out.push(mask_secret_assignment_in_line(line));
    }
    let mut joined = lines_out.join("\n");
    if ends_nl {
        joined.push('\n');
    }
    joined
}

fn mask_secret_assignment_in_line(line: &str) -> String {
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') {
        return line.to_string();
    }
    let body = trimmed.strip_prefix("export ").unwrap_or(trimmed);
    if let Some((key, val)) = body.split_once('=') {
        let key_clean = key.trim();
        let key_upper = key_clean.to_ascii_uppercase();
        let looks_env_key = !key_clean.is_empty()
            && key_clean
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_');
        let is_sensitive = looks_env_key
            && [
                "SECRET",
                "TOKEN",
                "PASSWORD",
                "PASSWD",
                "API_KEY",
                "APIKEY",
                "PRIVATE_KEY",
                "ACCESS_KEY",
            ]
            .iter()
            .any(|kw| key_upper.contains(kw));
        if is_sensitive && !val.trim().is_empty() && val.trim() != "***" {
            let ws = &line[..line.len() - trimmed.len()];
            let exp = if trimmed.starts_with("export ") {
                "export "
            } else {
                ""
            };
            return format!("{ws}{exp}{key_clean}=***");
        }
    }
    line.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corta_texto_longo_com_acentos_na_fronteira_sem_quebrar_utf8() {
        let entrada = "ação ".repeat(30);
        let cortado = truncate_tool_text(&entrada, 12);
        assert!(cortado.starts_with("ação ação aç…"));
        assert!(cortado.contains("caracteres omitidos"));
    }

    #[test]
    fn mascara_tokens_e_variaveis_sensiveis() {
        let texto = "Authorization: Bearer supersecrettoken12345\nGITHUB_TOKEN=ghp_1234567890abcdef1234\nOPENAI_KEY=sk-proj-abcdefghijklmnopqrstuv\nNORMAL_VAR=ok\n";
        let limpo = redact_common_secrets(texto);
        assert!(!limpo.contains("supersecrettoken12345"));
        assert!(!limpo.contains("1234567890abcdef1234"));
        assert!(!limpo.contains("abcdefghijklmnopqrstuv"));
        assert!(limpo.contains("Bearer ***"));
        assert!(limpo.contains("GITHUB_TOKEN=***"));
        assert!(limpo.contains("NORMAL_VAR=ok"));
    }
}
