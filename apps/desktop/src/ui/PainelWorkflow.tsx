import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Background,
  Controls,
  Handle,
  MarkerType,
  Panel,
  Position as Lado,
  ReactFlow,
  useNodesState,
  type Edge,
  type Node,
  type NodeProps,
  type ReactFlowInstance,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import { Alert, Badge, Group, Paper, Stack, Text, useComputedColorScheme } from "@mantine/core";
import { IconClipboardCheck } from "@tabler/icons-react";
import { ouvirRunEvent } from "../api/run";
import { lerLayoutCanvas, previewWorkflow, salvarLayoutCanvas } from "../api/workflow";
import { salvarOrdemWorkflow } from "../api/roles";
import type { Position, RunEvent, WorkflowPreview } from "../api/types";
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
  ativa: boolean;
}

type NoWorkflow = Node<DadosNo, "etapa">;

/** Distância horizontal entre nós no layout padrão. */
const PASSO_X = 280;

// Alças invisíveis: as ligações vêm do backend, o usuário não liga nós à mão.
const alca = { opacity: 0, pointerEvents: "none" as const };

function CartaoEtapa({ data }: NodeProps<NoWorkflow>) {
  const t = useT();
  const cor = data.ativa ? "var(--mantine-color-green-6)" : data.pendencia ? "var(--mantine-color-orange-6)" : data.aprovacao ? "var(--mantine-color-blue-6)" : undefined;
  return (
    <Paper withBorder radius="md" p="xs" w={190} shadow={data.ativa ? "md" : "xs"} style={cor ? { borderColor: cor, borderWidth: data.ativa ? 2 : 1, boxShadow: data.ativa ? "0 0 0 3px var(--mantine-color-green-light)" : undefined } : undefined}>
      <Handle id="entrada" type="target" position={Lado.Left} style={alca} isConnectable={false} />
      <Handle id="saida" type="source" position={Lado.Right} style={alca} isConnectable={false} />
      <Handle id="volta-entrada" type="target" position={Lado.Bottom} style={alca} isConnectable={false} />
      <Handle id="volta-saida" type="source" position={Lado.Bottom} style={alca} isConnectable={false} />
      <Group gap={6} wrap="nowrap" mb={2}>
        {data.aprovacao ? <IconClipboardCheck size={16} /> : <Badge size="xs" variant="light" circle>{data.etapa}</Badge>}
        <Text size="sm" fw={600} truncate>{data.aprovacao ? t(data.titulo) : data.titulo}</Text>
      </Group>
      {data.subtitulo && <Text size="xs" c={data.pendencia ? "orange" : "dimmed"} truncate>{data.semAgente ? t(data.subtitulo) : data.subtitulo}</Text>}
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

function montarNos(previa: WorkflowPreview, layout: Record<string, Position>): NoWorkflow[] {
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
        subtitulo: no.role ? no.role : null,
        pendencia: no.issue,
        aprovacao,
        semAgente: !aprovacao && no.agentId === null,
        etapa: aprovacao ? null : etapa,
        ativa: false,
      },
    };
  });
}

function montarArestas(previa: WorkflowPreview): Edge[] {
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
}

// Canvas do workflow que o start_run vai rodar. Com papéis, arrastar um papel na horizontal
// muda a ordem; as posições ficam salvas no banco.
export function PainelWorkflow({ versao }: Props) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const esquema = useComputedColorScheme("dark");
  const [previa, setPrevia] = useState<WorkflowPreview | null>(null);
  const [nos, setNos, aoMudarNos] = useNodesState<NoWorkflow>([]);
  const [arestas, setArestas] = useState<Edge[]>([]);
  const [erro, setErro] = useState<string | null>(null);
  const [noAtivo, setNoAtivo] = useState<string | null>(null);
  const layout = useRef<Record<string, Position>>({});
  const area = useRef<HTMLDivElement>(null);
  const [instancia, setInstancia] = useState<ReactFlowInstance<NoWorkflow> | null>(null);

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
      setNos(montarNos(novaPrevia, layout.current));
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
  // Os rótulos das arestas ("Sempre", "Aprovado", "Reprovado") vêm do backend; a cor usa o original.
  const arestasTraduzidas = useMemo(() => arestas.map((aresta) => ({ ...aresta, label: t(String(aresta.label)) })), [arestas, t]);

  return (
    <Stack gap={0} style={{ position: "absolute", inset: 0 }}>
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
            nodesConnectable={false}
            edgesFocusable={false}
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
                {comPapeis
                  ? t("Arraste os papéis na horizontal para mudar a ordem. O primeiro escreve o plano que você aprova.")
                  : t("Sem papéis, os agentes rodam na ordem de cadastro. Crie papéis em Configurações para reordenar.")}
              </Text>
            </Panel>
          </ReactFlow>
        </div>
      )}
    </Stack>
  );
}
