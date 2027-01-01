import { invoke } from "@tauri-apps/api/core";

export interface OrchestratorQueuedRequest {
  id: string;
  prompt: string;
  selectedAgentId?: string | null;
  threadId?: string | null;
  planMode: boolean;
  chatOnly: boolean;
  attachments: string[];
  originProjectRoot?: string | null;
  originChatId?: string | null;
}

export interface OrchestratorStepItem {
  index: number;
  title: string;
  description: string;
  prompt: string;
  acceptance: string[];
  pauseAfter: boolean;
  threadId?: string | null;
  status: "pending" | "running" | "done" | "failed" | "skipped";
}

export interface OrchestratorStepPlanState {
  planThreadId: string;
  originalRequest: string;
  selectedAgentId?: string | null;
  attachments: string[];
  steps: OrchestratorStepItem[];
  currentIndex: number;
  status: "draft" | "awaiting_approval" | "running" | "paused" | "completed" | "failed" | "cancelled";
  pausedAfterIndex?: number | null;
}

export interface OrchestratorState {
  queue: OrchestratorQueuedRequest[];
  activeStepPlan: OrchestratorStepPlanState | null;
}

export interface OrchestratorDequeueResult {
  request: OrchestratorQueuedRequest | null;
  state: OrchestratorState;
}

export interface OrchestratorDelegationMatch {
  agentId: string;
  agentName: string;
  body: string;
}

export function orchestratorGetState(scope: string): Promise<OrchestratorState> {
  return invoke<OrchestratorState>("orchestrator_get_state", { scope });
}

export function orchestratorEnqueue(
  scope: string,
  request: OrchestratorQueuedRequest,
): Promise<OrchestratorState> {
  return invoke<OrchestratorState>("orchestrator_enqueue", { scope, request });
}

export function orchestratorDequeue(scope: string): Promise<OrchestratorDequeueResult> {
  return invoke<OrchestratorDequeueResult>("orchestrator_dequeue", { scope });
}

export function orchestratorRemoveQueued(
  scope: string,
  requestId: string,
): Promise<OrchestratorState> {
  return invoke<OrchestratorState>("orchestrator_remove_queued", { scope, requestId });
}

export function orchestratorSetStepPlan(
  scope: string,
  plan: OrchestratorStepPlanState | null,
): Promise<OrchestratorState> {
  return invoke<OrchestratorState>("orchestrator_set_step_plan", { scope, plan });
}

export function orchestratorResolveDelegation(
  text: string,
  visited: string[],
): Promise<OrchestratorDelegationMatch | null> {
  return invoke<OrchestratorDelegationMatch | null>("orchestrator_resolve_delegation", {
    text,
    visited,
  });
}
