import { useId, useState } from "react";
import {
  Badge,
  Box,
  Collapse,
  Group,
  Loader,
  Paper,
  Progress,
  ScrollArea,
  Stack,
  Text,
  Timeline,
  UnstyledButton,
} from "@mantine/core";
import {
  IconAlertCircle,
  IconCheck,
  IconChevronDown,
  IconChevronUp,
  IconCircleCheck,
  IconClock,
} from "@tabler/icons-react";
import type { WorkflowTask } from "../api/types";

export interface DevelopmentBatchSummary {
  batchId: string;
  tasks: WorkflowTask[];
  completedCount: number;
  failedCount: number;
  inProgressCount: number;
  pendingCount: number;
  averageProgress: number;
  isFinished: boolean;
  hasFailures: boolean;
  activeTask: WorkflowTask | null;
}

export function summarizeLatestDevelopmentBatch(tasks: WorkflowTask[]): DevelopmentBatchSummary | null {
  if (tasks.length === 0) return null;
  const batchId = tasks[tasks.length - 1].batchId;
  const lote = tasks.filter((task) => task.batchId === batchId);
  if (lote.length === 0 || !lote.some((task) => task.status !== "pending")) return null;

  let completedCount = 0;
  let failedCount = 0;
  let inProgressCount = 0;
  let pendingCount = 0;
  let progressSum = 0;

  for (const task of lote) {
    if (task.status === "completed") completedCount += 1;
    else if (task.status === "failed") failedCount += 1;
    else if (task.status === "in-progress") inProgressCount += 1;
    else pendingCount += 1;
    progressSum += Math.max(0, Math.min(100, task.progress));
  }

  const isFinished = completedCount + failedCount === lote.length;
  const averageProgress = Math.round(progressSum / lote.length);
  const activeTask = lote.find((task) => task.status === "in-progress") ?? null;

  return {
    batchId,
    tasks: lote,
    completedCount,
    failedCount,
    inProgressCount,
    pendingCount,
    averageProgress,
    isFinished,
    hasFailures: failedCount > 0,
    activeTask,
  };
}

interface DevelopmentProgressCardProps {
  summary: DevelopmentBatchSummary;
  variant: "docked" | "inline";
  t: (key: string, params?: Record<string, string | number>) => string;
}

