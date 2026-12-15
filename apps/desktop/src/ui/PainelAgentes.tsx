import { useEffect, useState } from "react";
import {
  ActionIcon,
  Badge,
  Button,
  Group,
  Loader,
  Paper,
  ScrollArea,
  SegmentedControl,
  Stack,
  Text,
  Tooltip,
} from "@mantine/core";
import { IconCpu, IconPlayerStop, IconTrash } from "@tabler/icons-react";
import { cancelarExecucao, cancelarSubagente } from "../api/run";
import { useT } from "./i18n";

export interface TrackedAgentRun {
  id: string;
  kind: "coordinator" | "subagent";
  agentId: string;
  agentName: string;
  parentAgentId?: string;
  task: string;
  status: "running" | "completed" | "failed" | "cancelled";
  lastTool?: string;
  startedAt: number;
  finishedAt?: number;
}

interface Props {
  runs: TrackedAgentRun[];
  onClearFinished: () => void;
}

function formatDuration(startedAt: number, finishedAt: number | undefined, now: number): string {
  const elapsedSec = Math.max(0, Math.floor(((finishedAt ?? now) - startedAt) / 1000));
  if (elapsedSec < 60) return `${elapsedSec}s`;
  const min = Math.floor(elapsedSec / 60);
  const sec = elapsedSec % 60;
  return `${min}m ${sec}s`;
}

export function PainelAgentes({ runs, onClearFinished }: Props) {
  const t = useT();
  const [filter, setFilter] = useState<"all" | "running" | "failed">("all");
  const [now, setNow] = useState(() => Date.now());
  const hasRunning = runs.some((r) => r.status === "running");

  useEffect(() => {
    if (!hasRunning) return;
    const interval = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(interval);
  }, [hasRunning]);

  const filtered = runs.filter((item) => {
    if (filter === "running") return item.status === "running";
    if (filter === "failed") return item.status === "failed" || item.status === "cancelled";
    return true;
  });

  const runningCount = runs.filter((r) => r.status === "running").length;
  const finishedCount = runs.length - runningCount;

  return (
    <Stack gap="sm" h="100%" p="sm" style={{ minHeight: 0 }}>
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
                              onClick={() => {
                                if (item.kind === "subagent") {
                                  void cancelarSubagente(item.id).catch(() => {});
                                } else {
                                  void cancelarExecucao().catch(() => {});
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

                    {item.lastTool && item.status === "running" && (
                      <Text size="xs" c="blue" truncate>
                        {item.lastTool}
                      </Text>
                    )}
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
          onClick={() => void cancelarExecucao().catch(() => {})}
        >
          {t("Parar todos")}
        </Button>
      )}
    </Stack>
  );
}
