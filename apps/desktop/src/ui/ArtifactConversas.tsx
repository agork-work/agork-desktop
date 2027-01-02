import { useEffect, useRef, useSyncExternalStore } from "react";
import { gerarArtifact, ouvirArtifacts, type ArtifactEvent, type ArtifactRecord } from "../api/artifacts";
import { carregarConversa, excluirConversa, salvarConversa } from "../api/history-store";
import { armazenarDiff, type ConversationRecord } from "../api/messages_db";
import { lerPerfil } from "../api/settings";
import type { RunEvent } from "../api/types";
import {
  aplicarEvento, chaveArtifact, fecharResposta, historicoDaConversa, novaResposta, PREFIXO_ARTIFACT, raizDaConversa,
  type RespostaEmCurso,
} from "./artifact-conversa";
import { avatarGuardavel, type ChatMessage } from "./chat-types";
import { atualizarExecucaoThread } from "./estado-thread";
import { alvoDaFerramenta, categoriaDaFerramenta, verboDaFerramenta } from "./ferramentas";
import { carregarHistoricoCompleto } from "./history-ui";
import { useT, useTextoDoAviso, useTextoDoErro } from "./i18n";
import { mensagensStore } from "./mensagens-store";

interface Pedido {
  agentId: string;
  /** Mensagem que originou o pedido; as anteriores a ela são o contexto. */
  mensagemId: string;
  /** Vazio quando o agente só deve criar a página ou atualizar os dados. */
  message: string | null;
  attachments: string[];
}

// Ficam fora dos componentes: o agente continua quando a pessoa sai da tela.
const emCurso = new Map<string, RespostaEmCurso>();
const ouvintesEmCurso = new Set<() => void>();
const marcarEmCurso = (artifactId: string, resposta: RespostaEmCurso | null) => {
  if (resposta) emCurso.set(artifactId, resposta); else emCurso.delete(artifactId);
  for (const ouvinte of ouvintesEmCurso) ouvinte();
};
const assinarEmCurso = (ouvinte: () => void) => {
  ouvintesEmCurso.add(ouvinte);
  return () => { ouvintesEmCurso.delete(ouvinte); };
};
/** Execução iniciada neste app, conhecida antes de a lista de artifacts recarregar. */
export const useExecucaoDoArtifact = (artifactId: string | undefined) =>
  useSyncExternalStore(assinarEmCurso, () => (artifactId ? emCurso.get(artifactId)?.runId : undefined));
const filas = new Map<string, Pedido[]>();
const ultimos = new Map<string, Pedido>();
const registros = new Map<string, ConversationRecord>();
const carregamentos = new Map<string, Promise<void>>();

/** Carrega a conversa salva. Nada é gravado antes disso. */
export function carregarConversaDoArtifact(artifact: ArtifactRecord): Promise<void> {
  const key = chaveArtifact(artifact.id);
  const pendente = carregamentos.get(key);
  if (pendente) return pendente;
  const registro: ConversationRecord = {
    id: key, kind: "artifact", title: artifact.title, projectRoot: artifact.projectRoot, updatedAt: Date.now(),
  };
  const carga = carregarConversa(key, registro).then(async (messages) => {
    mensagensStore.hydrate(key, messages);
    await carregarHistoricoCompleto(key);
    registros.set(key, registro);
  });
  carregamentos.set(key, carga);
  carga.catch(() => carregamentos.delete(key));
  return carga;
}

export async function excluirConversaDoArtifact(artifactId: string): Promise<void> {
  const key = chaveArtifact(artifactId);
  registros.delete(key);
  carregamentos.delete(key);
  filas.delete(artifactId);
  ultimos.delete(artifactId);
  mensagensStore.delete(key);
  await excluirConversa(key);
}

