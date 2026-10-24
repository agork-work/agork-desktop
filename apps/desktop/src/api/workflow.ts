import { invoke } from "@tauri-apps/api/core";
import type { Position, WorkflowPreview } from "./types";

// O workflow que o start_run rodaria, com pendências marcadas em vez de erro.
export const previewWorkflow = () => invoke<WorkflowPreview>("workflow_preview");

// Posições dos nós do canvas, por id de nó.
export const lerLayoutCanvas = () => invoke<Record<string, Position>>("get_canvas_layout");

export const salvarLayoutCanvas = (layout: Record<string, Position>) =>
  invoke<void>("set_canvas_layout", { layout });
