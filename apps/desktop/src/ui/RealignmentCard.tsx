import { useMemo, useState } from "react";
import { useT } from "./i18n";
import { Alert, Badge, Button, Group, Paper, Stack, Table, Text } from "@mantine/core";
import { IconCheck, IconGitBranch, IconX } from "@tabler/icons-react";
import { aplicarRealinhamentoAgentes, type AgentRealignmentEdge, type AgentRealignmentEntry } from "../api/agents";
import type { Agent, Tool } from "../api/types";

export interface ParsedRealignment {
  agents: AgentRealignmentEntry[];
  workflowOrder?: string[];
  edges?: AgentRealignmentEdge[];
}

export function extrairPropostaRealinhamento(text: string): ParsedRealignment | null {
  const regex = /```(?:agork-realign|json)\s*\n([\s\S]*?)```/gi;
  let match: RegExpExecArray | null;
  while ((match = regex.exec(text)) !== null) {
    const raw = match[1]?.trim();
    if (!raw) continue;
    try {
      const parsed = JSON.parse(raw) as Record<string, unknown>;
      if (!Array.isArray(parsed.agents) || parsed.agents.length === 0) continue;
      const isRealignBlock = match[0].toLowerCase().startsWith("```agork-realign");
      const entries: AgentRealignmentEntry[] = [];
      for (const item of parsed.agents) {
        if (!item || typeof item !== "object") continue;
        const obj = item as Record<string, unknown>;
        const name = String(obj.name ?? obj.agent ?? obj.label ?? obj.role ?? "").trim();
        if (!name) continue;
        const role = typeof obj.label === "string" && obj.label.trim()
          ? obj.label.trim()
          : typeof obj.role === "string" && obj.role.trim()
            ? obj.role.trim()
            : undefined;
        const model = typeof obj.model === "string" && obj.model.trim() ? obj.model.trim() : undefined;
        const tool = typeof obj.tool === "string" && obj.tool.trim() ? (obj.tool.trim() as Tool) : undefined;
        const executionOrderRaw = obj.executionOrder ?? obj.execution_order;
        const executionOrder = typeof executionOrderRaw === "number" ? executionOrderRaw : undefined;
        const mentorRaw = obj.mentor ?? obj.mentor_role ?? obj.reports_to;
        const mentor = typeof mentorRaw === "string" && mentorRaw.trim() ? mentorRaw.trim() : undefined;
        const id = typeof obj.id === "string" && obj.id.trim() ? obj.id.trim() : undefined;
        if (!isRealignBlock && !role && !model && executionOrder === undefined && !mentor) continue;
        entries.push({ id, name, role, tool, model, executionOrder, mentor });
      }
      if (entries.length === 0) continue;
      if (!isRealignBlock && !entries.some((e) => e.executionOrder !== undefined || e.mentor !== undefined)) {
        continue;
      }
      const workflowOrderRaw = parsed.workflowOrder ?? parsed.workflow_order;
      const workflowOrder = Array.isArray(workflowOrderRaw)
        ? workflowOrderRaw.filter((v): v is string => typeof v === "string" && v.trim().length > 0)
        : undefined;
      const edges = Array.isArray(parsed.edges)
        ? parsed.edges
            .filter((e): e is Record<string, unknown> => Boolean(e && typeof e === "object"))
            .map((e) => ({ from: String(e.from ?? "").trim(), to: String(e.to ?? "").trim() }))
            .filter((e) => e.from && e.to)
        : undefined;
      return { agents: entries, workflowOrder, edges };
    } catch {
      continue;
    }
  }
  return null;
}

interface RealignmentCardProps {
  text: string;
  agents: Agent[];
  projectRoot?: string | null;
}

