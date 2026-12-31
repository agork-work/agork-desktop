import {
  Alert,
  Badge,
  Box,
  Button,
  Divider,
  Group,
  Popover,
  ScrollArea,
  Stack,
  Text,
  Tooltip,
  UnstyledButton,
} from "@mantine/core";
import {
  IconAlertTriangle,
  IconArrowsSplit2,
  IconFileAnalytics,
  IconFilePlus,
  IconMinimize,
} from "@tabler/icons-react";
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
  if (m.includes("claude-opus-4-6") || m.includes("claude-opus-5") || m.includes("claude-sonnet-4-6") || m.includes("claude-sonnet-5")) return 1_000_000;
  if (m.includes("claude")) return 200_000;
  if (m.includes("gpt-4.1")) return 1_000_000;
  if (m.includes("gpt-5") || m.includes("gpt-6")) return 400_000;
  if (m.includes("o3") || m.includes("o4") || m.includes("o1") || m.includes("codex")) return 200_000;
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
  const { mensagensContexto, allMessages, selectedAgent, resolveAgent, chatOnly, hasActiveThread } = params;

  const ultimoAgenteMsg =
    [...mensagensContexto].reverse().find((m) => m.role === "assistant") ??
    [...allMessages].reverse().find((m) => m.role === "assistant");
  const agenteAtivo = selectedAgent ?? (ultimoAgenteMsg ? resolveAgent(ultimoAgenteMsg) : undefined);
  const modeloAtivo = agenteAtivo?.model ?? ultimoAgenteMsg?.model ?? null;

  const estimativaChars = mensagensContexto.reduce((acc, m) => acc + (m.text?.length ?? 0), 0);
  const estimatedHistoryTokens = Math.ceil(estimativaChars / 4);

  const lastUsageMsg = [...mensagensContexto]
    .reverse()
    .find((m) => m.role === "assistant" && m.usage && (m.usage.inputTokens > 0 || m.usage.outputTokens > 0));
  const lastUsage = lastUsageMsg?.usage ?? null;

  // Ocupação real da janela (#140): usa exclusivamente `contextWindow` da última resposta;
  // conversas antigas ou provedores sem `contextWindow` caem para estimativa, nunca `usage` somado.
  const lastContextMsg = [...mensagensContexto]
    .reverse()
    .find((m) => m.role === "assistant" && m.contextWindow && m.contextWindow.usedTokens > 0);
  const lastLimitMsg = [...mensagensContexto]
    .reverse()
    .find((m) => m.role === "assistant" && m.contextWindow?.limitTokens && m.contextWindow.limitTokens > 0);

  const isEstimated = !lastContextMsg && mensagensContexto.length > 0;
  const activeWindowTokens = lastContextMsg
    ? lastContextMsg.contextWindow!.usedTokens
    : estimatedHistoryTokens;
  const activeWindowLimit =
    lastLimitMsg?.contextWindow?.limitTokens ?? limiteContextoModelo(modeloAtivo);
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

    if (msg.contextWindow) {
      if (msg.contextWindow.usedTokens > 0) {
        entry.lastContextTokens = msg.contextWindow.usedTokens;
      }
      if (msg.contextWindow.limitTokens && msg.contextWindow.limitTokens > 0) {
        entry.lastContextLimit = msg.contextWindow.limitTokens;
      }
    }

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

export interface ContextBlock {
  id: string;
  index: number;
  kind: "initial" | "new" | "split" | "report";
  label: string;
  messages: ChatMessage[];
}

export function splitIntoContextBlocks(messages: ChatMessage[]): ContextBlock[] {
  const blocks: ContextBlock[] = [
    { id: "block-1", index: 1, kind: "initial", label: "Contexto #1", messages: [] },
  ];
  for (const msg of messages) {
    if (msg.contextBoundary) {
      const nextIndex = blocks.length + 1;
      blocks.push({
        id: msg.contextBoundary.blockId,
        index: nextIndex,
        kind: msg.contextBoundary.kind,
        label: msg.contextBoundary.label || `Contexto #${nextIndex}`,
        messages: [],
      });
      continue;
    }
    blocks[blocks.length - 1].messages.push(msg);
  }
  return blocks;
}

