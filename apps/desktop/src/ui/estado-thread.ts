import type { ChatMessage } from "./chat-types";

export type EstadoThread = "trabalhando" | "na_fila" | "precisa_de_voce" | "sua_vez" | "falhou" | "cancelada" | "concluida";
export type PendenciaThread = "aprovacao" | "autorizacao" | "pergunta" | null;

export function estadoDaThread({ raiz, executando = false, naFila = false, pendencia = null, ultimaMensagem }: {
  raiz: ChatMessage; executando?: boolean; naFila?: boolean; pendencia?: PendenciaThread;
  ultimaMensagem?: ChatMessage;
}): EstadoThread {
  if (pendencia || raiz.ultimaExecucao?.pergunta || (executando && raiz.ultimaExecucao?.pendencia)) return "precisa_de_voce";
  if (executando) return "trabalhando";
  if (naFila) return "na_fila";
  if (raiz.threadStatus === "done") return "concluida";
  const status = raiz.ultimaExecucao?.status;
  if (status === "failed" || status === "running") return "falhou";
  if (status === "cancelled") return "cancelada";
  if (!status && ultimaMensagem?.role === "user") return "falhou";
  return "sua_vez";
}

export function motivoDaThread(raiz: ChatMessage): string | undefined {
  return raiz.ultimaExecucao?.erro ?? (raiz.ultimaExecucao?.status === "running"
    ? "A execução foi interrompida quando o app fechou" : undefined);
}

export function atualizarExecucaoThread(messages: ChatMessage[], threadId: string | null | undefined,
  runId: string, update: Partial<NonNullable<ChatMessage["ultimaExecucao"]>>): ChatMessage[] {
  if (!threadId) return messages;
  return messages.map(message => {
    if (message.id !== threadId) return message;
    const old = message.ultimaExecucao;
    if (update.status !== "running" && old && old.runId !== runId) return message;
    return { ...message, threadStatus: update.status === "running" ? "in_progress" : message.threadStatus,
      ultimaExecucao: { runId, status: "running", iniciadaEm: Date.now(), ...(old?.runId === runId ? old : {}), ...update } };
  });
}