export function DevelopmentProgressCard({ summary, variant, t }: DevelopmentProgressCardProps) {
  const [expanded, setExpanded] = useState(false);
  const timelineId = useId();

  const corDaTarefa = (status: WorkflowTask["status"]) =>
    status === "completed" ? "teal" : status === "failed" ? "red" : status === "in-progress" ? "blue" : "gray";

  const rotuloDoStatus = (status: WorkflowTask["status"]) =>
    status === "completed"
      ? t("Concluída")
      : status === "failed"
        ? t("Falhou")
        : status === "in-progress"
          ? t("Em andamento")
          : t("Pendente");

  const iconeDaTarefa = (status: WorkflowTask["status"]) => {
    if (status === "completed") return <IconCheck size={12} />;
    if (status === "failed") return <IconAlertCircle size={12} />;
    if (status === "in-progress") return <Loader size={11} color="white" />;
    return <IconClock size={12} />;
  };

  const lastActiveIndex = (() => {
    for (let i = summary.tasks.length - 1; i >= 0; i -= 1) {
      if (summary.tasks[i].status !== "pending") return i;
    }
    return -1;
  })();

  const titulo =
    variant === "inline"
      ? summary.hasFailures
        ? t("Desenvolvimento finalizado com falhas")
        : t("Desenvolvimento concluído")
      : t("Progresso do desenvolvimento");

  const corBadge = summary.hasFailures ? "red" : summary.isFinished ? "teal" : "blue";

  return (
    <Paper
      className={variant === "docked" ? "chat-tasks-progress" : "chat-tasks-progress chat-tasks-progress--inline"}
      p="sm"
      radius="lg"
      withBorder
      mb={variant === "docked" ? "sm" : undefined}
      mt={variant === "inline" ? "sm" : undefined}
    >
      <UnstyledButton
        type="button"
        onClick={() => setExpanded((prev) => !prev)}
        aria-expanded={expanded}
        aria-controls={timelineId}
        style={{ width: "100%", display: "block" }}
      >
        <Group justify="space-between" gap="xs" wrap="nowrap">
          <Group gap="xs" wrap="nowrap" style={{ minWidth: 0 }}>
            {variant === "inline" ? (
              summary.hasFailures ? (
                <IconAlertCircle size={18} color="var(--mantine-color-red-6)" style={{ flexShrink: 0 }} />
              ) : (
                <IconCircleCheck size={18} color="var(--mantine-color-teal-6)" style={{ flexShrink: 0 }} />
              )
            ) : (
              <Loader size={14} color="blue" style={{ flexShrink: 0 }} />
            )}
            <Stack gap={1} style={{ minWidth: 0 }}>
              <Text size="sm" fw={600} truncate>
                {titulo}
              </Text>
              {!expanded && variant === "docked" && summary.activeTask && (
                <Text size="xs" c="dimmed" truncate>
                  {`${summary.activeTask.agentName}: ${summary.activeTask.title}`}
                </Text>
              )}
            </Stack>
          </Group>

          <Group gap={6} wrap="nowrap" style={{ flexShrink: 0 }}>
            <Badge size="sm" variant="light" color={corBadge}>
              {variant === "inline"
                ? summary.hasFailures
                  ? `${summary.completedCount}/${summary.tasks.length} · ${summary.failedCount} ${t("falha(s)")}`
                  : `${summary.completedCount}/${summary.tasks.length}`
                : `${summary.completedCount}/${summary.tasks.length} · ${summary.averageProgress}%`}
            </Badge>
            <Box c="dimmed" style={{ display: "flex", alignItems: "center" }} aria-hidden="true">
              {expanded ? <IconChevronUp size={16} /> : <IconChevronDown size={16} />}
            </Box>
          </Group>
        </Group>

        {variant === "docked" && !expanded && (
          <Progress
            aria-label={t("Progresso do desenvolvimento")}
            mt="xs"
            size="sm"
            radius="md"
            value={summary.averageProgress}
            color={corBadge}
            animated={summary.inProgressCount > 0}
          />
        )}
      </UnstyledButton>

      <Collapse expanded={expanded}>
        <Box id={timelineId} mt="sm" pt="xs" style={{ borderTop: "1px solid var(--mantine-color-default-border)" }}>
          <ScrollArea.Autosize mah={260} type="auto" offsetScrollbars>
            <Timeline active={lastActiveIndex} bulletSize={20} lineWidth={2} pr="xs">
              {summary.tasks.map((task) => {
                const pct = Math.round(Math.max(0, Math.min(100, task.progress)));
                const cor = corDaTarefa(task.status);
                return (
                  <Timeline.Item
                    key={task.id}
                    color={cor}
                    bullet={iconeDaTarefa(task.status)}
                    title={
                      <Group justify="space-between" gap="xs" wrap="nowrap">
                        <Text size="xs" fw={600} style={{ minWidth: 0 }}>
                          {task.title}
                        </Text>
                        <Badge size="xs" variant="light" color={cor} style={{ flexShrink: 0 }}>
                          {task.status === "in-progress" ? `${rotuloDoStatus(task.status)} · ${pct}%` : rotuloDoStatus(task.status)}
                        </Badge>
                      </Group>
                    }
                  >
                    <Group gap={6} mt={2} wrap="wrap">
                      <Badge size="xs" variant="outline" color="gray" tt="none">
                        {task.agentName}
                      </Badge>
                      {task.status !== "in-progress" && (
                        <Text size="xs" c="dimmed">
                          {`${pct}%`}
                        </Text>
                      )}
                    </Group>
                    {task.closingLog && (
                      <Text size="xs" c="dimmed" mt={4} lineClamp={2}>
                        {task.closingLog}
                      </Text>
                    )}
                  </Timeline.Item>
                );
              })}
            </Timeline>
          </ScrollArea.Autosize>
        </Box>
      </Collapse>
    </Paper>
  );
}
