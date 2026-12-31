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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepItem {
    pub index: usize,
    pub title: String,
    pub prompt: String,
    pub status: String, // "pending" | "running" | "done" | "failed"
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepPlanState {
    pub plan_thread_id: String,
    pub steps: Vec<StepItem>,
    pub current_index: usize,
}

impl StepPlanState {
    pub fn new(plan_thread_id: impl Into<String>, steps: Vec<StepItem>) -> Self {
        Self {
            plan_thread_id: plan_thread_id.into(),
            steps,
            current_index: 0,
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
        self.steps.iter().all(|s| s.status == "done")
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
        self.queue.push_back(req);
    }

    pub fn dequeue(&mut self) -> Option<QueuedRequest> {
        self.queue.pop_front()
    }

    pub fn clear_queue(&mut self) {
        self.queue.clear();
    }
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
        });
        state.active_step_plan = Some(StepPlanState::new(
            "t1",
            vec![
                StepItem {
                    index: 0,
                    title: "Passo 1".into(),
                    prompt: "fazer 1".into(),
                    status: "pending".into(),
                },
                StepItem {
                    index: 1,
                    title: "Passo 2".into(),
                    prompt: "fazer 2".into(),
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
    fn parses_at_agent_delegation() {
        assert_eq!(
            parse_agent_delegation("@reviewer verifique os testes"),
            Some(("reviewer".to_string(), "verifique os testes".to_string()))
        );
        assert_eq!(parse_agent_delegation("sem mencao"), None);
    }
}
