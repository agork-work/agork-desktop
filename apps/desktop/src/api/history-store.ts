import type { ChatMessage } from "../ui/chat-types";
import {
  dbApplyConversation, dbDeleteConversation, dbHistoryMigrated, dbListMessagesPage,
  type ConversationRecord, type MessageRecord,
} from "./messages_db";

const PAGE_SIZE = 100;
const snapshots = new Map<string, Map<string, string>>();
const titles = new Map<string, string>();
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

/** Lê páginas em ordem para preservar as threads e a busca existentes. */
export async function carregarConversa(id: string, conversation?: ConversationRecord): Promise<ChatMessage[]> {
  return enqueue(id, async () => {
    let cursor: number | null = null;
    const pages: MessageRecord[][] = [];
    for (;;) {
      const page = await dbListMessagesPage(id, cursor, PAGE_SIZE);
      pages.push(page);
      if (page.length < PAGE_SIZE) break;
      cursor = page[0].seq;
    }
    const rows = pages.reverse().flat();
    const messages = rows.map((row) => JSON.parse(row.payload) as ChatMessage);
    snapshots.set(id, new Map(rows.map((row) => [row.id, row.payload])));
    if (conversation) titles.set(id, conversation.title);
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
  });
}
