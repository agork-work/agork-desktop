import { invoke } from "@tauri-apps/api/core";
import type { Agent, RtkToolStatus, Tool, ToolStatus } from "./types";

export const listarAgentes = () => invoke<Agent[]>("list_agents");

// Cria se id vazio; devolve o agente com id e issues atualizados.
export const salvarAgente = (agent: Agent) => invoke<Agent>("save_agent", { agent });

export const excluirAgente = (id: string) => invoke<void>("delete_agent", { id });

export const lerPermissoesAntigravityAgente = (agentId: string) =>
  invoke<string[]>("get_agent_agy_permissions", { agentId });

export const salvarPermissoesAntigravityAgente = (agentId: string, permissions: string[]) =>
  invoke<string[]>("set_agent_agy_permissions", { agentId, permissions });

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

export type OpenAiCompatibleProvider =
  | "google-ai-studio"
  | "nvidia"
  | "zai"
  | "cloudflare"
  | "openrouter"
  | "freeai"
  | "groq"
  | "cerebras"
  | "muse-spark"
  | "aws-bedrock"
  | "agork-cloud";

export interface OpenAiCompatibleConfig {
  provider: OpenAiCompatibleProvider;
  baseUrl: string;
  hasApiKey: boolean;
}

export const obterConfigOpenAiCompatible = (provider?: OpenAiCompatibleProvider) =>
  invoke<OpenAiCompatibleConfig>("get_openai_compatible_config", {
    provider: provider ?? null,
  });

export const salvarConfigOpenAiCompatible = (
  provider: OpenAiCompatibleProvider,
  baseUrl: string,
  apiKey?: string,
) =>
  invoke<OpenAiCompatibleConfig>("set_openai_compatible_config", {
    provider,
    baseUrl,
    apiKey: apiKey !== undefined ? apiKey : null,
  });

export const listarModelosOpenAiCompatible = (provider: OpenAiCompatibleProvider) =>
  invoke<string[]>("list_openai_compatible_models", { provider });

export interface AgentRealignmentEntry {
  id?: string;
  name: string;
  role?: string;
  tool?: Tool;
  model?: string;
  executionOrder?: number;
  mentor?: string;
}

export interface AgentRealignmentEdge {
  from: string;
  to: string;
}

export interface AgentRealignmentInput {
  agents: AgentRealignmentEntry[];
  workflowOrder?: string[];
  edges?: AgentRealignmentEdge[];
  projectRoot?: string | null;
}

export interface AgentRealignmentResult {
  agents: Agent[];
  workflowOrder: string[];
  updatedCount: number;
  setupJsonUpdated: boolean;
}

export const aplicarRealinhamentoAgentes = (input: AgentRealignmentInput) =>
  invoke<AgentRealignmentResult>("apply_agent_realignment", { input });
