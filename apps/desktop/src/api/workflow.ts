import { invoke } from "@tauri-apps/api/core";
import type { Position, WorkflowEdge, WorkflowList, WorkflowPreview, WorkflowSummary } from "./types";

export const listarWorkflows = () => invoke<WorkflowList>("list_workflows");

export const criarWorkflow = (name: string) => invoke<WorkflowSummary>("create_workflow", { name });

export const ativarWorkflow = (id: string | null) => invoke<void>("set_active_workflow", { id });

export const excluirWorkflow = (id: string) => invoke<void>("delete_workflow", { id });

export const adicionarNoWorkflow = (kind: "agent" | "approval", agentId?: string | null) =>
  invoke<void>("add_workflow_node", { kind, agentId: agentId ?? null });

export const removerNoWorkflow = (nodeId: string) => invoke<void>("remove_workflow_node", { nodeId });

export const atualizarNoWorkflow = (nodeId: string, requireApproval: boolean, onlyIfAssigned: boolean) =>
  invoke<void>("update_workflow_node", { nodeId, requireApproval, onlyIfAssigned });

// O workflow que o start_run rodaria, com pendências marcadas em vez de erro.
export const previewWorkflow = () => invoke<WorkflowPreview>("workflow_preview");

export const salvarArestasWorkflow = (edges: Array<Pick<WorkflowEdge, "from" | "to" | "condition" | "maxLoops" | "whenContains">>) =>
  invoke<void>("set_workflow_edges", { edges });

// Posições dos nós do canvas, por id de nó.
export const lerLayoutCanvas = () => invoke<Record<string, Position>>("get_canvas_layout");

export const salvarLayoutCanvas = (layout: Record<string, Position>) =>
  invoke<void>("set_canvas_layout", { layout });
