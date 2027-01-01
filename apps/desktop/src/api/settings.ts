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

export type ClearDataModule = "agents" | "projects" | "roles" | "providers" | "vault" | "mcp" | "skills";

export const limparDadosAgork = (vaultPassword?: string | null) =>
  invoke<void>("clear_agork_data", { vaultPassword: vaultPassword || null });
export const limparModuloAgork = (module: ClearDataModule, vaultPassword?: string | null) =>
  invoke<void>("clear_agork_module", { module, vaultPassword: vaultPassword || null });
export const exportarBackupConfiguracoes = (password?: string) =>
  invoke<string | null>("backup_agork_settings", { password: password || null });

export const restaurarBackupConfiguracoes = (password?: string) =>
  invoke<string | null>("restore_agork_settings", { password: password || null });
