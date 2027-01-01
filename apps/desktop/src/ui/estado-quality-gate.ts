export type SeloGate = "verificando" | "passou" | "falhou" | "incompleto" | "desatualizado" | "nao_verificado";

export interface ResumoGate {
  id: string;
  projectRoot: string;
  repoPath: string;
  branch: string | null;
  currentBranch: string | null;
  threadId: string | null;
  originRunId: string | null;
  trigger: string;
  status: string;
  fingerprint: string | null;
  stale: boolean;
  startedAt: number;
  finishedAt: number | null;
  changed: boolean;
  attempt: number;
  fixState: string | null;
  fixGateId: string | null;
  autoFixEnabled: boolean;
  tokens: number;
  firstError: string | null;
  checks: { kind: string; label: string; status: string; durationMs: number }[];
}

export function estadoDoGate(g: ResumoGate): SeloGate {
  if (["fixing", "verifying", "waiting"].includes(g.fixState ?? "")) return "verificando";
  if (g.stale) return "desatualizado";
  if (g.fixState === "accepted" || g.fixState === "passed") return "passou";
  if (g.status === "running") return "verificando";
  if (g.status === "passed") return "passou";
  if (g.status === "failed") return "falhou";
  return "incompleto";
}

export function entregasRecentes(resultados: ResumoGate[]): ResumoGate[] {
  return resultados.filter((g) => g.trigger === "delivery").sort((a, b) => b.startedAt - a.startedAt);
}

export function seloDaThread(resultados: ResumoGate[], threadId: string): SeloGate | null {
  const porRepo = new Map<string, ResumoGate>();
  for (const g of entregasRecentes(resultados)) {
    if (g.threadId === threadId && !porRepo.has(g.repoPath)) porRepo.set(g.repoPath, g);
  }
  const estados = [...porRepo.values()].map(estadoDoGate);
  if (estados.includes("falhou")) return "falhou";
  if (estados.includes("verificando")) return "verificando";
  return null;
}

export function seloDoRepositorio(resultados: ResumoGate[], repo: string, branch: string | null): SeloGate {
  const gate = resultados.filter((g) => g.trigger !== "fix" && g.repoPath === repo && g.branch === branch)
    .sort((a, b) => b.startedAt - a.startedAt)[0];
  if (!gate) return "nao_verificado";
  return estadoDoGate(gate);
}

export function precisaDeAcao(g: ResumoGate): boolean {
  if (g.trigger !== "delivery" || !g.threadId || g.stale || estadoDoGate(g) !== "falhou") return false;
  if (["review", "exhausted", "interrupted"].includes(g.fixState ?? "")) return true;
  return !g.autoFixEnabled && !g.fixState;
}

export function qualidadePorThread(resultados: ResumoGate[]): ResumoGate[] {
  const latest = new Map<string, ResumoGate>();
  for (const g of entregasRecentes(resultados)) {
    if (g.threadId && !latest.has(g.threadId)) latest.set(g.threadId, g);
  }
  return [...latest.values()];
}

export function acoesDeQualidade(resultados: ResumoGate[]): ResumoGate[] {
  const latest = new Map<string, ResumoGate>();
  for (const g of entregasRecentes(resultados)) {
    if (!g.threadId) continue;
    const key = JSON.stringify([g.projectRoot, g.threadId, g.repoPath]);
    if (!latest.has(key)) latest.set(key, g);
  }
  return [...latest.values()].filter(precisaDeAcao);
}

export function resumoRelatorioQualidade(resultados: ResumoGate[]) {
  const entregas = entregasRecentes(resultados).filter((g) => g.changed);
  const groups = new Map<string, ResumoGate[]>();
  for (const g of entregas) {
    const key = g.originRunId ?? g.id;
    groups.set(key, [...(groups.get(key) ?? []), g]);
  }
  let firstPass = 0, incomplete = 0;
  for (const gates of groups.values()) {
    if (gates.some((g) => !["passed", "failed"].includes(g.status))) incomplete++;
    else if (gates.every((g) => g.status === "passed")) firstPass++;
  }
  const failures: Record<string, number> = {};
  let resolved = 0, tokens = 0;
  for (const g of entregas) {
    for (const c of g.checks) if (["failed", "timed_out"].includes(c.status)) failures[c.kind] = (failures[c.kind] ?? 0) + 1;
    if (g.fixState === "passed" && g.attempt > 0) resolved++;
    tokens += g.tokens;
  }
  const valid = groups.size - incomplete;
  return { deliveries: groups.size, firstPass, incomplete, rate: valid >= 5 ? Math.round(firstPass / valid * 100) : null,
    failures, resolved, tokens, history: [...resultados].sort((a, b) => b.startedAt - a.startedAt).slice(0, 20) };
}
