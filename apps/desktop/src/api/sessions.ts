import { invoke } from "@tauri-apps/api/core";

export interface LocalCliSessionSummary {
  id: string;
  source: "claude" | "codex" | string;
  path: string;
  title: string;
  updatedAtMs: number;
  messageCount: number;
  messageCountComplete: boolean;
}

export interface ImportedCliMessage {
  role: "user" | "assistant";
  text: string;
}

export interface ImportedCliSession {
  id: string;
  source: "claude" | "codex" | string;
  title: string;
  messages: ImportedCliMessage[];
}

export function listarSessoesLocais(limit = 30): Promise<LocalCliSessionSummary[]> {
  return invoke<LocalCliSessionSummary[]>("list_local_cli_sessions", { limit });
}

export function importarSessaoLocal(path: string): Promise<ImportedCliSession> {
  return invoke<ImportedCliSession>("import_local_cli_session", { path });
}
