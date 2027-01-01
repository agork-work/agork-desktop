import { useEffect, useState } from "react";
import {
  ActionIcon,
  Badge,
  Box,
  Button,
  Group,
  Loader,
  Paper,
  Progress,
  ScrollArea,
  SegmentedControl,
  Stack,
  Text,
  Tooltip,
} from "@mantine/core";
import { IconCpu, IconPlayerStop, IconTrash } from "@tabler/icons-react";
import { cancelarExecucao, cancelarSubagente } from "../api/run";
import type { WorkflowTask } from "../api/types";
import { alvoDaFerramenta, categoriaDaFerramenta, iconeDaCategoria, verboDaFerramenta } from "./ferramentas";
import { useT } from "./i18n";

export interface TrackedAgentRun {
  id: string;
  /** Execução (`run_id`) à qual o item pertence; usado para parar e encerrar só esta execução. */
  runId?: string;
  kind: "coordinator" | "subagent";
  agentId: string;
  agentName: string;
  parentAgentId?: string;
  threadId?: string;
  task: string;
  status: "running" | "completed" | "failed" | "cancelled";
  lastTool?: string;
  lastToolName?: string;
  lastToolSummary?: string;
  startedAt: number;
  finishedAt?: number;
}

interface Props {
  runs: TrackedAgentRun[];
  tasks?: WorkflowTask[];
  onClearFinished: () => void;
}

function formatDuration(startedAt: number, finishedAt: number | undefined, now: number): string {
  const elapsedSec = Math.max(0, Math.floor(((finishedAt ?? now) - startedAt) / 1000));
  if (elapsedSec < 60) return `${elapsedSec}s`;
  const min = Math.floor(elapsedSec / 60);
  const sec = elapsedSec % 60;
  return `${min}m ${sec}s`;
}

