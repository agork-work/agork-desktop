import { invoke } from "@tauri-apps/api/core";
import type { AgentDefaults, McpServerConfig, Profile } from "./types";

export const lerPerfil = () => invoke<Profile>("get_profile");

export const listarFontesDoSistema = () => invoke<string[]>("list_system_fonts");

export const setupInicialPendente = () => invoke<boolean>("initial_setup_pending");

export const salvarPerfil = (profile: Profile) => invoke<void>("set_profile", { profile });

export const lerPadroesAgente = () => invoke<AgentDefaults>("get_agent_defaults");

export const salvarPadroesAgente = (defaults: AgentDefaults) =>
  invoke<void>("set_agent_defaults", { defaults });

export const lerLimiteAgentes = () => invoke<number>("get_agent_limit");

// Faixa 1 a 500 (validada também no backend).
export const salvarLimiteAgentes = (limit: number) =>
  invoke<void>("set_agent_limit", { limit });

export const listarMcpServers = () => invoke<McpServerConfig[]>("list_mcp_servers");

export const salvarMcpServers = (servers: McpServerConfig[]) =>
  invoke<McpServerConfig[]>("save_mcp_servers", { servers });

export const limparDadosAgork = () => invoke<void>("clear_agork_data");
