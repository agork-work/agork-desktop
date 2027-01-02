import type { RunEvent } from "../api/types";
import { avatarGuardavel, type ChatMessage, type ToolActivityItem } from "./chat-types";
import { appendTextPart, appendToolPart } from "./response-parts";

export const PREFIXO_ARTIFACT = "artifact:";
/** Conversa do artifact no histórico. */
export const chaveArtifact = (artifactId: string) => `${PREFIXO_ARTIFACT}${artifactId}`;
/** A conversa é uma thread só: a primeira mensagem é a raiz. */
export const raizDaConversa = (artifactId: string) => `artifact-${artifactId}`;

const LIMITE_MENSAGEM = 1800;
const LIMITE_TOTAL = 12_000;
const MENSAGENS_RECENTES = 10;

const encurtar = (texto: string) => {
  if (texto.length <= LIMITE_MENSAGEM) return texto;
  const ponta = Math.floor((LIMITE_MENSAGEM - 40) / 2);
  return `${texto.slice(0, ponta)}\n…[trecho omitido]…\n${texto.slice(-ponta)}`;
};

/** Mensagens anteriores enviadas ao agente, das mais recentes para trás até o limite. */
export function historicoDaConversa(messages: ChatMessage[]): string | null {
  const blocos: string[] = [];
  let total = 0;
  for (const message of messages.filter((item) => item.text.trim()).slice(-MENSAGENS_RECENTES).reverse()) {
    const bloco = `${message.role === "user" ? "Usuário" : message.name || "Agente"}:\n${encurtar(message.text.trim())}`;
    if (blocos.length && total + bloco.length > LIMITE_TOTAL) break;
    blocos.unshift(bloco);
    total += bloco.length;
  }
  return blocos.length ? blocos.join("\n\n") : null;
}

/** O documento HTML vira a página; na conversa ele só atrapalha a leitura. */
export const semPagina = (texto: string) =>
  texto.replace(/\s*(?:```(?:html)?[ \t]*\n)?\s*(?:<!doctype html|<html)[\s\S]*<\/html>\s*(?:```)?\s*/i, "\n\n").trim();

/** Resposta em andamento. Muda no lugar a cada evento. */
export interface RespostaEmCurso {
  runId: string;
  mensagemId: string | null;
  /** Texto recebido em pedaços, que alguns agentes repetem inteiro no fim. */
  parcial: string;
}

export const novaResposta = (runId: string): RespostaEmCurso => ({ runId, mensagemId: null, parcial: "" });

function comFerramenta(message: ChatMessage, event: Extract<RunEvent, { kind: "tool-use" }>, agora: number): ChatMessage {
  const callId = event.callId || crypto.randomUUID();
  const status = event.status ?? "unknown";
  const tools = message.tools ?? [];
  const anterior = tools.find((item) => item.callId === callId);
  const atual: ToolActivityItem = {
    callId,
    name: event.name || anterior?.name || "",
    summary: event.summary || anterior?.summary || "",
    status: event.status ?? anterior?.status ?? "unknown",
    input: event.input ?? anterior?.input,
    output: event.output ?? anterior?.output,
    edits: event.edits?.length ? event.edits : anterior?.edits,
    startedAt: anterior?.startedAt ?? agora,
    finishedAt: status === "running" ? undefined : agora,
  };
  return {
    ...appendToolPart(message, callId),
    tools: anterior ? tools.map((item) => item === anterior ? atual : item) : [...tools, atual],
  };
}

/** Aplica um evento da execução à conversa, com as mesmas partes que o chat mostra. */
export function aplicarEvento(
  messages: ChatMessage[], resposta: RespostaEmCurso, event: RunEvent, raiz: string,
  textoDoAviso: (event: Extract<RunEvent, { kind: "notice" }>) => string, agora = Date.now(),
): ChatMessage[] {
  const naResposta = (mudar: (message: ChatMessage) => ChatMessage): ChatMessage[] => {
    if (!resposta.mensagemId) {
      resposta.mensagemId = crypto.randomUUID();
      return [...messages, mudar({ id: resposta.mensagemId, threadId: raiz, role: "assistant", text: "", name: "Agork", startedAt: agora })];
    }
    return messages.map((message) => message.id === resposta.mensagemId ? mudar(message) : message);
  };
  switch (event.kind) {
    case "agent": {
      const anterior = resposta.mensagemId;
      resposta.mensagemId = crypto.randomUUID();
      resposta.parcial = "";
      return [
        ...messages.map((message) => anterior && message.id === anterior ? { ...message, finishedAt: agora } : message),
        {
          id: resposta.mensagemId, threadId: raiz, role: "assistant", text: "", startedAt: agora, agentId: event.id,
          name: event.name, avatar: avatarGuardavel(event.avatar), model: event.model, tool: event.tool, agentRole: event.role,
        },
      ];
    }
    case "text-delta":
      resposta.parcial += event.text;
      return naResposta((message) => appendTextPart(message, event.text, ""));
    case "log": {
      const repetido = resposta.parcial === event.text;
      resposta.parcial = "";
      return repetido ? messages : naResposta((message) => appendTextPart(message, event.text, "\n"));
    }
    case "notice":
      return naResposta((message) => appendTextPart(message, textoDoAviso(event), "\n"));
    case "tool-use":
      return naResposta((message) => comFerramenta(message, event, agora));
    case "usage":
      return naResposta((message) => {
        const { inputTokens, outputTokens } = message.usage ?? { inputTokens: 0, outputTokens: 0 };
        return { ...message, usage: event.mode === "delta"
          ? { inputTokens: inputTokens + event.inputTokens, outputTokens: outputTokens + event.outputTokens }
          : { inputTokens: Math.max(inputTokens, event.inputTokens), outputTokens: Math.max(outputTokens, event.outputTokens) } };
      });
    default:
      return messages;
  }
}

/** Fecha a resposta: tira o HTML do texto e encerra as ferramentas que ficaram abertas. */
export function fecharResposta(
  messages: ChatMessage[], resposta: RespostaEmCurso, concluida: boolean, agora = Date.now(),
): ChatMessage[] {
  return messages.map((message) => {
    if (message.id !== resposta.mensagemId) return message;
    return {
      ...message,
      text: semPagina(message.text),
      partes: message.partes
        ?.map((parte) => parte.tipo === "texto" ? { ...parte, texto: semPagina(parte.texto) } : parte)
        .filter((parte) => parte.tipo !== "texto" || parte.texto),
      tools: message.tools?.map((tool) => tool.status === "running"
        ? { ...tool, status: concluida ? "unknown" as const : "interrupted" as const, finishedAt: agora } : tool),
      finishedAt: agora,
    };
  });
}