export function getActiveContextBlock(messages: ChatMessage[]): ContextBlock {
  const blocks = splitIntoContextBlocks(messages);
  return blocks[blocks.length - 1];
}

export function buildAllContextsReportPrompt(
  groups: { label: string; messages: ChatMessage[] }[],
  t: (key: string, params?: Record<string, string | number>) => string,
): string {
  const nonEmpty = groups.filter((g) => g.messages.length > 0);
  const sections = nonEmpty.map((group, idx) => {
    const firstUser = group.messages.find((m) => m.role === "user");
    const lastAssistant = [...group.messages].reverse().find((m) => m.role === "assistant");
    const pedido = (firstUser?.text ?? group.messages[0]?.text ?? "")
      .replace(/\s+/g, " ")
      .trim()
      .slice(0, 140);
    const conclusao = (lastAssistant?.text ?? "")
      .replace(/\s+/g, " ")
      .trim()
      .slice(0, 200);
    const linhas = [
      `### ${idx + 1}. ${group.label} (${group.messages.length} msgs)`,
      pedido ? `- ${t("Solicitação")}: ${pedido}${pedido.length >= 140 ? "…" : ""}` : null,
      conclusao ? `- ${t("Último resultado")}: ${conclusao}${conclusao.length >= 200 ? "…" : ""}` : null,
    ].filter(Boolean);
    return linhas.join("\n");
  });

  return [
    t("Gere um relatório/resumo consolidado com base nos contextos abaixo (decisões, progresso, pendências e próximos passos):"),
    "",
    ...sections,
  ].join("\n");
}

interface ContextUsageBarProps {
  analysis: ContextUsageAnalysis;
  canCompact: boolean;
  canReport?: boolean;
  onCompact: () => void;
  onSplit: () => void;
  onNewContext: () => void;
  onGenerateReport?: () => void;
  t: (key: string, params?: Record<string, string | number>) => string;
}

