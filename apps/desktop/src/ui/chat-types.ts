import { invoke } from "@tauri-apps/api/core";
import type { FileChange, Tool, WorkflowTask } from "../api/types";
import { armazenarDiff } from "../api/messages_db";
import { carregarConversa, conversaMigrada, migrarConversa, salvarConversa } from "../api/history-store";
import type { ConversationRecord } from "../api/messages_db";

export type ToolActivityStatus = "running" | "completed" | "failed" | "unknown" | "interrupted";

export interface FileEditItem {
  path: string;
  kind: "created" | "modified" | "deleted" | "renamed";
  from?: string;
  additions: number | null;
  deletions: number | null;
  patch: string | null;
  fullPatch?: string | null;
  reverted?: boolean;
  redacted?: boolean;
}

export type ParteDaResposta =
  | { tipo: "texto"; texto: string }
  | { tipo: "ferramentas"; callIds: string[] };

export interface UltimaExecucaoThread {
  runId: string;
  status: "running" | "completed" | "failed" | "cancelled";
  agente?: string;
  iniciadaEm: number;
  terminadaEm?: number;
  erro?: string;
  pergunta?: string;
  pendencia?: "aprovacao" | "autorizacao" | "pergunta";
}

export interface ToolActivityItem {
  callId: string;
  name: string;
  summary: string;
  status?: ToolActivityStatus;
  input?: string;
  output?: string;
  startedAt?: number;
  finishedAt?: number;
  edits?: FileEditItem[];
  subagentName?: string;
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
  /** Ordem intercalada de blocos de texto e grupos de ferramentas na resposta (#137). */
  partes?: ParteDaResposta[];
  startedAt?: number;
  finishedAt?: number;
  /** Resultado persistido da última execução na mensagem raiz da thread (#136). */
  ultimaExecucao?: UltimaExecucaoThread;
  /** Pull requests criados ou destacados na resposta do agente (#142). */
  pullRequests?: { url: string; owner: string; repo: string; numero: number }[];
  pullRequestRunStartedAt?: number;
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
  qualityGateIds?: string[];
  qualityCorrection?: { label: string };
  /** Metadados gravados na raiz de uma thread criada por agente (#180). */
  criadaPor?: {
    agentId: string;
    agentName: string;
    threadId: string;
    runId: string;
    nivel: number;
  };
  /** IDs das threads criadas por esta mensagem de origem (#180). */
  threadsCriadas?: string[];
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

const conversaProjeto = (root: string): ConversationRecord => ({
  id: `project:${root}`, kind: "project", title: root, projectRoot: root, updatedAt: Date.now(),
});

/** Migra o histórico legado uma vez e carrega as páginas do SQLite. */
export async function carregarMensagensProjeto(root: string): Promise<ChatMessage[]> {
  const conversation = conversaProjeto(root);
  if (await conversaMigrada(conversation.id)) return carregarConversa(conversation.id, conversation);
  const doDisco = await invoke<ChatMessage[]>("load_project_messages", { root });
  if (!Array.isArray(doDisco)) throw new Error("Histórico de projeto inválido");

  let doIndexedDb: ChatMessage[] = [];
  if (doDisco.length === 0) {
    const db = await bancoDeConversas();
    try {
      doIndexedDb = await new Promise<ChatMessage[]>((resolve, reject) => {
        const request = db.transaction(STORE_NAME, "readonly").objectStore(STORE_NAME).get(root);
        request.onsuccess = () => resolve(Array.isArray(request.result) ? (request.result as ChatMessage[]) : []);
        request.onerror = () => reject(request.error);
      });
    } finally {
      db.close();
    }
  }
  const legadas = await migrarDiffs(doDisco.length ? doDisco : doIndexedDb, true);
  await migrarConversa(conversation, legadas);
  return carregarConversa(conversation.id, conversation);
}

async function migrarDiffs(messages: ChatMessage[], strict = false): Promise<ChatMessage[]> {
  return Promise.all(messages.map(async (message) => {
    if (!message.changes || message.changes.every((change) => change.diffRefs || change.diffAvailable === false)) return message;
    const changes = await Promise.all(message.changes.map(async (change) => {
      try {
        return await armazenarDiff(change);
      } catch (error) {
        if (strict) throw error;
        // Mantém o conteúdo legado quando o banco não está disponível.
        return change;
      }
    }));
    return { ...message, changes };
  }));
}

const gravacoesProjeto = new Map<string, Promise<void>>();

export function salvarMensagensProjeto(root: string, messages: ChatMessage[]): Promise<void> {
  const previous = gravacoesProjeto.get(root) ?? Promise.resolve();
  const next = previous.catch(() => {}).then(async () => {
    const comReferencias = await migrarDiffs(messages, true);
    const sanitized = comReferencias.map((message) => message.avatar?.startsWith("data:")
      ? { ...message, avatar: undefined } : message);
    await salvarConversa(conversaProjeto(root), sanitized);
  });
  gravacoesProjeto.set(root, next);
  void next.finally(() => { if (gravacoesProjeto.get(root) === next) gravacoesProjeto.delete(root); }).catch(() => {});
  return next;
}

export interface ChatSession {
  id: string;
  title: string;
  messages: ChatMessage[];
  updatedAt: number;
}
