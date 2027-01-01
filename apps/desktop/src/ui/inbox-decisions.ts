import { useSyncExternalStore } from "react";
import type { InboxItem } from "./inbox-types";
import type { PlannedStep } from "./step-plan";

export interface StepDecision {
  item: InboxItem;
  approved: boolean;
  feedback: string;
  steps?: PlannedStep[];
}

let pending: StepDecision[] = [];
const handled = new Set<string>();
const startedPlans = new Set<string>();
const listeners = new Set<() => void>();
const notify = () => { for (const listener of listeners) listener(); };
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
};
const snapshot = () => pending;

export function publicarDecisaoPassos(decision: StepDecision): boolean {
  if (handled.has(decision.item.id) || pending.some((entry) => entry.item.id === decision.item.id)) return false;
  pending = [...pending, decision];
  notify();
  return true;
}

export function consumirDecisaoPassos(id: string): StepDecision | undefined {
  const decision = pending.find((entry) => entry.item.id === id);
  if (!decision || handled.has(id)) return undefined;
  handled.add(id);
  pending = pending.filter((entry) => entry.item.id !== id);
  notify();
  return decision;
}

export function iniciarPlanoUmaVez(threadId: string): boolean {
  if (startedPlans.has(threadId)) return false;
  startedPlans.add(threadId);
  return true;
}

export function useStepDecisions() {
  return useSyncExternalStore(subscribe, snapshot, snapshot);
}
