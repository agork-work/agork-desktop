import { invoke } from "@tauri-apps/api/core";
import type { Agent, RtkToolStatus, Tool, ToolStatus } from "./types";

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
export const verificarIntegracoesRtk = () => invoke<RtkToolStatus[]>("rtk_tool_statuses");
export const configurarIntegracaoRtk = (tool: Tool) => invoke<RtkToolStatus>("configure_rtk_tool", { tool });

export interface BillionContextStatus {
  installed: boolean;
  enabled: boolean;
  version: string | null;
}

export const verificarBillionContext = () => invoke<BillionContextStatus>("billion_context_status");
export const instalarBillionContext = () => invoke<BillionContextStatus>("install_billion_context");

export const listarModelosDaFerramenta = (tool: Agent["tool"]) =>
  tool ? invoke<string[]>("list_tool_models", { tool }) : Promise.resolve([]);

export const listarModelosOpenRouter = () => invoke<string[]>("list_openrouter_models");
export const openRouterConfigurado = () => invoke<boolean>("openrouter_api_key_configured");
export const salvarChaveOpenRouter = (apiKey: string) => invoke<void>("save_openrouter_api_key", { apiKey });
