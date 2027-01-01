import { memo, type ReactNode } from "react";
import type { ChatMessage, ToolActivityItem } from "./chat-types";

export const RespostaDoAgente = memo(function RespostaDoAgente({ message, renderText, renderTools }: {
  message: ChatMessage;
  contexto?: unknown;
  streaming?: boolean;
  renderText: (text: string) => ReactNode;
  renderTools: (tools: ToolActivityItem[]) => ReactNode;
}) {
  if (!message.partes) return <>{message.text.trim() ? renderText(message.text) : null}{message.tools?.length ? renderTools(message.tools) : null}</>;
  const tools = new Map((message.tools ?? []).map(tool => [tool.callId, tool]));
  return <>{message.partes.map((part, index) => part.tipo === "texto"
    ? <div key={index}>{renderText(part.texto)}</div>
    : <div key={index}>{renderTools(part.callIds.flatMap(id => { const tool = tools.get(id); return tool ? [tool] : []; }))}</div>)}</>;
}, (anterior, atual) => anterior.message === atual.message
  && anterior.contexto === atual.contexto && anterior.streaming === atual.streaming);
