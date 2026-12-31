import { invoke } from "@tauri-apps/api/core";

export interface ConversationRecord {
  id: string;
  kind: "chat" | "project";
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
