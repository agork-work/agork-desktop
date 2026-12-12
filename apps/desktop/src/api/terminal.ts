import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { TerminalDataPayload } from "./types";

// Abre o shell no projeto (ou na pasta pessoal, se não houver projeto).
export const terminalIniciar = (id: string, cols: number, rows: number) =>
  invoke<void>("terminal_start", { id, cols, rows });

export const terminalEscrever = (id: string, data: string) => invoke<void>("terminal_write", { id, data });

export const terminalRedimensionar = (id: string, cols: number, rows: number) =>
  invoke<void>("terminal_resize", { id, cols, rows });

export const terminalParar = (id: string) => invoke<void>("terminal_stop", { id });

export function ouvirTerminal(
  tratar: (payload: TerminalDataPayload) => void,
): Promise<UnlistenFn> {
  return listen<TerminalDataPayload>("terminal-data", (evento) => tratar(evento.payload));
}
