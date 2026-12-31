import { ActionIcon, Badge, Button, Checkbox, Group, Paper, Progress, ScrollArea, Stack, Text, Tooltip } from "@mantine/core";
import { IconArrowDown, IconCircleDashed, IconCircleCheck, IconLoader2, IconLock, IconPlayerPlay, IconTrash, IconUser, IconX } from "@tabler/icons-react";
import type { WorkflowTask } from "../api/types";
import { useEffect, useState } from "react";
import { useT } from "./i18n";
import { useConfirmar } from "./Confirmacao";

interface Props {
  tasks: WorkflowTask[];
  aguardandoLiberacao: boolean;
  onLiberar: () => Promise<void>;
  onSelectTask?: (task: WorkflowTask) => void;
  onDeleteTasks?: (taskIds: string[]) => void;
}

const statusInfo = {
  pending: { label: "Waiting", color: "gray", Icon: IconCircleDashed },
  "in-progress": { label: "In progress", color: "blue", Icon: IconLoader2 },
  completed: { label: "Completed", color: "green", Icon: IconCircleCheck },
  failed: { label: "Failed", color: "red", Icon: IconX },
} as const;

export function PainelTarefas({ tasks, aguardandoLiberacao, onLiberar, onSelectTask, onDeleteTasks }: Props) {
  const t = useT();
  const confirmar = useConfirmar();
  const [busy, setBusy] = useState(false);
  const [selecionadas, setSelecionadas] = useState<string[]>([]);

  useEffect(() => {
    const ids = new Set(tasks.map((task) => task.id));
    setSelecionadas((atual) => atual.filter((id) => ids.has(id)));
  }, [tasks]);

  const liberar = async () => {
    setBusy(true);
    try { await onLiberar(); } finally { setBusy(false); }
  };

  if (tasks.length === 0) {
    return <Text p="md" size="sm" c="dimmed">{t("Tasks appear here after you approve a plan.")}</Text>;
  }

  const todasSelecionadas = tasks.length > 0 && selecionadas.length === tasks.length;
  const algumaSelecionada = selecionadas.length > 0 && selecionadas.length < tasks.length;

  const alternarTodas = () => {
    setSelecionadas(todasSelecionadas ? [] : tasks.map((task) => task.id));
  };

  const alternarTarefa = (id: string) => {
    setSelecionadas((atual) => (atual.includes(id) ? atual.filter((item) => item !== id) : [...atual, id]));
  };

  const excluirSelecionadas = () => {
    if (!onDeleteTasks || selecionadas.length === 0) return;
    onDeleteTasks(selecionadas);
    setSelecionadas([]);
  };

  const excluirTodas = async () => {
    if (!onDeleteTasks || tasks.length === 0) return;
    if (!(await confirmar({ titulo: t("Excluir todas as tarefas?"), texto: t("{count} tarefas serão apagadas do quadro. Não dá para desfazer.", { count: tasks.length }), acao: t("Excluir todas") }))) return;
    onDeleteTasks(tasks.map((task) => task.id));
    setSelecionadas([]);
  };

  return (
    <ScrollArea h="100%" p="sm">
      <Stack gap="sm">
        {onDeleteTasks && (
          <Group justify="space-between" align="center" wrap="nowrap" gap="xs">
            <Checkbox
              size="xs"
              checked={todasSelecionadas}
              indeterminate={algumaSelecionada}
              onChange={alternarTodas}
              label={selecionadas.length > 0 ? t("{count} selecionadas", { count: selecionadas.length }) : t("Selecionar todas")}
            />
            <Group gap={6} wrap="nowrap">
              {selecionadas.length > 0 && (
                <Button size="compact-xs" color="red" variant="light" leftSection={<IconTrash size={13} />} onClick={excluirSelecionadas}>
                  {t("Excluir selecionadas")}
                </Button>
              )}
              <Button size="compact-xs" color="red" variant="subtle" leftSection={<IconTrash size={13} />} onClick={() => void excluirTodas()}>
                {t("Excluir todas")}
              </Button>
            </Group>
          </Group>
        )}
        {aguardandoLiberacao && (
          <Paper className="task-release-banner" withBorder p="sm" radius="md">
            <Group justify="space-between" align="center" wrap="nowrap">
              <Group gap="xs" wrap="nowrap">
                <IconLock size={18} color="var(--mantine-color-orange-6)" />
                <Text size="sm" fw={600}>{t("Tasks are locked until you release them.")}</Text>
              </Group>
              <Button size="xs" leftSection={<IconPlayerPlay size={14} />} loading={busy} onClick={() => void liberar()}>
                {t("Release execution")}
              </Button>
            </Group>
          </Paper>
        )}
        <Stack gap="xs">
          {tasks.map((task, index) => {
            const info = statusInfo[task.status];
            const StatusIcon = info.Icon;
            return (
              <div key={task.id}>
                <Paper
                  className="task-card"
                  withBorder
                  radius="md"
                  p="sm"
                  shadow="xs"
                  role={onSelectTask ? "button" : undefined}
                  tabIndex={onSelectTask ? 0 : undefined}
                  style={onSelectTask ? { cursor: "pointer" } : undefined}
                  onClick={() => onSelectTask?.(task)}
                  onKeyDown={(e) => {
                    if (onSelectTask && (e.key === "Enter" || e.key === " ")) {
                      e.preventDefault();
                      onSelectTask(task);
                    }
                  }}
                >
                  <Group justify="space-between" align="flex-start" wrap="nowrap" gap="xs">
                    <Group gap="xs" align="flex-start" wrap="nowrap" style={{ minWidth: 0, flex: 1 }}>
                      {onDeleteTasks && (
                        <Checkbox
                          size="xs"
                          mt={3}
                          checked={selecionadas.includes(task.id)}
                          aria-label={t("Selecionar tarefa {title}", { title: task.title })}
                          onClick={(e) => e.stopPropagation()}
                          onChange={() => alternarTarefa(task.id)}
                        />
                      )}
                      <StatusIcon size={18} color={`var(--mantine-color-${info.color}-6)`} style={{ flex: "none", marginTop: 2 }} />
                      <Stack gap={4} style={{ minWidth: 0, flex: 1 }}>
                        <Text size="sm" fw={600} style={{ overflowWrap: "anywhere" }}>{task.title}</Text>
                        <Group gap={6}>
                          <Badge size="sm" variant="outline" color="gray" leftSection={<IconUser size={12} />} tt="none">
                            {task.agentName}
                          </Badge>
                        </Group>
                      </Stack>
                    </Group>
                    <Group gap={4} wrap="nowrap" style={{ flex: "none" }}>
                      <Badge size="xs" color={info.color} variant="light">
                        {t(info.label)}
                      </Badge>
                      {onDeleteTasks && (
                        <Tooltip label={t("Excluir tarefa")} withinPortal>
                          <ActionIcon
                            size="sm"
                            variant="subtle"
                            color="red"
                            aria-label={t("Excluir tarefa")}
                            onClick={(e) => {
                              e.stopPropagation();
                              onDeleteTasks([task.id]);
                            }}
                          >
                            <IconTrash size={14} />
                          </ActionIcon>
                        </Tooltip>
                      )}
                    </Group>
                  </Group>
                  {task.description && (
                    <Text size="xs" c="dimmed" mt="xs" style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>
                      {task.description}
                    </Text>
                  )}
                  <Group gap="xs" align="center" mt="sm" wrap="nowrap">
                    <Progress aria-label={t("Progresso de {title}", { title: task.title })} value={task.progress} color={info.color} size="xs" radius="xl" style={{ flex: 1 }} />
                    <Text size="xs" c="dimmed" fw={500}>{task.progress}%</Text>
                  </Group>
                  {task.status === "completed" && task.closingLog && (
                    <Text size="xs" mt="xs" c="dimmed" lineClamp={3}>
                      {task.closingLog}
                    </Text>
                  )}
                </Paper>
                {index < tasks.length - 1 && (
                  <Group justify="center" py={4}>
                    <IconArrowDown size={14} color="var(--mantine-color-dimmed)" />
                  </Group>
                )}
              </div>
            );
          })}
        </Stack>
      </Stack>
    </ScrollArea>
  );
}
