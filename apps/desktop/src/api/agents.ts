import { invoke } from "@tauri-apps/api/core";
import type { Agent, ToolStatus } from "./types";

export const listarAgentes = () => invoke<Agent[]>("list_agents");

// Cria se id vazio; devolve o agente com id e issues atualizados.
export const salvarAgente = (agent: Agent) => invoke<Agent>("save_agent", { agent });

export const excluirAgente = (id: string) => invoke<void>("delete_agent", { id });

export const statusFerramentas = () => invoke<ToolStatus[]>("tool_statuses");

export interface RtkStatus {
  installed: boolean;
  version: string | null;
}

export const verificarRtk = () => invoke<RtkStatus>("rtk_status");

export const listarModelosDaFerramenta = (tool: Agent["tool"]) =>
  tool ? invoke<string[]>("list_tool_models", { tool }) : Promise.resolve([]);
