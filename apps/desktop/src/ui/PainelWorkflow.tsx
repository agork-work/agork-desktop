import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ActionIcon,
  Alert,
  Avatar,
  Badge,
  Box,
  Button,
  Group,
  Loader,
  Modal,
  Paper,
  ScrollArea,
  Stack,
  Text,
  Textarea,
  Tooltip,
} from "@mantine/core";
import {
  IconArrowRight,
  IconCheck,
  IconEdit,
  IconGripVertical,
  IconPlayerPlay,
  IconPlayerStop,
  IconPlus,
  IconRefresh,
  IconRobot,
  IconRoute,
  IconUser,
  IconX,
} from "@tabler/icons-react";
import { listarAgentes, salvarAgente } from "../api/agents";
import { cancelarExecucao, decidirPlano, iniciarExecucao, ouvirRunEvent } from "../api/run";
import { lerPadroesAgente, lerPerfil } from "../api/settings";
import type { Agent, Profile, RunEvent } from "../api/types";
import { getProjectEnvironments, type EnvironmentProfile } from "../api/vault";
import { VisualizadorMarkdown } from "./ChatCentral";
import { useT } from "./i18n";

interface LiveWorkflowRun {
  agentId: string;
  status: "running" | "completed" | "failed" | "cancelled";
  threadId?: string;
  task?: string;
}

interface Props {
  versao?: number;
  onEditAgent?: (agentId: string) => void;
  activeRuns?: LiveWorkflowRun[];
  onOpenThread?: (threadId: string) => void;
}

const USER_NODE_ID = "__user__";

interface AgentRunState {
  status: "running" | "done" | "error";
  activity: string;
  output?: string;
}

interface PendingInteraction {
  agentId: string;
  approvalId: string;
  agentName: string;
  plan: string;
}

function resumirPalavras(texto: string, limite = 25): { preview: string; truncado: boolean } {
  const limpo = texto.replace(/\s+/g, " ").trim();
  if (!limpo) return { preview: "", truncado: false };
  const palavras = limpo.split(" ");
  if (palavras.length <= limite) return { preview: texto, truncado: false };
  return { preview: `${palavras.slice(0, limite).join(" ")}…`, truncado: true };
}

function SpeechBubble({
  title,
  text,
  status,
  activity,
  accentColor,
  pendingApproval,
  approvalFeedback,
  onFeedbackChange,
  onApprove,
  onReject,
  onOpenFull,
}: {
  title: string;
  text?: string;
  status?: "running" | "done" | "error";
  activity?: string;
  accentColor?: string;
  pendingApproval?: PendingInteraction | null;
  approvalFeedback?: string;
  onFeedbackChange?: (v: string) => void;
  onApprove?: () => void;
  onReject?: () => void;
  onOpenFull?: (title: string, text: string) => void;
}) {
  const t = useT();
  const border =
    pendingApproval
      ? "var(--mantine-color-orange-6)"
      : status === "error"
        ? "var(--mantine-color-red-6)"
        : status === "done"
          ? "var(--mantine-color-green-6)"
          : accentColor ?? "var(--mantine-color-blue-5)";
  const { preview, truncado } = resumirPalavras(text ?? "", 25);

  return (
    <Box
      style={{
        position: "absolute",
        left: "50%",
        bottom: "calc(100% + 14px)",
        transform: "translateX(-50%)",
        width: 268,
        zIndex: 30,
        pointerEvents: "auto",
      }}
      data-no-drag="true"
    >
      <Paper
        radius="lg"
        p="xs"
        onClick={() => {
          if (text && onOpenFull && !pendingApproval) {
            onOpenFull(title, text);
          }
        }}
        style={{
          background: "rgba(10, 10, 14, 0.8)",
          backdropFilter: "blur(10px)",
          WebkitBackdropFilter: "blur(10px)",
          border: `1.5px solid ${border}`,
          color: "#f4f4f6",
          cursor: text && !pendingApproval ? "pointer" : "default",
          boxShadow:
            "0 14px 28px rgba(0, 0, 0, 0.55), 0 4px 10px rgba(0, 0, 0, 0.4), inset 0 1px 0 rgba(255, 255, 255, 0.16), inset 0 -2px 6px rgba(0, 0, 0, 0.45)",
        }}
      >
        <Stack gap={4}>
          {activity && (
            <Group gap={6} wrap="nowrap">
              {status === "running" && <Loader size={11} color="blue" />}
              {status === "done" && <IconCheck size={12} color="var(--mantine-color-green-4)" />}
              {status === "error" && <IconX size={12} color="var(--mantine-color-red-4)" />}
              <Text
                size="xs"
                fw={600}
                c={
                  pendingApproval
                    ? "orange.4"
                    : status === "running"
                      ? "blue.4"
                      : status === "done"
                        ? "green.4"
                        : status === "error"
                          ? "red.4"
                          : "blue.4"
                }
                truncate
              >
                {activity}
              </Text>
            </Group>
          )}
          {preview && (
            <Box style={{ fontSize: 12, color: "#f1f1f4" }}>
              <VisualizadorMarkdown text={preview} temProjeto={false} />
            </Box>
          )}
          {truncado && !pendingApproval && (
            <Text size="10px" c="dimmed" ta="right">
              {t("Clique para ler tudo")}
            </Text>
          )}
          {pendingApproval && (
            <Stack gap={6} mt={4}>
              <Textarea
                size="xs"
                placeholder={t("Feedback opcional...")}
                autosize
                minRows={1}
                value={approvalFeedback ?? ""}
                onChange={(e) => onFeedbackChange?.(e.currentTarget.value)}
              />
              <Group justify="flex-end" gap={6}>
                <Button size="compact-xs" color="red" variant="light" onClick={onReject}>
                  {t("Rejeitar")}
                </Button>
                <Button size="compact-xs" color="green" onClick={onApprove}>
                  {t("Aprovar")}
                </Button>
              </Group>
            </Stack>
          )}
        </Stack>
      </Paper>
      {/* Pontinha 3D do balão apontando para o card */}
      <Box
        style={{
          position: "absolute",
          left: "50%",
          bottom: -6,
          width: 12,
          height: 12,
          transform: "translateX(-50%) rotate(45deg)",
          background: "rgba(10, 10, 14, 0.8)",
          borderRight: `1.5px solid ${border}`,
          borderBottom: `1.5px solid ${border}`,
          boxShadow: "3px 3px 6px rgba(0, 0, 0, 0.35)",
        }}
      />
    </Box>
  );
}

