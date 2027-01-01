import type { PlannedStep, StepPlanExecution } from "./step-plan";

export type InboxItemKind = "step-plan" | "workflow-approval" | "delivery" | "release-notes" | "quality-gate" | "ci-check" | "question";
export type InboxItemStatus = "pending" | "approved" | "rejected" | "completed";

export interface InboxItem {
  /** ID curto legível e referenciável pelos agentes (ex.: INB-001). */
  id: string;
  kind: InboxItemKind;
  status: InboxItemStatus;
  read: boolean;
  title: string;
  summary: string;
  body: string;
  projectRoot: string;
  projectName: string;
  threadId: string;
  agentName?: string;
  approvalId?: string;
  runId?: string;
  gateId?: string;
  steps?: PlannedStep[];
  stepPlan?: StepPlanExecution;
  changedFiles?: string[];
  feedback?: string;
  createdAt: number;
  updatedAt: number;
}

const STORAGE_KEY = "agork.inbox.items.v1";
const COUNTER_KEY = "agork.inbox.counter.v1";

export function gerarProximoInboxId(): string {
  try {
    const atual = Number(localStorage.getItem(COUNTER_KEY) ?? "0") || 0;
    const proximo = atual + 1;
    localStorage.setItem(COUNTER_KEY, String(proximo));
    return `INB-${String(proximo).padStart(3, "0")}`;
  } catch {
    return `INB-${Math.floor(100 + Math.random() * 900)}`;
  }
}

export function carregarInboxItems(): InboxItem[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? (parsed as InboxItem[]) : [];
  } catch {
    return [];
  }
}

export function salvarInboxItems(items: InboxItem[]): void {
  try {
    // Mantém os últimos 200 itens para não estourar cota do localStorage.
    localStorage.setItem(STORAGE_KEY, JSON.stringify(items.slice(0, 200)));
  } catch {
    // Ignora se o storage estiver indisponível.
  }
}

/**
 * Formata um item do Inbox em Markdown para que agentes consigam lê-lo
 * quando referenciado pelo ID (ex.: INB-001) ou ao receber feedback.
 */
export function formatarInboxItemParaAgente(item: InboxItem): string {
  const linhas = [
    `# [${item.id}] ${item.title}`,
    `- Tipo: ${item.kind}`,
    `- Status: ${item.status}`,
    `- Projeto: ${item.projectName}`,
  ];
  if (item.summary) linhas.push("", "## Resumo", item.summary);
  if (item.kind === "quality-gate") linhas.push("", "## Falha de verificação", item.body.slice(0, 3000));
  if (item.steps && item.steps.length > 0) {
    linhas.push(
      "",
      "## Passos",
      ...item.steps.map((step, idx) => `${idx + 1}. **${step.title}**: ${step.prompt}`),
    );
  }
  if (item.changedFiles && item.changedFiles.length > 0) {
    linhas.push("", "## Arquivos alterados", ...item.changedFiles.map((f) => `- \`${f}\``));
  }
  if (item.feedback) linhas.push("", "## Comentário do usuário", item.feedback);
  return linhas.join("\n");
}
