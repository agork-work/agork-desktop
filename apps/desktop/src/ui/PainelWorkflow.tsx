import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Background,
  Controls,
  Handle,
  MarkerType,
  Panel,
  Position as Lado,
  ReactFlow,
  addEdge,
  useNodesState,
  type Edge,
  type Connection,
  type Node,
  type NodeProps,
  type ReactFlowInstance,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import { Alert, Avatar, Button, Group, Modal, NumberInput, Paper, Select, Stack, Text, TextInput, useComputedColorScheme } from "@mantine/core";
import { IconCheck, IconTrash, IconUser } from "@tabler/icons-react";
import { ouvirRunEvent } from "../api/run";
import { lerLayoutCanvas, previewWorkflow, salvarArestasWorkflow, salvarLayoutCanvas } from "../api/workflow";
import { salvarOrdemWorkflow } from "../api/roles";
import type { Position, RunEvent, WorkflowCondition, WorkflowEdge, WorkflowPreview } from "../api/types";
import { useT, useTextoDoErro } from "./i18n";

interface DadosNo extends Record<string, unknown> {
  titulo: string;
  role: string | null;
  agentId: string | null;
  subtitulo: string | null;
  pendencia: string | null;
  aprovacao: boolean;
  /** O subtítulo é o texto fixo "Sem agente" do backend, não um nome de agente. */
  semAgente: boolean;
  etapa: number | null;
  avatar: string;
  modelo: string | null;
  ativa: boolean;
  editandoConexoes: boolean;
}

type NoWorkflow = Node<DadosNo, "etapa">;
type ArestaWorkflow = Edge<{ condition: WorkflowCondition; maxLoops: number | null; whenContains: string | null }>;

/** Distância horizontal entre nós no layout padrão. */
const PASSO_X = 280;

type RegraTransicao = Pick<WorkflowEdge, "from" | "to" | "condition" | "maxLoops" | "whenContains">;

function CartaoEtapa({ data }: NodeProps<NoWorkflow>) {
  const t = useT();
  const estiloAlca = {
    width: data.editandoConexoes ? 14 : 10,
    height: data.editandoConexoes ? 14 : 10,
    background: data.editandoConexoes ? "var(--mantine-color-blue-6)" : "var(--mantine-color-body)",
    border: `2px solid ${data.editandoConexoes ? "var(--mantine-color-blue-6)" : "var(--mantine-color-gray-6)"}`,
    borderRadius: "50%",
    opacity: 1,
    zIndex: 5,
    pointerEvents: data.editandoConexoes ? "all" as const : "none" as const,
    boxShadow: data.editandoConexoes ? "0 0 0 3px var(--mantine-color-blue-light)" : undefined,
  };
  const avatarBuiltIn = data.avatar && !data.avatar.startsWith("data:image/")
    ? ({ robot: "🤖", fox: "🦊", owl: "🦉", cat: "🐱", astronaut: "👩‍🚀", alien: "👽", plant: "🌱", lightning: "⚡️" } as Record<string, string>)[data.avatar]
    : undefined;
  return (
    <Paper className={`workflow-card${data.ativa ? " workflow-card--active" : data.pendencia ? " workflow-card--pending" : data.aprovacao ? " workflow-card--approval" : ""}`} withBorder radius="md" p="sm" w={190} mih={174} shadow={data.ativa ? "md" : "xs"}>
      <Handle id="entrada" type="target" position={Lado.Left} style={estiloAlca} isConnectable={data.editandoConexoes} />
      <Handle id="saida" type="source" position={Lado.Right} style={estiloAlca} isConnectable={data.editandoConexoes} />
      <Handle id="volta-entrada" type="target" position={Lado.Bottom} style={{ ...estiloAlca, left: "35%" }} isConnectable={data.editandoConexoes} />
      <Handle id="volta-saida" type="source" position={Lado.Bottom} style={{ ...estiloAlca, left: "65%" }} isConnectable={data.editandoConexoes} />
      <Stack align="center" gap={4}>
        <Avatar size={64} radius="xl" color={data.aprovacao ? "blue" : "grape"} src={data.avatar.startsWith("data:image/") ? data.avatar : undefined}>
          {data.aprovacao ? avatarBuiltIn ?? <IconUser size={30} /> : avatarBuiltIn ?? data.titulo.trim().slice(0, 1).toUpperCase()}
        </Avatar>
        <Text size="sm" fw={700} ta="center" lineClamp={1} w="100%">{data.aprovacao ? data.titulo || t("You") : data.titulo}</Text>
        <Text size="xs" c="dimmed" ta="center" lineClamp={1} w="100%">
          {data.aprovacao ? t(data.subtitulo ?? "Plan approval") : data.modelo || (data.semAgente ? t(data.subtitulo ?? "No agent") : data.role ?? "")}
        </Text>
      </Stack>
      {/* Pendências de agente chegam juntas ("falta o papel, falta a ferramenta"); traduz cada uma. */}
      {data.pendencia && <Text size="xs" c="orange" lineClamp={2}>{data.pendencia.split(", ").map((item) => t(item)).join(", ")}</Text>}
    </Paper>
  );
}