async function iniciar(artifactId: string, pedido: Pedido): Promise<void> {
  const key = chaveArtifact(artifactId);
  const raiz = raizDaConversa(artifactId);
  const runId = crypto.randomUUID();
  marcarEmCurso(artifactId, novaResposta(runId));
  ultimos.set(artifactId, pedido);
  const messages = mensagensStore.get(key);
  const posicao = messages.findIndex((message) => message.id === pedido.mensagemId);
  const conversation = historicoDaConversa(posicao < 0 ? messages : messages.slice(0, posicao));
  mensagensStore.set(key, (atuais) => atualizarExecucaoThread(atuais, raiz, runId, {
    status: "running", iniciadaEm: Date.now(), terminadaEm: undefined, erro: undefined,
  }));
  try {
    await gerarArtifact({
      artifactId, agentId: pedido.agentId, runId, message: pedido.message, conversation, attachments: pedido.attachments,
    });
  } catch (error) {
    marcarEmCurso(artifactId, null);
    filas.delete(artifactId);
    mensagensStore.set(key, (atuais) => atualizarExecucaoThread(atuais, raiz, runId, {
      status: "failed", terminadaEm: Date.now(), erro: textoDoErroAtual(error),
    }));
  }
}

/** Põe a mensagem na conversa e chama o agente; se ele estiver trabalhando, ela espera a vez. */
export async function enviarAoArtifact(artifact: ArtifactRecord, params: {
  text: string; agentId: string; attachments?: string[];
  /** A mensagem só pede a criação da página ou a atualização dos dados. */
  semMensagem?: boolean;
}): Promise<void> {
  await carregarConversaDoArtifact(artifact);
  const perfil = await lerPerfil().catch(() => null);
  const key = chaveArtifact(artifact.id);
  const raiz = raizDaConversa(artifact.id);
  const temRaiz = mensagensStore.get(key).some((message) => message.id === raiz);
  const attachments = params.attachments ?? [];
  const imagens = attachments.filter((path) => /\.(?:png|jpe?g|gif|webp|bmp|avif)$/i.test(path));
  const mensagem: ChatMessage = {
    id: temRaiz ? crypto.randomUUID() : raiz,
    threadId: temRaiz ? raiz : undefined,
    role: "user",
    text: params.text,
    name: perfil?.name,
    avatar: avatarGuardavel(perfil?.avatar),
    images: imagens.length ? imagens.map((path) => ({ root: "attachment", path })) : undefined,
    attachments: attachments.length ? attachments : undefined,
  };
  mensagensStore.set(key, (atuais) => [...atuais, mensagem]);
  const pedido: Pedido = {
    agentId: params.agentId, mensagemId: mensagem.id!, message: params.semMensagem ? null : params.text, attachments,
  };
  if (emCurso.has(artifact.id)) filas.set(artifact.id, [...(filas.get(artifact.id) ?? []), pedido]);
  else await iniciar(artifact.id, pedido);
}

/** Repete o último pedido sem escrever outra mensagem. */
export async function repetirNoArtifact(artifact: ArtifactRecord, agentId: string): Promise<void> {
  if (emCurso.has(artifact.id)) return;
  await carregarConversaDoArtifact(artifact);
  const ultima = mensagensStore.get(chaveArtifact(artifact.id)).filter((message) => message.role === "user").at(-1);
  const pedido = ultimos.get(artifact.id) ?? (ultima && {
    agentId, mensagemId: ultima.id!, message: ultima.text, attachments: ultima.attachments ?? [],
  });
  if (pedido) await iniciar(artifact.id, pedido);
}

/** Quem para o agente também desiste do que estava na fila. */
export const esvaziarFilaDoArtifact = (artifactId: string) => { filas.delete(artifactId); };

let textoDoErroAtual: (error: unknown) => string = String;

