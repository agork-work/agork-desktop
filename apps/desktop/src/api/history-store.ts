import type { ChatMessage } from "../ui/chat-types";
import {
  dbApplyConversation, dbDeleteConversation, dbHistoryMigrated, dbListMessagesPage,
  type ConversationRecord, type MessageRecord,
} from "./messages_db";

const PAGE_SIZE = 100;
const snapshots = new Map<string, Map<string, string>>();
const titles = new Map<string, string>();
const cursors = new Map<string, number | null>();
const initialLoads = new Map<string, Promise<ChatMessage[]>>();
const queues = new Map<string, Promise<unknown>>();
const temporaryIds = new WeakMap<ChatMessage, string>();

function enqueue<T>(id: string, action: () => Promise<T>): Promise<T> {
  const previous = queues.get(id) ?? Promise.resolve();
  const next = previous.catch(() => undefined).then(action);
  queues.set(id, next);
  void next.finally(() => { if (queues.get(id) === next) queues.delete(id); }).catch(() => {});
  return next;
}

function records(id: string, messages: ChatMessage[], legacy: boolean): MessageRecord[] {
  const ids = new Set<string>();
  return messages.map((message, index) => {
    let localId = message.id ?? temporaryIds.get(message);
    if (!localId) {
      localId = legacy ? `legacy-${index}` : crypto.randomUUID();
      temporaryIds.set(message, localId);
    }
    const recordId = JSON.stringify([id, localId]);
    if (ids.has(recordId)) throw new Error("O histórico contém IDs de mensagem duplicados.");
    ids.add(recordId);
    return {
      id: recordId, conversationId: id, seq: index + 1,
      role: message.role, payload: JSON.stringify({ ...message, id: localId }), createdAt: Date.now(),
    };
  });
}

/** Importa uma vez. Os arquivos legados permanecem intactos até a transação concluir. */
export async function migrarConversa(conversation: ConversationRecord, messages: ChatMessage[]): Promise<void> {
  await dbApplyConversation(conversation, records(conversation.id, messages, true), [], true);
}

export const conversaMigrada = dbHistoryMigrated;

/** Carrega somente a página mais recente. As anteriores são solicitadas sob demanda. */
export async function carregarConversa(id: string, conversation?: ConversationRecord): Promise<ChatMessage[]> {
  const pending = initialLoads.get(id);
  if (pending) return pending;
  const request = enqueue(id, async () => {
    const rows = await dbListMessagesPage(id, null, PAGE_SIZE);
    const messages = rows.map((row) => JSON.parse(row.payload) as ChatMessage);
    snapshots.set(id, new Map(rows.map((row) => [row.id, row.payload])));
    cursors.set(id, rows.length === PAGE_SIZE ? rows[0].seq : null);
    if (conversation) titles.set(id, conversation.title);
    return messages;
  });
  initialLoads.set(id, request);
  void request.finally(() => { if (initialLoads.get(id) === request) initialLoads.delete(id); }).catch(() => {});
  return request;
}

export const temPaginaAnterior = (id: string) => cursors.get(id) != null;

/** Retorna apenas a página anterior. Mensagens ainda não carregadas nunca entram no diff de gravação. */
export function carregarPaginaAnterior(id: string): Promise<ChatMessage[]> {
  return enqueue(id, async () => {
    const cursor = cursors.get(id);
    if (cursor == null) return [];
    const rows = await dbListMessagesPage(id, cursor, PAGE_SIZE);
    const previous = snapshots.get(id) ?? new Map<string, string>();
    const older = rows.filter(row => !previous.has(row.id));
    const messages = older.map(row => JSON.parse(row.payload) as ChatMessage);
    snapshots.set(id, new Map([...older.map(row => [row.id, row.payload] as const), ...previous]));
    cursors.set(id, rows.length === PAGE_SIZE ? rows[0].seq : null);
    return messages;
  });
}

/** Envia apenas mensagens novas, alteradas ou excluídas desde a última gravação. */
export function salvarConversa(conversation: ConversationRecord, messages: ChatMessage[]): Promise<void> {
  let next: MessageRecord[];
  try { next = records(conversation.id, messages, false); }
  catch (error) { return Promise.reject(error); }
  return enqueue(conversation.id, async () => {
    const previous = snapshots.get(conversation.id) ?? new Map<string, string>();
    const current = new Map(next.map((row) => [row.id, row.payload]));
    const changed = next.filter((row) => previous.get(row.id) !== row.payload);
    const deleted = [...previous.keys()].filter((id) => !current.has(id));
    const expected = Object.fromEntries(
      [...changed.map((row) => row.id), ...deleted]
        .filter((id) => previous.has(id))
        .map((id) => [id, previous.get(id)!]),
    );
    const previousOrder = [...previous.keys()];
    const nextOrder = [...current.keys()];
    const retained = previousOrder.filter((id) => current.has(id));
    const reordered = retained.some((id, index) => nextOrder[index] !== id);
    const previousTitle = titles.get(conversation.id);
    await dbApplyConversation(conversation, changed, deleted, false, expected,
      reordered ? previousOrder : undefined, reordered ? nextOrder : undefined,
      previousTitle !== undefined && previousTitle !== conversation.title ? previousTitle : undefined);
    snapshots.set(conversation.id, current);
    titles.set(conversation.id, conversation.title);
  });
}

export function excluirConversa(id: string): Promise<void> {
  return enqueue(id, async () => {
    await dbDeleteConversation(id);
    snapshots.delete(id);
    titles.delete(id);
    cursors.delete(id);
  });
}
