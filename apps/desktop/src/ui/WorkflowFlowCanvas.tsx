import { useCallback, useEffect, useMemo, useRef } from "react";
import {
  Background,
  BackgroundVariant,
  Controls,
  Handle,
  MiniMap,
  Position,
  ReactFlow,
  useEdgesState,
  useNodesInitialized,
  useNodesState,
  useReactFlow,
  type Connection,
  type Edge,
  type Node,
  type NodeProps,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import {
  ActionIcon,
  Avatar,
  Box,
  Group,
  Loader,
  Paper,
  Stack,
  Text,
  ThemeIcon,
  Tooltip,
  useComputedColorScheme,
} from "@mantine/core";
import {
  IconCheck,
  IconCircle,
  IconEdit,
  IconUser,
  IconX,
} from "@tabler/icons-react";
import type { Agent, Profile } from "../api/types";
import { AgentAvatarGlyph } from "./agentAvatars";
import { podeConectarWorkflow } from "./workflow-connections";

export interface FlowLiveRun {
  agentId: string;
  status: "running" | "completed" | "failed" | "cancelled";
  threadId?: string;
  task?: string;
}

interface UserNodeData extends Record<string, unknown> {
  nodeId: string;
  label: string;
  subtitle: string;
  avatar?: string;
  hasActiveFlow: boolean;
}

interface AgentNodeData extends Record<string, unknown> {
  agent: Agent;
  liveStatus?: "running" | "completed" | "failed" | "cancelled";
  threadId?: string;
  task?: string;
  dimmed?: boolean;
  onEdit?: (agentId: string) => void;
  onRemove?: (agent: Agent) => void;
  onOpenThread?: (threadId: string) => void;
}

const ROLE_COLORS: Record<string, string> = {
  architect: "violet",
  planner: "indigo",
  developer: "blue",
  reviewer: "teal",
  devops: "orange",
  qa: "grape",
  security: "red",
};

function roleColor(role?: string): string {
  if (!role) return "blue";
  const key = role.toLowerCase();
  for (const [k, color] of Object.entries(ROLE_COLORS)) {
    if (key.includes(k)) return color;
  }
  return "blue";
}

function ModelBrandIcon({ model, tool }: { model?: string | null; tool?: string | null }) {
  const key = `${model ?? ""} ${tool ?? ""}`.toLowerCase();
  if (key.includes("claude") || key.includes("anthropic")) {
    return (
      <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="#D97757" strokeWidth="2.2" strokeLinecap="round" style={{ flexShrink: 0 }}>
        <path d="M12 3v18M4.2 7.5l15.6 9M19.8 7.5l-15.6 9" />
      </svg>
    );
  }
  if (key.includes("gemini") || key.includes("google") || key.includes("antigravity")) {
    return (
      <svg width="13" height="13" viewBox="0 0 24 24" fill="#4285F4" style={{ flexShrink: 0 }}>
        <path d="M12 2C12 8.2 15.8 12 22 12C15.8 12 12 15.8 12 22C12 15.8 8.2 12 2 12C8.2 12 12 8.2 12 2Z" />
      </svg>
    );
  }
  if (key.includes("gpt") || key.includes("openai") || key.includes("codex") || /\bo[134]\b/.test(key)) {
    return (
      <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="#10A37F" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" style={{ flexShrink: 0 }}>
        <circle cx="12" cy="12" r="8.5" />
        <path d="M12 3.5v17M4.6 7.8l14.8 8.4M19.4 7.8L4.6 16.2" />
      </svg>
    );
  }
  if (key.includes("llama") || key.includes("meta") || key.includes("muse")) {
    return (
      <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="#0668E1" strokeWidth="2.1" strokeLinecap="round" strokeLinejoin="round" style={{ flexShrink: 0 }}>
        <path d="M4 14c0-4 2.5-7 5-7 2 0 3 2 3 5s1 5 3 5c2.5 0 5-3 5-7 0-3-2-5-4.5-5-2 0-3.5 2-3.5 5s-1.5 5-3.5 5C6 17 4 16 4 14Z" />
      </svg>
    );
  }
  if (key.includes("nova") || key.includes("bedrock") || key.includes("aws")) {
    return (
      <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="#FF9900" strokeWidth="2.1" strokeLinecap="round" strokeLinejoin="round" style={{ flexShrink: 0 }}>
        <path d="M4 16c4 3 12 3 16 0" />
        <path d="M17 14l3 2-2 3" />
        <path d="M8 11l4-7 4 7" />
      </svg>
    );
  }
  return (
    <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" style={{ flexShrink: 0, opacity: 0.7 }}>
      <circle cx="12" cy="12" r="4" />
      <path d="M12 2v3M12 19v3M2 12h3M19 12h3" />
    </svg>
  );
}

const handleStyle = {
  width: 7,
  height: 7,
  border: "1.5px solid var(--mantine-color-body)",
  background: "var(--mantine-color-dimmed)",
};

function StatusDot({
  status,
  threadId,
  onOpenThread,
}: {
  status?: "running" | "completed" | "failed" | "cancelled";
  threadId?: string;
  onOpenThread?: (threadId: string) => void;
}) {
  if (status === "running") {
    return (
      <Tooltip label={threadId && onOpenThread ? "Executando (clique para abrir thread)" : "Executando"}>
        <Box
          style={{
            display: "flex",
            alignItems: "center",
            cursor: threadId && onOpenThread ? "pointer" : "default",
          }}
          onClick={threadId && onOpenThread ? () => onOpenThread(threadId) : undefined}
        >
          <Loader size={16} color="blue" />
        </Box>
      </Tooltip>
    );
  }
  if (status === "completed") {
    return (
      <ThemeIcon size={20} radius="xl" color="green" variant="filled">
        <IconCheck size={12} stroke={2.5} />
      </ThemeIcon>
    );
  }
  if (status === "failed") {
    return (
      <ThemeIcon size={20} radius="xl" color="red" variant="filled">
        <IconX size={12} stroke={2.5} />
      </ThemeIcon>
    );
  }
  return <IconCircle size={18} stroke={1.4} opacity={0.28} />;
}

function UserFlowNode({ data }: NodeProps<Node<UserNodeData>>) {
  return (
    <Paper
      p="sm"
      radius="lg"
      withBorder
      data-workflow-drop={data.nodeId}
      style={{
        width: 245,
        background: "var(--mantine-color-body)",
        borderColor: "var(--mantine-color-default-border)",
        boxShadow: "0 2px 10px rgba(0, 0, 0, 0.05)",
      }}
    >
      <Stack gap="xs">
        <Group justify="space-between" wrap="nowrap" gap="xs">
          <Group gap="sm" wrap="nowrap" miw={0}>
            <Avatar
              src={data.avatar || undefined}
              size={34}
              radius="xl"
              color="blue"
            >
              <IconUser size={18} />
            </Avatar>
            <Box miw={0}>
              <Text size="sm" fw={650} truncate="end" lh={1.2}>
                {data.label}
              </Text>
              <Text size="xs" c="dimmed" lh={1.25}>
                {data.subtitle}
              </Text>
            </Box>
          </Group>
          <StatusDot status={data.hasActiveFlow ? "completed" : undefined} />
        </Group>
      </Stack>
      <Handle
        type="source"
        position={Position.Right}
        style={handleStyle}
      />
    </Paper>
  );
}

function AgentFlowNode({ data }: NodeProps<Node<AgentNodeData>>) {
  const { agent, liveStatus, threadId, task, dimmed, onEdit, onRemove, onOpenThread } = data;
  const isRunning = liveStatus === "running";
  const color = roleColor(agent.role);

  return (
    <Paper
      p="sm"
      radius="lg"
      withBorder
      data-workflow-drop={agent.id}
      style={{
        width: 255,
        background: "var(--mantine-color-body)",
        borderColor: isRunning
          ? "var(--mantine-color-blue-5)"
          : liveStatus === "failed"
            ? "var(--mantine-color-red-6)"
            : liveStatus === "completed"
              ? "var(--mantine-color-green-6)"
              : "var(--mantine-color-default-border)",
        borderWidth: isRunning ? 1.5 : 1,
        boxShadow: isRunning
          ? "0 0 0 3px rgba(59, 130, 246, 0.22), 0 4px 14px rgba(59, 130, 246, 0.14)"
          : "0 2px 10px rgba(0, 0, 0, 0.05)",
        opacity: dimmed ? 0.55 : 1,
        transition: "opacity 160ms ease, box-shadow 160ms ease, border-color 160ms ease",
      }}
    >
      <Handle
        type="target"
        position={Position.Left}
        style={handleStyle}
      />

      <Stack gap="xs">
        <Group justify="space-between" wrap="nowrap" gap="xs">
          <Group gap="sm" wrap="nowrap" miw={0}>
            <Avatar
              src={agent.avatar?.startsWith("data:image/") ? agent.avatar : undefined}
              size={34}
              radius="xl"
              color={color}
              variant="light"
            >
              <AgentAvatarGlyph id={agent.avatar} size={18} />
            </Avatar>
            <Box miw={0}>
              <Text size="sm" fw={650} truncate="end" lh={1.2}>
                {agent.name}
              </Text>
              <Text size="xs" c="dimmed" truncate="end" lh={1.25}>
                {agent.role || agent.tool}
              </Text>
            </Box>
          </Group>

          <Group gap={4} wrap="nowrap" style={{ flexShrink: 0 }}>
            {onEdit && (
              <Tooltip label="Editar agente">
                <ActionIcon
                  size="xs"
                  variant="subtle"
                  color="gray"
                  onClick={() => onEdit(agent.id)}
                >
                  <IconEdit size={13} />
                </ActionIcon>
              </Tooltip>
            )}
            {onRemove && (
              <Tooltip label="Remover do fluxo">
                <ActionIcon
                  size="xs"
                  variant="subtle"
                  color="gray"
                  onClick={() => onRemove(agent)}
                >
                  <IconX size={13} />
                </ActionIcon>
              </Tooltip>
            )}
            <StatusDot
              status={liveStatus}
              threadId={threadId}
              onOpenThread={onOpenThread}
            />
          </Group>
        </Group>

        {(agent.model || task) && (
          <Group
            gap={6}
            wrap="nowrap"
            px="xs"
            py={4}
            style={{
              borderRadius: 6,
              background: "var(--mantine-color-default-hover)",
            }}
          >
            {!task && <ModelBrandIcon model={agent.model} tool={agent.tool} />}
            <Text
              size="11px"
              c="dimmed"
              truncate="end"
              ff="var(--mantine-font-family-monospace)"
            >
              {task || agent.model?.split("/").pop()}
            </Text>
          </Group>
        )}
      </Stack>

      <Handle
        type="source"
        position={Position.Right}
        style={handleStyle}
      />
    </Paper>
  );
}

const nodeTypes = {
  userNode: UserFlowNode,
  agentNode: AgentFlowNode,
};

interface Props {
  agents: Agent[];
  profile: Profile | null;
  activeRuns: FlowLiveRun[];
  userNodeId: string;
  onChangeParent: (agent: Agent, parentId: string | null) => Promise<void> | void;
  onEditAgent?: (agentId: string) => void;
  onOpenThread?: (threadId: string) => void;
}

function AutoCenter({ trigger }: { trigger: string }) {
  const { fitView } = useReactFlow();
  const nodesInitialized = useNodesInitialized();
  useEffect(() => {
    if (!nodesInitialized) return;
    const run = () => {
      void fitView({ padding: 0.25, minZoom: 0.5, maxZoom: 1, duration: 0 });
    };
    const raf = requestAnimationFrame(run);
    const timer = setTimeout(run, 80);
    return () => {
      cancelAnimationFrame(raf);
      clearTimeout(timer);
    };
  }, [fitView, nodesInitialized, trigger]);
  return null;
}

export function WorkflowFlowCanvas({
  agents,
  profile,
  activeRuns,
  userNodeId,
  onChangeParent,
  onEditAgent,
  onOpenThread,
}: Props) {
  const colorScheme = useComputedColorScheme("light");
  const { initialNodes, initialEdges } = useMemo(() => {
    const byId = new Map(agents.map((a) => [a.id, a]));
    const childrenMap = new Map<string, Agent[]>();
    const addChild = (parentId: string, child: Agent) => {
      const list = childrenMap.get(parentId) ?? [];
      list.push(child);
      childrenMap.set(parentId, list);
    };

    for (const agent of agents) {
      if (agent.parentId === userNodeId) {
        addChild(userNodeId, agent);
      } else if (agent.parentId && byId.has(agent.parentId)) {
        addChild(agent.parentId, agent);
      }
    }

    const runByAgent = new Map<string, FlowLiveRun>();
    for (const run of activeRuns) {
      if (run.status === "running" || runByAgent.get(run.agentId)?.status !== "running") {
        runByAgent.set(run.agentId, run);
      }
    }
    const hasAnyRunning = activeRuns.some((r) => r.status === "running");

    const nodes: Node[] = [];
    const edges: Edge[] = [];
    const visited = new Set<string>();

    // Layout horizontal Left -> Right por coluna (profundidade)
    const columns: string[][] = [[userNodeId]];
    visited.add(userNodeId);
    for (let col = 0; col < columns.length; col++) {
      const nextCol: string[] = [];
      for (const id of columns[col]) {
        const kids = childrenMap.get(id) ?? [];
        for (const kid of kids) {
          if (!visited.has(kid.id)) {
            visited.add(kid.id);
            nextCol.push(kid.id);
          }
          const kidRun = runByAgent.get(kid.id);
          const isRunning = kidRun?.status === "running";
          const isCompleted = kidRun?.status === "completed";
          edges.push({
            id: `${id}->${kid.id}`,
            source: id,
            target: kid.id,
            type: "smoothstep",
            animated: isRunning,
            style: isRunning
              ? { stroke: "#22c55e", strokeWidth: 2, strokeDasharray: "5 5" }
              : isCompleted
                ? { stroke: "#22c55e", strokeWidth: 2 }
                : { stroke: "var(--mantine-color-dimmed)", strokeWidth: 1.5, strokeDasharray: "4 4", opacity: 0.45 },
          });
        }
      }
      if (nextCol.length > 0) columns.push(nextCol);
    }

    const COL_SPACING = 330;
    const ROW_SPACING = 140;
    const maxColLen = Math.max(1, ...columns.map((c) => c.length));

    columns.forEach((colIds, colIdx) => {
      const yOffset = ((maxColLen - colIds.length) * ROW_SPACING) / 2;
      colIds.forEach((id, rowIdx) => {
        const x = 60 + colIdx * COL_SPACING;
        const y = 60 + yOffset + rowIdx * ROW_SPACING;
        if (id === userNodeId) {
          nodes.push({
            id: userNodeId,
            type: "userNode",
            position: { x, y },
            data: {
              nodeId: userNodeId,
              label: profile?.name?.trim() || "Usuário",
              subtitle: "Trigger · Solicitação",
              avatar: profile?.avatar,
              hasActiveFlow: activeRuns.length > 0,
            },
          });
        } else {
          const agent = byId.get(id);
          if (!agent) return;
          const live = runByAgent.get(agent.id);
          nodes.push({
            id: agent.id,
            type: "agentNode",
            position: { x, y },
            data: {
              agent,
              liveStatus: live?.status,
              threadId: live?.threadId,
              task: live?.task,
              dimmed: hasAnyRunning && !live,
              onEdit: onEditAgent,
              onRemove: (ag: Agent) => void onChangeParent(ag, null),
              onOpenThread,
            },
          });
        }
      });
    });

    return { initialNodes: nodes, initialEdges: edges };
  }, [agents, profile, activeRuns, userNodeId, onChangeParent, onEditAgent, onOpenThread]);

  const [nodes, setNodes, onNodesChange] = useNodesState(initialNodes);
  const [edges, setEdges, onEdgesChange] = useEdgesState(initialEdges);
  const layoutKey = JSON.stringify([
    initialNodes.map(({ id, position }) => [id, position.x, position.y]),
    initialEdges.map(({ source, target }) => [source, target]),
  ]);
  const previousLayout = useRef(layoutKey);

  useEffect(() => {
    const sameLayout = previousLayout.current === layoutKey;
    setNodes(current => {
      const previous = new Map(current.map(node => [node.id, node]));
      return initialNodes.map(node => {
        const old = previous.get(node.id);
        return old && sameLayout ? { ...old, ...node, position: old.position } : node;
      });
    });
    setEdges(initialEdges);
    previousLayout.current = layoutKey;
  }, [initialNodes, initialEdges, layoutKey, setNodes, setEdges]);

  const validConnection = useCallback(
    (connection: Pick<Connection, "source" | "target">) =>
      podeConectarWorkflow(agents, userNodeId, connection.source, connection.target),
    [agents, userNodeId],
  );

  const handleConnect = useCallback(
    (connection: Connection) => {
      if (!connection.source || !connection.target || !validConnection(connection)) return;
      const targetAgent = agents.find((a) => a.id === connection.target);
      if (!targetAgent) return;
      void onChangeParent(targetAgent, connection.source);
    },
    [agents, onChangeParent, validConnection],
  );

  return (
    <Box
      className="agork-workflow-flow"
      data-workflow-drop={userNodeId}
      style={{ width: "100%", height: "100%", minHeight: 360 }}
    >
      <ReactFlow
        nodes={nodes}
        edges={edges}
        nodeTypes={nodeTypes}
        onNodesChange={onNodesChange}
        onEdgesChange={onEdgesChange}
        onConnect={handleConnect}
        isValidConnection={validConnection}
        colorMode={colorScheme}
        fitView
        fitViewOptions={{ padding: 0.2, minZoom: 0.65, maxZoom: 1 }}
      >
        <AutoCenter trigger={layoutKey} />
        <Background variant={BackgroundVariant.Dots} gap={20} size={1.2} />
        <Controls showInteractive={false} />
        <MiniMap
          pannable
          zoomable
          nodeColor={node => {
            const status = (node.data as AgentNodeData).liveStatus;
            if (status === "running") return "var(--mantine-color-blue-5)";
            if (status === "completed") return "var(--mantine-color-green-6)";
            if (status === "failed") return "var(--mantine-color-red-6)";
            return "var(--mantine-color-gray-5)";
          }}
          maskColor="color-mix(in srgb, var(--mantine-color-body) 70%, transparent)"
        />
      </ReactFlow>
    </Box>
  );
}
