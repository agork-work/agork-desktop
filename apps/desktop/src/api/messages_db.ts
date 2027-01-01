import { invoke } from "@tauri-apps/api/core";
import type { FileChange } from "./types";

const diffsEmGravacao = new WeakMap<FileChange, Promise<FileChange>>();

export function armazenarDiff(change: FileChange): Promise<FileChange> {
  if (change.diffRefs || change.diffAvailable === false) return Promise.resolve(change);
  const existing = diffsEmGravacao.get(change);
  if (existing) return existing;
  const saving = invoke<NonNullable<FileChange["diffRefs"]>>("db_store_file_diff", {
    before: change.original,
    after: change.updated,
  }).then((diffRefs) => ({ ...change, original: null, updated: null, diffRefs }))
    .catch((error: unknown) => {
      diffsEmGravacao.delete(change);
      throw error;
    });
  diffsEmGravacao.set(change, saving);
  return saving;
}

export async function carregarDiff(change: FileChange): Promise<FileChange> {
  if (!change.diffRefs) return change;
  const [original, updated] = await invoke<[string | null, string | null]>("db_load_file_diff", {
    refs: change.diffRefs,
  });
  return { ...change, original, updated };
}

export interface ConversationRecord {
  id: string;
  kind: string;
  title: string;
  projectRoot?: string | null;
  updatedAt: number;
}

export interface MessageRecord {
  id: string;
  conversationId: string;
  seq: number;
  role: string;
  payload: string;
  createdAt: number;
}

export const dbListConversations = (kind: "chat" | "project") =>
  invoke<ConversationRecord[]>("db_list_conversations", { kind });
export const dbHistoryMigrated = (id: string) =>
  invoke<boolean>("db_history_migrated", { id });
export const dbApplyConversation = (
  conversation: ConversationRecord, messages: MessageRecord[], deleted: string[], migrateOnly = false,
  expected?: Record<string, string>, previousOrder?: string[], nextOrder?: string[],
  expectedTitle?: string,
) => invoke<boolean>("db_apply_conversation", {
  conversation, messages, deleted, migrateOnly, expected: expected ?? null,
  previousOrder: previousOrder ?? null, nextOrder: nextOrder ?? null,
  expectedTitle: expectedTitle ?? null,
});
export const dbDeleteConversation = (id: string) =>
  invoke<void>("db_delete_conversation", { id });

export interface MessageDiffMeta {
  messageId: string;
  filePath: string;
  addedLines: number;
  removedLines: number;
}

export interface MessageDiffContent extends MessageDiffMeta {
  before?: string | null;
  after?: string | null;
}

export function dbUpsertConversation(conversation: ConversationRecord): Promise<void> {
  return invoke<void>("db_upsert_conversation", { conversation });
}

export function dbUpsertMessage(message: MessageRecord): Promise<void> {
  return invoke<void>("db_upsert_message", { message });
}

export function dbListMessagesPage(
  conversationId: string,
  beforeSeq?: number | null,
  limit = 50,
): Promise<MessageRecord[]> {
  return invoke<MessageRecord[]>("db_list_messages_page", {
    conversationId,
    beforeSeq: beforeSeq ?? null,
    limit,
  });
}

export function dbSaveMessageDiff(
  messageId: string,
  filePath: string,
  before?: string | null,
  after?: string | null,
): Promise<MessageDiffMeta> {
  return invoke<MessageDiffMeta>("db_save_message_diff", {
    messageId,
    filePath,
    before: before ?? null,
    after: after ?? null,
  });
}

export function dbListMessageDiffsMeta(messageId: string): Promise<MessageDiffMeta[]> {
  return invoke<MessageDiffMeta[]>("db_list_message_diffs_meta", { messageId });
}

export function dbGetMessageDiff(
  messageId: string,
  filePath: string,
): Promise<MessageDiffContent | null> {
  return invoke<MessageDiffContent | null>("db_get_message_diff", { messageId, filePath });
}
