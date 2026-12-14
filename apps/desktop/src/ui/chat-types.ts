import type { FileChange, Tool } from "../api/types";

export interface ToolActivityItem {
  callId?: string;
  name: string;
  summary: string;
  status?: "running" | "completed" | "failed";
  input?: string;
  output?: string;
  startedAt?: number;
  finishedAt?: number;
}

export interface ChatMessage {
  role: "user" | "assistant";
  text: string;
  /** Só avatar embutido (ex.: "robot"); imagem importada é buscada no perfil ou no agente ao mostrar. */
  avatar?: string;
  name?: string;
  agentId?: string;
  model?: string;
  tool?: Tool | null;
  agentRole?: string;
  tools?: ToolActivityItem[];
  pinned?: boolean;
  threadStatus?: "in_progress" | "done";
  usage?: { inputTokens: number; outputTokens: number };
  images?: { root: string; path: string }[];
  /** Arquivos anexados pelo usuário, preservados para respostas futuras na mesma thread. */
  attachments?: string[];
  changes?: FileChange[];
  /** ID da mensagem inicial do usuário à qual esta resposta pertence. */
  threadId?: string;
  /** ID estável para agrupar mensagens relacionadas, sem depender da posição na lista. */
  id?: string;
}

/**
 * Avatar que pode ficar na mensagem. Imagens importadas (data URL) têm centenas de milhares a
 * milhões de caracteres; copiadas em cada mensagem, o histórico estoura a cota do localStorage
 * (~5,2 milhões de caracteres no WKWebView) e a tela some.
 */
export function avatarGuardavel(avatar: string | undefined): string | undefined {
  return avatar && !avatar.startsWith("data:") ? avatar : undefined;
}

/** Tira as imagens embutidas das mensagens (históricos gravados antes da regra acima). */
export function semImagensEmbutidas(messages: ChatMessage[]): ChatMessage[] {
  return messages.map((message) => ({
    ...message,
    avatar: message.avatar?.startsWith("data:") ? undefined : message.avatar,
    changes: message.changes?.map((change) => ({ ...change, original: null, updated: null, diffAvailable: false })),
  }));
}

const DB_NAME = "agork-project-conversations";
const STORE_NAME = "messages";

function bancoDeConversas(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open(DB_NAME, 1);
    request.onupgradeneeded = () => request.result.createObjectStore(STORE_NAME);
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

/** Histórico do chat de projeto, incluindo snapshots usados para reabrir diffs depois do restart. */
export async function carregarMensagensProjeto(root: string): Promise<ChatMessage[]> {
  const db = await bancoDeConversas();
  return new Promise((resolve, reject) => {
    const request = db.transaction(STORE_NAME, "readonly").objectStore(STORE_NAME).get(root);
    request.onsuccess = () => resolve(Array.isArray(request.result) ? request.result as ChatMessage[] : []);
    request.onerror = () => reject(request.error);
  });
}

export async function salvarMensagensProjeto(root: string, messages: ChatMessage[]): Promise<void> {
  const db = await bancoDeConversas();
  await new Promise<void>((resolve, reject) => {
    const transaction = db.transaction(STORE_NAME, "readwrite");
    transaction.objectStore(STORE_NAME).put(messages.map((message) => ({
      ...message,
      avatar: message.avatar?.startsWith("data:") ? undefined : message.avatar,
    })), root);
    transaction.oncomplete = () => resolve();
    transaction.onerror = () => reject(transaction.error);
    transaction.onabort = () => reject(transaction.error);
  });
}

export interface ChatSession {
  id: string;
  title: string;
  messages: ChatMessage[];
  updatedAt: number;
}
