import { useSyncExternalStore } from "react";

export interface RunApproval {
  runId: string;
  approvalId: string;
  threadId: string | null;
  kind: "plan" | "tasks";
  plan: string;
  stepApproval: boolean;
}

let approvals: RunApproval[] = [];
const listeners = new Set<() => void>();
const notify = () => { for (const listener of listeners) listener(); };
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
};
const snapshot = () => approvals;
export const listarAprovacoesPendentes = snapshot;

export function registrarAprovacao(approval: RunApproval) {
  approvals = [...approvals.filter((item) => item.runId !== approval.runId), approval];
  notify();
}

export function concluirAprovacao(approvalId: string) {
  const next = approvals.filter((item) => item.approvalId !== approvalId);
  if (next.length !== approvals.length) { approvals = next; notify(); }
}

export function concluirAprovacoesDaExecucao(runId: string | undefined) {
  if (!runId) return;
  const next = approvals.filter((item) => item.runId !== runId);
  if (next.length !== approvals.length) { approvals = next; notify(); }
}

export function useRunApprovals() {
  return useSyncExternalStore(subscribe, snapshot, snapshot);
}
