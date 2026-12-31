//! Fila offline de envio de totais de uso para o `agork-server` (#117).
//!
//! Guarda e envia apenas contadores numéricos (tokens, custo, modelo, ferramenta) —
//! nunca prompts, mensagens ou trechos de código.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageEventRecord {
    pub run_id: String,
    pub tool: String,
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_cost_usd: Option<f64>,
    pub timestamp_unix: u64,
}

/// Acumula o uso informado pelas ferramentas durante uma execução, por ferramenta.
///
/// Eventos `delta` somam. Eventos `snapshot` trazem o total corrente da sessão; quando o valor
/// cai (nova sessão/agente da mesma ferramenta), o total anterior é consolidado antes de seguir.
#[derive(Debug, Default)]
pub struct UsageAccumulator {
    per_tool: std::collections::BTreeMap<String, ToolUsage>,
}

#[derive(Debug, Default, Clone, Copy)]
struct ToolUsage {
    banked_input: u64,
    banked_output: u64,
    last_input: u64,
    last_output: u64,
}

impl UsageAccumulator {
    pub fn record(&mut self, tool: &str, input: u64, output: u64, delta: bool) {
        let entry = self.per_tool.entry(tool.to_string()).or_default();
        if delta {
            entry.banked_input += input;
            entry.banked_output += output;
            return;
        }
        if input < entry.last_input || output < entry.last_output {
            entry.banked_input += entry.last_input;
            entry.banked_output += entry.last_output;
        }
        entry.last_input = input;
        entry.last_output = output;
    }

    /// Totais por ferramenta: `(ferramenta, tokens_de_entrada, tokens_de_saida)`.
    pub fn totals(&self) -> Vec<(String, u64, u64)> {
        self.per_tool
            .iter()
            .map(|(tool, u)| {
                (
                    tool.clone(),
                    u.banked_input + u.last_input,
                    u.banked_output + u.last_output,
                )
            })
            .filter(|(_, i, o)| *i > 0 || *o > 0)
            .collect()
    }
}

pub struct UsageQueue {
    path: PathBuf,
}

impl UsageQueue {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn load(&self) -> Vec<UsageEventRecord> {
        fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn enqueue(&self, event: UsageEventRecord) -> Result<usize, String> {
        let mut items = self.load();
        items.push(event);
        self.save(&items)?;
        Ok(items.len())
    }

    fn save(&self, items: &[UsageEventRecord]) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(items).map_err(|e| e.to_string())?;
        fs::write(&self.path, json).map_err(|e| e.to_string())
    }

    /// Tenta enviar todos os eventos pendentes para o `agork-server`. Mantém na fila o que falhar.
    pub async fn flush(&self, server_url: &str, token: &str) -> Result<usize, String> {
        let items = self.load();
        if items.is_empty() {
            return Ok(0);
        }
        let base = server_url.trim().trim_end_matches('/');
        let client = reqwest::Client::new();
        let mut remaining = Vec::new();
        let mut sent = 0usize;

        for item in items {
            let ok = client
                .post(format!("{base}/api/usage/events"))
                .bearer_auth(token)
                .json(&item)
                .send()
                .await
                .map(|r| r.status().is_success())
                .unwrap_or(false);
            if ok {
                sent += 1;
            } else {
                remaining.push(item);
            }
        }

        self.save(&remaining)?;
        Ok(sent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accumulator_sums_deltas_and_consolidates_snapshot_resets() {
        let mut acc = UsageAccumulator::default();
        acc.record("opencode", 10, 5, true);
        acc.record("opencode", 20, 1, true);
        acc.record("claude-code", 100, 50, false);
        acc.record("claude-code", 150, 80, false);
        // Nova sessão da mesma ferramenta: o snapshot recomeça menor.
        acc.record("claude-code", 30, 10, false);

        let totals = acc.totals();
        assert!(totals.contains(&("opencode".to_string(), 30, 6)));
        assert!(totals.contains(&("claude-code".to_string(), 180, 90)));
    }

    #[test]
    fn usage_queue_persists_events_offline() {
        let path = std::env::temp_dir().join(format!("agork-usage-q-{}.json", std::process::id()));
        let _ = fs::remove_file(&path);
        let q = UsageQueue::new(path.clone());

        let count = q
            .enqueue(UsageEventRecord {
                run_id: "run-1".into(),
                tool: "claude".into(),
                model: "claude-sonnet-4".into(),
                input_tokens: 1200,
                output_tokens: 450,
                total_cost_usd: Some(0.012),
                timestamp_unix: 1_700_000_000,
            })
            .expect("enqueue");

        assert_eq!(count, 1);
        let loaded = q.load();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].input_tokens, 1200);

        let _ = fs::remove_file(&path);
    }
}
