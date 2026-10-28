import { invoke } from "@tauri-apps/api/core";
import type { ChatSession } from "../ui/chat-types";

export const carregarHistoricoChat = () => invoke<ChatSession[]>("load_chat_history");
export const salvarHistoricoChat = (history: ChatSession[]) =>
  invoke<void>("save_chat_history", { history });
