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
import type { ChatMessage } from "./chat-types";

export { analyzeContextUsage, formatarTokens, limiteContextoModelo } from "./context-usage";
import { formatarTokens, type ContextUsageAnalysis } from "./context-usage";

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
                ? t("Contexto: {pct}% — clique para detalhes", { pct: pctValue })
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
            {pctValue !== null && <Box w={84} h={7} style={{ borderRadius: 999, background: "var(--mantine-color-default-border)", overflow: "hidden" }}>
              <Box
                h="100%"
                style={{
                  width: `${barWidthPct}%`,
                  borderRadius: 999,
                  background: `var(--mantine-color-${corBarra}-6)`,
                  transition: "width 180ms ease",
                }}
              />
            </Box>}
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
