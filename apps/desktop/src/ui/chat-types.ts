import { invoke } from "@tauri-apps/api/core";
import type { FileChange, Tool, WorkflowTask } from "../api/types";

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
  threadTitle?: string;
  threadStatus?: "in_progress" | "done";
  usage?: { inputTokens: number; outputTokens: number };
  /** Ocupação da janela na última chamada ao modelo (#140). */
  contextWindow?: { usedTokens: number; limitTokens?: number | null };
  images?: { root: string; path: string }[];
  /** Arquivos anexados pelo usuário, preservados para respostas futuras na mesma thread. */
  attachments?: string[];
  changes?: FileChange[];
  /** ID da mensagem inicial do usuário à qual esta resposta pertence. */
  threadId?: string;
  /** ID estável para agrupar mensagens relacionadas, sem depender da posição na lista. */
  id?: string;
  /** Marcador visual de início de um novo bloco de contexto no chat principal (não enviado ao modelo). */
  contextBoundary?: {
    blockId: string;
    kind: "new" | "split" | "report";
    label: string;
    createdAt?: string;
  };
  /** Registro cronológico no histórico de um lote de desenvolvimento concluído. */
  developmentBatch?: {
    batchId: string;
    tasks: WorkflowTask[];
  };
}

/**
 * Avatar que pode ficar na mensagem. Imagens importadas (data URL) têm centenas de milhares a
 * milhões de caracteres; copiadas em cada mensagem, o histórico estoura a cota do localStorage
 * (~5,2 milhões de caracteres no WKWebView) e a tela some.
 */
export function avatarGuardavel(avatar: string | undefined): string | undefined {
  return avatar && !avatar.startsWith("data:") ? avatar : undefined;
}

/** Gera um título limpo e legível para uma thread a partir do título customizado ou da mensagem inicial. */
export function gerarTituloThread(text: string, customTitle?: string): string {
  const custom = customTitle?.trim();
  if (custom) return custom;
  const firstLine = text
    .trim()
    .split(/\r?\n/)
    .map((line) => line.trim())
    .find(Boolean) ?? "";
  const cleaned = firstLine
    .replace(/^#+\s*/, "")
    .replace(/^@[a-zA-Z0-9._-]+\s+/, "")
    .replace(/\s+/g, " ")
    .trim();
  if (!cleaned) return "Thread sem título";
  if (cleaned.length <= 64) return cleaned;
  const sliced = cleaned.slice(0, 64);
  const lastSpace = sliced.lastIndexOf(" ");
  return `${(lastSpace > 24 ? sliced.slice(0, lastSpace) : sliced).trimEnd()}…`;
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

/** Histórico do chat de projeto: autoritativo em `~/.agork/project-chats/`, com migração automática do IndexedDB. */
export async function carregarMensagensProjeto(root: string): Promise<ChatMessage[]> {
  let doDisco: ChatMessage[] = [];
  try {
    const res = await invoke<ChatMessage[]>("load_project_messages", { root });
    if (Array.isArray(res)) doDisco = res;
  } catch {
    // fallback para IndexedDB
  }
  if (doDisco.length > 0) return doDisco;

  let doIndexedDb: ChatMessage[] = [];
  try {
    const db = await bancoDeConversas();
    doIndexedDb = await new Promise<ChatMessage[]>((resolve, reject) => {
      const request = db.transaction(STORE_NAME, "readonly").objectStore(STORE_NAME).get(root);
      request.onsuccess = () => resolve(Array.isArray(request.result) ? (request.result as ChatMessage[]) : []);
      request.onerror = () => reject(request.error);
    });
  } catch {
    doIndexedDb = [];
  }
  if (doIndexedDb.length > 0) {
    // Migra silenciosamente para o disco para compartilhar entre dev e produção.
    void invoke("save_project_messages", { root, messages: doIndexedDb }).catch(() => {});
  }
  return doIndexedDb;
}

export async function salvarMensagensProjeto(root: string, messages: ChatMessage[]): Promise<void> {
  const sanitized = messages.map((message) => ({
    ...message,
    avatar: message.avatar?.startsWith("data:") ? undefined : message.avatar,
  }));
  await invoke("save_project_messages", { root, messages: sanitized });
  try {
    const db = await bancoDeConversas();
    await new Promise<void>((resolve, reject) => {
      const transaction = db.transaction(STORE_NAME, "readwrite");
      transaction.objectStore(STORE_NAME).put(sanitized, root);
      transaction.oncomplete = () => resolve();
      transaction.onerror = () => reject(transaction.error);
      transaction.onabort = () => reject(transaction.error);
    });
  } catch {
    // O histórico autoritativo já foi salvo no disco.
  }
}

export interface ChatSession {
  id: string;
  title: string;
  messages: ChatMessage[];
  updatedAt: number;
}