export function ContextUsageBar({
  analysis,
  canCompact,
  canReport = false,
  onCompact,
  onSplit,
  onNewContext,
  onGenerateReport,
  t,
}: ContextUsageBarProps) {
  const pctValue = analysis.displayPct;
  const barWidthPct = pctValue !== null ? Math.min(100, Math.max(0, pctValue)) : 0;
  const pctLabel =
    pctValue !== null
      ? `${analysis.isEstimated ? "≈ " : ""}${pctValue}%`
      : `${analysis.isEstimated ? "≈ " : ""}${formatarTokens(analysis.activeWindowTokens)}`;
  const corBarra =
    analysis.level === "critical" || (!analysis.isEstimated && pctValue !== null && pctValue >= 85)
      ? "red"
      : analysis.level === "high" || (pctValue !== null && pctValue >= 65)
        ? "orange"
        : "blue";

  return (
    <Popover position="bottom-end" shadow="md" radius="md" withArrow width={340}>
      <Popover.Target>
        <Tooltip
          label={
            pctValue !== null
              ? analysis.level !== "normal"
                ? t("Contexto: {pct}% (consumo alto) — clique para gerenciar", { pct: pctValue })
                : t("Contexto: {pct}% — clique para detalhes", { pct: pctValue })
              : `${t("Contexto")}: ${pctLabel}`
          }
          withinPortal
        >
          <UnstyledButton
            aria-label={`${t("Contexto")}: ${pctLabel}`}
            style={{ display: "flex", alignItems: "center", gap: 6, padding: "6px 2px", cursor: "pointer", flexShrink: 0 }}
          >
            {analysis.level !== "normal" && (
              <IconAlertTriangle
                size={14}
                color={analysis.level === "critical" ? "var(--mantine-color-red-6)" : "var(--mantine-color-orange-6)"}
              />
            )}
            <Box w={84} h={7} style={{ borderRadius: 999, background: "var(--mantine-color-default-border)", overflow: "hidden" }}>
              <Box
                h="100%"
                style={{
                  width: `${barWidthPct}%`,
                  borderRadius: 999,
                  background: `var(--mantine-color-${corBarra}-6)`,
                  transition: "width 180ms ease",
                }}
              />
            </Box>
          </UnstyledButton>
        </Tooltip>
      </Popover.Target>

      <Popover.Dropdown p="sm">
        <Stack gap="xs">
          <Group justify="space-between" wrap="nowrap">
            <Text size="xs" fw={600}>{t("Contexto")}</Text>
            {pctValue !== null ? (
              <Badge size="xs" variant="light" color={corBarra}>{pctLabel}</Badge>
            ) : (
              <Text size="xs" ff="monospace" c="dimmed">{pctLabel}</Text>
            )}
          </Group>

          {pctValue !== null && (
            <Box w="100%" h={6} style={{ borderRadius: 999, background: "var(--mantine-color-default-border)", overflow: "hidden" }}>
              <Box h="100%" style={{ width: `${barWidthPct}%`, borderRadius: 999, background: `var(--mantine-color-${corBarra}-6)` }} />
            </Box>
          )}

          <Stack gap={4}>
            <Group justify="space-between" gap="xs">
              <Text size="xs" c="dimmed">{t("Na última resposta")}</Text>
              <Text size="xs" ff="monospace">
                {analysis.isEstimated ? "≈ " : ""}
                {formatarTokens(analysis.activeWindowTokens)}
                {analysis.activeWindowLimit ? ` / ${formatarTokens(analysis.activeWindowLimit)}` : ""}
                {analysis.isEstimated ? ` (${t("estimado")})` : ""}
              </Text>
            </Group>
            <Group justify="space-between" gap="xs">
              <Text size="xs" c="dimmed">{t("Consumo da conversa")}</Text>
              <Text size="xs" ff="monospace">
                {formatarTokens(analysis.totalAccumulatedTokens)} tokens
              </Text>
            </Group>
            <Group justify="space-between" gap="xs">
              <Text size="xs" c="dimmed">{t("Escopo / Mensagens")}</Text>
              <Text size="xs" ff="monospace">{`${t(analysis.scopeLabel)} · ${analysis.messageCount}`}</Text>
            </Group>
          </Stack>

          {analysis.agents.length > 0 && (
            <>
              <Divider />
              <Text size="xs" fw={600}>{t("Por agente")}</Text>
              <ScrollArea.Autosize mah={150} type="auto">
                <Stack gap={6}>
                  {analysis.agents.map((agent) => {
                    const corAgente =
                      !agent.isEstimated && agent.pct !== null && agent.pct >= 85
                        ? "red"
                        : agent.pct !== null && agent.pct >= 65
                          ? "orange"
                          : "blue";
                    const agentBarWidth = agent.pct !== null ? Math.min(100, Math.max(0, agent.pct)) : 0;
                    return (
                      <Stack key={agent.key} gap={3}>
                        <Group justify="space-between" gap="xs" wrap="nowrap">
                          <Text size="xs" fw={500} truncate style={{ minWidth: 0 }}>
                            {agent.agentName}
                          </Text>
                          <Group gap={6} wrap="nowrap" style={{ flexShrink: 0 }}>
                            <Text size="xs" ff="monospace" c="dimmed">
                              {agent.isEstimated ? "≈ " : ""}
                              {formatarTokens(agent.currentTokens)}
                              {agent.limit ? `/${formatarTokens(agent.limit)}` : ""}
                            </Text>
                            {agent.pct !== null && (
                              <Badge size="xs" variant="light" color={corAgente}>
                                {agent.isEstimated ? "≈ " : ""}{agent.pct}%
                              </Badge>
                            )}
                          </Group>
                        </Group>
                        {agent.pct !== null && (
                          <Box w="100%" h={4} style={{ borderRadius: 999, background: "var(--mantine-color-default-border)", overflow: "hidden" }}>
                            <Box
                              h="100%"
                              style={{
                                width: `${agentBarWidth}%`,
                                borderRadius: 999,
                                background: `var(--mantine-color-${corAgente}-6)`,
                              }}
                            />
                          </Box>
                        )}
                      </Stack>
                    );
                  })}
                </Stack>
              </ScrollArea.Autosize>
            </>
          )}

          {analysis.level !== "normal" && analysis.reason && (
            <Alert color={corBarra} variant="light" p="xs" radius="md" icon={<IconAlertTriangle size={14} />}>
              <Text size="xs">{t(analysis.reason.texto, analysis.reason.vars)}</Text>
            </Alert>
          )}

          <Divider />
          <Group gap={6} grow>
            <Button
              size="compact-xs"
              px={6}
              variant="light"
              color="blue"
              leftSection={<IconMinimize size={13} />}
              disabled={!canCompact}
              onClick={onCompact}
            >
              {t("Compactar")}
            </Button>
            <Button
              size="compact-xs"
              px={6}
              variant="light"
              color="grape"
              leftSection={<IconArrowsSplit2 size={13} />}
              disabled={analysis.messageCount === 0}
              onClick={onSplit}
            >
              {t("Split")}
            </Button>
            <Button
              size="compact-xs"
              px={6}
              variant="light"
              color="gray"
              leftSection={<IconFilePlus size={13} />}
              disabled={analysis.messageCount === 0}
              onClick={onNewContext}
            >
              {t("Novo")}
            </Button>
          </Group>
          {onGenerateReport && (
            <Button
              size="compact-xs"
              variant="subtle"
              color="teal"
              fullWidth
              leftSection={<IconFileAnalytics size={13} />}
              disabled={!canReport}
              onClick={onGenerateReport}
            >
              {t("Gerar resumo / report de todos os contextos")}
            </Button>
          )}
        </Stack>
      </Popover.Dropdown>
    </Popover>
  );
}