const tiposDeNo = { etapa: CartaoEtapa };

// Posição padrão na ordem do fluxo: primeira etapa, aprovação e depois as demais.
function posicaoPadrao(previa: WorkflowPreview): Record<string, Position> {
  const agentes = previa.nodes.filter((no) => no.kind === "agent");
  const aprovacao = previa.nodes.find((no) => no.kind === "approval");
  const fluxo = [agentes[0], aprovacao, ...agentes.slice(1)].filter((no) => no !== undefined);
  return Object.fromEntries(fluxo.map((no, indice) => [no.id, { x: indice * PASSO_X, y: 0 }]));
}

function montarNos(previa: WorkflowPreview, layout: Record<string, Position>, editandoConexoes: boolean): NoWorkflow[] {
  const padrao = posicaoPadrao(previa);
  let etapa = 0;
  return previa.nodes.map((no) => {
    const aprovacao = no.kind === "approval";
    if (!aprovacao) etapa += 1;
    return {
      id: no.id,
      type: "etapa",
      position: layout[no.id] ?? padrao[no.id] ?? { x: 0, y: 0 },
      deletable: false,
      data: {
        titulo: no.label,
        role: no.role,
        agentId: no.agentId,
        subtitulo: aprovacao ? no.agentRole : no.role ? no.role : null,
        pendencia: no.issue,
        aprovacao,
        semAgente: !aprovacao && no.agentId === null,
        etapa: aprovacao ? null : etapa,
        avatar: no.avatar,
        modelo: no.model,
        ativa: false,
        editandoConexoes,
      },
    };
  });
}

function montarArestas(previa: WorkflowPreview): ArestaWorkflow[] {
  return previa.edges.map((aresta, indice) => {
    const volta = aresta.label === "Reprovado";
    const cor = volta ? "var(--mantine-color-red-6)" : aresta.label === "Aprovado" ? "var(--mantine-color-green-6)" : undefined;
    return {
      id: `${aresta.from}->${aresta.to}#${indice}`,
      source: aresta.from,
      target: aresta.to,
      sourceHandle: volta ? "volta-saida" : "saida",
      targetHandle: volta ? "volta-entrada" : "entrada",
      type: volta ? "smoothstep" : "default",
      label: aresta.label,
      data: { condition: aresta.condition, maxLoops: aresta.maxLoops, whenContains: aresta.whenContains },
      deletable: false,
      markerEnd: { type: MarkerType.ArrowClosed, color: cor },
      style: { stroke: cor, strokeDasharray: volta ? "6 4" : undefined },
      labelStyle: { fill: cor, fontSize: 11 },
    };
  });
}

interface Props {
  /** Muda quando agentes ou papéis podem ter mudado (ex.: ao fechar as configurações). */
  versao: number;
  onEditAgent?: (agentId: string) => void;
}