export function PainelAgentes({ runs, tasks = [], onClearFinished }: Props) {
  const t = useT();
  const [filter, setFilter] = useState<"all" | "running" | "failed">("all");
  const [now, setNow] = useState(() => Date.now());
  const hasRunning = runs.some((r) => r.status === "running") || tasks.some((tk) => tk.status === "in-progress");

  useEffect(() => {
    if (!hasRunning) return;
    const interval = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(interval);
  }, [hasRunning]);

  // Progresso geral: usa tarefas do plano quando disponíveis, complementadas por subagentes ativos/concluídos.
  const subagentRuns = runs.filter((r) => r.kind === "subagent");
  const totalSteps = tasks.length > 0 ? tasks.length : subagentRuns.length > 0 ? subagentRuns.length : runs.length;
  const completedSteps = tasks.length > 0
    ? tasks.filter((tk) => tk.status === "completed").length
    : subagentRuns.length > 0
      ? subagentRuns.filter((r) => r.status === "completed").length
      : runs.filter((r) => r.status === "completed").length;
  const inProgressSteps = tasks.length > 0
    ? tasks.filter((tk) => tk.status === "in-progress").length
    : subagentRuns.length > 0
      ? subagentRuns.filter((r) => r.status === "running").length
      : runs.filter((r) => r.status === "running").length;

  const weightedPercent = (() => {
    if (totalSteps === 0) return 0;
    if (tasks.length > 0) {
      const sum = tasks.reduce((acc, tk) => {
        if (tk.status === "completed") return acc + 100;
        if (tk.status === "in-progress") return acc + Math.max(5, Math.min(90, tk.progress ?? 10));
        return acc;
      }, 0);
      return Math.round(sum / tasks.length);
    }
    const base = subagentRuns.length > 0 ? subagentRuns : runs;
    const sum = base.reduce((acc, item) => {
      if (item.status === "completed") return acc + 100;
      if (item.status === "running") return acc + 35;
      return acc;
    }, 0);
    return Math.round(sum / base.length);
  })();

  const etaLabel = (() => {
    const remaining = Math.max(0, totalSteps - completedSteps);
    if (remaining === 0 || !hasRunning) return null;
    const finishedRuns = (subagentRuns.length > 0 ? subagentRuns : runs).filter(
      (r) => r.status === "completed" && typeof r.finishedAt === "number",
    );
    if (finishedRuns.length === 0) return null;
    const avgMs =
      finishedRuns.reduce((acc, r) => acc + Math.max(1000, (r.finishedAt ?? r.startedAt) - r.startedAt), 0)
      / finishedRuns.length;
    const etaSec = Math.round((avgMs * remaining) / 1000);
    if (etaSec < 60) return `~${etaSec}s`;
    return `~${Math.ceil(etaSec / 60)}m`;
  })();

  const filtered = runs.filter((item) => {
    if (filter === "running") return item.status === "running";
    if (filter === "failed") return item.status === "failed" || item.status === "cancelled";
    return true;
  });

  const runningCount = runs.filter((r) => r.status === "running").length;
  const finishedCount = runs.length - runningCount;
  const pararTodos = () => {
    const ids = new Set(runs.filter((item) => item.status === "running" && item.kind === "coordinator")
      .flatMap((item) => item.runId ? [item.runId] : []));
    for (const id of ids) void cancelarExecucao(id).catch(() => {});
    for (const item of runs) {
      if (item.status === "running" && item.kind === "subagent") {
        void cancelarSubagente(item.id).catch(() => {});
      }
    }
  };

  return (
    <Stack gap="sm" h="100%" p="sm" style={{ minHeight: 0 }}>
      {totalSteps > 0 && (
        <Paper p="xs" radius="md" withBorder>
          <Stack gap={6}>
            <Group justify="space-between" gap="xs" wrap="nowrap">
              <Text size="xs" fw={600}>
                {t("Progresso geral")}
              </Text>
              <Group gap={6} wrap="nowrap">
                {etaLabel && (
                  <Text size="xs" c="dimmed">
                    {etaLabel} {t("restantes")}
                  </Text>
                )}
                <Badge size="xs" variant="light" color={weightedPercent >= 100 ? "green" : "blue"}>
                  {weightedPercent}%
                </Badge>
              </Group>
            </Group>
            <Progress aria-label={t("Progresso geral")} value={weightedPercent} size="sm" radius="xl" animated={hasRunning} color={weightedPercent >= 100 ? "green" : "blue"} />
            <Text size="xs" c="dimmed">
              {completedSteps} {t("de")} {totalSteps} {t("etapas concluídas")}
              {inProgressSteps > 0 ? ` · ${inProgressSteps} ${t("em andamento")}` : ""}
            </Text>
          </Stack>
        </Paper>
      )}

      <Group justify="space-between" gap="xs" wrap="nowrap">
        <SegmentedControl
          size="xs"
          value={filter}
          onChange={(v) => setFilter(v as "all" | "running" | "failed")}
          data={[
            { label: `${t("Todos")} (${runs.length})`, value: "all" },
            { label: `${t("Ativos")} (${runningCount})`, value: "running" },
            { label: t("Falhas"), value: "failed" },
          ]}
        />
        {finishedCount > 0 && (
          <Tooltip label={t("Limpar concluídos")}>
            <ActionIcon size="sm" variant="subtle" color="gray" onClick={onClearFinished} aria-label={t("Limpar concluídos")}>
              <IconTrash size={14} />
            </ActionIcon>
          </Tooltip>
        )}
      </Group>

      <ScrollArea style={{ flex: 1, minHeight: 0 }} offsetScrollbars>
        {filtered.length === 0 ? (
          <Stack align="center" justify="center" py="xl" gap={6}>
            <IconCpu size={24} opacity={0.4} />
            <Text size="xs" c="dimmed" ta="center">
              {runs.length === 0
                ? t("Nenhum agente ou subagente em execução no momento.")
                : t("Nenhum item corresponde ao filtro selecionado.")}
            </Text>
          </Stack>
        ) : (
          <Stack gap="xs">
            {filtered.map((item) => {
              const statusColor =
                item.status === "running"
                  ? "blue"
                  : item.status === "completed"
                    ? "green"
                    : item.status === "cancelled"
                      ? "gray"
                      : "red";
              const statusLabel =
                item.status === "running"
                  ? t("Rodando")
                  : item.status === "completed"
                    ? t("Concluído")
                    : item.status === "cancelled"
                      ? t("Cancelado")
                      : t("Falhou");

              return (
                <Paper
                  key={item.id}
                  p="xs"
                  radius="md"
                  withBorder
                  style={{
                    marginLeft: item.kind === "subagent" ? 12 : 0,
                    borderLeftWidth: item.kind === "subagent" ? 3 : 1,
                  }}
                >
                  <Stack gap={4}>
                    <Group justify="space-between" gap="xs" wrap="nowrap">
                      <Group gap={6} wrap="nowrap" style={{ minWidth: 0 }}>
                        {item.status === "running" && <Loader size={12} />}
                        <Text size="xs" fw={600} truncate>
                          @{item.agentName}
                        </Text>
                        <Badge size="xs" variant="light" color={statusColor}>
                          {statusLabel}
                        </Badge>
                        {item.kind === "subagent" && (
                          <Badge size="xs" variant="outline" color="gray">
                            {t("Subagente")}
                          </Badge>
                        )}
                      </Group>
                      <Group gap={4} wrap="nowrap">
                        <Text size="xs" c="dimmed">
                          {formatDuration(item.startedAt, item.finishedAt, now)}
                        </Text>
                        {item.status === "running" && (
                          <Tooltip label={item.kind === "subagent" ? t("Parar subagente") : t("Parar execução")}>
                            <ActionIcon
                              size="xs"
                              color="red"
                              variant="subtle"
                              aria-label={item.kind === "subagent" ? t("Parar subagente") : t("Parar execução")}
                              disabled={item.kind === "coordinator" && !item.runId}
                              onClick={() => {
                                if (item.kind === "subagent") {
                                  void cancelarSubagente(item.id).catch(() => {});
                                } else if (item.runId) {
                                  void cancelarExecucao(item.runId).catch(() => {});
                                }
                              }}
                            >
                              <IconPlayerStop size={14} />
                            </ActionIcon>
                          </Tooltip>
                        )}
                      </Group>
                    </Group>

                    <Text size="xs" c="dimmed" lineClamp={2}>
                      {item.task}
                    </Text>

                    {item.lastTool && item.status === "running" && (() => {
                      const toolName = item.lastToolName ?? item.lastTool.split(":")[0]?.trim() ?? item.lastTool;
                      const cat = categoriaDaFerramenta(toolName);
                      const ToolIcon = iconeDaCategoria(cat);
                      const alvo = item.lastToolName
                        ? alvoDaFerramenta({ callId: item.id, name: item.lastToolName, summary: item.lastToolSummary ?? "" })
                        : item.lastTool;
                      return (
                        <Group gap={5} wrap="nowrap" style={{ minWidth: 0 }}>
                          <Box component="span" aria-hidden="true" style={{ display: "inline-flex", color: "var(--mantine-color-blue-6)", flexShrink: 0 }}>
                            <ToolIcon size={13} aria-hidden="true" />
                          </Box>
                          <Text size="xs" c="blue" truncate>
                            {item.lastToolName ? `${verboDaFerramenta(cat, true, t)} ${alvo}`.trim() : item.lastTool}
                          </Text>
                        </Group>
                      );
                    })()}
                  </Stack>
                </Paper>
              );
            })}
          </Stack>
        )}
      </ScrollArea>

      {runningCount > 0 && (
        <Button
          size="xs"
          color="red"
          variant="light"
          leftSection={<IconPlayerStop size={14} />}
          onClick={pararTodos}
        >
          {t("Parar todos")}
        </Button>
      )}
    </Stack>
  );
}