function isDescendant(agents: Agent[], candidateParentId: string, agentId: string): boolean {
  let cursor: string | null | undefined = candidateParentId;
  const visited = new Set<string>();
  while (cursor && cursor !== USER_NODE_ID) {
    if (cursor === agentId) return true;
    if (visited.has(cursor)) return false;
    visited.add(cursor);
    cursor = agents.find((a) => a.id === cursor)?.parentId ?? null;
  }
  return false;
}

function formatWorkflowError(err: unknown): string {
  if (typeof err === "string") return err;
  if (err instanceof Error) return err.message;
  if (err && typeof err === "object") {
    const obj = err as { message?: unknown; code?: unknown };
    if (typeof obj.message === "string" && obj.message.trim()) return obj.message;
    if (typeof obj.code === "string" && obj.code.trim()) return obj.code;
  }
  return String(err);
}

export function PainelWorkflow({ versao = 0, onEditAgent, activeRuns = [], onOpenThread }: Props) {
  const t = useT();
  const [agents, setAgents] = useState<Agent[]>([]);
  const [envs, setEnvs] = useState<EnvironmentProfile[]>([]);
  const [profile, setProfile] = useState<Profile>({ name: "Usuário", avatar: "" });
  const [defaultAgentId, setDefaultAgentId] = useState<string | null>(null);
  const [savingId, setSavingId] = useState<string | null>(null);
  const [dragState, setDragState] = useState<{
    agentId: string;
    x: number;
    y: number;
    targetId: string | null;
  } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [testPrompt, setTestPrompt] = useState("");
  const [sentPrompt, setSentPrompt] = useState<string | null>(null);
  const [testing, setTesting] = useState(false);
  const [runStates, setRunStates] = useState<Record<string, AgentRunState>>({});
  const [pendingApproval, setPendingApproval] = useState<PendingInteraction | null>(null);
  const [approvalFeedback, setApprovalFeedback] = useState("");
  const [lastAgentId, setLastAgentId] = useState<string | null>(null);
  const [expandedBubble, setExpandedBubble] = useState<{ title: string; text: string } | null>(null);
  const testCancelledRef = useRef(false);
  const agentsRef = useRef<Agent[]>(agents);
  agentsRef.current = agents;

  const carregar = useCallback(async () => {
    setError(null);
    try {
      const [lista, envCfg, perfil, defaults] = await Promise.all([
        listarAgentes(),
        getProjectEnvironments().catch(() => ({ activeId: null, environments: [] })),
        lerPerfil().catch(() => ({ name: "Usuário", avatar: "" })),
        lerPadroesAgente().catch(() => ({ tool: null, permission: "plan" as const, chatAgentId: null })),
      ]);
      setAgents(lista);
      setEnvs(envCfg.environments);
      setProfile(perfil);
      setDefaultAgentId(defaults.chatAgentId ?? null);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }, []);

  useEffect(() => {
    void carregar();
  }, [carregar, versao]);

  const envNameById = useMemo(
    () => new Map(envs.map((e) => [e.id, e])),
    [envs],
  );

  const agentIds = useMemo(() => new Set(agents.map((a) => a.id)), [agents]);

  // Agentes posicionados no fluxo: parentId === "__user__" ou parentId de outro agente no fluxo
  const inFlowIds = useMemo(() => {
    const ids = new Set<string>();
    const isInFlow = (ag: Agent, seen = new Set<string>()): boolean => {
      if (!ag.parentId) return false;
      if (ag.parentId === USER_NODE_ID) return true;
      if (!agentIds.has(ag.parentId) || seen.has(ag.id)) return false;
      seen.add(ag.id);
      const parent = agents.find((a) => a.id === ag.parentId);
      return parent ? isInFlow(parent, seen) : false;
    };
    for (const a of agents) {
      if (isInFlow(a)) ids.add(a.id);
    }
    return ids;
  }, [agents, agentIds]);

  const roots = useMemo(
    () => agents.filter((a) => a.parentId === USER_NODE_ID),
    [agents],
  );

  const availableAgents = useMemo(
    () => agents.filter((a) => !inFlowIds.has(a.id)),
    [agents, inFlowIds],
  );

  const defaultAgent = useMemo(() => {
    if (defaultAgentId) {
      const found = agents.find((a) => a.id === defaultAgentId);
      if (found) return found;
    }
    return agents.find((a) => a.issues.length === 0) ?? agents[0] ?? null;
  }, [agents, defaultAgentId]);

  const childrenOf = useCallback(
    (parentId: string) => agents.filter((a) => a.parentId === parentId && inFlowIds.has(a.id)),
    [agents, inFlowIds],
  );

  const canDrop = useCallback((sourceId: string, targetId: string | null, list: Agent[]) => {
    if (!targetId) return false;
    if (targetId === USER_NODE_ID || targetId === "__pool__") return true;
    if (sourceId === targetId) return false;
    return !isDescendant(list, targetId, sourceId);
  }, []);

  const alterarPai = useCallback(async (agent: Agent, nextParentId: string | null) => {
    if ((agent.parentId ?? null) === nextParentId) return;
    setSavingId(agent.id);
    setError(null);
    try {
      const saved = await salvarAgente({
        ...agent,
        parentId: nextParentId,
      });
      setAgents((prev) => prev.map((a) => (a.id === saved.id ? saved : a)));
      window.dispatchEvent(new Event("agork:agents-updated"));
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSavingId(null);
    }
  }, []);

  const iniciarArraste = (e: React.PointerEvent, agent: Agent) => {
    const target = e.target as HTMLElement | null;
    if (target?.closest("button, input, select, [data-no-drag='true']")) return;
    if (e.button !== 0) return;
    e.preventDefault();
    window.getSelection()?.removeAllRanges();

    const startX = e.clientX;
    const startY = e.clientY;
    let moved = false;
    const prevUserSelect = document.body.style.userSelect;
    document.body.style.userSelect = "none";

    const findDropTarget = (x: number, y: number): string | null => {
      const el = document.elementFromPoint(x, y) as HTMLElement | null;
      const dropEl = el?.closest<HTMLElement>("[data-workflow-drop]");
      const id = dropEl?.dataset.workflowDrop ?? null;
      if (!id) return null;
      return canDrop(agent.id, id, agentsRef.current) ? id : null;
    };

    const onMove = (ev: PointerEvent) => {
      ev.preventDefault();
      if (!moved && Math.hypot(ev.clientX - startX, ev.clientY - startY) < 6) return;
      moved = true;
      const hit = findDropTarget(ev.clientX, ev.clientY);
      setDragState({ agentId: agent.id, x: ev.clientX, y: ev.clientY, targetId: hit });
    };

    const onUp = (ev: PointerEvent) => {
      document.body.style.userSelect = prevUserSelect;
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
      if (moved) {
        const hit = findDropTarget(ev.clientX, ev.clientY);
        setDragState(null);
        if (hit) {
          void alterarPai(agent, hit === "__pool__" ? null : hit);
        }
      } else {
        setDragState(null);
      }
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
  };

  const renderFlowBranch = (agent: Agent) => {
    const children = childrenOf(agent.id);
    const isDragging = dragState?.agentId === agent.id;
    const isDropTarget = dragState?.targetId === agent.id;
    const runState = runStates[agent.id];
    const liveRun = activeRuns.find((run) => run.agentId === agent.id && run.status === "running");
    const isWorking = runState?.status === "running" || Boolean(liveRun);
    const borderColor = isDropTarget
      ? "var(--mantine-color-blue-5)"
      : isWorking
        ? "var(--mantine-color-blue-5)"
        : runState?.status === "done"
          ? "var(--mantine-color-green-6)"
          : runState?.status === "error"
            ? "var(--mantine-color-red-6)"
            : undefined;
    const boxShadow = isDropTarget
      ? "0 0 0 2px var(--mantine-color-blue-5)"
      : isWorking
        ? "0 0 0 2px var(--mantine-color-blue-5), 0 0 14px color-mix(in srgb, var(--mantine-color-blue-5) 45%, transparent)"
        : undefined;

    const agentPending = pendingApproval?.agentId === agent.id ? pendingApproval : null;

    return (
      <Group key={agent.id} align="center" gap="sm" wrap="nowrap">
        <Box style={{ position: "relative" }}>
          {(runState || agentPending) && (
            <SpeechBubble
              title={agent.name}
              text={agentPending ? agentPending.plan : runState?.output}
              status={runState?.status}
              activity={agentPending ? t("Aguardando sua aprovação") : runState?.activity}
              pendingApproval={agentPending}
              approvalFeedback={approvalFeedback}
              onFeedbackChange={setApprovalFeedback}
              onApprove={() => void responderAprovacao(true)}
              onReject={() => void responderAprovacao(false)}
              onOpenFull={(title, text) => setExpandedBubble({ title, text })}
            />
          )}
          <Paper
          withBorder
          radius="md"
          p="sm"
          data-workflow-drop={agent.id}
          onPointerDown={(e) => iniciarArraste(e, agent)}
          onClick={(e) => {
            if (!liveRun?.threadId || !onOpenThread) return;
            if ((e.target as HTMLElement).closest("[data-no-drag='true']")) return;
            if (dragState) return;
            onOpenThread(liveRun.threadId);
          }}
          style={{
            width: 245,
            userSelect: "none",
            cursor: isDragging ? "grabbing" : liveRun?.threadId && onOpenThread ? "pointer" : "grab",
            opacity: isDragging ? 0.45 : 1,
            borderColor,
            boxShadow,
            transition: "border-color 120ms ease, box-shadow 120ms ease, opacity 120ms ease",
          }}
        >
          <Stack gap={6}>
            <Group justify="space-between" wrap="nowrap" gap={4}>
              <Group gap={6} wrap="nowrap" style={{ minWidth: 0 }}>
                <IconGripVertical size={14} style={{ opacity: 0.45, flexShrink: 0 }} />
                <IconRobot size={15} style={{ flexShrink: 0 }} />
                <Text size="sm" fw={600} truncate>
                  {agent.name}
                </Text>
              </Group>
              <Group gap={2} wrap="nowrap" data-no-drag="true">
                {onEditAgent && (
                  <Tooltip label={t("Editar agente")}>
                    <ActionIcon size="xs" variant="subtle" aria-label={`${t("Editar agente")}: ${agent.name}`} onClick={() => onEditAgent(agent.id)}>
                      <IconEdit size={13} />
                    </ActionIcon>
                  </Tooltip>
                )}
                <Tooltip label={t("Remover do fluxo")}>
                  <ActionIcon
                    aria-label={`${t("Remover do fluxo")}: ${agent.name}`}
                    size="xs"
                    variant="subtle"
                    color="gray"
                    disabled={savingId === agent.id}
                    onClick={() => void alterarPai(agent, null)}
                  >
                    <IconX size={13} />
                  </ActionIcon>
                </Tooltip>
              </Group>
            </Group>

            <Group gap={4} wrap="wrap">
              {isWorking && (
                <Tooltip label={liveRun?.threadId && onOpenThread ? t("Clique para ir até a thread") : t("Executando agora")}>
                  <Badge
                    size="xs"
                    variant="filled"
                    color="blue"
                    leftSection={<Loader size={9} color="white" />}
                    data-no-drag="true"
                    style={liveRun?.threadId && onOpenThread ? { cursor: "pointer" } : undefined}
                    onClick={liveRun?.threadId && onOpenThread ? () => onOpenThread(liveRun.threadId!) : undefined}
                  >
                    {t("Trabalhando")}
                  </Badge>
                </Tooltip>
              )}
              {agent.role && (
                <Badge size="xs" variant="light" color="blue">
                  {agent.role}
                </Badge>
              )}
              {agent.model && (
                <Badge
                  size="xs"
                  variant="outline"
                  color="gray"
                  tt="none"
                  style={{ fontFamily: "var(--mantine-font-family-monospace)" }}
                >
                  {agent.model.split("/").pop()}
                </Badge>
              )}
            </Group>

            {(agent.allowedEnvironmentIds ?? []).length > 0 && (
              <Group gap={4} wrap="wrap">
                {(agent.allowedEnvironmentIds ?? []).map((envId) => {
                  const env = envNameById.get(envId);
                  return (
                    <Badge key={envId} size="xs" variant="dot" color={env?.color ?? "teal"}>
                      {env?.name ?? envId}
                    </Badge>
                  );
                })}
              </Group>
            )}

            {agent.skills.length > 0 && (
              <Text size="xs" c="dimmed" truncate>
                {agent.skills.map((s) => `/${s}`).join(" · ")}
              </Text>
            )}

            {isDropTarget && (
              <Text size="xs" c="blue" fw={600}>
                {t("Solte para conectar abaixo de")} {agent.name}
              </Text>
            )}
          </Stack>
        </Paper>
        </Box>

        {children.length > 0 && (
          <Group align="center" gap="sm" wrap="nowrap">
            <IconArrowRight size={16} style={{ opacity: 0.45, flexShrink: 0 }} />
            <Stack
              gap="sm"
              style={{
                borderLeft: children.length > 1 ? "2px solid var(--mantine-color-default-border)" : undefined,
                paddingLeft: children.length > 1 ? 12 : 0,
              }}
            >
              {children.map((child) => renderFlowBranch(child))}
            </Stack>
          </Group>
        )}
      </Group>
    );
  };

  const runSingleAgent = (agent: Agent, promptText: string): Promise<{ ok: boolean; text: string }> =>
    new Promise((resolve) => {
      const runId = `wf-test-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
      let deltaText = "";
      let logText = "";
      let settled = false;
      let unlisten: (() => void) | null = null;

      setLastAgentId(agent.id);

      const finish = (ok: boolean, text: string, errMsg?: string) => {
        if (settled) return;
        settled = true;
        unlisten?.();
        setPendingApproval((cur) => (cur?.agentId === agent.id ? null : cur));
        const finalBody = text.trim() || errMsg || (ok ? t("Concluído.") : t("Erro na execução"));
        setRunStates((prev) => ({
          ...prev,
          [agent.id]: {
            status: ok ? "done" : "error",
            activity: ok ? t("Concluído") : errMsg || t("Erro na execução"),
            output: finalBody,
          },
        }));
        resolve({ ok, text: finalBody });
      };

      setRunStates((prev) => ({
        ...prev,
        [agent.id]: { status: "running", activity: t("Analisando solicitação…") },
      }));

      void ouvirRunEvent((payload: RunEvent) => {
        if (payload.runId && payload.runId !== runId) return;
        if (payload.kind === "text-delta") {
          deltaText += payload.text;
          setRunStates((prev) => ({
            ...prev,
            [agent.id]: {
              status: "running",
              activity: "Respondendo…",
              output: deltaText,
            },
          }));
        } else if (payload.kind === "log") {
          // Só usa `log` se o adaptador não estiver enviando `text-delta` em streaming;
          // concatena diretamente sem inserir `\n` artificial entre chunks de streaming.
          if (!deltaText && payload.text) {
            logText += payload.text;
            setRunStates((prev) => ({
              ...prev,
              [agent.id]: {
                status: "running",
                activity: "Respondendo…",
                output: logText,
              },
            }));
          }
        } else if (payload.kind === "tool-use") {
          setRunStates((prev) => ({
            ...prev,
            [agent.id]: {
              status: "running",
              activity: `Tool: ${payload.name}`,
              output: payload.summary,
            },
          }));
        } else if (payload.kind === "approval") {
          setPendingApproval({
            agentId: agent.id,
            approvalId: payload.approvalId,
            agentName: agent.name,
            plan: payload.plan,
          });
          setRunStates((prev) => ({
            ...prev,
            [agent.id]: {
              status: "running",
              activity: t("Aguardando sua aprovação…"),
              output: payload.plan,
            },
          }));
        } else if (payload.kind === "done") {
          // Prioriza a resposta real do agente (deltaText / logText) em vez do status genérico `payload.text`
          const finalText = deltaText.trim() || logText.trim() || payload.text?.trim() || "";
          if (payload.status === "completed") {
            finish(true, finalText || t("Concluído."));
          } else if (payload.status === "cancelled") {
            finish(false, finalText, "Cancelado");
          } else {
            finish(false, finalText, payload.error?.message || payload.text || t("Erro na execução"));
          }
        }
      }).then((fn) => {
        unlisten = fn;
        void iniciarExecucao(promptText, agent.id, true, false, [], undefined, runId).catch((err) => {
          finish(false, "", formatWorkflowError(err));
        });
      });
    });

  const responderAprovacao = async (approved: boolean) => {
    if (!pendingApproval) return;
    const { approvalId } = pendingApproval;
    const fb = approvalFeedback.trim();
    setPendingApproval(null);
    setApprovalFeedback("");
    window.dispatchEvent(new CustomEvent("agork:inbox-resolve", {
      detail: { approvalId, kind: "workflow-approval", status: approved ? "approved" : "rejected" },
    }));
    await decidirPlano(approved, fb, approvalId).catch((err) => {
      setError(err instanceof Error ? err.message : String(err));
    });
  };

  const executarTesteFluxo = async (continuar = false) => {
    const prompt = testPrompt.trim();
    if (!prompt || testing) return;
    if (!continuar) {
      await cancelarExecucao().catch(() => {});
    }
    const targetContinue = continuar && lastAgentId ? agents.find((a) => a.id === lastAgentId) : null;
    const startAgents = targetContinue
      ? [targetContinue]
      : roots.length > 0
        ? roots
        : defaultAgent
          ? [defaultAgent]
          : [];
    if (startAgents.length === 0) {
      setError(t("Cadastre pelo menos um agente antes de testar o fluxo."));
      return;
    }
    setError(null);
    setTesting(true);
    if (!continuar) {
      setRunStates({});
    }
    setSentPrompt(prompt);
    if (continuar) setTestPrompt("");
    testCancelledRef.current = false;

    const visited = new Set<string>();
    const executarNo = async (ag: Agent, pedido: string) => {
      if (testCancelledRef.current || visited.has(ag.id)) return;
      visited.add(ag.id);
      const filhos = childrenOf(ag.id);
      const contextoSubagentes =
        filhos.length > 0
          ? `\n\n[Contexto do fluxo: você tem os seguintes subagentes diretamente abaixo de você: ${filhos
              .map((f) => `@${f.name}${f.role ? ` (${f.role})` : ""}`)
              .join(", ")}. Se a solicitação precisar deles, delegue mencionando @NomeDoAgente com as instruções.]`
          : "";
      const res = await runSingleAgent(ag, `${pedido}${contextoSubagentes}`);
      if (!res.ok || testCancelledRef.current || filhos.length === 0) return;
      // Encadeia automaticamente para subagentes diretos mencionados na resposta (ex.: @DevOps)
      const mencionados = filhos.filter((f) =>
        res.text.toLowerCase().includes(`@${f.name.toLowerCase()}`) ||
        res.text.toLowerCase().includes(f.name.toLowerCase()),
      );
      for (const filho of mencionados) {
        if (testCancelledRef.current) break;
        const subPedido = `Solicitação original do usuário:\n${prompt}\n\nDelegação de ${ag.name}:\n${res.text}`;
        await executarNo(filho, subPedido);
      }
    };

    try {
      for (const root of startAgents) {
        if (testCancelledRef.current) break;
        await executarNo(root, prompt);
      }
    } finally {
      setTesting(false);
    }
  };

  const pararTesteFluxo = async () => {
    testCancelledRef.current = true;
    await cancelarExecucao().catch(() => {});
    setTesting(false);
  };

  const hasBubbles = Boolean(sentPrompt) || Object.keys(runStates).length > 0 || Boolean(pendingApproval);
  const draggedAgent = dragState ? agents.find((a) => a.id === dragState.agentId) : null;
  const isUserDropTarget = dragState?.targetId === USER_NODE_ID;
  const isPoolDropTarget = dragState?.targetId === "__pool__";

  return (
    <Stack className="workflow-painel" h="100%" gap={0} style={{ minHeight: 0, position: "relative" }}>
      <Group
        className="agork-top-header" data-tauri-drag-region
        justify="space-between"
        px="md"
        py="xs"
        style={{ borderBottom: "1px solid var(--mantine-color-default-border)", flexShrink: 0 }}
      >
        <Group gap="xs">
          <IconRoute size={16} />
          <Text size="sm" fw={600}>
            {t("Fluxo de Trabalho")}
          </Text>
          <Badge size="xs" variant="light" color="gray">
            {inFlowIds.size}/{agents.length} {t("no fluxo")}
          </Badge>
        </Group>
        <Button
          size="compact-xs"
          variant="subtle"
          leftSection={<IconRefresh size={13} />}
          onClick={() => void carregar()}
        >
          {t("Atualizar")}
        </Button>
      </Group>

      {error && (
        <Alert color="red" variant="light" m="sm">
          {error}
        </Alert>
      )}

      <Group className="workflow-corpo" flex={1} align="stretch" gap={0} wrap="nowrap" style={{ minHeight: 0 }}>
        {/* Lista de agentes disponíveis para organizar */}
        {availableAgents.length > 0 && (
        <Box
          className="workflow-disponiveis"
          p="sm"
          data-workflow-drop="__pool__"
          style={{
            background: isPoolDropTarget ? "var(--mantine-color-blue-light)" : undefined,
            display: "flex",
            flexDirection: "column",
            flexShrink: 0,
            minHeight: 0,
          }}
        >
          <Text size="xs" fw={600} c="dimmed" mb="xs">
            {t("Agentes disponíveis")} ({availableAgents.length})
          </Text>
          <ScrollArea flex={1} type="auto">
            <Stack gap="xs">
              {availableAgents.length === 0 ? (
                <Text size="xs" c="dimmed">
                  {agents.length === 0
                    ? t("Cadastre agentes em Settings → 6. Agentes.")
                    : t("Todos os agentes já estão no fluxo.")}
                </Text>
              ) : (
                availableAgents.map((agent) => (
                  <Paper
                    key={agent.id}
                    withBorder
                    radius="md"
                    p="xs"
                    onPointerDown={(e) => iniciarArraste(e, agent)}
                    style={{
                      userSelect: "none",
                      cursor: dragState?.agentId === agent.id ? "grabbing" : "grab",
                      opacity: dragState?.agentId === agent.id ? 0.45 : 1,
                    }}
                  >
                    <Group justify="space-between" wrap="nowrap" gap={6}>
                      <Group gap={6} wrap="nowrap" style={{ minWidth: 0 }}>
                        <IconGripVertical size={13} style={{ opacity: 0.45, flexShrink: 0 }} />
                        <Stack gap={1} style={{ minWidth: 0 }}>
                          <Text size="xs" fw={600} truncate>
                            {agent.name}
                          </Text>
                          {agent.role && (
                            <Text size="xs" c="dimmed" truncate>
                              {agent.role}
                            </Text>
                          )}
                        </Stack>
                      </Group>
                      <Tooltip label={t("Adicionar ao início do fluxo")}>
                        <ActionIcon
                          aria-label={`${t("Adicionar ao início do fluxo")}: ${agent.name}`}
                          size="xs"
                          variant="light"
                          data-no-drag="true"
                          disabled={savingId === agent.id}
                          onClick={() => void alterarPai(agent, USER_NODE_ID)}
                        >
                          <IconPlus size={12} />
                        </ActionIcon>
                      </Tooltip>
                    </Group>
                  </Paper>
                ))
              )}
            </Stack>
          </ScrollArea>
          {roots.length === 0 && defaultAgent && (
            <Paper withBorder radius="sm" p="xs" mt="xs">
              <Text size="xs" c="dimmed">
                {t("Fluxo não organizado: o agente padrão")}{" "}
                <Text span fw={600} c="var(--mantine-color-text)">
                  {defaultAgent.name}
                </Text>{" "}
                {t("assume automaticamente.")}
              </Text>
            </Paper>
          )}
        </Box>
        )}

        {/* Canvas horizontal do fluxo (esquerda -> direita) */}
        <ScrollArea flex={1} type="auto" viewportProps={{ tabIndex: 0, role: "region", "aria-label": t("Fluxo de trabalho") }}>
          <Group
            align="center"
            gap="md"
            wrap="nowrap"
            style={{
              minHeight: "100%",
              width: "max-content",
              paddingTop: hasBubbles ? 220 : 24,
              paddingBottom: 32,
              paddingLeft: 44,
              paddingRight: 44,
              transition: "padding-top 180ms ease",
            }}
          >
            {/* Card do Usuário (lado esquerdo) com balão flutuante acima */}
            <Box style={{ position: "relative" }}>
              {sentPrompt && (
                <SpeechBubble
                  title={profile.name || t("Usuário")}
                  text={sentPrompt}
                  activity={t("Solicitação enviada")}
                  accentColor="var(--mantine-color-blue-6)"
                  onOpenFull={(title, text) => setExpandedBubble({ title, text })}
                />
              )}
              <Paper
                withBorder
                radius="md"
                p="md"
                data-workflow-drop={USER_NODE_ID}
                style={{
                  width: 210,
                  borderColor: isUserDropTarget ? "var(--mantine-color-blue-5)" : "var(--mantine-color-blue-7)",
                  boxShadow: isUserDropTarget ? "0 0 0 2px var(--mantine-color-blue-5)" : undefined,
                  transition: "border-color 120ms ease, box-shadow 120ms ease",
                }}
              >
                <Stack align="center" gap="xs">
                  <Avatar src={profile.avatar || undefined} size={48} radius="xl" color="blue">
                    <IconUser size={24} />
                  </Avatar>
                  <Text size="sm" fw={600} ta="center">
                    {profile.name || t("Usuário")}
                  </Text>
                  <Badge size="xs" variant="light" color="blue">
                    {t("Solicitação")}
                  </Badge>
                  {isUserDropTarget && (
                    <Text size="xs" c="blue" fw={600} ta="center">
                      {t("Solte aqui para conectar ao Usuário")}
                    </Text>
                  )}
                </Stack>
              </Paper>
            </Box>

            <IconArrowRight size={18} style={{ opacity: 0.45, flexShrink: 0 }} />

            {roots.length === 0 ? (
              <Paper
                withBorder
                radius="md"
                p="md"
                data-workflow-drop={USER_NODE_ID}
                style={{
                  width: 260,
                  borderStyle: "dashed",
                  borderColor: isUserDropTarget ? "var(--mantine-color-blue-5)" : undefined,
                }}
              >
                <Stack gap={4} align="center">
                  <Text size="xs" fw={600} ta="center">
                    {t("Arraste um agente para cá")}
                  </Text>
                  <Text size="xs" c="dimmed" ta="center">
                    {defaultAgent
                      ? t("Sem fluxo definido, \"{name}\" (padrão) atende todas as solicitações.", { name: defaultAgent.name })
                      : t("Arraste da lista ao lado ou clique em + para montar o fluxo.")}
                  </Text>
                </Stack>
              </Paper>
            ) : (
              <Stack
                gap="md"
                style={{
                  borderLeft: roots.length > 1 ? "2px solid var(--mantine-color-default-border)" : undefined,
                  paddingLeft: roots.length > 1 ? 14 : 0,
                }}
              >
                {roots.map((root) => renderFlowBranch(root))}
              </Stack>
            )}
          </Group>
        </ScrollArea>
      </Group>

      {/* Barra de teste de fluxo */}
      <Paper
        px="md"
        py="sm"
        radius={0}
        style={{
          borderTop: "1px solid var(--mantine-color-default-border)",
          flexShrink: 0,
        }}
      >
        <Group align="flex-end" gap="sm" wrap="nowrap">
          <Textarea
            flex={1}
            size="xs"
            label={t("Testar fluxo (simula uma requisição real pelos agentes da árvore)")}
            placeholder={t("Digite um pedido de exemplo para testar o fluxo...")}
            autosize
            minRows={1}
            maxRows={3}
            value={testPrompt}
            onChange={(e) => setTestPrompt(e.currentTarget.value)}
            disabled={testing}
          />
          <Group gap={6} wrap="nowrap">
            {(Object.keys(runStates).length > 0 || Boolean(sentPrompt)) && !testing && (
              <Button
                size="xs"
                variant="subtle"
                color="gray"
                onClick={() => {
                  setRunStates({});
                  setSentPrompt(null);
                  setPendingApproval(null);
                  setLastAgentId(null);
                }}
              >
                {t("Limpar")}
              </Button>
            )}
            {testing ? (
              <Button
                size="xs"
                color="red"
                variant="light"
                leftSection={<IconPlayerStop size={14} />}
                onClick={() => void pararTesteFluxo()}
              >
                {t("Parar")}
              </Button>
            ) : (
              <>
                {sentPrompt && lastAgentId && (
                  <Button
                    size="xs"
                    variant="light"
                    disabled={!testPrompt.trim()}
                    onClick={() => void executarTesteFluxo(true)}
                  >
                    {t("Responder")}
                  </Button>
                )}
                <Button
                  size="xs"
                  leftSection={<IconPlayerPlay size={14} />}
                  disabled={!testPrompt.trim() || agents.length === 0}
                  onClick={() => void executarTesteFluxo(false)}
                >
                  {t("Testar fluxo")}
                </Button>
              </>
            )}
          </Group>
        </Group>
      </Paper>

      <Modal
        opened={expandedBubble !== null}
        onClose={() => setExpandedBubble(null)}
        title={expandedBubble?.title}
        size="xl"
        centered
        closeOnClickOutside
      >
        <ScrollArea.Autosize mah="72vh" type="auto">
          {expandedBubble && (
            <VisualizadorMarkdown text={expandedBubble.text} temProjeto={false} />
          )}
        </ScrollArea.Autosize>
      </Modal>

      {dragState && draggedAgent && (
        <Paper
          withBorder
          shadow="lg"
          radius="md"
          px="sm"
          py={6}
          style={{
            position: "fixed",
            left: dragState.x + 12,
            top: dragState.y + 12,
            zIndex: 9999,
            pointerEvents: "none",
            borderColor: "var(--mantine-color-blue-5)",
          }}
        >
          <Group gap={6}>
            <IconRobot size={14} />
            <Text size="xs" fw={600}>
              {draggedAgent.name}
            </Text>
          </Group>
        </Paper>
      )}
    </Stack>
  );
}