// Canvas do workflow que o start_run vai rodar. Com papéis, arrastar um papel na horizontal
// muda a ordem; as posições ficam salvas no banco.
export function PainelWorkflow({ versao, onEditAgent }: Props) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const esquema = useComputedColorScheme("dark");
  const [previa, setPrevia] = useState<WorkflowPreview | null>(null);
  const [nos, setNos, aoMudarNos] = useNodesState<NoWorkflow>([]);
  const [arestas, setArestas] = useState<ArestaWorkflow[]>([]);
  const [erro, setErro] = useState<string | null>(null);
  const [noAtivo, setNoAtivo] = useState<string | null>(null);
  const layout = useRef<Record<string, Position>>({});
  const area = useRef<HTMLDivElement>(null);
  const [instancia, setInstancia] = useState<ReactFlowInstance<NoWorkflow> | null>(null);
  const [editando, setEditando] = useState(false);
  const [arestaSelecionada, setArestaSelecionada] = useState<string | null>(null);
  const [rascunhoAresta, setRascunhoAresta] = useState<RegraTransicao | null>(null);
  const [noSelecionado, setNoSelecionado] = useState<WorkflowPreview["nodes"][number] | null>(null);
  const [salvandoArestas, setSalvandoArestas] = useState(false);
  const editandoRef = useRef(false);

  // Reenquadra quando o painel muda de tamanho (ex.: maximizar), senão os nós ficam cortados.
  useEffect(() => {
    if (!area.current || !instancia) return;
    const observador = new ResizeObserver(() => void instancia.fitView({ padding: 0.2 }));
    observador.observe(area.current);
    return () => observador.disconnect();
  }, [instancia]);

  // `reorganizar` põe os nós de volta na fileira, na ordem do fluxo, e salva esse layout.
  const carregar = useCallback(async (reorganizar = false) => {
    try {
      const [novaPrevia, layoutSalvo] = await Promise.all([previewWorkflow(), lerLayoutCanvas()]);
      layout.current = reorganizar ? { ...layoutSalvo, ...posicaoPadrao(novaPrevia) } : layoutSalvo;
      if (reorganizar) await salvarLayoutCanvas(layout.current);
      setPrevia(novaPrevia);
      setNos(montarNos(novaPrevia, layout.current, editandoRef.current));
      setArestas(montarArestas(novaPrevia));
      setErro(null);
    } catch (e) {
      setErro(textoDoErro(e));
    }
  }, [setNos]);

  useEffect(() => {
    void carregar();
  }, [carregar, versao]);

  useEffect(() => {
    let cancelado = false;
    let parar: (() => void) | undefined;
    const tratar = (evento: RunEvent) => {
      if (evento.kind === "node-started") {
        setNoAtivo(evento.nodeId);
        setNos((atuais) => atuais.map((no) => ({ ...no, data: { ...no.data, ativa: no.id === evento.nodeId } })));
      } else if (evento.kind === "node-finished") {
        setNos((atuais) => atuais.map((no) => ({ ...no, data: { ...no.data, ativa: false } })));
        setNoAtivo((atual) => atual === evento.nodeId ? null : atual);
      } else if (evento.kind === "done") {
        setNoAtivo(null);
        setNos((atuais) => atuais.map((no) => ({ ...no, data: { ...no.data, ativa: false } })));
      }
    };
    ouvirRunEvent(tratar).then((unlisten) => {
      if (cancelado) unlisten();
      else parar = unlisten;
    }).catch(() => {});
    return () => {
      cancelado = true;
      parar?.();
    };
  }, [setNos]);

  useEffect(() => {
    if (noAtivo) setNos((atuais) => atuais.map((no) => ({ ...no, data: { ...no.data, ativa: no.id === noAtivo } })));
  }, [noAtivo, previa, setNos]);

  const aoSoltar = async (_evento: unknown, _no: NoWorkflow, arrastados: NoWorkflow[]) => {
    if (!previa) return;
    const atuais = nos.map((no) => arrastados.find((item) => item.id === no.id) ?? no);
    layout.current = { ...layout.current, ...Object.fromEntries(atuais.map((no) => [no.id, no.position])) };
    try {
      await salvarLayoutCanvas(layout.current);
      const ordemAtual = previa.nodes.filter((no) => no.role !== null).map((no) => no.agentId ?? no.role!);
      const novaOrdem = atuais
        .filter((no) => no.data.role !== null)
        .sort((a, b) => a.position.x - b.position.x)
        .map((no) => no.data.agentId ?? no.data.role!);
      if (novaOrdem.join("\n") !== ordemAtual.join("\n")) {
        await salvarOrdemWorkflow(novaOrdem);
        await carregar(true);
        requestAnimationFrame(() => void instancia?.fitView({ padding: 0.2 }));
      }
    } catch (e) {
      setErro(textoDoErro(e));
    }
  };

  const comPapeis = previa?.nodes.some((no) => no.role !== null) ?? false;
  const arestasTraduzidas = useMemo(() => arestas.map((aresta) => {
    const limite = aresta.data?.maxLoops == null ? "" : ` · ${t("max {max} loops", { max: aresta.data.maxLoops })}`;
    const filtro = aresta.data?.whenContains ? ` · ${aresta.data.whenContains}` : "";
    return { ...aresta, label: `${t(String(aresta.label))}${filtro}${limite}` };
  }), [arestas, t]);

  const arestaAtiva = arestas.find((aresta) => aresta.id === arestaSelecionada) ?? null;
  const origemArestaAtiva = previa?.nodes.find((no) => no.id === arestaAtiva?.source);
  // O motor inicia no primeiro agente mesmo quando ele recebe uma aresta de retorno
  // (por exemplo, aprovação reprovada). O gatilho `request` pertence a esse nó inicial.
  const noInicial = previa?.nodes.find((no) => no.kind === "agent");
  const condicoesPossiveis = origemArestaAtiva?.kind === "approval"
    ? ["always", "approved", "rejected"] as WorkflowCondition[]
    : origemArestaAtiva && origemArestaAtiva.id === noInicial?.id
      ? ["request", "always"] as WorkflowCondition[]
      : ["always"] as WorkflowCondition[];
  const condicoesDisponiveis = condicoesPossiveis.filter((condition) => !arestas.some((edge) =>
    edge.source === arestaAtiva?.source && edge.id !== arestaAtiva?.id && edge.data?.condition === condition,
  ));

  const rotuloCondicao = (condition: WorkflowCondition) => condition === "request" ? "Request" : condition === "approved" ? "Aprovado" : condition === "rejected" ? "Reprovado" : "Sempre";

  const persistirArestas = async (proximas: ArestaWorkflow[]) => {
    if (!previa) return;
    setSalvandoArestas(true);
    setErro(null);
    setArestas(proximas);
    try {
      const regras = proximas.map((aresta) => ({
        from: aresta.source,
        to: aresta.target,
        condition: aresta.data?.condition ?? "always",
        maxLoops: aresta.data?.maxLoops ?? null,
        whenContains: aresta.data?.whenContains ?? null,
      }));
      await salvarArestasWorkflow(regras);
      setPrevia({
        ...previa,
        edges: regras.map((regra) => ({ ...regra, label: rotuloCondicao(regra.condition) })),
      });
    } catch (failure) {
      setErro(textoDoErro(failure));
      await carregar();
    } finally {
      setSalvandoArestas(false);
    }
  };

  const aoConectar = async (connection: Connection) => {
    if (!editando || !connection.source || !connection.target || !previa) return;
    const origem = previa.nodes.find((node) => node.id === connection.source);
    const inicio = previa.nodes.find((node) => node.kind === "agent");
    const possiveis = origem?.kind === "approval"
      ? ["always", "approved", "rejected"] as WorkflowCondition[]
      : origem && origem.id === inicio?.id
        ? ["request", "always"] as WorkflowCondition[]
        : ["always"] as WorkflowCondition[];
    const usadas = arestas.filter((edge) => edge.source === connection.source).map((edge) => edge.data?.condition ?? "always");
    const condition = possiveis.find((item) => !usadas.includes(item));
    if (!condition) {
      setErro(t("This step already uses all available transition conditions."));
      return;
    }
    const color = condition === "rejected" ? "var(--mantine-color-red-6)" : condition === "approved" ? "var(--mantine-color-green-6)" : condition === "request" ? "var(--mantine-color-blue-6)" : undefined;
    const nova: ArestaWorkflow = {
      id: `${connection.source}->${connection.target}#${Date.now()}`,
      source: connection.source,
      target: connection.target,
      sourceHandle: connection.sourceHandle ?? "saida",
      targetHandle: connection.targetHandle ?? "entrada",
      type: condition === "always" ? "default" : "smoothstep",
      label: rotuloCondicao(condition),
        data: { condition, maxLoops: null, whenContains: null },
      markerEnd: { type: MarkerType.ArrowClosed, color },
      style: { stroke: color, strokeDasharray: condition === "rejected" ? "6 4" : undefined },
      labelStyle: { fill: color, fontSize: 11 },
    };
    await persistirArestas(addEdge(nova, arestas) as ArestaWorkflow[]);
  };

  const aoReconectar = async (aresta: ArestaWorkflow, connection: Connection) => {
    if (!connection.source || !connection.target || !previa) return;
    const origem = previa.nodes.find((node) => node.id === connection.source);
    const condition = origem?.kind === "approval" ? aresta.data?.condition ?? "always" : "always";
    const cor = condition === "rejected" ? "var(--mantine-color-red-6)" : condition === "approved" ? "var(--mantine-color-green-6)" : undefined;
    const proximas = arestas.map((item) => item.id === aresta.id ? {
      ...item,
      source: connection.source!,
      target: connection.target!,
      sourceHandle: connection.sourceHandle ?? "saida",
      targetHandle: connection.targetHandle ?? "entrada",
      data: { condition, maxLoops: item.data?.maxLoops ?? null, whenContains: item.data?.whenContains ?? null },
      label: rotuloCondicao(condition),
      markerEnd: { type: MarkerType.ArrowClosed, color: cor },
      style: { stroke: cor, strokeDasharray: condition === "rejected" ? "6 4" : undefined },
      labelStyle: { fill: cor, fontSize: 11 },
    } : item);
    setArestaSelecionada(null);
    setRascunhoAresta(null);
    await persistirArestas(proximas);
  };

  const selecionarAresta = (_event: unknown, edge: Edge) => {
    if (!editando) return;
    const aresta = edge as ArestaWorkflow;
    setArestaSelecionada(aresta.id);
    setRascunhoAresta({
      from: aresta.source,
      to: aresta.target,
      condition: aresta.data?.condition ?? "always",
      maxLoops: aresta.data?.maxLoops ?? null,
      whenContains: aresta.data?.whenContains ?? null,
    });
  };

  const salvarArestaSelecionada = async () => {
    if (!arestaAtiva || !rascunhoAresta) return;
    const condition = rascunhoAresta.condition;
    const cor = condition === "rejected" ? "var(--mantine-color-red-6)" : condition === "approved" ? "var(--mantine-color-green-6)" : undefined;
    const proximas = arestas.map((item) => item.id === arestaAtiva.id ? {
      ...item,
      data: { condition, maxLoops: rascunhoAresta.maxLoops, whenContains: rascunhoAresta.whenContains?.trim() || null },
      label: rotuloCondicao(condition),
      type: condition === "always" ? "default" : "smoothstep",
      sourceHandle: condition === "rejected" ? "volta-saida" : "saida",
      targetHandle: condition === "rejected" ? "volta-entrada" : "entrada",
      markerEnd: { type: MarkerType.ArrowClosed, color: cor },
      style: { stroke: cor, strokeDasharray: condition === "rejected" ? "6 4" : undefined },
      labelStyle: { fill: cor, fontSize: 11 },
    } : item);
    await persistirArestas(proximas);
  };

  const excluirArestaSelecionada = async () => {
    if (!arestaAtiva) return;
    const proximas = arestas.filter((item) => item.id !== arestaAtiva.id);
    setArestaSelecionada(null);
    setRascunhoAresta(null);
    await persistirArestas(proximas);
  };

  const alternarEdicao = () => {
    const proximo = !editando;
    editandoRef.current = proximo;
    setEditando(proximo);
    setArestaSelecionada(null);
    setRascunhoAresta(null);
    setNos((atuais) => atuais.map((no) => ({ ...no, data: { ...no.data, editandoConexoes: proximo } })));
  };

  return (
    <Stack gap={0} style={{ position: "absolute", inset: 0 }}>
      <Modal opened={noSelecionado !== null} onClose={() => setNoSelecionado(null)} title={noSelecionado ? t(noSelecionado.label) : undefined} centered>
        {noSelecionado && (
          <Stack>
            {noSelecionado.kind === "approval" ? (
              <Text size="sm" c="dimmed">{t("This step pauses the workflow so you can approve or reject the plan.")}</Text>
            ) : (
              <>
                {noSelecionado.role && <Text size="sm"><strong>{t("Role")}:</strong> {noSelecionado.role}</Text>}
                {noSelecionado.agentRole && <Text size="sm"><strong>{t("Agent role")}:</strong> {noSelecionado.agentRole}</Text>}
                {noSelecionado.model && <Text size="sm"><strong>{t("Model")}:</strong> {noSelecionado.model}</Text>}
                {noSelecionado.issue && <Alert color="orange" variant="light">{noSelecionado.issue.split(", ").map((item) => t(item)).join(", ")}</Alert>}
                {noSelecionado.agentId && <Button leftSection={<IconCheck size={16} />} onClick={() => { onEditAgent?.(noSelecionado.agentId!); setNoSelecionado(null); }} disabled={!onEditAgent}>{t("Edit agent properties")}</Button>}
              </>
            )}
          </Stack>
        )}
      </Modal>
      {erro && <Alert color="red" variant="light" m="sm" withCloseButton onClose={() => setErro(null)}>{erro}</Alert>}
      {previa && previa.nodes.length === 0 ? (
        <Text p="md" size="sm" c="dimmed">{t("Cadastre agentes em Configurações para ver o workflow.")}</Text>
      ) : (
        <div ref={area} style={{ flex: 1, minHeight: 0 }}>
          <ReactFlow
            onInit={setInstancia}
            nodes={nos}
            edges={arestasTraduzidas}
            nodeTypes={tiposDeNo}
            onNodesChange={aoMudarNos}
            onNodeDragStop={(evento, no, arrastados) => void aoSoltar(evento, no, arrastados)}
            onNodeClick={(_event, node) => setNoSelecionado(previa?.nodes.find((item) => item.id === node.id) ?? null)}
            onEdgeClick={selecionarAresta}
            onConnect={(connection) => void aoConectar(connection)}
            onReconnect={(edge, connection) => void aoReconectar(edge as ArestaWorkflow, connection)}
            nodesConnectable={editando}
            edgesReconnectable={editando}
            edgesFocusable={editando}
            elementsSelectable={editando}
            deleteKeyCode={null}
            colorMode={esquema}
            fitView
            fitViewOptions={{ padding: 0.2 }}
            // O painel tem 420 px; com o mínimo padrão (0,5) uma fileira de 4 nós não cabe.
            minZoom={0.2}
          >
            <Background gap={20} />
            <Controls showInteractive={false} />
            <Panel position="top-left">
              <Text size="xs" c="dimmed" maw={320}>
                {editando
                  ? t("Drag from a dot to connect steps. Select a connection to configure its condition and loop limit. Click a step to edit its agent.")
                  : comPapeis
                    ? t("Click a step to view its properties. Drag roles horizontally to change their order.")
                    : t("Click a step to view its properties. Agents run in their configured order.")}
              </Text>
            </Panel>
            <Panel position="top-right">
              <Button size="xs" variant={editando ? "filled" : "default"} onClick={alternarEdicao} loading={salvandoArestas}>
                {editando ? t("Done editing") : t("Edit workflow visually")}
              </Button>
            </Panel>
            {editando && arestaAtiva && rascunhoAresta && (
              <Panel position="bottom-right">
                <Paper className="workflow-transition-form" withBorder shadow="md" p="sm" radius="md" w={300}>
                  <Stack gap="xs">
                    <Text size="sm" fw={600}>{t("Transition settings")}</Text>
                    <Text size="xs" c="dimmed">{`${previa?.nodes.find((node) => node.id === arestaAtiva.source)?.label ?? ""} → ${previa?.nodes.find((node) => node.id === arestaAtiva.target)?.label ?? ""}`}</Text>
                    <Select
                      label={t("Condition")}
                      data={condicoesDisponiveis.map((condition) => ({ value: condition, label: t(rotuloCondicao(condition)) }))}
                      value={rascunhoAresta.condition}
                      onChange={(value) => value && setRascunhoAresta((draft) => draft ? { ...draft, condition: value as WorkflowCondition } : draft)}
                      allowDeselect={false}
                    />
                    <TextInput
                      label={t("Previous output must contain")}
                      description={t("Use this to route an approved app plan by area, such as backend or frontend.")}
                      value={rascunhoAresta.whenContains ?? ""}
                      onChange={(event) => {
                        // Capture the value before scheduling the state updater; React may clear
                        // currentTarget before the updater is evaluated.
                        const whenContains = event.currentTarget.value || null;
                        setRascunhoAresta((draft) => draft ? { ...draft, whenContains } : draft);
                      }}
                    />
                    <NumberInput
                      label={t("Loop limit")}
                      description={t("Leave empty for unlimited loops.")}
                      value={rascunhoAresta.maxLoops ?? ""}
                      min={1}
                      max={1_000}
                      allowDecimal={false}
                      onChange={(value) => setRascunhoAresta((draft) => draft ? { ...draft, maxLoops: value === "" ? null : Number(value) || null } : draft)}
                    />
                    <Group justify="space-between">
                      <Button size="xs" color="red" variant="subtle" leftSection={<IconTrash size={14} />} onClick={() => void excluirArestaSelecionada()}>{t("Remove transition")}</Button>
                      <Button size="xs" leftSection={<IconCheck size={14} />} onClick={() => void salvarArestaSelecionada()} loading={salvandoArestas}>{t("Save")}</Button>
                    </Group>
                  </Stack>
                </Paper>
              </Panel>
            )}
          </ReactFlow>
        </div>
      )}
    </Stack>
  );
}
