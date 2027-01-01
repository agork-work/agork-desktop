import { invoke } from "@tauri-apps/api/core";
import type { ChatSession } from "../ui/chat-types";
import { carregarConversa, conversaMigrada, excluirConversa, migrarConversa, salvarConversa } from "./history-store";
import { dbListConversations, type ConversationRecord } from "./messages_db";

const INDEX_MIGRATION = "migration:chat-index:v1";
const conhecidos = new Set<string>();
const conversationId = (id: string) => `chat:${id}`;
const record = (chat: ChatSession): ConversationRecord => ({
  id: conversationId(chat.id), kind: "chat", title: chat.title,
  projectRoot: null, updatedAt: chat.updatedAt,
});

export async function carregarHistoricoChat(): Promise<ChatSession[]> {
  if (!await conversaMigrada(INDEX_MIGRATION)) {
    const legacy = await carregarHistoricoLegado();
    for (const chat of legacy) await migrarConversa(record(chat), chat.messages);
    // O marcador só é gravado após todas as conversas terem sido importadas.
    await migrarConversa({
      id: INDEX_MIGRATION, kind: "migration", title: "", projectRoot: null, updatedAt: Date.now(),
    }, []);
  }
  const conversations = await dbListConversations("chat");
  const chats = await Promise.all(conversations.map(async (conv): Promise<ChatSession> => ({
    id: conv.id.slice("chat:".length), title: conv.title, updatedAt: conv.updatedAt,
    messages: await carregarConversa(conv.id, conv),
  })));
  conhecidos.clear();
  for (const chat of chats) conhecidos.add(conversationId(chat.id));
  return chats;
}

export async function carregarHistoricoLegado(): Promise<ChatSession[]> {
  const disk = await invoke<ChatSession[]>("load_chat_history");
  let local: ChatSession[] = [];
  try {
    const value = JSON.parse(localStorage.getItem("agork.chats") ?? "[]");
    if (Array.isArray(value)) local = value;
  } catch { /* O histórico em disco continua disponível. */ }
  const merged = new Map<string, ChatSession>();
  for (const chat of [...disk, ...local]) {
    if (!chat || typeof chat.id !== "string" || !Array.isArray(chat.messages)) continue;
    const previous = merged.get(chat.id);
    if (!previous || chat.updatedAt >= previous.updatedAt) merged.set(chat.id, chat);
  }
  return [...merged.values()].sort((a, b) => b.updatedAt - a.updatedAt);
}

export async function salvarHistoricoChat(history: ChatSession[]): Promise<void> {
  const current = new Set(history.map((chat) => conversationId(chat.id)));
  for (const chat of history) {
    await salvarConversa(record(chat), chat.messages);
    conhecidos.add(conversationId(chat.id));
  }
  for (const id of [...conhecidos]) {
    if (!current.has(id)) {
      await excluirConversa(id);
      conhecidos.delete(id);
    }
  }
}
