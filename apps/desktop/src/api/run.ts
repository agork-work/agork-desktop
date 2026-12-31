import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { RunEvent } from "./types";

// Progresso sai pelo evento run-event; start_run só confirma o início.
export const iniciarExecucao = (request: string, selectedAgent?: string, chatOnly = false, planMode = false, attachments: string[] = [], threadId?: string, runId?: string, worktreePath?: string) =>
  invoke<void>("start_run", { request, selectedAgent: selectedAgent ?? null, chatOnly, planMode, attachments, threadId: threadId ?? null, runId: runId ?? null, editorMode: false, editorWorkspaceRoot: null, worktreePath: worktreePath ?? null });

// Responde à aprovação pendente do plano.
export const decidirPlano = (approved: boolean, feedback: string, approvalId: string, runId?: string) =>
  invoke<void>("decide_plan", { approved, feedback, approvalId, runId: runId ?? null });

export const cancelarExecucao = (runId?: string) => invoke<void>("cancel_run", { runId: runId ?? null });

export const cancelarSubagente = (subagentRunId: string) =>
  invoke<boolean>("cancel_subagent", { subagentRunId });

export const salvarImagemColada = (bytes: number[], mimeType: string, chatOnly: boolean, selectedAgent?: string) =>
  invoke<string>("save_pasted_image", { bytes, mimeType, chatOnly, selectedAgent: selectedAgent ?? null });

export function ouvirRunEvent(tratar: (evento: RunEvent) => void): Promise<UnlistenFn> {
  return listen<RunEvent>("run-event", (evento) => tratar(evento.payload));
}
