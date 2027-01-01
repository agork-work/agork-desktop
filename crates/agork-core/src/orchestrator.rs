//! Orquestrador de fila, plano por passos e delegação por `@agente` no motor em Rust (#112).
//!
//! Independente de interface gráfica (pode rodar em desktop, CLI ou contêiner) e serializável
//! para sobreviver ao recarregamento da janela.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuedRequest {
    pub id: String,
    pub prompt: String,
    pub selected_agent_id: Option<String>,
    pub thread_id: Option<String>,
    pub plan_mode: bool,
    pub chat_only: bool,
    #[serde(default)]
    pub attachments: Vec<String>,
    #[serde(default)]
    pub origin_project_root: Option<String>,
    #[serde(default)]
    pub origin_chat_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepItem {
    pub index: usize,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub acceptance: Vec<String>,
    #[serde(default)]
    pub pause_after: bool,
    #[serde(default)]
    pub thread_id: Option<String>,
    pub status: String, // "pending" | "running" | "done" | "failed" | "skipped"
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepPlanState {
    pub plan_thread_id: String,
    #[serde(default)]
    pub original_request: String,
    #[serde(default)]
    pub selected_agent_id: Option<String>,
    #[serde(default)]
    pub attachments: Vec<String>,
    pub steps: Vec<StepItem>,
    pub current_index: usize,
    #[serde(default = "default_step_plan_status")]
    pub status: String, // "draft" | "running" | "paused" | "completed" | "cancelled"
    #[serde(default)]
    pub paused_after_index: Option<usize>,
}

fn default_step_plan_status() -> String {
    "draft".to_string()
}

impl StepPlanState {
    pub fn new(plan_thread_id: impl Into<String>, steps: Vec<StepItem>) -> Self {
        Self {
            plan_thread_id: plan_thread_id.into(),
            original_request: String::new(),
            selected_agent_id: None,
            attachments: Vec::new(),
            steps,
            current_index: 0,
            status: "running".to_string(),
            paused_after_index: None,
        }
    }

    pub fn next_pending(&mut self) -> Option<&mut StepItem> {
        while self.current_index < self.steps.len() {
            if self.steps[self.current_index].status == "pending" {
                self.steps[self.current_index].status = "running".to_string();
                return Some(&mut self.steps[self.current_index]);
            }
            self.current_index += 1;
        }
        None
    }

    pub fn mark_current_done(&mut self) {
        if let Some(step) = self.steps.get_mut(self.current_index) {
            step.status = "done".to_string();
            self.current_index += 1;
        }
    }

    pub fn is_complete(&self) -> bool {
        self.steps
            .iter()
            .all(|s| s.status == "done" || s.status == "skipped")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrchestratorState {
    pub queue: VecDeque<QueuedRequest>,
    pub active_step_plan: Option<StepPlanState>,
}

impl OrchestratorState {
    pub fn enqueue(&mut self, req: QueuedRequest) {
        if self.queue.iter().any(|existing| existing.id == req.id) {
            return;
        }
        self.queue.push_back(req);
    }

    pub fn dequeue(&mut self) -> Option<QueuedRequest> {
        self.queue.pop_front()
    }

    pub fn remove_from_queue(&mut self, id: &str) -> bool {
        let before = self.queue.len();
        self.queue.retain(|item| item.id != id);
        self.queue.len() != before
    }

    pub fn clear_queue(&mut self) {
        self.queue.clear();
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DelegationMatch {
    pub agent_id: String,
    pub agent_name: String,
    pub body: String,
}

/// Extrai delegação explícita por `@agente` no início de um pedido (ex.: `@reviewer revise este diff`).
pub fn parse_agent_delegation(prompt: &str) -> Option<(String, String)> {
    let trimmed = prompt.trim();
    let rest = trimmed.strip_prefix('@')?;
    let mut parts = rest.splitn(2, char::is_whitespace);
    let mention = parts.next()?.trim();
    if mention.is_empty()
        || !mention
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    let body = parts.next().unwrap_or("").trim().to_string();
    Some((mention.to_string(), body))
}

/// Procura uma menção `@agente` em qualquer linha do texto contra a lista de agentes conhecidos
/// `(id, name)`, ignorando agentes já visitados nesta cadeia de delegação (#112).
pub fn resolve_agent_delegation(
    text: &str,
    known_agents: &[(String, String)],
    visited_ids: &[String],
) -> Option<DelegationMatch> {
    if text.trim().is_empty() || known_agents.is_empty() {
        return None;
    }
    let lower_text = text.to_lowercase();
    let mut best: Option<(usize, &str, &str)> = None;
    for (id, name) in known_agents {
        if visited_ids.iter().any(|v| v == id) {
            continue;
        }
        let needle = format!("@{}", name.trim().to_lowercase());
        if needle.len() <= 1 {
            continue;
        }
        let mut search_from = 0usize;
        while let Some(rel) = lower_text[search_from..].find(&needle) {
            let pos = search_from + rel;
            let after = pos + needle.len();
            let valid_before = pos == 0
                || !lower_text[..pos]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.');
            let valid_after = after >= lower_text.len()
                || !lower_text[after..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-');
            if valid_before && valid_after {
                if best.is_none_or(|(best_pos, _, _)| pos < best_pos) {
                    best = Some((pos, id.as_str(), name.as_str()));
                }
                break;
            }
            search_from = after;
        }
    }
    let (pos, id, name) = best?;
    let after = pos + 1 + name.trim().len();
    let body = text
        .get(after..)
        .unwrap_or("")
        .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ':' | ',' | '-'))
        .trim()
        .to_string();
    Some(DelegationMatch {
        agent_id: id.to_string(),
        agent_name: name.to_string(),
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_and_step_plan_serialize_and_advance() {
        let mut state = OrchestratorState::default();
        state.enqueue(QueuedRequest {
            id: "r1".into(),
            prompt: "corrija o bug".into(),
            selected_agent_id: None,
            thread_id: Some("t1".into()),
            plan_mode: false,
            chat_only: false,
            attachments: vec!["src/main.rs".into()],
            origin_project_root: Some("/tmp/proj".into()),
            origin_chat_id: None,
        });
        state.active_step_plan = Some(StepPlanState::new(
            "t1",
            vec![
                StepItem {
                    index: 0,
                    title: "Passo 1".into(),
                    description: String::new(),
                    prompt: "fazer 1".into(),
                    acceptance: Vec::new(),
                    pause_after: false,
                    thread_id: None,
                    status: "pending".into(),
                },
                StepItem {
                    index: 1,
                    title: "Passo 2".into(),
                    description: String::new(),
                    prompt: "fazer 2".into(),
                    acceptance: Vec::new(),
                    pause_after: true,
                    thread_id: None,
                    status: "pending".into(),
                },
            ],
        ));

        let json = serde_json::to_string(&state).expect("serialize");
        let mut restored: OrchestratorState = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(restored.dequeue().expect("r1").id, "r1");

        let plan = restored.active_step_plan.as_mut().expect("plan");
        assert_eq!(plan.next_pending().expect("step 0").index, 0);
        plan.mark_current_done();
        assert!(!plan.is_complete());
        assert_eq!(plan.next_pending().expect("step 1").index, 1);
        plan.mark_current_done();
        assert!(plan.is_complete());
    }

    #[test]
    fn parses_and_resolves_at_agent_delegation() {
        assert_eq!(
            parse_agent_delegation("@reviewer verifique os testes"),
            Some(("reviewer".to_string(), "verifique os testes".to_string()))
        );
        assert_eq!(parse_agent_delegation("sem mencao"), None);

        let agents = vec![
            ("a1".to_string(), "Planner".to_string()),
            ("a2".to_string(), "Reviewer".to_string()),
        ];
        let matched = resolve_agent_delegation(
            "Concluí a etapa. @Reviewer: por favor valide o diff.",
            &agents,
            &["a1".to_string()],
        )
        .expect("deve encontrar Reviewer");
        assert_eq!(matched.agent_id, "a2");
        assert_eq!(matched.body, "por favor valide o diff.");

        assert!(resolve_agent_delegation(
            "Concluí a etapa. @Reviewer: por favor valide o diff.",
            &agents,
            &["a1".to_string(), "a2".to_string()],
        )
        .is_none());
    }
}
