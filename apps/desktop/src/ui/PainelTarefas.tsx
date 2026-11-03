import { Accordion, Badge, Button, Group, Paper, Progress, ScrollArea, Stack, Text } from "@mantine/core";
import { IconCircleDashed, IconCircleCheck, IconLoader2, IconPlayerPlay, IconX } from "@tabler/icons-react";
import type { WorkflowTask } from "../api/types";
import { useT } from "./i18n";

interface Props {
  tasks: WorkflowTask[];
}

const statusInfo = {
  pending: { label: "Waiting", color: "gray", Icon: IconCircleDashed },
  "in-progress": { label: "In progress", color: "blue", Icon: IconLoader2 },
  completed: { label: "Completed", color: "green", Icon: IconCircleCheck },
  failed: { label: "Failed", color: "red", Icon: IconX },
} as const;

function rodarTarefa(task: WorkflowTask) {
  const instruction = [
    `Execute a tarefa atribuída a você: ${task.title}`,
    task.description && `Descrição:\n${task.description}`,
    task.context && `Contexto do pedido original:\n${task.context}`,
    task.closingLog && `Registro da execução anterior:\n${task.closingLog}`,
  ].filter(Boolean).join("\n\n");
  window.dispatchEvent(new CustomEvent("agork:thread-send", {
    detail: { threadId: task.threadId, text: instruction, selectedAgentId: task.agentId, direct: true },
  }));
}

export function PainelTarefas({ tasks }: Props) {
  const t = useT();
  const ordenadas = [...tasks].sort((a, b) => a.status === "in-progress" ? -1 : b.status === "in-progress" ? 1 : 0);

  if (tasks.length === 0) {
    return <Text p="md" size="sm" c="dimmed">{t("Tasks appear here after you approve a plan.")}</Text>;
  }

  return (
    <ScrollArea h="100%" p="sm">
      <Accordion variant="separated" radius="md">
        <Stack gap="xs">
          {ordenadas.map((task) => {
            const info = statusInfo[task.status];
            const StatusIcon = info.Icon;
            return (
              <Accordion.Item key={task.id} value={task.id}>
                <Paper withBorder radius="md" style={{ overflow: "hidden" }}>
                  <Accordion.Control px="sm" py="xs">
                    <Group justify="space-between" align="flex-start" wrap="nowrap" gap="xs">
                      <Group gap="xs" wrap="nowrap" align="flex-start" style={{ minWidth: 0 }}>
                        <StatusIcon size={17} color={`var(--mantine-color-${info.color}-6)`} style={{ flex: "none", marginTop: 2 }} />
                        <Stack gap={4} style={{ minWidth: 0 }}>
                          <Text size="sm" fw={600} style={{ overflowWrap: "anywhere" }}>{task.title}</Text>
                          <Text size="xs" c="dimmed">{t("Assigned to {name}", { name: task.agentName })} · {task.progress}%</Text>
                        </Stack>
                      </Group>
                      <Badge size="xs" color={info.color} variant="light">{t(info.label)}</Badge>
                    </Group>
                    <Progress value={task.progress} color={info.color} size="xs" radius="xl" mt="xs" />
                  </Accordion.Control>
                  <Accordion.Panel>
                    <Stack gap="xs" pt="xs">
                      <Text size="xs" fw={600}>{t("Description")}</Text>
                      <Text size="sm" style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>{task.description}</Text>
                      <Text size="xs" fw={600} mt={4}>{t("Request context")}</Text>
                      <Text size="sm" c="dimmed" style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>{task.context}</Text>
                      {task.status === "completed" && task.closingLog && <>
                        <Text size="xs" fw={600} mt={4}>{t("Completion log")}</Text>
                        <Paper withBorder p="xs" radius="sm" bg="var(--mantine-color-default)">
                          <Text size="xs" style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>{task.closingLog}</Text>
                        </Paper>
                      </>}
                      <Group justify="flex-end" mt="xs">
                        <Button size="xs" leftSection={<IconPlayerPlay size={14} />} onClick={() => rodarTarefa(task)} disabled={!task.threadId || task.status === "in-progress"}>
                          {t(task.status === "completed" ? "Run again" : "Run task")}
                        </Button>
                      </Group>
                    </Stack>
                  </Accordion.Panel>
                </Paper>
              </Accordion.Item>
            );
          })}
        </Stack>
      </Accordion>
    </ScrollArea>
  );
}
