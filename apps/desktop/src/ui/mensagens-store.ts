import { useCallback, useMemo, useSyncExternalStore, type SetStateAction } from "react";
import type { ChatMessage } from "./chat-types";

const VAZIO: ChatMessage[] = [];

/** Histórico observável por conversa. Uma alteração só notifica seus assinantes. */
export class MensagensStore {
  private valores = new Map<string, ChatMessage[]>();
  private ouvintes = new Map<string, Set<() => void>>();
  private gerais = new Set<(key: string, messages: ChatMessage[], anteriores: ChatMessage[]) => void>();
  private idsTemporarios = new WeakMap<ChatMessage, string>();

  private identificar(messages: ChatMessage[]): ChatMessage[] {
    let alterou = false;
    const identified = messages.map((message) => {
      if (message.id) return message;
      const id = this.idsTemporarios.get(message) ?? crypto.randomUUID();
      this.idsTemporarios.set(message, id);
      alterou = true;
      return { ...message, id };
    });
    return alterou ? identified : messages;
  }

  has(key: string) { return this.valores.has(key); }
  get(key: string): ChatMessage[] { return this.valores.get(key) ?? VAZIO; }
  /** Carregamento inicial não dispara persistência nem atualiza datas. */
  hydrate(key: string, messages: ChatMessage[]) {
    this.valores.set(key, this.identificar(messages));
    for (const listener of this.ouvintes.get(key) ?? []) listener();
  }
  set(key: string, update: SetStateAction<ChatMessage[]>) {
    const atual = this.get(key);
    const updateResult = typeof update === "function" ? update(atual) : update;
    const proximo = this.identificar(updateResult);
    if (Object.is(atual, proximo)) return;
    this.valores.set(key, proximo);
    for (const listener of this.ouvintes.get(key) ?? []) listener();
    for (const listener of this.gerais) listener(key, proximo, atual);
  }
  subscribe(key: string, listener: () => void) {
    const grupo = this.ouvintes.get(key) ?? new Set<() => void>();
    grupo.add(listener);
    this.ouvintes.set(key, grupo);
    return () => { grupo.delete(listener); if (!grupo.size) this.ouvintes.delete(key); };
  }
  subscribeAll(listener: (key: string, messages: ChatMessage[], anteriores: ChatMessage[]) => void) {
    this.gerais.add(listener);
    return () => { this.gerais.delete(listener); };
  }
  delete(key: string) { this.valores.delete(key); }
}

/** Texto em streaming não altera o resumo da lista de threads. */
export function mudaramMetadadosThreads(antes: ChatMessage[], depois: ChatMessage[]): boolean {
  if (antes.length !== depois.length) return true;
  return depois.some((mensagem, i) => {
    const antiga = antes[i];
    if (mensagem === antiga) return false;
    return mensagem.id !== antiga.id || mensagem.threadId !== antiga.threadId || mensagem.role !== antiga.role
      || (mensagem.role === "user" && !mensagem.threadId
        && (mensagem.text !== antiga.text || mensagem.threadTitle !== antiga.threadTitle
          || mensagem.threadStatus !== antiga.threadStatus || mensagem.ultimaExecucao !== antiga.ultimaExecucao));
  });
}

export const mensagensStore = new MensagensStore();
export const chaveChat = (id: string | null | undefined) => `chat:${id ?? ""}`;
export const chaveProjeto = (root: string | null | undefined) => `project:${root ?? ""}`;

export function useMensagens(key: string) {
  const subscribe = useCallback((listener: () => void) => mensagensStore.subscribe(key, listener), [key]);
  const get = useCallback(() => mensagensStore.get(key), [key]);
  const messages = useSyncExternalStore(subscribe, get, get);
  const setMessages = useMemo(() => (update: SetStateAction<ChatMessage[]>) => mensagensStore.set(key, update), [key]);
  return { messages, setMessages };
}
