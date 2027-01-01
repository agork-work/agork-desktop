import { useSyncExternalStore } from "react";
import type { ChatMessage } from "../ui/chat-types";

type Listener = () => void;

const scopeMessages = new Map<string, ChatMessage[]>();
const scopeListeners = new Map<string, Set<Listener>>();

const streamingText = new Map<string, string>();
const streamingListeners = new Map<string, Set<Listener>>();

const EMPTY_MESSAGES: ChatMessage[] = [];

function notify(map: Map<string, Set<Listener>>, key: string) {
  const listeners = map.get(key);
  if (!listeners) return;
  for (const listener of listeners) {
    listener();
  }
}

export function setScopeMessages(scopeKey: string, messages: ChatMessage[]) {
  if (scopeMessages.get(scopeKey) === messages) return;
  scopeMessages.set(scopeKey, messages);
  notify(scopeListeners, scopeKey);
}

export function getScopeMessages(scopeKey: string): ChatMessage[] {
  return scopeMessages.get(scopeKey) ?? EMPTY_MESSAGES;
}

export function useScopeMessages(scopeKey: string): ChatMessage[] {
  return useSyncExternalStore(
    (listener) => {
      let set = scopeListeners.get(scopeKey);
      if (!set) {
        set = new Set();
        scopeListeners.set(scopeKey, set);
      }
      set.add(listener);
      return () => {
        set?.delete(listener);
        if (set && set.size === 0) {
          scopeListeners.delete(scopeKey);
        }
      };
    },
    () => scopeMessages.get(scopeKey) ?? EMPTY_MESSAGES,
    () => EMPTY_MESSAGES,
  );
}

export function setStreamingText(messageId: string, text: string) {
  if (streamingText.get(messageId) === text) return;
  streamingText.set(messageId, text);
  notify(streamingListeners, messageId);
}

export function clearStreamingText(messageId: string) {
  if (!streamingText.has(messageId)) return;
  streamingText.delete(messageId);
  notify(streamingListeners, messageId);
}

export function useStreamingText(messageId: string | undefined, fallbackText: string): string {
  return useSyncExternalStore(
    (listener) => {
      if (!messageId) return () => {};
      let set = streamingListeners.get(messageId);
      if (!set) {
        set = new Set();
        streamingListeners.set(messageId, set);
      }
      set.add(listener);
      return () => {
        set?.delete(listener);
        if (set && set.size === 0) {
          streamingListeners.delete(messageId);
        }
      };
    },
    () => (messageId ? streamingText.get(messageId) ?? fallbackText : fallbackText),
    () => fallbackText,
  );
}
