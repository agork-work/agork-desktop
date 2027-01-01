import { useEffect, useMemo, useState } from "react";
import {
  Badge,
  Button,
  Skeleton,
  UnstyledButton,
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
import { contarIssuesResolvidas, listarSubRepositoriosGit, type ResolvedIssuesReport } from "../api/git";
import { calcularRelatorioProjeto, type ReportThread } from "./relatorio-projeto";
import { useLanguage, useT } from "./i18n";
import { QualityReport } from "./QualityReport";
import type { ResumoGate } from "./estado-quality-gate";

interface Props {
  project: ProjectInfo;
  threads: ReportThread[];
  messages?: ChatMessage[];
  qualityResults?: ResumoGate[];
  loaded?: boolean;
  onOpenThread: (id: string) => void;
  onOpenChat: () => void;
  onConnectGitHub: () => void;
}

export function ProjectReportDashboard({ project, threads, messages = [], qualityResults = [], loaded = true, onOpenThread, onOpenChat, onConnectGitHub }: Props) {
  const t = useT();
  const language = useLanguage();
  const number = useMemo(() => new Intl.NumberFormat(language), [language]);
  const [issues, setIssues] = useState<ResolvedIssuesReport | null>(null);
  const [issueError, setIssueError] = useState(false);
  const [refresh, setRefresh] = useState(0);
  const [sort, setSort] = useState<{ key: "title" | "isDone" | "agents" | "input" | "output" | "total"; asc: boolean }>({ key: "total", asc: false });
  useEffect(() => {
    let active = true;
    setIssues(null);
    setIssueError(false);
    void listarSubRepositoriosGit()
      .then(repos => contarIssuesResolvidas(repos.map(repo => repo.path), refresh > 0))
      .then(result => { if (active) setIssues(result); })
      .catch(() => { if (active) setIssueError(true); });
    return () => { active = false; };
  }, [project.root, refresh]);
  const metrics = useMemo(() => calcularRelatorioProjeto(threads, messages), [threads, messages]);
  const rows = useMemo(() => [...metrics.threadRows].sort((a, b) => {
    const av = sort.key === "agents" ? a.agents.join(", ") : a[sort.key];
    const bv = sort.key === "agents" ? b.agents.join(", ") : b[sort.key];
    return (typeof av === "string" && typeof bv === "string" ? av.localeCompare(bv, language) : Number(av) - Number(bv)) * (sort.asc ? 1 : -1);
  }), [metrics.threadRows, sort, language]);
  const changeSort = (key: typeof sort.key) => setSort(old => ({ key, asc: old.key === key ? !old.asc : key === "title" }));
  const issueCounts = issues?.repositories.flatMap(repo => repo.count == null ? [] : [repo.count]) ?? [];
  const partialIssues = !!issues?.repositories.some(repo => repo.error);
  return (
    <ScrollArea h="100%" type="auto">
      <Stack p="lg" gap="lg" maw={1120} mx="auto">
        <Group className="agork-top-header" data-tauri-drag-region justify="space-between" align="center" wrap="wrap">
          <Group gap="sm">
            <ThemeIcon size={36} radius="md" variant="light" color="blue">
              <IconReportAnalytics size={20} />
            </ThemeIcon>
            <Box>
              <Text size="lg" fw={700}>
                Report Artifact — {project.appearance?.displayName || project.name}
              </Text>
              <Text size="xs" c="dimmed">
                {t("Relatório consolidado somente leitura do projeto")} ({project.root})
              </Text>
            </Box>
          </Group>
          <Button variant="light" onClick={() => setRefresh(n => n + 1)}>{t("Atualizar")}</Button>
        </Group>

        <QualityReport projectRoot={project.root} results={qualityResults.filter((g) => g.projectRoot === project.root)} threads={threads} />

        <SimpleGrid cols={{ base: 1, sm: 2, lg: 4 }} spacing="md">
          <Paper p="md" radius="md" withBorder>
            <Group justify="space-between" mb={6}>
              <Text size="xs" c="dimmed" fw={600} tt="uppercase">
                {t("Issues resolvidas")}
              </Text>
              <ThemeIcon size={26} radius="md" variant="light" color="green">
                <IconGitPullRequestClosed size={15} />
              </ThemeIcon>
            </Group>
            <Text size="xl" fw={700}>
              {issues && issueCounts.length > 0 ? number.format(issueCounts.reduce((a, b) => a + b, 0)) : "—"}
            </Text>
            <Text size="xs" c="dimmed" mt={2}>
              {issueError ? t("Falha ao consultar o GitHub") : !issues ? t("Carregando…") : !issues.connected ? t("Conectar GitHub") : partialIssues ? t("Total parcial de issues") : issues.repositories.length === 0 ? t("Nenhum repositório GitHub") : t("Issues concluídas no GitHub")}
            </Text>
            {issues && !issues.connected && <Button size="xs" variant="subtle" onClick={onConnectGitHub}>{t("Conectar GitHub")}</Button>}
          </Paper>

          <Paper p="md" radius="md" withBorder>
            <Group justify="space-between" mb={6}>
              <Text size="xs" c="dimmed" fw={600} tt="uppercase">
                {t("Agentes utilizados")}
              </Text>
              <ThemeIcon size={26} radius="md" variant="light" color="violet">
                <IconRobot size={15} />
              </ThemeIcon>
            </Group>
            <Text size="xl" fw={700}>
              {loaded ? number.format(metrics.agentsCount) : "—"}
            </Text>
            <Text size="xs" c="dimmed" mt={2}>
              {t("Agentes distintos atuando no projeto")}
            </Text>
          </Paper>

          <Paper p="md" radius="md" withBorder>
            <Group justify="space-between" mb={6}>
              <Text size="xs" c="dimmed" fw={600} tt="uppercase">
                {t("Threads")}
              </Text>
              <ThemeIcon size={26} radius="md" variant="light" color="blue">
                <IconMessageCircle size={15} />
              </ThemeIcon>
            </Group>
            <Group gap="xs" align="baseline">
              <Text size="xl" fw={700}>
                {loaded ? number.format(metrics.doneThreads) : "—"}
              </Text>
              <Text size="xs" c="green" fw={600}>
                {t("concluídas")}
              </Text>
              <Text size="xs" c="dimmed">
                ·
              </Text>
              <Text size="lg" fw={650}>
                {loaded ? number.format(metrics.openThreads) : "—"}
              </Text>
              <Text size="xs" c="yellow" fw={600}>
                {t("em aberto")}
              </Text>
            </Group>
            <Text size="xs" c="dimmed" mt={2}>
              {t("{count} threads no total", { count: number.format(threads.length) })}
            </Text>
          </Paper>

          <Paper p="md" radius="md" withBorder>
            <Group justify="space-between" mb={6}>
              <Text size="xs" c="dimmed" fw={600} tt="uppercase">
                {t("Tokens consumidos")}
              </Text>
              <ThemeIcon size={26} radius="md" variant="light" color="orange">
                <IconCoins size={15} />
              </ThemeIcon>
            </Group>
            <Text size="xl" fw={700}>
              {loaded ? number.format(metrics.totalTokens) + (metrics.missingUsage ? " *" : "") : "—"}
            </Text>
            <Text size="xs" c="dimmed" mt={2}>
              {t("Entrada")} {loaded ? number.format(metrics.totalInput) : "—"} · {t("Saída")} {loaded ? number.format(metrics.totalOutput) : "—"}
            </Text>
            {metrics.missingUsage && <Text size="xs" c="dimmed">{t("Total parcial de tokens")}</Text>}
          </Paper>
        </SimpleGrid>

        <Paper p="md" radius="md" withBorder>
          <Text size="sm" fw={650} mb="sm">
            {t("Consumo de tokens por thread")}
          </Text>
          {!loaded ? <Skeleton height={100} /> : metrics.threadRows.length === 0 && metrics.unassigned.total === 0 ? (
            <Group><Text size="xs" c="dimmed">{t("Nenhuma conversa ainda")}</Text>
              <Button variant="light" onClick={onOpenChat}>{t("Chat do projeto")}</Button></Group>
          ) : (
            <Table striped highlightOnHover verticalSpacing="xs">
              <Table.Thead>
                <Table.Tr>
                  {([["title", "Thread"], ["isDone", "Status"], ["agents", "Agentes"], ["input", "Entrada"], ["output", "Saída"], ["total", "Total"]] as const).map(([key, label]) =>
                    <Table.Th key={key}><UnstyledButton onClick={() => changeSort(key)}>{t(label)} {sort.key === key ? (sort.asc ? "↑" : "↓") : ""}</UnstyledButton></Table.Th>)}
                </Table.Tr>
              </Table.Thead>
              <Table.Tbody>
                {rows.map((row) => (
                  <Table.Tr key={row.id}>
                    <Table.Td>
                      <UnstyledButton onClick={() => onOpenThread(row.id)}><Text size="xs" fw={550} lineClamp={1} c="blue">{row.title}</Text></UnstyledButton>
                    </Table.Td>
                    <Table.Td>
                      <Badge
                        size="xs"
                        variant="light"
                        color={row.isDone ? "green" : "yellow"}
                        leftSection={row.isDone ? <IconCheck size={10} /> : undefined}
                      >
                        {t(row.isDone ? "Concluída" : "Em aberto")}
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
                        {row.missingUsage ? "—" : number.format(row.input)}
                      </Text>
                    </Table.Td>
                    <Table.Td>{row.missingUsage ? "—" : number.format(row.output)}</Table.Td>
                    <Table.Td>
                      <Stack gap={3}>
                        <Text size="xs" fw={600} ff="var(--mantine-font-family-monospace)">
                          {row.missingUsage ? "—" : number.format(row.total)}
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
              <Table.Tfoot>
                {metrics.unassigned.total > 0 && <Table.Tr><Table.Td>{t("Sem thread")}</Table.Td><Table.Td /><Table.Td /><Table.Td>{number.format(metrics.unassigned.input)}</Table.Td><Table.Td>{number.format(metrics.unassigned.output)}</Table.Td><Table.Td>{number.format(metrics.unassigned.total)}</Table.Td></Table.Tr>}
                <Table.Tr><Table.Th colSpan={3}>{t("Total do projeto")}</Table.Th><Table.Th>{number.format(metrics.totalInput)}</Table.Th><Table.Th>{number.format(metrics.totalOutput)}</Table.Th><Table.Th>{number.format(metrics.totalTokens)}</Table.Th></Table.Tr>
              </Table.Tfoot>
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
                      {number.format(ag.tokens)} tok
                    </Badge>
                  </Group>
                  <Text size="xs" c="dimmed" mt={2}>
                    {t("{count} respostas", { count: number.format(ag.messages) })}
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
