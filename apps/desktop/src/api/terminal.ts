import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { TerminalDataPayload } from "./types";

// Abre o shell no projeto (ou na pasta pessoal, se não houver projeto).
export const terminalIniciar = (cols: number, rows: number) =>
  invoke<void>("terminal_start", { cols, rows });

export const terminalEscrever = (data: string) => invoke<void>("terminal_write", { data });

export const terminalRedimensionar = (cols: number, rows: number) =>
  invoke<void>("terminal_resize", { cols, rows });

export const terminalParar = () => invoke<void>("terminal_stop");

export function ouvirTerminal(
  tratar: (payload: TerminalDataPayload) => void,
): Promise<UnlistenFn> {
  return listen<TerminalDataPayload>("terminal-data", (evento) => tratar(evento.payload));
}
