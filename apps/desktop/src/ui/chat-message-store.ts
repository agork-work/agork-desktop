import type { SetStateAction } from "react";
import type { ChatMessage } from "./chat-types";

const emptyMessages: ChatMessage[] = [];
const messagesByKey = new Map<string, ChatMessage[]>();
const listenersByKey = new Map<string, Set<() => void>>();

export function getChatMessages(key: string): ChatMessage[] {
  return messagesByKey.get(key) ?? emptyMessages;
}

export function initializeChatMessages(key: string, messages: ChatMessage[]): void {
  if (!messagesByKey.has(key)) messagesByKey.set(key, messages);
}

export function replaceChatMessages(key: string, messages: ChatMessage[]): void {
  if (messagesByKey.get(key) === messages) return;
  messagesByKey.set(key, messages);
  listenersByKey.get(key)?.forEach((listener) => listener());
}

export function updateChatMessages(
  key: string,
  update: SetStateAction<ChatMessage[]>,
): ChatMessage[] {
  const current = getChatMessages(key);
  const next = typeof update === "function" ? update(current) : update;
  if (next !== current) replaceChatMessages(key, next);
  return next;
}

export function subscribeChatMessages(key: string, listener: () => void): () => void {
  let listeners = listenersByKey.get(key);
  if (!listeners) {
    listeners = new Set();
    listenersByKey.set(key, listeners);
  }
  listeners.add(listener);
  return () => {
    listeners?.delete(listener);
    if (listeners?.size === 0) listenersByKey.delete(key);
  };
}
