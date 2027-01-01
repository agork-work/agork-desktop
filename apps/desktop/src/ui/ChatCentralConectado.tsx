import { memo, useMemo, type ComponentProps, type SetStateAction } from "react";
import { ChatCentral } from "./ChatCentral";
import { useMensagens } from "./mensagens-store";
import type { ChatMessage } from "./chat-types";

type Props = Omit<ComponentProps<typeof ChatCentral>, "messages" | "setMessages"> & {
  messageKey: string;
};

/** Apenas este componente assina o texto em streaming. */
export const ChatCentralConectado = memo(function ChatCentralConectado({ messageKey, threadViewId, ...props }: Props) {
  const { messages, setMessages } = useMensagens(messageKey);
  const visiveis = useMemo(() => threadViewId
    ? messages.filter(message => message.id === threadViewId || message.threadId === threadViewId)
    : messages, [messages, threadViewId]);
  const atualizarThread = useMemo(() => (update: SetStateAction<ChatMessage[]>) => {
    if (!threadViewId) { setMessages(update); return; }
    setMessages(current => {
      const outras = current.filter(message => message.id !== threadViewId && message.threadId !== threadViewId);
      const thread = current.filter(message => message.id === threadViewId || message.threadId === threadViewId);
      return [...outras, ...(typeof update === "function" ? update(thread) : update)];
    });
  }, [setMessages, threadViewId]);
  return <ChatCentral {...props} threadViewId={threadViewId} messages={visiveis} setMessages={atualizarThread} />;
});
