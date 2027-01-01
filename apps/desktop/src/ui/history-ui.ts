import { carregarPaginaAnterior, temPaginaAnterior } from "../api/history-store";
import { mensagensStore } from "./mensagens-store";

const pending = new Map<string, Promise<void>>();

/** Hidrata sem disparar gravação e preserva edições feitas enquanto a página era lida. */
export function carregarAnteriores(key: string): Promise<void> {
  const existing = pending.get(key);
  if (existing) return existing;
  const request = (async () => {
    const older = await carregarPaginaAnterior(key);
    const current = mensagensStore.get(key);
    const ids = new Set(current.map(message => message.id));
    const messages = [...older.filter(message => !ids.has(message.id)), ...current];
    mensagensStore.hydrate(key, messages);
    window.dispatchEvent(new CustomEvent("agork:history-page", { detail: { key, messages } }));
  })();
  pending.set(key, request);
  void request.finally(() => { if (pending.get(key) === request) pending.delete(key); }).catch(() => {});
  return request;
}

export async function carregarHistoricoCompleto(key: string): Promise<void> {
  while (temPaginaAnterior(key)) await carregarAnteriores(key);
}
