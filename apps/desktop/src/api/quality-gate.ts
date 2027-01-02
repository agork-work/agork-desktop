import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { DevCheckCommand } from "./dev_harness";
import { falhasDoGate, pedidoDeCorrecao } from "../ui/pedido-correcao";

export interface QualityPreferences {
  customChecks: DevCheckCommand[];
  approvedSignature: string | null;
  approvedSignatures?: Record<string, string>;
  autoEnabled?: boolean | null;
  selectedCheckIds?: string[] | null;
  autoFixEnabled?: boolean | null;
  maxFixAttempts?: number | null;
}
export interface GateRequest {
  root: string;
  projectRoot: string;
  threadId: string | null;
  runId: string | null;
  trigger: "delivery" | "manual" | "prePr" | "fix";
  changedFiles: string[];
  checkIds?: string[];
  customChecks: DevCheckCommand[];
  approvedSignature?: string;
}
export interface GateCheck {
  id: string;
  label: string;
  kind: string;
  command: string;
  args: string[];
  cwd: string;
}
export interface GatePreview { checks: GateCheck[]; signature: string; warnings?: string[]; sharedRules?: boolean; approvalCommands?: string[]; approvalRoot?: string | null }
export interface QualityCheckRecord {
  checkId: string;
  label: string;
  kind: string;
  status: string;
  exitCode: number | null;
  durationMs: number;
  output: string;
}
export interface QualityGateRecord {
  id: string;
  projectRoot: string;
  repoPath: string;
  branch: string | null;
  threadId: string | null;
  runId: string | null;
  trigger: string;
  status: string;
  fingerprint: string | null;
  request: GateRequest | null;
  originRunId: string | null;
  attempt: number;
  fixRunId: string | null;
  stale: boolean;
  changedDuring: string[];
  startedAt: number;
  finishedAt: number | null;
  checks: QualityCheckRecord[];
}
export interface QualityGateEvent {
  kind: "started" | "check-started" | "check-finished" | "finished";
  gateId: string;
  projectRoot: string;
  threadId: string | null;
  runId: string | null;
  gate: QualityGateRecord;
  check: QualityCheckRecord | null;
}

export const qualityGateRepositories = (request: GateRequest) =>
  invoke<{ root: string; changedFiles: string[] }[]>("quality_gate_repositories", { request });
export const previewQualityGate = (request: GateRequest) => invoke<GatePreview>("preview_quality_gate", { request });
/** Pedido de correção com os comandos que falharam; sem o plano, segue só com a saída. */
export async function montarPedidoDeCorrecao(gate: QualityGateRecord, apontamento?: { checkId: string; texto: string }): Promise<string> {
  const falhas = falhasDoGate(gate.checks).filter((c) => !apontamento || c.checkId === apontamento.checkId);
  const plano = gate.request ? await previewQualityGate(gate.request).catch(() => null) : null;
  return pedidoDeCorrecao(
    apontamento ? [apontamento.texto] : falhas.map((c) => `${c.label}\n${c.output}`),
    plano?.checks.filter((c) => falhas.some((f) => f.checkId === c.id)),
  );
}
export const startQualityGate = (request: GateRequest) => invoke<string>("start_quality_gate", { request });
export const cancelQualityGate = (gateId: string) => invoke<void>("cancel_quality_gate", { gateId });
export const invalidateUnfingerprintedQualityGates = (projectRoot: string) =>
  invoke<void>("invalidate_unfingerprinted_quality_gates", { projectRoot });
export const refreshQualityGate = (gateId: string) => invoke<QualityGateRecord | null>("refresh_quality_gate", { gateId });
export const readQualityGateFile = (gateId: string, path: string) => invoke<string>("read_quality_gate_file", { gateId, path });
export const getQualityGate = (gateId: string) => invoke<QualityGateRecord | null>("get_quality_gate", { gateId });
export const listQualityGates = (projectRoot: string, threadId?: string, limit = 50) =>
  invoke<QualityGateRecord[]>("list_quality_gates", { projectRoot, threadId, limit });
