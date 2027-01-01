import { Badge, Group, Paper, ScrollArea, Stack, Table, Text } from "@mantine/core";
import { resumoRelatorioQualidade, estadoDoGate, type ResumoGate } from "./estado-quality-gate";
import { qualityCheckName } from "./quality-output";
import { useLanguage, useT } from "./i18n";
import { useEffect, useState } from "react";
import { qualityGateReport, type QualityReportStats } from "../api/quality-gate";

export function QualityReport({ results, threads, projectRoot }: { results: ResumoGate[]; threads: { id: string; title: string }[]; projectRoot: string }) {
  const t = useT();
  const language = useLanguage();
  const [storedStats, setStoredStats] = useState<QualityReportStats | null>(null);
  const revision = results.map((g) => `${g.id}:${g.status}:${g.fixState}:${g.tokens}`).join(",");
  useEffect(() => {
    let live = true;
    void qualityGateReport(projectRoot).then((stats) => { if (live) setStoredStats(stats); }).catch(console.error);
    return () => { live = false; };
  }, [projectRoot, revision]);
  const recent = resumoRelatorioQualidade(results);
  const stats = storedStats ?? recent;
  const labels = { verificando: "Verificando o código", passou: "Verificação passou", falhou: "Falhou na verificação",
    incompleto: "Incompleto", desatualizado: "Desatualizado", nao_verificado: "Não verificado" };
  return <Paper withBorder p="md" radius="md"><Stack gap="sm">
    <Text fw={700}>{t("Qualidade")}</Text>
    <Group gap="lg">
      <Text size="sm">{t("Entregas verificadas")}: {stats.deliveries}</Text>
      <Text size="sm">{t("Passaram na primeira vez")}: {stats.firstPass}{stats.rate !== null ? ` (${stats.rate}%)` : ""}</Text>
      <Text size="sm">{t("Incompletos")}: {stats.incomplete}</Text>
      <Text size="sm">{t("Correções resolvidas")}: {stats.resolved} · {t("Tokens")}: {stats.tokens}</Text>
    </Group>
    <Group gap="xs">
      {Object.entries(stats.failures).map(([kind, count]) => <Badge key={kind} variant="light" color="red">{t(qualityCheckName(kind))}: {count}</Badge>)}
    </Group>
    <Text size="sm" fw={600}>{t("Últimas verificações")}</Text>
    <ScrollArea><Table striped><Table.Thead><Table.Tr>
      {["Data", "Thread", "Repositório", "Branch", "Resultado", "Duração"].map((label) => <Table.Th key={label}>{t(label)}</Table.Th>)}
    </Table.Tr></Table.Thead><Table.Tbody>{recent.history.map((g) => <Table.Tr key={g.id}>
      <Table.Td>{new Date(g.startedAt).toLocaleString(language)}</Table.Td>
      <Table.Td>{threads.find((thread) => thread.id === g.threadId)?.title ?? g.threadId ?? "—"}</Table.Td>
      <Table.Td>{g.repoPath.split(/[\\/]/).filter(Boolean).at(-1)}</Table.Td>
      <Table.Td>{g.branch ?? "—"}</Table.Td>
      <Table.Td>{t(labels[estadoDoGate({ ...g, fixState: null })])}</Table.Td>
      <Table.Td>{(g.checks.reduce((sum, c) => sum + c.durationMs, 0) / 1000).toFixed(1)}s</Table.Td>
    </Table.Tr>)}</Table.Tbody></Table></ScrollArea>
  </Stack></Paper>;
}