interface ContextHighConsumptionBannerProps {
  analysis: ContextUsageAnalysis;
  canCompact: boolean;
  onCompact: () => void;
  onSplit: () => void;
  onNewContext: () => void;
  onDismiss: () => void;
  t: (key: string, params?: Record<string, string | number>) => string;
}

export function ContextHighConsumptionBanner({
  analysis,
  canCompact,
  onCompact,
  onSplit,
  onNewContext,
  onDismiss,
  t,
}: ContextHighConsumptionBannerProps) {
  if (analysis.level === "normal") return null;
  const color = analysis.level === "critical" ? "red" : "orange";

  return (
    <Alert
      color={color}
      variant="light"
      radius="lg"
      mb="sm"
      withCloseButton
      onClose={onDismiss}
      icon={<IconAlertTriangle size={16} />}
      title={t("Consumo alto de tokens pelo tamanho do contexto")}
    >
      <Stack gap="xs">
        {analysis.reason && <Text size="xs">{t(analysis.reason.texto, analysis.reason.vars)}</Text>}
        <Group gap="xs" wrap="wrap">
          <Button
            size="compact-xs"
            variant="filled"
            color={color}
            leftSection={<IconMinimize size={13} />}
            disabled={!canCompact}
            onClick={onCompact}
          >
            {t("Compactar contexto")}
          </Button>
          <Button
            size="compact-xs"
            variant="light"
            color={color}
            leftSection={<IconArrowsSplit2 size={13} />}
            onClick={onSplit}
          >
            {t("Fazer split")}
          </Button>
          <Button
            size="compact-xs"
            variant="default"
            leftSection={<IconFilePlus size={13} />}
            onClick={onNewContext}
          >
            {t("Novo contexto")}
          </Button>
        </Group>
      </Stack>
    </Alert>
  );
}