export const listenQualityGates = (handler: (event: QualityGateEvent) => void) =>
  listen<QualityGateEvent>("quality-gate-event", ({ payload }) => handler(payload));

export async function loadQualityPreferences(projectRoot: string): Promise<QualityPreferences> {
  const saved = await invoke<QualityPreferences | null>("get_quality_preferences", { projectRoot });
  if (saved) return saved;
  let customChecks: DevCheckCommand[] = [];
  const key = `agork.devHarness.customChecks:${projectRoot}`;
  try {
    const legacy = localStorage.getItem(key);
    if (legacy) {
      const parsed: unknown = JSON.parse(legacy);
      if (Array.isArray(parsed)) customChecks = parsed as DevCheckCommand[];
    }
  } catch { /* mantém a chave original caso não possa ser lida */ }
  const preferences = { customChecks, approvedSignature: null };
  await saveQualityPreferences(projectRoot, preferences);
  try { localStorage.removeItem(key); } catch { /* armazenamento indisponível */ }
  return preferences;
}
export const saveQualityPreferences = (projectRoot: string, preferences: QualityPreferences) =>
  invoke<void>("set_quality_preferences", { projectRoot, preferences });

const generations = new Map<string, number>();
const active = new Map<string, Set<string>>();
export function cancelDeliveryGate(root: string) {
  generations.set(root, (generations.get(root) ?? 0) + 1);
  for (const id of active.get(root) ?? []) void cancelQualityGate(id).catch(console.error);
  active.delete(root);
}
export function deliveryGeneration(root: string) { return generations.get(root) ?? 0; }
export function registerDeliveryGate(root: string, id: string) {
  const ids = active.get(root) ?? new Set<string>();
  ids.add(id);
  active.set(root, ids);
}
export function finishDeliveryGate(root: string, id: string) { active.get(root)?.delete(id); }

export interface QualityFixCycle {
  originRunId: string;
  projectRoot: string;
  root: string;
  attempt: number;
  state: string;
  fixRunId: string | null;
  gateId: string | null;
  fingerprint: string | null;
  tokensInput: number;
  tokensOutput: number;
  acceptedBy: string | null;
  detail: string | null;
}
export const stopQualityFixes = (projectRoot: string) => invoke<void>("stop_quality_fixes", { projectRoot });
export const stopQualityFix = (originRunId: string) => invoke<void>("stop_quality_fix", { originRunId });
export const getQualityFixCycle = (originRunId: string, root: string) => invoke<QualityFixCycle | null>("get_quality_fix_cycle", { originRunId, root });
export interface QualityFixFile { attempt: number; path: string; original: string | null; updated: string | null }
export const getQualityFixFiles = (originRunId: string) => invoke<QualityFixFile[]>("get_quality_fix_files", { originRunId });
export const acceptQualityFix = (originRunId: string, root: string, acceptedBy: string) =>
  invoke<void>("accept_quality_fix", { originRunId, root, acceptedBy });
export const listenQualityFixes = (handler: (cycle: QualityFixCycle) => void) =>
  listen<QualityFixCycle>("quality-fix-event", ({ payload }) => handler(payload));

export const waitQualityDelivery = (gateIds: string[]) => invoke<string | null>("wait_quality_delivery", { gateIds });

export const continueQualityFix = (gateId: string) => invoke<void>("continue_quality_fix", { gateId });

export const qualityGateOverview = (projectRoots: string[], refresh = false) =>
  invoke<import("../ui/estado-quality-gate").ResumoGate[]>("quality_gate_overview", { projectRoots, refresh });
export const acceptQualityGate = (gateId: string, acceptedBy: string) =>
  invoke<void>("accept_quality_gate", { gateId, acceptedBy });
export interface QualityReportStats {
  deliveries: number;
  firstPass: number;
  incomplete: number;
  rate: number | null;
  failures: Record<string, number>;
  resolved: number;
  tokens: number;
}
export const qualityGateReport = (projectRoot: string) =>
  invoke<QualityReportStats>("quality_gate_report", { projectRoot });
