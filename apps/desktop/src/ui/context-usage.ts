import type { Agent } from "../api/types";
import type { ChatMessage } from "./chat-types";

export interface AgentContextMetrics {
  key: string;
  agentId: string | null;
  agentName: string;
  model: string | null;
  limit: number | null;
  currentTokens: number;
  isEstimated: boolean;
  accumulatedInputTokens: number;
  accumulatedOutputTokens: number;
  accumulatedTotalTokens: number;
  lastInputTokens: number;
  lastOutputTokens: number;
  messageCount: number;
  pct: number | null;
}

export type ContextConsumptionLevel = "normal" | "high" | "critical";

export interface ContextUsageAnalysis {
  scopeLabel: string;
  messageCount: number;
  totalAccumulatedInputTokens: number;
  totalAccumulatedOutputTokens: number;
  totalAccumulatedTokens: number;
  estimatedHistoryTokens: number;
  activeWindowTokens: number;
  activeWindowLimit: number | null;
  activeWindowPct: number | null;
  isEstimated: boolean;
  peakAgentPct: number;
  displayPct: number | null;
  agents: AgentContextMetrics[];
  level: ContextConsumptionLevel;
  reason: { texto: string; vars: Record<string, string | number> } | null;
  activeAgentName: string | null;
  activeModel: string | null;
  lastUsage: { inputTokens: number; outputTokens: number } | null;
}

export function limiteContextoModelo(model?: string | null): number | null {
  const m = (model ?? "").toLowerCase().trim();
  if (!m) return null;
  if (/(?:^|[-_/:])1m(?:$|[-_/:])/.test(m)) return 1_000_000;
  if (/(?:^|[-_/:])2m(?:$|[-_/:])/.test(m)) return 2_000_000;
  if (m.includes("nemotron-3") || m.includes("nemotron-super") || m.includes("nemotron-ultra")) return 1_000_000;
  if (m.includes("nemotron")) return 128_000;
  if (m.includes("gemini-1.5-pro")) return 2_000_000;
  if (m.includes("gemini")) return 1_000_000;
  // https://platform.claude.com/docs/en/models/overview
  if (/claude-(opus-(4-6|5)|sonnet-(4-6|5)|haiku-5)/.test(m)) return 1_000_000;
  if (/claude-(opus-(4-[015]|3)|sonnet-(4-[015]|3)|haiku-(4-5|3))/.test(m)) return 200_000;
  // https://developers.openai.com/api/docs/models
  if (/gpt-6\.[123]-(astra|sol|terra|luna)/.test(m)) return 1_050_000;
  if (/gpt-5\.4(?:-pro)?(?:$|-[0-9])/.test(m)) return 1_050_000;
  if (m.includes("gpt-4.1")) return 1_047_576;
  if (/gpt-5(?:$|[-.])/.test(m)) return 400_000;
  if (/(?:^|[/:])(o3|o4-mini|o1)(?:$|[-/])/.test(m)) return 200_000;
  if (m.includes("gpt-4o") || m.includes("gpt-4-turbo")) return 128_000;
  if (m.includes("llama-4")) return 1_000_000;
  if (m.includes("llama-3.1") || m.includes("llama-3.2") || m.includes("llama-3.3")) return 128_000;
  if (m.includes("qwen3") || m.includes("qwen-3")) return 262_144;
  if (m.includes("qwen")) return 128_000;
  if (m.includes("grok-4-fast")) return 2_000_000;
  if (m.includes("grok-4") || m.includes("grok-3")) return 256_000;
  if (m.includes("devstral") || m.includes("codestral") || m.includes("mistral-large")) return 256_000;
  if (m.includes("mistral")) return 128_000;
  if (m.includes("minimax")) return 1_000_000;
  if (m.includes("kimi-k2") || m.includes("kimi")) return 256_000;
  if (m.includes("deepseek") || m.includes("glm-4")) return 128_000;
  if (m.includes("nova-premier") || m.includes("nova-pro") || m.includes("nova-lite")) return 300_000;
  if (m.includes("nova-micro")) return 128_000;
  return null;
}

