import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Background, Controls, MiniMap, ReactFlow, type Connection, type Edge, type Node } from "@xyflow/react";
import { Alert, Button, Checkbox, Group, Modal, NumberInput, Select, Stack, Text, TextInput, useComputedColorScheme } from "@mantine/core";
import type { Agent } from "../api/types";
import { useConfirmar } from "./Confirmacao";
import { useT } from "./i18n";

type Condition = "always" | "request" | "approved" | "rejected";
interface Summary { id: string; name: string }
interface List { activeId: string | null; workflows: Summary[]; migrationError?: string | null }
interface PreviewNode { id: string; label: string; kind: string; issue: string | null; requireApproval: boolean; onlyIfAssigned: boolean }
interface Rule { from: string; to: string; condition: Condition; maxLoops: number | null; whenContains: string | null }
interface Preview { nodes: PreviewNode[]; edges: (Rule & { label: string })[] }

export function SavedWorkflowModal({ opened, onClose, agents }: { opened: boolean; onClose: () => void; agents: Agent[] }) {
  const t = useT();
  const confirm = useConfirmar();
  const [list, setList] = useState<List>({ activeId: null, workflows: [] });
  const [preview, setPreview] = useState<Preview | null>(null);
  const [rules, setRules] = useState<Rule[]>([]);
  const [name, setName] = useState("");
  const [agent, setAgent] = useState<string | null>(null);
  const [selectedNode, setSelectedNode] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [dirty, setDirty] = useState(false);
  const selected = preview?.nodes.find(n => n.id === selectedNode);

  const reload = useCallback(async () => {
    const next = await invoke<List>("list_workflows");
    setList(next);
    setError(next.migrationError ?? null);
    const graph = next.activeId ? await invoke<Preview>("workflow_preview") : null;
    setPreview(graph); setRules(graph?.edges ?? []); setDirty(false);
  }, []);
  useEffect(() => {
    if (opened) { setError(null); void reload().catch(e => setError(String(e))); }
  }, [opened, reload]);
  const action = async (fn: () => Promise<unknown>) => {
    setBusy(true); setError(null);
    try { await fn(); await reload(); }
    catch (e) { setError(typeof e === "object" && e && "message" in e ? String(e.message) : String(e)); }
    finally { setBusy(false); }
  };
  const nodes = useMemo<Node[]>(() => (preview?.nodes ?? []).map((n, i) => ({
    id: n.id, position: { x: (i % 4) * 220, y: Math.floor(i / 4) * 110 },
    data: { label: `${n.label}${n.issue ? " ⚠" : ""}` },
  })), [preview]);
  const edges = useMemo<Edge[]>(() => rules.map((r, i) => ({
    id: String(i), source: r.from, target: r.to, label: t(r.condition),
  })), [rules, t]);
  const connect = (c: Connection) => {
    if (!c.source || !c.target || rules.some(r => r.from === c.source && r.to === c.target && r.condition === "always")) return;
    setRules(old => [...old, { from: c.source, to: c.target, condition: "always", maxLoops: null, whenContains: null }]);
    setDirty(true);
  };
  const close = async () => {
    if (dirty && !(await confirm({ titulo: t("Descartar alterações?"), texto: t("As transições ainda não foram salvas."), acao: t("Descartar") }))) return;
    setDirty(false); onClose();
  };
  return <Modal opened={opened} onClose={() => void close()} title={t("Workflows salvos")} size="xl" centered>
    <Stack gap="sm">
      {error && <Alert color="red">{error}</Alert>}
      <Select label={t("Workflow ativo")} value={list.activeId} disabled={busy || dirty}
        data={list.workflows.map(w => ({ value: w.id, label: w.name }))}
        onChange={id => { if (id) void action(() => invoke("set_active_workflow", { id })); }} />
      <Group align="end">
        <TextInput flex={1} label={t("Nome do workflow")} value={name} onChange={e => setName(e.currentTarget.value)} />
        <Button disabled={!name.trim() || busy || dirty} onClick={() => void action(async () => { await invoke("create_workflow", { name: name.trim() }); setName(""); })}>{t("Criar")}</Button>
        <Button color="red" variant="light" disabled={!list.activeId || busy || dirty} onClick={() => void (async () => {
          const id = list.activeId;
          if (id && await confirm({ titulo: t("Excluir workflow?"), texto: list.workflows.find(w => w.id === id)?.name ?? id, acao: t("Excluir") }))
            await action(() => invoke("delete_workflow", { id }));
        })()}>{t("Excluir")}</Button>
      </Group>
      {list.activeId && <>
        <BoxFlow nodes={nodes} edges={edges} onConnect={connect} onDelete={ids => { setRules(old => old.filter((_, i) => !ids.includes(String(i)))); setDirty(true); }} />
        <Text size="xs" c="dimmed">{t("Conecte os nós para adicionar uma transição. Selecione uma conexão e pressione Delete para removê-la.")}</Text>
        {rules.map((r, i) => <Group key={`${r.from}-${r.to}-${i}`} wrap="wrap">
          <Text size="xs" flex={1} truncate>{preview?.nodes.find(n => n.id === r.from)?.label} → {preview?.nodes.find(n => n.id === r.to)?.label}</Text>
          <Select size="xs" w={140} value={r.condition} data={(["always", "request", "approved", "rejected"] as const).map(c => ({ value: c, label: t(c) }))}
            onChange={value => { if (value) { setRules(old => old.map((item, j) => j === i ? { ...item, condition: value as Condition } : item)); setDirty(true); } }} />
          <NumberInput size="xs" w={95} min={1} max={1000} allowDecimal={false} placeholder={t("Limite")} value={r.maxLoops ?? ""}
            onChange={value => { setRules(old => old.map((item, j) => j === i ? { ...item, maxLoops: typeof value === "number" ? value : null } : item)); setDirty(true); }} />
          <TextInput size="xs" w={130} placeholder={t("Contém texto")} value={r.whenContains ?? ""}
            onChange={e => { const value = e.currentTarget.value; setRules(old => old.map((item, j) => j === i ? { ...item, whenContains: value || null } : item)); setDirty(true); }} />
        </Group>)}
        <Group>
          <Select flex={1} searchable placeholder={t("Selecionar agente")} value={agent} onChange={setAgent} data={agents.map(a => ({ value: a.id, label: a.name }))} />
          <Button disabled={!agent || busy || dirty} onClick={() => void action(() => invoke("add_workflow_node", { kind: "agent", agentId: agent }))}>{t("Adicionar agente")}</Button>
          <Button variant="light" disabled={busy || dirty} onClick={() => void action(() => invoke("add_workflow_node", { kind: "approval", agentId: null }))}>{t("Adicionar aprovação")}</Button>
        </Group>
        <Select label={t("Propriedades da etapa")} value={selectedNode} onChange={setSelectedNode}
          data={(preview?.nodes ?? []).filter(n => n.kind === "agent").map(n => ({ value: n.id, label: n.label }))} />
        {selected && <Group>
          <Checkbox label={t("Exigir aprovação")} checked={selected.requireApproval} disabled={busy || dirty}
            onChange={e => { const requireApproval = e.currentTarget.checked; void action(() => invoke("update_workflow_node", { nodeId: selected.id, requireApproval, onlyIfAssigned: selected.onlyIfAssigned })); }} />
          <Checkbox label={t("Somente quando atribuído")} checked={selected.onlyIfAssigned} disabled={busy || dirty}
            onChange={e => { const onlyIfAssigned = e.currentTarget.checked; void action(() => invoke("update_workflow_node", { nodeId: selected.id, requireApproval: selected.requireApproval, onlyIfAssigned })); }} />
        </Group>}
        <Select clearable placeholder={t("Remover etapa")} value={null} disabled={busy || dirty} data={(preview?.nodes ?? []).map(n => ({ value: n.id, label: n.label }))}
          onChange={id => { if (id) void (async () => {
            if (await confirm({ titulo: t("Remover etapa?"), texto: t("As conexões desta etapa também serão removidas."), acao: t("Excluir") }))
              await action(() => invoke("remove_workflow_node", { nodeId: id }));
          })(); }} />
        <Button disabled={!dirty || busy} onClick={() => void action(() => invoke("set_workflow_edges", { edges: rules.map(({ from, to, condition, maxLoops, whenContains }) => ({ from, to, condition, maxLoops, whenContains })) }))}>{t("Salvar transições")}</Button>
      </>}
    </Stack>
  </Modal>;
}

function BoxFlow({ nodes, edges, onConnect, onDelete }: { nodes: Node[]; edges: Edge[]; onConnect: (c: Connection) => void; onDelete: (ids: string[]) => void }) {
  const colorScheme = useComputedColorScheme("light");
  return <div className="agork-workflow-flow" style={{ height: 300, border: "1px solid var(--mantine-color-default-border)" }}>
    <ReactFlow nodes={nodes} edges={edges} onConnect={onConnect} onEdgesDelete={deleted => onDelete(deleted.map(e => e.id))}
      colorMode={colorScheme} fitView deleteKeyCode={["Backspace", "Delete"]}>
      <Background /><Controls /><MiniMap pannable zoomable />
    </ReactFlow>
  </div>;
}
