import type { ChatMessage, ParteDaResposta } from "./chat-types";

function initial(message: ChatMessage): ParteDaResposta[] {
  if (message.partes) return message.partes;
  const parts: ParteDaResposta[] = [];
  if (message.text) parts.push({ tipo: "texto", texto: message.text });
  if (message.tools?.length) parts.push({ tipo: "ferramentas", callIds: message.tools.map(tool => tool.callId) });
  return parts;
}

function openFence(text: string): boolean {
  return (text.match(/^\s*\x60\x60\x60/gm)?.length ?? 0) % 2 === 1;
}

export function appendTextPart(message: ChatMessage, text: string, separator: string): ChatMessage {
  const addition = (message.text ? separator : "") + text;
  const parts = [...initial(message)];
  // Uma cerca aberta continua recebendo texto até fechar, mesmo se uma ferramenta chegar no meio.
  let index = parts.length - 1;
  if (index >= 0 && parts[index].tipo !== "texto") {
    for (let i = index - 1; i >= 0; i--) {
      const part = parts[i];
      if (part.tipo === "texto") { if (openFence(part.texto)) index = i; break; }
    }
  }
  const last = parts[index];
  if (last?.tipo === "texto") parts[index] = { ...last, texto: last.texto + addition };
  else parts.push({ tipo: "texto", texto: addition });
  return { ...message, text: message.text + addition, partes: parts };
}

export function appendToolPart(message: ChatMessage, callId: string): ChatMessage {
  const parts = [...initial(message)];
  if (parts.some(part => part.tipo === "ferramentas" && part.callIds.includes(callId))) return message;
  const last = parts.at(-1);
  if (last?.tipo === "ferramentas") parts[parts.length - 1] = { ...last, callIds: [...last.callIds, callId] };
  else parts.push({ tipo: "ferramentas", callIds: [callId] });
  return { ...message, partes: parts };
}