export function RealignmentCard({ text, agents, projectRoot }: RealignmentCardProps) {
  const t = useT();
  const proposta = useMemo(() => extrairPropostaRealinhamento(text), [text]);
  const [status, setStatus] = useState<"idle" | "applying" | "applied" | "dismissed">("idle");
  const [error, setError] = useState<string | null>(null);
  const [updatedCount, setUpdatedCount] = useState<number>(0);

  if (!proposta || status === "dismissed") return null;

  const encontrarAgente = (entry: AgentRealignmentEntry) => {
    const limpo = entry.name.trim().replace(/^@/, "").toLowerCase();
    return agents.find(
      (a) =>
        (entry.id && a.id === entry.id) ||
        a.name.trim().toLowerCase() === limpo ||
        a.role.trim().toLowerCase() === limpo,
    );
  };

  const mentorNome = (agent?: Agent) => {
    if (!agent?.parentId) return "—";
    const pai = agents.find((a) => a.id === agent.parentId);
    return pai ? `@${pai.name}` : "—";
  };

  const aplicar = async () => {
    setStatus("applying");
    setError(null);
    try {
      const result = await aplicarRealinhamentoAgentes({
        agents: proposta.agents,
        workflowOrder: proposta.workflowOrder,
        edges: proposta.edges,
        projectRoot: projectRoot ?? null,
      });
      setUpdatedCount(result.updatedCount);
      setStatus("applied");
      window.dispatchEvent(new CustomEvent("agork:agents-updated", { detail: result }));
      window.dispatchEvent(new CustomEvent("agork:agents-realigned", { detail: result }));
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setStatus("idle");
    }
  };

  return (
    <Paper p="sm" mt="xs" radius="md" withBorder>
      <Stack gap="xs">
        <Group justify="space-between" align="center" gap="xs">
          <Group gap="xs">
            <IconGitBranch size={16} />
            <Text size="sm" fw={600}>
              {t("Proposta de realinhamento de agentes (Antes → Depois)")}
            </Text>
          </Group>
          {status === "applied" && (
            <Badge color="green" variant="light" leftSection={<IconCheck size={12} />}>
              {t("Aplicado")} ({updatedCount} {updatedCount === 1 ? t("agente") : t("agentes")})
            </Badge>
          )}
        </Group>

        <Table.ScrollContainer minWidth={520}>
          <Table striped withTableBorder fz="xs">
            <Table.Thead>
              <Table.Tr>
                <Table.Th>{t("Agente")}</Table.Th>
                <Table.Th>{t("Papel (Antes → Depois)")}</Table.Th>
                <Table.Th>{t("Modelo (Antes → Depois)")}</Table.Th>
                <Table.Th>{t("Ordem")}</Table.Th>
                <Table.Th>{t("Mentor (Antes → Depois)")}</Table.Th>
              </Table.Tr>
            </Table.Thead>
            <Table.Tbody>
              {proposta.agents.map((entry, idx) => {
                const atual = encontrarAgente(entry);
                const papelAntes = atual?.role || "—";
                const papelDepois = entry.role || papelAntes;
                const modeloAntes = atual?.model || "—";
                const modeloDepois = entry.model || modeloAntes;
                const mentorAntes = mentorNome(atual);
                const mentorDepois = entry.mentor || mentorAntes;
                return (
                  <Table.Tr key={`${entry.name}-${idx}`}>
                    <Table.Td fw={600}>
                      {atual ? `@${atual.name}` : entry.name}
                    </Table.Td>
                    <Table.Td>
                      {papelAntes} → <strong>{papelDepois}</strong>
                    </Table.Td>
                    <Table.Td>
                      {modeloAntes} → <strong>{modeloDepois}</strong>
                    </Table.Td>
                    <Table.Td>{entry.executionOrder ?? idx + 1}</Table.Td>
                    <Table.Td>
                      {mentorAntes} → <strong>{mentorDepois}</strong>
                    </Table.Td>
                  </Table.Tr>
                );
              })}
            </Table.Tbody>
          </Table>
        </Table.ScrollContainer>

        {error && (
          <Alert color="red" title={t("Erro ao aplicar realinhamento")}>
            {error}
          </Alert>
        )}

        {status !== "applied" && (
          <Group justify="flex-end" gap="xs">
            <Button
              size="xs"
              variant="subtle"
              color="gray"
              leftSection={<IconX size={14} />}
              disabled={status === "applying"}
              onClick={() => setStatus("dismissed")}
            >
              {t("Ignorar")}
            </Button>
            <Button
              size="xs"
              leftSection={<IconCheck size={14} />}
              loading={status === "applying"}
              onClick={() => void aplicar()}
            >
              {t("Confirmar e aplicar realinhamento")}
            </Button>
          </Group>
        )}
      </Stack>
    </Paper>
  );
}