export function formatarTokens(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(n);
}

export function analyzeContextUsage(params: {
  mensagensContexto: ChatMessage[];
  allMessages: ChatMessage[];
  selectedAgent?: Agent | null;
  resolveAgent: (message: ChatMessage) => Agent | undefined;
  chatOnly: boolean;
  hasActiveThread: boolean;
}): ContextUsageAnalysis {
  const { mensagensContexto, selectedAgent, resolveAgent, chatOnly, hasActiveThread } = params;

  const ultimoAgenteMsg = [...mensagensContexto].reverse().find((m) =>
    m.role === "assistant" && (!selectedAgent || (m.agentId ?? resolveAgent(m)?.id) === selectedAgent.id)
  );
  const agenteAtivo = selectedAgent ?? (ultimoAgenteMsg ? resolveAgent(ultimoAgenteMsg) : undefined);
  const modeloAtivo = ultimoAgenteMsg?.model ?? agenteAtivo?.model ?? null;

  const estimativaChars = mensagensContexto.reduce((acc, m) => acc + (m.text?.length ?? 0), 0);
  const estimatedHistoryTokens = Math.ceil(estimativaChars / 4);

  const lastUsageMsg = [...mensagensContexto]
    .reverse()
    .find((m) => m.role === "assistant" && m.usage && (m.usage.inputTokens > 0 || m.usage.outputTokens > 0));
  const lastUsage = lastUsageMsg?.usage ?? null;

  // Ocupação real da janela (#140): usa exclusivamente `contextWindow` da última resposta;
  // conversas antigas ou provedores sem `contextWindow` caem para estimativa, nunca `usage` somado.
  const lastContext = ultimoAgenteMsg?.contextWindow;
  const hasContext = Boolean(lastContext && lastContext.usedTokens > 0);
  const isEstimated = !hasContext && mensagensContexto.length > 0;
  const activeWindowTokens = hasContext ? lastContext!.usedTokens : estimatedHistoryTokens;
  const activeWindowLimit = lastContext?.limitTokens ?? limiteContextoModelo(modeloAtivo);
  const rawActivePct =
    activeWindowLimit && activeWindowLimit > 0
      ? Math.round((activeWindowTokens / activeWindowLimit) * 100)
      : null;
  if (rawActivePct !== null && rawActivePct > 100) {
    console.warn("[agork:context-window] ocupação calculada acima de 100%:", {
      activeWindowTokens,
      activeWindowLimit,
      modeloAtivo,
    });
  }
  const activeWindowPct = rawActivePct;

  // Agrupamento individual por agente dentro do contexto atual
  const agentMap = new Map<
    string,
    {
      agentId: string | null;
      agentName: string;
      model: string | null;
      accumulatedInputTokens: number;
      accumulatedOutputTokens: number;
      lastInputTokens: number;
      lastOutputTokens: number;
      lastContextTokens: number | null;
      lastContextLimit: number | null;
      hasUsage: boolean;
      estimatedChars: number;
      messageCount: number;
    }
  >();

  let totalAccumulatedInputTokens = 0;
  let totalAccumulatedOutputTokens = 0;

  for (const msg of mensagensContexto) {
    if (msg.role !== "assistant") continue;
    const resolved = resolveAgent(msg);
    const agentId = msg.agentId ?? resolved?.id ?? null;
    const agentName = resolved?.name ?? msg.name ?? "Agork";
    const key = agentId ?? `name:${agentName}`;
    const model = resolved?.model ?? msg.model ?? null;

    let entry = agentMap.get(key);
    if (!entry) {
      entry = {
        agentId,
        agentName,
        model,
        accumulatedInputTokens: 0,
        accumulatedOutputTokens: 0,
        lastInputTokens: 0,
        lastOutputTokens: 0,
        lastContextTokens: null,
        lastContextLimit: null,
        hasUsage: false,
        estimatedChars: 0,
        messageCount: 0,
      };
      agentMap.set(key, entry);
    }

    if (model) entry.model = model;
    entry.messageCount += 1;
    entry.estimatedChars += msg.text?.length ?? 0;

    entry.lastContextTokens = msg.contextWindow?.usedTokens && msg.contextWindow.usedTokens > 0
      ? msg.contextWindow.usedTokens : null;
    entry.lastContextLimit = msg.contextWindow?.limitTokens && msg.contextWindow.limitTokens > 0
      ? msg.contextWindow.limitTokens : null;

    if (msg.usage && (msg.usage.inputTokens > 0 || msg.usage.outputTokens > 0)) {
      entry.hasUsage = true;
      entry.accumulatedInputTokens += msg.usage.inputTokens;
      entry.accumulatedOutputTokens += msg.usage.outputTokens;
      entry.lastInputTokens = msg.usage.inputTokens;
      entry.lastOutputTokens = msg.usage.outputTokens;
      totalAccumulatedInputTokens += msg.usage.inputTokens;
      totalAccumulatedOutputTokens += msg.usage.outputTokens;
    }
  }

  const agents: AgentContextMetrics[] = Array.from(agentMap.entries())
    .map(([key, entry]) => {
      const limit = entry.lastContextLimit ?? limiteContextoModelo(entry.model);
      const agentEstimated = entry.lastContextTokens === null;
      const currentTokens = entry.lastContextTokens ?? Math.ceil(entry.estimatedChars / 4);
      const accumulatedTotalTokens = entry.hasUsage
        ? entry.accumulatedInputTokens + entry.accumulatedOutputTokens
        : Math.ceil(entry.estimatedChars / 4);
      const pct = limit && limit > 0 ? Math.round((currentTokens / limit) * 100) : null;
      return {
        key,
        agentId: entry.agentId,
        agentName: entry.agentName,
        model: entry.model,
        limit,
        currentTokens,
        isEstimated: agentEstimated,
        accumulatedInputTokens: entry.accumulatedInputTokens,
        accumulatedOutputTokens: entry.accumulatedOutputTokens,
        accumulatedTotalTokens,
        lastInputTokens: entry.lastInputTokens,
        lastOutputTokens: entry.lastOutputTokens,
        messageCount: entry.messageCount,
        pct,
      };
    })
    .sort((a, b) => (b.pct ?? -1) - (a.pct ?? -1) || b.accumulatedTotalTokens - a.accumulatedTotalTokens);

  const peakAgent = agents[0] ?? null;
  const peakAgentPct = peakAgent?.pct ?? 0;
  // `displayPct` reflete o agente ativo, nunca o pior agente inativo (#140).
  const displayPct = activeWindowPct;
  const totalAccumulatedTokens =
    totalAccumulatedInputTokens + totalAccumulatedOutputTokens > 0
      ? totalAccumulatedInputTokens + totalAccumulatedOutputTokens
      : estimatedHistoryTokens;

  let level: ContextConsumptionLevel = "normal";
  let reason: ContextUsageAnalysis["reason"] = null;

  if (displayPct !== null) {
    if (!isEstimated && displayPct >= 85) {
      level = "critical";
      reason = { texto: "O contexto atual atingiu {pct}% da janela do modelo.", vars: { pct: displayPct } };
    } else if (displayPct >= 65) {
      level = "high";
      reason = { texto: "O contexto atual já ocupa {pct}% da janela do modelo.", vars: { pct: displayPct } };
    }
  }

  return {
    scopeLabel: chatOnly ? "Chat" : hasActiveThread ? "Thread ativa" : "Nova thread",
    messageCount: mensagensContexto.length,
    totalAccumulatedInputTokens,
    totalAccumulatedOutputTokens,
    totalAccumulatedTokens,
    estimatedHistoryTokens,
    activeWindowTokens,
    activeWindowLimit,
    activeWindowPct,
    isEstimated,
    peakAgentPct,
    displayPct,
    agents,
    level,
    reason,
    activeAgentName: agenteAtivo?.name ?? null,
    activeModel: modeloAtivo,
    lastUsage,
  };
}

