import { useEffect, useMemo, useState } from "react";
import {
  Badge,
  Box,
  Group,
  Paper,
  Progress,
  ScrollArea,
  SimpleGrid,
  Stack,
  Table,
  Text,
  ThemeIcon,
} from "@mantine/core";
import {
  IconCheck,
  IconCoins,
  IconGitPullRequestClosed,
  IconMessageCircle,
  IconReportAnalytics,
  IconRobot,
} from "@tabler/icons-react";
import type { ProjectInfo } from "../api/types";
import type { ChatMessage } from "./chat-types";
import { carregarPainelGitHub } from "../api/git";
import { formatarTokens } from "./ContextUsageBar";

export interface ReportThread {
  id: string;
  title: string;
  status?: string;
  messages?: ChatMessage[];
}

interface Props {
  project: ProjectInfo;
  threads: ReportThread[];
  messages?: ChatMessage[];
}

export function ProjectReportDashboard({ project, threads, messages = [] }: Props) {
  const [closedIssuesCount, setClosedIssuesCount] = useState<number | null>(null);
  const [totalIssuesCount, setTotalIssuesCount] = useState<number | null>(null);

  useEffect(() => {
    let active = true;
    setClosedIssuesCount(null);
    setTotalIssuesCount(null);
    void carregarPainelGitHub(project.root)
      .then((dash) => {
        if (!active) return;
        const issues = dash.issues ?? [];
        const closed = issues.filter(
          (i) => i.state.toLowerCase() === "closed",
        ).length;
        setClosedIssuesCount(closed);
        setTotalIssuesCount(issues.length);
      })
      .catch(() => {
        if (!active) return;
        setClosedIssuesCount(null);
        setTotalIssuesCount(null);
      });
    return () => {
      active = false;
    };
  }, [project.root]);

  const metrics = useMemo(() => {
    let doneThreads = 0;
    let openThreads = 0;
    let totalInput = 0;
    let totalOutput = 0;

    const agentStats = new Map<
      string,
      { name: string; messages: number; tokens: number }
    >();

    // Indexa mensagens do projeto por threadId para que tokens e agentes sejam calculados
    // mesmo quando `threads` traz apenas os metadados da barra lateral.
    const messagesByThread = new Map<string, ChatMessage[]>();
    const countedMessageIds = new Set<string>();
    for (const msg of messages) {
      const tid = msg.threadId ?? msg.id;
      if (!tid) continue;
      const list = messagesByThread.get(tid);
      if (list) list.push(msg);
      else messagesByThread.set(tid, [msg]);
    }

    const recordAssistantMessage = (
      msg: ChatMessage,
      threadAgents?: Set<string>,
    ): { input: number; output: number } => {
      if (msg.role !== "assistant") return { input: 0, output: 0 };
      if (msg.id) {
        if (countedMessageIds.has(msg.id)) return { input: 0, output: 0 };
        countedMessageIds.add(msg.id);
      }
      const agentName = msg.name?.trim() || msg.agentId || "Agork";
      threadAgents?.add(agentName);
      const msgInput = msg.usage?.inputTokens ?? 0;
      const msgOutput = msg.usage?.outputTokens ?? 0;

      const prev = agentStats.get(agentName) ?? {
        name: agentName,
        messages: 0,
        tokens: 0,
      };
      prev.messages += 1;
      prev.tokens += msgInput + msgOutput;
      agentStats.set(agentName, prev);

      return { input: msgInput, output: msgOutput };
    };

    const threadRows = threads.map((thread) => {
      const isDone = thread.status === "done";
      if (isDone) doneThreads += 1;
      else openThreads += 1;

      let input = 0;
      let output = 0;
      const threadAgents = new Set<string>();
      const threadMessages =
        thread.messages && thread.messages.length > 0
          ? thread.messages
          : messagesByThread.get(thread.id) ?? [];

      for (const msg of threadMessages) {
        const delta = recordAssistantMessage(msg, threadAgents);
        input += delta.input;
        output += delta.output;
      }

      totalInput += input;
      totalOutput += output;

      return {
        id: thread.id,
        title: thread.title || "Sem título",
        isDone,
        input,
        output,
        total: input + output,
        agents: Array.from(threadAgents),
      };
    });

    // Inclui mensagens de assistente fora de threads conhecidas no consolidado do projeto.
    for (const msg of messages) {
      const delta = recordAssistantMessage(msg);
      totalInput += delta.input;
      totalOutput += delta.output;
    }

    const maxThreadTokens = Math.max(1, ...threadRows.map((r) => r.total));
    const agentsList = Array.from(agentStats.values()).sort(
      (a, b) => b.tokens - a.tokens || b.messages - a.messages,
    );

    return {
      doneThreads,
      openThreads,
      totalInput,
      totalOutput,
      totalTokens: totalInput + totalOutput,
      agentsCount: agentsList.length,
      agentsList,
      threadRows,
      maxThreadTokens,
    };
  }, [threads, messages]);

  return (
    <ScrollArea h="100%" type="auto">
      <Stack p="lg" gap="lg" maw={1120} mx="auto">
        <Group justify="space-between" align="center" wrap="wrap">
          <Group gap="sm">
            <ThemeIcon size={36} radius="md" variant="light" color="blue">
              <IconReportAnalytics size={20} />
            </ThemeIcon>
            <Box>
              <Text size="lg" fw={700}>
                Report Artifact — {project.appearance?.displayName || project.name}
              </Text>
              <Text size="xs" c="dimmed">
                Relatório consolidado somente leitura do projeto ({project.root})
              </Text>
            </Box>
          </Group>
          <Badge variant="light" color="gray" size="sm">
            Somente leitura
          </Badge>
        </Group>

        <SimpleGrid cols={{ base: 1, sm: 2, lg: 4 }} spacing="md">
          <Paper p="md" radius="md" withBorder>
            <Group justify="space-between" mb={6}>
              <Text size="xs" c="dimmed" fw={600} tt="uppercase">
                Issues resolvidas
              </Text>
              <ThemeIcon size={26} radius="md" variant="light" color="green">
                <IconGitPullRequestClosed size={15} />
              </ThemeIcon>
            </Group>
            <Text size="xl" fw={700}>
              {closedIssuesCount !== null ? closedIssuesCount : "—"}
            </Text>
            <Text size="xs" c="dimmed" mt={2}>
              {totalIssuesCount !== null
                ? `de ${totalIssuesCount} issues no GitHub`
                : "Conecte o GitHub para sincronizar issues"}
            </Text>
          </Paper>

          <Paper p="md" radius="md" withBorder>
            <Group justify="space-between" mb={6}>
              <Text size="xs" c="dimmed" fw={600} tt="uppercase">
                Agentes utilizados
              </Text>
              <ThemeIcon size={26} radius="md" variant="light" color="violet">
                <IconRobot size={15} />
              </ThemeIcon>
            </Group>
            <Text size="xl" fw={700}>
              {metrics.agentsCount}
            </Text>
            <Text size="xs" c="dimmed" mt={2}>
              agentes distintos atuando no projeto
            </Text>
          </Paper>

          <Paper p="md" radius="md" withBorder>
            <Group justify="space-between" mb={6}>
              <Text size="xs" c="dimmed" fw={600} tt="uppercase">
                Threads
              </Text>
              <ThemeIcon size={26} radius="md" variant="light" color="blue">
                <IconMessageCircle size={15} />
              </ThemeIcon>
            </Group>
            <Group gap="xs" align="baseline">
              <Text size="xl" fw={700}>
                {metrics.doneThreads}
              </Text>
              <Text size="xs" c="green" fw={600}>
                concluídas
              </Text>
              <Text size="xs" c="dimmed">
                ·
              </Text>
              <Text size="lg" fw={650}>
                {metrics.openThreads}
              </Text>
              <Text size="xs" c="yellow" fw={600}>
                em aberto
              </Text>
            </Group>
            <Text size="xs" c="dimmed" mt={2}>
              {threads.length} threads no total
            </Text>
          </Paper>

          <Paper p="md" radius="md" withBorder>
            <Group justify="space-between" mb={6}>
              <Text size="xs" c="dimmed" fw={600} tt="uppercase">
                Tokens consumidos
              </Text>
              <ThemeIcon size={26} radius="md" variant="light" color="orange">
                <IconCoins size={15} />
              </ThemeIcon>
            </Group>
            <Text size="xl" fw={700}>
              {formatarTokens(metrics.totalTokens)}
            </Text>
            <Text size="xs" c="dimmed" mt={2}>
              in {formatarTokens(metrics.totalInput)} · out{" "}
              {formatarTokens(metrics.totalOutput)}
            </Text>
          </Paper>
        </SimpleGrid>

        <Paper p="md" radius="md" withBorder>
          <Text size="sm" fw={650} mb="sm">
            Consumo de tokens por thread
          </Text>
          {metrics.threadRows.length === 0 ? (
            <Text size="xs" c="dimmed">
              Nenhuma thread registrada neste projeto ainda.
            </Text>
          ) : (
            <Table striped highlightOnHover verticalSpacing="xs">
              <Table.Thead>
                <Table.Tr>
                  <Table.Th>Thread</Table.Th>
                  <Table.Th>Status</Table.Th>
                  <Table.Th>Agentes</Table.Th>
                  <Table.Th>Tokens (in / out)</Table.Th>
                  <Table.Th w={160}>Total</Table.Th>
                </Table.Tr>
              </Table.Thead>
              <Table.Tbody>
                {metrics.threadRows.map((row) => (
                  <Table.Tr key={row.id}>
                    <Table.Td>
                      <Text size="xs" fw={550} lineClamp={1}>
                        {row.title}
                      </Text>
                    </Table.Td>
                    <Table.Td>
                      <Badge
                        size="xs"
                        variant="light"
                        color={row.isDone ? "green" : "yellow"}
                        leftSection={row.isDone ? <IconCheck size={10} /> : undefined}
                      >
                        {row.isDone ? "Concluída" : "Em aberto"}
                      </Badge>
                    </Table.Td>
                    <Table.Td>
                      <Group gap={4} wrap="wrap">
                        {row.agents.length === 0 ? (
                          <Text size="xs" c="dimmed">
                            —
                          </Text>
                        ) : (
                          row.agents.map((name) => (
                            <Badge key={name} size="xs" variant="outline" color="gray">
                              {name}
                            </Badge>
                          ))
                        )}
                      </Group>
                    </Table.Td>
                    <Table.Td>
                      <Text size="xs" ff="var(--mantine-font-family-monospace)" c="dimmed">
                        {formatarTokens(row.input)} / {formatarTokens(row.output)}
                      </Text>
                    </Table.Td>
                    <Table.Td>
                      <Stack gap={3}>
                        <Text size="xs" fw={600} ff="var(--mantine-font-family-monospace)">
                          {formatarTokens(row.total)}
                        </Text>
                        <Progress
                          size="xs"
                          value={Math.round((row.total / metrics.maxThreadTokens) * 100)}
                          color="blue"
                        />
                      </Stack>
                    </Table.Td>
                  </Table.Tr>
                ))}
              </Table.Tbody>
            </Table>
          )}
        </Paper>

        {metrics.agentsList.length > 0 && (
          <Paper p="md" radius="md" withBorder>
            <Text size="sm" fw={650} mb="sm">
              Agentes utilizados no projeto
            </Text>
            <SimpleGrid cols={{ base: 1, sm: 2, md: 3 }} spacing="sm">
              {metrics.agentsList.map((ag) => (
                <Paper key={ag.name} p="sm" radius="md" withBorder>
                  <Group justify="space-between" wrap="nowrap">
                    <Text size="xs" fw={600} truncate="end">
                      {ag.name}
                    </Text>
                    <Badge size="xs" variant="light" color="blue">
                      {formatarTokens(ag.tokens)} tok
                    </Badge>
                  </Group>
                  <Text size="xs" c="dimmed" mt={2}>
                    {ag.messages} {ag.messages === 1 ? "resposta" : "respostas"}
                  </Text>
                </Paper>
              ))}
            </SimpleGrid>
          </Paper>
        )}
      </Stack>
    </ScrollArea>
  );
}