/** Escuta os agentes dos artifacts e guarda as conversas. Não mostra nada. */
export function ArtifactConversas() {
  const t = useT();
  const textoDoAviso = useTextoDoAviso();
  const textoDoErro = useTextoDoErro();
  const textos = useRef({ t, textoDoAviso });
  textos.current = { t, textoDoAviso };
  textoDoErroAtual = textoDoErro;

  useEffect(() => {
    let vivo = true;
    let parar: (() => void) | undefined;
    const anunciar = (artifactId: string, event: RunEvent) => {
      const { t } = textos.current;
      const resposta = emCurso.get(artifactId);
      const nome = mensagensStore.get(chaveArtifact(artifactId)).find((message) => message.id === resposta?.mensagemId)?.name ?? t("Agente");
      const atividade = event.kind === "agent" ? { titulo: t("{name} está trabalhando", { name: event.name }) }
        : event.kind === "text-delta" || event.kind === "log" ? { titulo: t("{name} está respondendo", { name: nome }) }
        : event.kind === "tool-use" ? {
          titulo: `${nome} · ${verboDaFerramenta(categoriaDaFerramenta(event.name), true, t)}`,
          detalhe: alvoDaFerramenta({ callId: "", name: event.name, summary: event.summary, input: event.input }) || event.summary || undefined,
          toolName: event.name,
        } : null;
      if (atividade) window.dispatchEvent(new CustomEvent("agork:thread-activity", {
        detail: { threadId: raizDaConversa(artifactId), atividade, arquivos: [] },
      }));
    };
    const terminar = async (evento: Extract<ArtifactEvent, { kind: "finished" }>) => {
      const { artifactId } = evento;
      const resposta = emCurso.get(artifactId);
      if (!resposta) return;
      const key = chaveArtifact(artifactId);
      const raiz = raizDaConversa(artifactId);
      const { t } = textos.current;
      const concluida = evento.status === "completed";
      const changes = await Promise.all(evento.changes.map((change) => armazenarDiff(change).catch(() => change)));
      if (registros.has(key)) mensagensStore.set(key, (atuais) => {
        const fechadas = fecharResposta(atuais, resposta, concluida).map((message) =>
          changes.length && message.id === resposta.mensagemId ? { ...message, changes } : message);
        const marco: ChatMessage[] = concluida ? [{
          id: crypto.randomUUID(), threadId: raiz, role: "assistant", text: "",
          contextBoundary: evento.version
            ? { blockId: resposta.runId, kind: "report", label: t("Página atualizada · v{version}", { version: evento.version }) }
            : { blockId: resposta.runId, kind: "new", label: t("A página não mudou") },
        }] : [];
        return atualizarExecucaoThread([...fechadas, ...marco], raiz, resposta.runId, {
          status: evento.status, terminadaEm: Date.now(), erro: evento.error ? textoDoErroAtual(evento.error) : undefined,
        });
      });
      marcarEmCurso(artifactId, null);
      const [proximo, ...resto] = filas.get(artifactId) ?? [];
      filas.set(artifactId, resto);
      if (proximo) await iniciar(artifactId, proximo);
    };
    void ouvirArtifacts((evento) => {
      if (evento.kind === "finished") { void terminar(evento).catch(console.error); return; }
      const resposta = emCurso.get(evento.artifactId);
      if (!resposta || !registros.has(chaveArtifact(evento.artifactId))) return;
      mensagensStore.set(chaveArtifact(evento.artifactId), (atuais) =>
        aplicarEvento(atuais, resposta, evento.event, raizDaConversa(evento.artifactId), textos.current.textoDoAviso));
      anunciar(evento.artifactId, evento.event);
    }).then((unlisten) => { if (vivo) parar = unlisten; else unlisten(); }).catch(console.error);
    return () => { vivo = false; parar?.(); };
  }, []);

  useEffect(() => {
    const timers = new Map<string, ReturnType<typeof setTimeout>>();
    const cancelar = mensagensStore.subscribeAll((key) => {
      if (!key.startsWith(PREFIXO_ARTIFACT) || timers.has(key)) return;
      timers.set(key, setTimeout(() => {
        timers.delete(key);
        const registro = registros.get(key);
        if (registro) void salvarConversa({ ...registro, updatedAt: Date.now() }, mensagensStore.get(key)).catch((falha: unknown) =>
          console.error("agork: falha ao salvar a conversa do artifact", falha));
      }, 1000));
    });
    return () => { cancelar(); for (const timer of timers.values()) clearTimeout(timer); };
  }, []);

  return null;
}
