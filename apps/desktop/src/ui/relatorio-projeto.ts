import type { ChatMessage } from "./chat-types";

export interface ReportThread {
  id: string;
  title: string;
  status?: string;
  messages?: ChatMessage[];
}

export interface ReportRow {
  id: string;
  title: string;
  isDone: boolean;
  agents: string[];
  input: number;
  output: number;
  total: number;
  missingUsage: boolean;
}

export function calcularRelatorioProjeto(threads: ReportThread[], messages: ChatMessage[]) {
  const rows = new Map<string, ReportRow>(threads.map(thread => [thread.id, {
    id: thread.id, title: thread.title, isDone: thread.status === "done" || thread.status === "completed",
    agents: [], input: 0, output: 0, total: 0, missingUsage: false,
  }]));
  const agents = new Map<string, { name: string; messages: number; tokens: number }>();
  const seen = new Set<string>();
  const unassigned: ReportRow = { id: "", title: "", isDone: false, agents: [], input: 0, output: 0, total: 0, missingUsage: false };
  let totalInput = 0;
  let totalOutput = 0;
  let missingUsage = false;
  const record = (message: ChatMessage, fallbackThread?: string) => {
    if (message.id && seen.has(message.id)) return;
    if (message.id) seen.add(message.id);
    const row = rows.get(message.threadId ?? message.id ?? fallbackThread ?? "") ?? unassigned;
    const input = message.usage?.inputTokens ?? 0;
    const output = message.usage?.outputTokens ?? 0;
    totalInput += input;
    totalOutput += output;
    row.input += input;
    row.output += output;
    row.total += input + output;
    if (message.role === "assistant" && (message.agentId || message.name?.trim()) && message.name?.trim().toLowerCase() !== "agork") {
      const key = message.agentId || message.name!.trim();
      const name = message.name?.trim() || key;
      const agent = agents.get(key) ?? { name, messages: 0, tokens: 0 };
      agent.messages++;
      agent.tokens += input + output;
      agents.set(key, agent);
      if (!row.agents.includes(name)) row.agents.push(name);
      if (!message.usage) { row.missingUsage = true; missingUsage = true; }
    }
  };
  for (const message of messages) record(message);
  for (const thread of threads) for (const message of thread.messages ?? []) record(message, thread.id);
  const threadRows = [...rows.values()].sort((a, b) => b.total - a.total || a.title.localeCompare(b.title));
  const doneThreads = threadRows.filter(row => row.isDone).length;
  return {
    threadRows, unassigned, doneThreads, openThreads: threadRows.length - doneThreads,
    totalInput, totalOutput, totalTokens: totalInput + totalOutput, missingUsage,
    agentsCount: agents.size,
    agentsList: [...agents.values()].sort((a, b) => b.tokens - a.tokens || b.messages - a.messages),
    maxThreadTokens: Math.max(1, ...threadRows.map(row => row.total)),
  };
}
