import { Fragment, memo, useEffect, useLayoutEffect, useMemo, useRef, useState, type ClipboardEvent, type Dispatch, type SetStateAction } from "react";
import {
  ActionIcon,
  Alert,
  Avatar,
  Badge,
  Box,
  Button,
  Divider,
  Group,
  Loader,
  Menu,
  Modal,
  Popover,
  Paper,
  ScrollArea,
  Stack,
  Text,
  Textarea,
  TextInput,
  Tooltip,
  UnstyledButton,
} from "@mantine/core";
import {
  IconArrowsMaximize,
  IconArrowsMinimize,
  IconAt,
  IconCircleCheck,
  IconCheck,
  IconClipboardCheck,
  IconCode,
  IconFile,
  IconFolder,
  IconGitBranch,
  IconListCheck,
  IconLayoutSidebarLeftExpand,
  IconLayoutSidebarRightCollapse,
  IconLayoutSidebarRightExpand,
  IconPaperclip,
  IconPin,
  IconPinFilled,
  IconPlayerPause,
  IconPlayerPlay,
  IconPlayerStop,
  IconPlus,
  IconSend2,
  IconServer,
  IconShieldCheck,
  IconSlash,
  IconCpu,
  IconUser,
  IconX,
  IconTrash,
  IconArrowBackUp,
  IconMessageCircle,
} from "@tabler/icons-react";
import { ToolActivitySequence } from "./ToolActivitySequence";
import { completarEdicoes, marcarEdicoesRevertidas } from "./activity-edits";
import { appendTextPart, appendToolPart } from "./response-parts";
import { RespostaDoAgente } from "./RespostaDoAgente";
import { atualizarExecucaoThread, estadoDaThread, motivoDaThread } from "./estado-thread";
import { EstadoThreadBarra, IconeEstadoThread, rotuloEstadoThread } from "./EstadoThreadBarra";
import { CartaoQualityGate, ThreadQualityStatus } from "./CartaoQualityGate";
import { alvoDaFerramenta, categoriaDaFerramenta, ehAlteracaoDeArquivo, iconeDaCategoria, verboDaFerramenta } from "./ferramentas";
import { hasMarkdownSyntax } from "./composerMarkdown";
import { DevelopmentProgressCard, summarizeLatestDevelopmentBatch } from "./DevelopmentProgressCard";
import {
  analyzeContextUsage,
  buildAllContextsReportPrompt,
  ContextHighConsumptionBanner,
  ContextUsageBar,
  getActiveContextBlock,
  splitIntoContextBlocks,
} from "./ContextUsageBar";
import {
  extrairPlanoPorPassos,
  montarPromptPasso,
  montarPromptPlanejamentoPorPassos,
  type StepPlanExecution,
} from "./step-plan";
import { carregarInboxItems, formatarInboxItemParaAgente } from "./inbox-types";
import { invoke } from "@tauri-apps/api/core";
import { lerImagemDoProjeto, listarDiretorio, restaurarArquivos } from "../api/project";
import { armazenarDiff, carregarDiff } from "../api/messages_db";
import { listarSkills, type SkillInfo } from "../api/skills";
import { cancelarExecucao, cancelarSubagente, decidirPlano, iniciarExecucao, ouvirRunEvent, salvarImagemColada } from "../api/run";
import { lerPerfil } from "../api/settings";
import { FERRAMENTAS, type Agent, type FileChange, type FileEntry, type ProjectInfo, type RunEvent, type WorkflowTask } from "../api/types";
import { lerPermissoesAntigravityAgente, listarAgentes, salvarPermissoesAntigravityAgente } from "../api/agents";
import {
  orchestratorEnqueue,
  orchestratorGetState,
  orchestratorRemoveQueued,
  orchestratorResolveDelegation,
  orchestratorSetStepPlan,
  type OrchestratorStepPlanState,
} from "../api/orchestrator";
import { RealignmentCard } from "./RealignmentCard";
import { lerPadroesAgente } from "../api/settings";
import { AgentAvatarGlyph } from "./agentAvatars";
import { useLanguage, useT, useTextoDoAviso, useTextoDoErro } from "./i18n";
import { useConfirmar } from "./Confirmacao";
import { CodeDiffViewer, type DiffLineComment } from "./CodeDiffViewer";
import { DevChecksModal } from "./DevChecksModal";
import { ImportLocalSessionModal } from "./ImportLocalSessionModal";
import type { TaskWorktreeInfo } from "../api/dev_harness";
import { stopQualityFixes, waitQualityDelivery, continueQualityFix, acceptQualityFix, cancelDeliveryGate, deliveryGeneration, finishDeliveryGate, registerDeliveryGate, getQualityGate, invalidateUnfingerprintedQualityGates, qualityGateRepositories, listenQualityGates, loadQualityPreferences, previewQualityGate, saveQualityPreferences, startQualityGate, cancelQualityGate, type GateRequest } from "../api/quality-gate";
import { getProjectEnvironments, setActiveEnvironment, type ProjectEnvironments } from "../api/vault";
import type { ReactNode } from "react";
import { avatarGuardavel, type ChatMessage, type ToolActivityItem } from "./chat-types";
import { concluirAprovacao, useRunApprovals } from "./run-approvals";
import { consumirDecisaoPassos, iniciarPlanoUmaVez, useStepDecisions } from "./inbox-decisions";
import { definirWorktreeThread, obterWorktreeThread } from "./thread-worktrees";
import { separarLinks, prsDeFerramenta, prsParaMensagem } from "./links";
import { LinkExterno } from "./LinkExterno";
import { CartaoPullRequest, DetectarPullRequests } from "./CartaoPullRequest";

interface Props {
  projetoAtual: ProjectInfo | null;
  chatOnly: boolean;
  chatId?: string | null;
  onUpdateOriginMessages?: (
    origin: { chatOnly: boolean; projectRoot: string | null; chatId: string | null },
    update: SetStateAction<ChatMessage[]>,
  ) => void;
  compact?: boolean;
  disableThreads?: boolean;
  threadViewId?: string | null;
  externalRunning?: boolean;
  extraContext?: string;
  messages: ChatMessage[];
  setMessages: Dispatch<SetStateAction<ChatMessage[]>>;
  hasOlder?: boolean;
  loadingOlder?: boolean;
  onLoadOlder?: () => Promise<void>;
  tasks?: WorkflowTask[];
  keepToolActivityInChat?: boolean;
  splitAberto?: boolean;
  onAlternarSplit?: () => void;
  branchAtual?: string | null;
  onAbrirGit?: () => void;
  sidebarAberta?: boolean;
  onExpandirSidebar?: () => void;
  maximizado?: boolean;
  onAlternarMaximizado?: () => void;
  onFechar?: () => void;
}

interface PedidoEnfileirado {
  request: string;
  selectedAgentId?: string;
  chatOnly: boolean;
  planMode: boolean;
  attachments: string[];
  threadId: string;
  runId: string;
  origin?: { chatOnly: boolean; projectRoot: string | null; chatId: string | null };
  worktreePath?: string | null;
}

function agruparThreads(messages: ChatMessage[]) {
  const threads: { id: string; messages: ChatMessage[] }[] = [];
  const porId = new Map<string, (typeof threads)[number]>();
  for (const [index, message] of messages.entries()) {
    if (message.developmentBatch) {
      const thread = { id: message.id ?? `dev-${index}`, messages: [message] };
      threads.push(thread);
      porId.set(thread.id, thread);
    } else if (message.role === "user" && !message.threadId) {
      const thread = { id: message.id ?? `legacy-${index}`, messages: [message] };
      threads.push(thread);
      porId.set(thread.id, thread);
    } else {
      const id = message.threadId ?? threads.at(-1)?.id;
      if (!id) continue;
      let thread = porId.get(id);
      if (!thread && message.threadId) {
        // A raiz pode estar em uma página anterior do histórico.
        thread = { id, messages: [] };
        threads.push(thread);
        porId.set(id, thread);
      }
      thread?.messages.push(message);
    }
  }
  return threads;
}

function textoVisivelDaMensagem(text: string): string {
  const marcadorAnexos = /\n\n(?:Arquivos anexados|Attached files|Archivos adjuntos):\n/i;
  const indice = text.search(marcadorAnexos);
  return indice < 0 ? text : text.slice(0, indice).trimEnd();
}

function textoVisivelDaResposta(text: string): string {
  const extensaoImagem = String.raw`(?:png|jpe?g|gif|webp|bmp|avif)`;
  const caminhoLocal = String.raw`(?:file:\/\/\/?|\/)`;
  const linkLocalDeImagem = new RegExp(
    String.raw`\[[^\]]*\]\s*\(\s*<?${caminhoLocal}[^)\n>]*\.${extensaoImagem}(?:[?#][^)\n>]*)?>?\s*\)`,
    "gi",
  );
  const caminhoEntreParenteses = new RegExp(
    String.raw`\(\s*<?${caminhoLocal}[^)\n>]*\.${extensaoImagem}(?:[?#][^)\n>]*)?>?\s*\)`,
    "gi",
  );
  const caminhoSolto = new RegExp(
    String.raw`^\s*<?${caminhoLocal}[^\s<>]*\.${extensaoImagem}(?:[?#]\S*)?>?\s*$`,
    "gim",
  );
  return text
    .replace(linkLocalDeImagem, "")
    .replace(caminhoEntreParenteses, "")
    .replace(caminhoSolto, "")
    .replace(/[ \t]+\n/g, "\n")
    .replace(/\n[ \t]*\n(?:[ \t]*\n)+/g, "\n\n")
    .trim();
}

function textoComMencoes(text: string, agents: Agent[], comoBadge = false): ReactNode[] {
  if (agents.length === 0 || !text.includes("@")) return [text];
  const mencoes: { start: number; end: number; agent: Agent }[] = [];
  for (const agent of [...agents].sort((a, b) => b.name.length - a.name.length)) {
    const escapedName = agent.name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    const regex = new RegExp(`(^|[\\s([{"'])@${escapedName}(?=$|[\\s.,!?;:)\\]}"'])`, "gi");
    for (const match of text.matchAll(regex)) {
      const start = (match.index ?? 0) + match[1].length;
      const end = start + match[0].length - match[1].length;
      if (!mencoes.some((mencao) => start < mencao.end && end > mencao.start)) mencoes.push({ start, end, agent });
    }
  }
  mencoes.sort((a, b) => a.start - b.start);
  const partes: ReactNode[] = [];
  let cursor = 0;
  for (const [index, mencao] of mencoes.entries()) {
    if (mencao.start < cursor) continue;
    if (mencao.start > cursor) partes.push(text.slice(cursor, mencao.start));
    const rotulo = `@${text.slice(mencao.start + 1, mencao.end)}`;
    partes.push(
      comoBadge ? (
        <Badge key={`agent-${mencao.start}-${index}`} size="sm" variant="light" color="blue" tt="none" style={{ verticalAlign: "middle" }}>
          {rotulo}
        </Badge>
      ) : (
        <span key={`agent-${mencao.start}-${index}`} className="chat-agent-pill chat-message-agent-pill" title={mencao.agent.name}>
          {rotulo}
        </span>
      ),
    );
    cursor = mencao.end;
  }
  if (cursor < text.length) partes.push(text.slice(cursor));
  return partes;
}

function formatarInline(text: string, temProjeto: boolean, agents: Agent[] = [], streaming = false): ReactNode[] {
  const links: { url: string; texto: string }[] = [];
  const protectedText = separarLinks(text, streaming).map((part) => {
    if (part.tipo === "texto") return part.texto;
    const index = links.push(part) - 1;
    return `\uE000${index}\uE001`;
  }).join("");
  const renderText = (value: string): ReactNode[] => {
    const nodes: ReactNode[] = [];
    let last = 0;
    for (const match of value.matchAll(/\uE000(\d+)\uE001/g)) {
      const index = match.index ?? 0;
      nodes.push(...textoComMencoes(value.slice(last, index), agents, true));
      const link = links[Number(match[1])];
      if (link) nodes.push(<LinkExterno key={index} url={link.url}>{link.texto}</LinkExterno>);
      else nodes.push(match[0]);
      last = index + match[0].length;
    }
    nodes.push(...textoComMencoes(value.slice(last), agents, true));
    return nodes;
  };
  // Capture links even when the model inserts spaces inside `file://` or the path.
  const partes = protectedText.split(/(!?\[[^\]]*\]\([^\n]*?\)|`[^`]+`|\*\*[^*]+\*\*|__[^_]+__|~~[^~]+~~|\*[^*]+\*|_[^_]+_|\[[^\]]+\]\([^)]+\))/gi);
  return partes.map((part, index) => {
    const image = part.match(/^!?\[([^\]]*)\]\((.*?)(?:\s+"[^"]*")?\)$/s);
    if (image) {
      // Markdown usa <...> para delimitar destinos locais com espaços; remove os delimitadores
      // antes de validar a extensão e carregar a imagem sem exibir o link bruto.
      const source = image[2].trim().replace(/^<([\s\S]*)>$/, "$1");
      const isImageSyntax = part.startsWith("!");
      const hasImageExtension = /\.(?:png|jpe?g|gif|webp|bmp|avif)(?:[?#].*)?$/i.test(source.replace(/\s+/g, ""));
      if ((/^https?:\/\//i.test(source) && (isImageSyntax || hasImageExtension)) || /^data:image\//i.test(source)) {
        return <img key={index} className="chat-image" src={source} alt={image[1]} loading="lazy" />;
      }
      const compactSource = source.replace(/\s+/g, "");
      const fileUrl = /^file/i.test(compactSource)
        ? compactSource
        : source.replace(/\s*\/\s*/g, "/");
      if (/^file:\/\//i.test(fileUrl) && /\.(?:png|jpe?g|gif|webp|bmp|avif)(?:[?#].*)?$/i.test(fileUrl)) {
        try { return <ImagemExterna key={index} source={decodeURIComponent(new URL(fileUrl).pathname)} alt={image[1]} />; } catch { return <span key={index}>{part}</span>; }
      }
      if (/^(?:\/|~\/)/.test(fileUrl) && /\.(?:png|jpe?g|gif|webp|bmp|avif)(?:[?#].*)?$/i.test(fileUrl)) {
        const path = fileUrl.startsWith("~/") ? fileUrl.slice(2) : fileUrl;
        return <ImagemExterna key={index} source={path} alt={image[1]} />;
      }
      if (temProjeto && /^(?:\.{1,2}\/)?[^:]+\.(?:png|jpe?g|gif|webp|bmp|avif)(?:[?#].*)?$/i.test(fileUrl)) {
        return <ImagemDoProjeto key={index} path={fileUrl.replace(/^\.\//, "").replace(/[?#].*$/, "")} />;
      }
    }
    if (part.startsWith("`") && part.endsWith("`")) {
      const inner = part.slice(1, -1);
      if (agents.some((agent) => `@${agent.name}`.toLowerCase() === inner.trim().toLowerCase())) {
        return <Fragment key={index}>{textoComMencoes(inner, agents, true)}</Fragment>;
      }
      return <code key={index}>{renderText(inner)}</code>;
    }
    if ((part.startsWith("**") && part.endsWith("**")) || (part.startsWith("__") && part.endsWith("__"))) return <strong key={index}>{renderText(part.slice(2, -2))}</strong>;
    if (part.startsWith("~~") && part.endsWith("~~")) return <del key={index}>{part.slice(2, -2)}</del>;
    if ((part.startsWith("*") && part.endsWith("*")) || (part.startsWith("_") && part.endsWith("_"))) return <em key={index}>{renderText(part.slice(1, -1))}</em>;
    const link = part.match(/^\[([^\]]+)\]\(([^)]+)\)$/);
    if (link) {
      if (/^file:\/\//i.test(link[2]) && /\.(png|jpe?g|gif|webp|bmp|avif)(?:\?.*)?$/i.test(link[2])) {
        try { return <ImagemExterna key={index} source={decodeURIComponent(new URL(link[2]).pathname)} alt={link[1]} />; } catch { return link[1]; }
      }
      const href = link[2].trim();
      const allowedExternal = /^(https?:\/\/|mailto:)/i.test(href);
      if (allowedExternal) {
        return <LinkExterno key={index} url={href}>{link[1]}</LinkExterno>;
      }
      const allowedLocal = /^(file:\/\/|\/|\.\.?\/|[a-zA-Z0-9._-]+\/)/i.test(href);
      if (allowedLocal) {
        return (
          <a
            key={index}
            href="#"
            title={href}
            onClick={(event) => {
              event.preventDefault();
              void invoke("open_local_path", { path: href }).catch(() => {});
            }}
          >
            {link[1]}
          </a>
        );
      }
      return part;
    }
    return <Fragment key={index}>{renderText(part)}</Fragment>;
  });
}

function ImagemExterna({ source, alt }: { source: string; alt: string }) {
  return <ImagemCarregavel source={source} alt={alt} escopo="externa" />;
}

function ImagemCarregavel({ source, alt, escopo, miniatura = false, tamanho }: { source: string; alt: string; escopo: "externa" | "projeto"; miniatura?: boolean; tamanho?: number }) {
  const t = useT();
  const [imagem, setImagem] = useState<string | null>(null);
  const [erroImagem, setErroImagem] = useState(false);
  const [tentativaImagem, setTentativaImagem] = useState(0);
  useEffect(() => {
    let active = true;
    let objectUrl: string | null = null;
    const extension = source.split(".").pop()?.toLowerCase();
    const mime = ({ png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg", gif: "image/gif", webp: "image/webp", bmp: "image/bmp", avif: "image/avif" } as Record<string, string>)[extension ?? ""];
    let timer: ReturnType<typeof setTimeout> | undefined;
    let tentativas = 0;
    setImagem(null);
    setErroImagem(false);
    const carregar = async () => {
      while (active && tentativas < 40) {
        tentativas += 1;
        try {
          const bytes = escopo === "projeto"
          ? source.startsWith("/") || /^[A-Za-z]:\\/.test(source)
            ? await invoke<number[]>("read_chat_image", { path: source })
          : await lerImagemDoProjeto(source)
          : await invoke<number[]>("read_chat_image", { path: source });
          if (!active || !mime) return;
          objectUrl = URL.createObjectURL(new Blob([Uint8Array.from(bytes)], { type: mime }));
          setImagem(objectUrl);
          return;
        } catch {
          if (tentativas >= 40) break;
          await new Promise<void>((resolve) => { timer = setTimeout(resolve, 750); });
        }
      }
      if (active) setErroImagem(true);
    };
    void carregar();
    return () => { active = false; if (timer) clearTimeout(timer); if (objectUrl) URL.revokeObjectURL(objectUrl); };
  }, [source, escopo, tentativaImagem]);
  return imagem
    ? <ImagemVisualizavel src={imagem} alt={alt} miniatura={miniatura} tamanho={tamanho} />
    : <span className="chat-image-status" role="status">
        {erroImagem ? <><Text size="xs">{t("Não foi possível carregar a imagem.")}</Text><Button size="compact-xs" variant="subtle" onClick={() => setTentativaImagem((valor) => valor + 1)}>{t("Tentar novamente")}</Button></> : <><Loader size={16} /><Text size="xs">{t("Carregando imagem…")}</Text></>}
      </span>;
}

function ImagemVisualizavel({ src, alt, miniatura = false, tamanho }: { src: string; alt: string; miniatura?: boolean; tamanho?: number }) {
  const t = useT();
  const [aberta, setAberta] = useState(false);
  return <>
    <UnstyledButton className="chat-image-button" aria-label={t("Abrir imagem em tela cheia: {alt}", { alt })} onClick={() => setAberta(true)}>
      <img className={miniatura ? "chat-image chat-image--thumbnail" : tamanho ? "chat-image chat-image--activity" : "chat-image"} style={tamanho ? { width: tamanho, height: tamanho } : undefined} src={src} alt={alt} />
    </UnstyledButton>
    <Modal opened={aberta} onClose={() => setAberta(false)} title={alt} size="90vw" centered radius="md" padding="md">
      <img className="chat-image-fullscreen" src={src} alt={alt} />
    </Modal>
  </>;
}

function MiniaturaAnexo({ path, tamanho = 120, projeto = false }: { path: string; tamanho?: number; projeto?: boolean }) {
  const t = useT();
  // Anexo colado num projeto volta como caminho relativo (`attachments/...`), que só o projeto resolve.
  const absoluto = path.startsWith("/") || /^[A-Za-z]:\\/.test(path);
  return <ImagemCarregavel source={path} alt={path.split(/[\\/]/).at(-1) ?? t("Imagem anexada")} escopo={projeto || !absoluto ? "projeto" : "externa"} miniatura={tamanho === 120} tamanho={tamanho} />;
}

const ElapsedTimer = memo(function ElapsedTimer({ running, resetKey, startedAt, finishedAt }: {
  running: boolean; resetKey: string | null; startedAt?: number; finishedAt?: number;
}) {
  const [elapsedSeconds, setElapsedSeconds] = useState(0);
  useEffect(() => {
    if (!running) {
      setElapsedSeconds(0);
      return;
    }
    const started = startedAt ?? Date.now();
    setElapsedSeconds(0);
    const interval = window.setInterval(() => {
      setElapsedSeconds(Math.floor((Date.now() - started) / 1000));
    }, 1000);
    return () => window.clearInterval(interval);
  }, [running, resetKey, startedAt]);
  const seconds = startedAt && finishedAt ? Math.max(0, Math.floor((finishedAt - startedAt) / 1000)) : elapsedSeconds;
  if (seconds <= 0) return null;
  return (
    <Text size="xs" c="dimmed" style={{ fontVariantNumeric: "tabular-nums" }}>
      {seconds >= 60
        ? `${Math.floor(seconds / 60)}m ${String(seconds % 60).padStart(2, "0")}s`
        : `${seconds}s`}
    </Text>
  );
});

const TextoFormatado = memo(function TextoFormatado({ text, temProjeto, agents = [], streaming = false }: { text: string; temProjeto: boolean; agents?: Agent[]; streaming?: boolean }) {
  const linhas = textoVisivelDaResposta(text).replace(/\r\n?/g, "\n").split("\n");
  const ehSeparadorTabela = (linha: string) =>
    /^\s*\|?\s*:?-{2,}:?\s*(?:\|\s*:?-{2,}:?\s*)+\|?\s*$/.test(linha)
    || /^\s*\|\s*:?-{2,}:?\s*\|\s*$/.test(linha);
  const ehInicioTabela = (i: number) =>
    i + 1 < linhas.length && linhas[i].includes("|") && ehSeparadorTabela(linhas[i + 1]);
  const blocos: ReactNode[] = [];
  let index = 0;
  while (index < linhas.length) {
    const line = linhas[index];
    const fence = line.match(/^\s*```([^`]*)$/);
    if (fence) {
      const code: string[] = [];
      index += 1;
      while (index < linhas.length && !/^\s*```\s*$/.test(linhas[index])) code.push(linhas[index++]);
      if (index < linhas.length) index += 1;
      blocos.push(<pre key={`code-${index}`}><code>{code.join("\n")}</code></pre>);
      continue;
    }
    const heading = line.match(/^\s{0,3}(#{1,6})\s+(.+)$/);
    if (heading) {
      const level = Math.min(heading[1].length, 4);
      const content = formatarInline(heading[2], temProjeto, agents, streaming && index === linhas.length - 1);
      if (level === 1) blocos.push(<h2 key={index}>{content}</h2>);
      else if (level === 2) blocos.push(<h3 key={index}>{content}</h3>);
      else if (level === 3) blocos.push(<h4 key={index}>{content}</h4>);
      else blocos.push(<h5 key={index}>{content}</h5>);
      index += 1;
      continue;
    }
    if (/^\s*([-*_])\1\1+\s*$/.test(line)) {
      blocos.push(<hr key={index} />);
      index += 1;
      continue;
    }
    if (/^\s*>/.test(line)) {
      const quote: string[] = [];
      while (index < linhas.length && /^\s*>/.test(linhas[index])) quote.push(linhas[index++].replace(/^\s*>\s?/, ""));
      blocos.push(<blockquote key={`quote-${index}`}>{quote.map((value, i) => <Fragment key={i}>{formatarInline(value, temProjeto, agents)}{i < quote.length - 1 && <br />}</Fragment>)}</blockquote>);
      continue;
    }
    if (ehInicioTabela(index)) {
      const cells = (value: string) => value.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map((cell) => cell.trim());
      const headers = cells(line);
      index += 2;
      const rows: string[][] = [];
      while (index < linhas.length && linhas[index].trim() && linhas[index].includes("|")) rows.push(cells(linhas[index++]));
      blocos.push(<Box className="chat-table-wrap" key={`table-${index}`}><table><thead><tr>{headers.map((cell, i) => <th key={i}>{formatarInline(cell, temProjeto, agents)}</th>)}</tr></thead><tbody>{rows.map((row, rowIndex) => <tr key={rowIndex}>{headers.map((_, i) => <td key={i}>{formatarInline(row[i] ?? "", temProjeto, agents)}</td>)}</tr>)}</tbody></table></Box>);
      continue;
    }
    const parseListLine = (raw: string): { indent: number; ordered: boolean; text: string } | null => {
      const mUnordered = raw.match(/^([ \t]*)[-*+]\s+(.+)$/);
      if (mUnordered) {
        const indent = mUnordered[1].replace(/\t/g, "  ").length;
        return { indent, ordered: false, text: mUnordered[2] };
      }
      const mOrdered = raw.match(/^([ \t]*)\d+[.)]\s+(.+)$/);
      if (mOrdered) {
        const indent = mOrdered[1].replace(/\t/g, "  ").length;
        return { indent, ordered: true, text: mOrdered[2] };
      }
      return null;
    };
    const firstList = parseListLine(line);
    if (firstList) {
      interface ListNode { indent: number; ordered: boolean; text: string; children: ListNode[] }
      const rawItems: ListNode[] = [];
      while (index < linhas.length) {
        const parsed = parseListLine(linhas[index]);
        if (!parsed) break;
        rawItems.push({ ...parsed, children: [] });
        index += 1;
        while (index < linhas.length && /^\s{2,}\S/.test(linhas[index]) && !parseListLine(linhas[index])) {
          rawItems[rawItems.length - 1].text += ` ${linhas[index].trim()}`;
          index += 1;
        }
      }
      const roots: ListNode[] = [];
      const stack: ListNode[] = [];
      for (const item of rawItems) {
        while (stack.length > 0 && stack[stack.length - 1].indent >= item.indent) {
          stack.pop();
        }
        if (stack.length === 0) {
          roots.push(item);
        } else {
          stack[stack.length - 1].children.push(item);
        }
        stack.push(item);
      }
      const renderNodes = (nodes: ListNode[], keyPrefix: string): ReactNode => {
        if (nodes.length === 0) return null;
        const isOrdered = nodes[0].ordered;
        const children = nodes.map((node, i) => (
          <li key={`${keyPrefix}-${i}`}>
            {formatarInline(node.text, temProjeto, agents)}
            {node.children.length > 0 && renderNodes(node.children, `${keyPrefix}-${i}`)}
          </li>
        ));
        return isOrdered ? <ol key={keyPrefix}>{children}</ol> : <ul key={keyPrefix}>{children}</ul>;
      };
      blocos.push(renderNodes(roots, `list-${index}`));
      continue;
    }
    if (!line.trim()) { index += 1; continue; }
    const paragraph: string[] = [];
    // Tabelas válidas já foram tratadas acima. Uma barra vertical em texto comum não
    // pode interromper o parágrafo, senão o loop não avança e trava a janela.
    while (index < linhas.length && linhas[index].trim() && !ehInicioTabela(index) && !/^\s*(#{1,6}\s|```|>|[-*+]\s+|\d+[.)]\s+)/.test(linhas[index])) paragraph.push(linhas[index++]);
    const partesDoParagrafo = paragraph.map((value) => value.replace(/(?: {2,}|\\)$/, ""));
    blocos.push(<p key={`p-${index}`}>{partesDoParagrafo.map((parte, i) => <Fragment key={i}>{formatarInline(parte, temProjeto, agents, streaming && index === linhas.length && i === partesDoParagrafo.length - 1)}{i < partesDoParagrafo.length - 1 && <br />}</Fragment>)}</p>);
  }
  return <div className="chat-formatted">{blocos}</div>;
});

export function VisualizadorMarkdown({ text, temProjeto = true }: { text: string; temProjeto?: boolean }) {
  return <TextoFormatado text={text} temProjeto={temProjeto} />;
}

function ImagemDoProjeto({ path }: { path: string }) {
  return <ImagemCarregavel source={path} alt={path} escopo="projeto" />;
}

function linhasDoDiff(original: string | null, atualizado: string | null): { tipo: "igual" | "removida" | "adicionada"; texto: string }[] {
  const antes = original ? original.split("\n") : [];
  const depois = atualizado ? atualizado.split("\n") : [];
  if (antes.length > 900 || depois.length > 900) {
    return [...antes.map((texto) => ({ tipo: "removida" as const, texto })), ...depois.map((texto) => ({ tipo: "adicionada" as const, texto }))];
  }
  const tabela = Array.from({ length: antes.length + 1 }, () => new Uint16Array(depois.length + 1));
  for (let i = antes.length - 1; i >= 0; i -= 1) for (let j = depois.length - 1; j >= 0; j -= 1) {
    tabela[i][j] = antes[i] === depois[j] ? tabela[i + 1][j + 1] + 1 : Math.max(tabela[i + 1][j], tabela[i][j + 1]);
  }
  const resultado: { tipo: "igual" | "removida" | "adicionada"; texto: string }[] = [];
  let i = 0; let j = 0;
  while (i < antes.length || j < depois.length) {
    if (i < antes.length && j < depois.length && antes[i] === depois[j]) resultado.push({ tipo: "igual", texto: antes[i++] }), j++;
    else if (i < antes.length && (j === depois.length || tabela[i + 1][j] >= tabela[i][j + 1])) resultado.push({ tipo: "removida", texto: antes[i++] });
    else resultado.push({ tipo: "adicionada", texto: depois[j++] });
  }
  return resultado;
}

const CHANGES_PREVIEW_LIMIT = 3;

function ChangesCard({
  changes,
  onUndo,
  onUndoFile,
  onCommentLine,
}: {
  changes: FileChange[];
  onUndo: () => Promise<void>;
  onUndoFile: (change: FileChange) => Promise<void>;
  onCommentLine?: (payload: DiffLineComment) => void;
}) {
  const t = useT();
  const [selected, setSelected] = useState<FileChange | null>(null);
  const [undoing, setUndoing] = useState(false);
  const [undoingPath, setUndoingPath] = useState<string | null>(null);
  const [expanded, setExpanded] = useState(false);
  const [diffError, setDiffError] = useState(false);
  const [loadingDiff, setLoadingDiff] = useState(false);
  const visibleChanges = expanded ? changes : changes.slice(0, CHANGES_PREVIEW_LIMIT);
  const hiddenCount = changes.length - visibleChanges.length;
  const additions = changes.reduce((sum, change) => sum + change.additions, 0);
  const deletions = changes.reduce((sum, change) => sum + change.deletions, 0);
  const undo = async () => { setUndoing(true); try { await onUndo(); } finally { setUndoing(false); } };
  const undoOne = async (change: FileChange) => {
    setUndoingPath(change.path);
    try {
      await onUndoFile(change);
      if (selected?.path === change.path) setSelected(null);
    } finally {
      setUndoingPath(null);
    }
  };
  const openDiff = async (change: FileChange | undefined) => {
    if (!change || loadingDiff) return;
    setLoadingDiff(true);
    setDiffError(false);
    try {
      setSelected(await carregarDiff(change));
    } catch {
      setDiffError(true);
    } finally {
      setLoadingDiff(false);
    }
  };
  return (
    <Paper className="chat-changes" withBorder radius="md" mt="sm">
      <Group justify="space-between" px="md" py="xs" wrap="nowrap">
        <Text size="sm" fw={500}>{t("Edited {count} files", { count: changes.length })}</Text>
        <UnstyledButton
          onClick={() => void undo()}
          disabled={undoing || changes.some((change) => change.diffAvailable === false || change.redacted)}
          style={{
            opacity: undoing || changes.some((change) => change.diffAvailable === false || change.redacted) ? 0.45 : 1,
            cursor: undoing || changes.some((change) => change.diffAvailable === false || change.redacted) ? "default" : "pointer",
          }}
        >
          <Text size="sm" c="dimmed" fw={500}>{t("Undo")}</Text>
        </UnstyledButton>
      </Group>
      <Divider />
      <Stack gap={2} px="md" py="xs">
        {diffError && <Alert color="red">{t("Could not load the diff.")}</Alert>}
        <ScrollArea.Autosize mah={260} type="auto">
          <Stack gap={6}>
            {visibleChanges.map((change) => {
              const fileName = change.path.split("/").pop() || change.path;
              return (
                <UnstyledButton
                  key={change.path}
                  onClick={() => void openDiff(change)}
                  title={change.path}
                  style={{
                    width: "100%",
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    gap: 12,
                    padding: "2px 0",
                    cursor: "pointer",
                  }}
                >
                  <Group gap={8} wrap="nowrap" style={{ minWidth: 0, flex: 1 }}>
                    <IconCode size={14} stroke={1.7} color="var(--mantine-color-dimmed)" style={{ flexShrink: 0 }} />
                    <Text size="sm" truncate>{fileName}</Text>
                  </Group>
                  <Group gap={8} wrap="nowrap" style={{ flexShrink: 0, fontVariantNumeric: "tabular-nums" }}>
                    {change.additions > 0 && <Text size="sm" c="green.7">+{change.additions}</Text>}
                    {change.deletions > 0 && <Text size="sm" c="red.7">-{change.deletions}</Text>}
                  </Group>
                </UnstyledButton>
              );
            })}
          </Stack>
        </ScrollArea.Autosize>
        {changes.length > CHANGES_PREVIEW_LIMIT && (
          <UnstyledButton
            onClick={() => setExpanded((open) => !open)}
            pl={22}
            py={4}
            style={{ width: "100%", textAlign: "left", cursor: "pointer" }}
          >
            <Text size="sm" c="dimmed">
              {expanded ? t("Show fewer files") : t("Show {count} more files", { count: hiddenCount })}
            </Text>
          </UnstyledButton>
        )}
        <UnstyledButton
          onClick={() => void openDiff(changes[0])}
          pt={4}
          style={{ display: "inline-flex", alignItems: "center", gap: 10, cursor: "pointer" }}
        >
          <Text size="sm" fw={500}>{t("View changes")}</Text>
          <Group gap={8} wrap="nowrap" style={{ fontVariantNumeric: "tabular-nums" }}>
            <Text size="sm" c="green.7">+{additions}</Text>
            <Text size="sm" c="red.7">-{deletions}</Text>
          </Group>
        </UnstyledButton>
      </Stack>
      <Modal
        opened={selected !== null}
        onClose={() => setSelected(null)}
        title={
          selected ? (
            <Group gap="sm" wrap="nowrap">
              <Text size="sm" fw={600} truncate>{selected.path}</Text>
              <Button
                size="compact-xs"
                variant="light"
                color="gray"
                leftSection={<IconArrowBackUp size={13} />}
                loading={undoingPath === selected.path}
                disabled={selected.diffAvailable === false || selected.redacted || undoing}
                onClick={() => void undoOne(selected)}
              >
                {t("Reverter arquivo")}
              </Button>
            </Group>
          ) : undefined
        }
        size="90vw"
        centered
      >
        {selected && (selected.diffAvailable === false
          ? <Text size="sm" c="dimmed">{t("Diff is available until this chat is closed.")}</Text>
          : (
            <CodeDiffViewer
              path={selected.path}
              original={selected.original}
              updated={selected.updated}
              onCommentLine={
                onCommentLine
                  ? (payload) => {
                      setSelected(null);
                      onCommentLine(payload);
                    }
                  : undefined
              }
            />
          ))}
      </Modal>
    </Paper>
  );
}

function usuarioPediuThread(texto: string): boolean {
  return /\b(criar|crie|nova|abrir|abra)\s+(uma\s+)?thread\b|^\/thread\b/i.test(texto.trim());
}

interface AtividadeThreadSnapshot {
  atividade: { titulo: string; detalhe?: string; toolName?: string } | null;
  arquivos: string[];
}

const atividadePorThread = new Map<string, AtividadeThreadSnapshot>();

const ChatMessageRow = memo(function ChatMessageRow({
  id,
  role,
  children,
}: {
  id: string;
  role: ChatMessage["role"];
  children: ReactNode;
}) {
  return (
    <Paper component="blockquote" id={id} className={`chat-message chat-message--${role}`}>
      {children}
    </Paper>
  );
});

export function ChatCentral({ projetoAtual, chatOnly, chatId = null, onUpdateOriginMessages, compact = false, disableThreads = false, threadViewId = null, externalRunning = false, extraContext = "", messages, setMessages, hasOlder, loadingOlder, onLoadOlder, tasks = [], keepToolActivityInChat = true, splitAberto = false, onAlternarSplit, branchAtual = null, onAbrirGit, sidebarAberta = true, onExpandirSidebar, maximizado = false, onAlternarMaximizado, onFechar }: Props) {
  const [pullHosts, setPullHosts] = useState<string[]>([]);
  useEffect(() => {
    let live = true;
    setPullHosts([]);
    if (projetoAtual?.root && !chatOnly) void invoke<string[]>("github_project_pull_hosts")
      .then((hosts) => { if (live) setPullHosts(hosts); }).catch(() => {});
    return () => { live = false; };
  }, [projetoAtual?.root, chatOnly]);
  const t = useT();
  const confirmar = useConfirmar();
  const idioma = useLanguage();
  const textoDoErro = useTextoDoErro();
  // O ouvinte de eventos da execução é registrado uma vez; lê o tradutor atual por aqui.
  const tAtual = useRef(t);
  tAtual.current = t;
  const textoDoErroAtual = useRef(textoDoErro);
  textoDoErroAtual.current = textoDoErro;
  const textoDoAviso = useTextoDoAviso();
  const textoDoAvisoAtual = useRef(textoDoAviso);
  textoDoAvisoAtual.current = textoDoAviso;
  const draftRef = useRef("");
  const [hasDraft, setHasDraft] = useState(false);
  const [token, setToken] = useState<{ trigger: string; query: string } | null>(null);
  const [composerRevision, setComposerRevision] = useState(0);
  const [files, setFiles] = useState<string[]>([]);
  const [projectFiles, setProjectFiles] = useState<FileEntry[]>([]);
  const [skills, setSkills] = useState<SkillInfo[]>([]);
  const [agents, setAgents] = useState<Agent[]>([]);
  const [defaultChatAgentId, setDefaultChatAgentId] = useState<string | null>(null);
  const [selectedAgentId, setSelectedAgentId] = useState<string | null>(null);
  const [activeChatAgentId, setActiveChatAgentId] = useState<string | null>(null);
  const [threadAbertaId, setThreadAbertaId] = useState<string | null>(null);
  const [threadRespostaId, setThreadRespostaId] = useState<string | null>(null);
  const [contextAlertDismissedKey, setContextAlertDismissedKey] = useState<string | null>(null);
  const [visibleHistoryCount, setVisibleHistoryCount] = useState(40);

  useEffect(() => {
    setVisibleHistoryCount(40);
  }, [projetoAtual?.root, chatId, chatOnly, threadViewId]);
  const [atividadeAberta, setAtividadeAberta] = useState(false);
  const [imagemAtividade, setImagemAtividade] = useState<string | null>(null);
  const threadEmExecucao = useRef<string | null>(null);
  const runEmExecucao = useRef<string | null>(null);
  const chatOnlyExecucao = useRef(false);
  const [running, setRunning] = useState(externalRunning);
  const [atividadeExecucao, setAtividadeExecucao] = useState<{ titulo: string; detalhe?: string; toolName?: string } | null>(() => {
    if (threadViewId) {
      const snapshot = atividadePorThread.get(threadViewId);
      if (snapshot?.atividade) return snapshot.atividade;
    }
    return externalRunning ? { titulo: t("Agente trabalhando…") } : null;
  });
  const [arquivosEmEdicao, setArquivosEmEdicao] = useState<string[]>(() =>
    threadViewId ? (atividadePorThread.get(threadViewId)?.arquivos ?? []) : []
  );
  const [subagentesAtivos, setSubagentesAtivos] = useState<Array<{ subagentRunId: string; agentId: string; agentName: string; task: string; status: "running" | "completed" | "failed" | "cancelled" }>>([]);
  const [eventsReady, setEventsReady] = useState(false);
  const [profile, setProfile] = useState<{ name: string; avatar: string }>({ name: "", avatar: "" });
  const [error, setError] = useState<string | null>(null);
  const [suggestion, setSuggestion] = useState<"file" | "skill" | null>(null);
  const [suggestionIndex, setSuggestionIndex] = useState(0);
  const aprovacoes = useRunApprovals();
  const aprovacao = aprovacoes.find((item) => item.kind === "plan" && (
    threadViewId ? item.threadId === threadViewId
      : Boolean(item.threadId && messages.some((message) => message.id === item.threadId || message.threadId === item.threadId))
  ));
  const pendingPlan = aprovacao?.plan ?? null;
  const pendingApprovalRunId = aprovacao?.runId ?? null;
  const pendingApprovalThreadId = aprovacao?.threadId ?? null;
  const [showRejectInput, setShowRejectInput] = useState(false);
  const pendingStepApproval = Boolean(aprovacao?.stepApproval);
  const pendingApprovalId = aprovacao?.approvalId ?? null;
  const [feedback, setFeedback] = useState("");
  const [deciding, setDeciding] = useState(false);
  const [modoPorPassos, setModoPorPassos] = useState(false);
  const [modoPlano, setModoPlano] = useState(false);
  const [stepPlan, setStepPlan] = useState<StepPlanExecution | null>(null);
  const decisoesPassos = useStepDecisions();
  const stepPlanRef = useRef<StepPlanExecution | null>(null);
  stepPlanRef.current = stepPlan;
  const planningRunIdRef = useRef<{ runId: string; planThreadId: string; originalRequest: string; selectedAgentId?: string; attachments: string[] } | null>(null);
  const activeStepRunRef = useRef<{ runId: string; stepIndex: number; stepThreadId: string } | null>(null);
  const executarProximoPassoRef = useRef<(plan: StepPlanExecution, stepIndex: number) => void>(() => {});
  const [taskFormOpen, setTaskFormOpen] = useState(false);
  const [importSessionOpen, setImportSessionOpen] = useState(false);
  const [devChecksOpen, setDevChecksOpen] = useState(false);
  useEffect(() => {
    const open = () => setDevChecksOpen(true);
    window.addEventListener("agork:open-quality", open);
    return () => window.removeEventListener("agork:open-quality", open);
  }, []);
  const [activeWorktree, setActiveWorktree] = useState<TaskWorktreeInfo | null>(null);
  const activeWorktreeRef = useRef<TaskWorktreeInfo | null>(null);
  activeWorktreeRef.current = activeWorktree;
  const threadWorktreeId = threadViewId ?? threadRespostaId ?? threadAbertaId;
  useEffect(() => {
    setActiveWorktree(projetoAtual?.root && threadWorktreeId
      ? obterWorktreeThread(projetoAtual.root, threadWorktreeId) : null);
  }, [projetoAtual?.root, threadWorktreeId]);
  const selecionarWorktree = (worktree: TaskWorktreeInfo | null) => {
    setActiveWorktree(worktree);
    if (projetoAtual?.root && threadWorktreeId) definirWorktreeThread(projetoAtual.root, threadWorktreeId, worktree);
  };
  const [projectEnvs, setProjectEnvs] = useState<ProjectEnvironments | null>(null);

  useEffect(() => {
    if (chatOnly || !projetoAtual?.root) {
      setProjectEnvs(null);
      return;
    }
    let ativo = true;
    const carregarEnvs = () => {
      getProjectEnvironments(projetoAtual.root)
        .then((envs) => {
          if (ativo) setProjectEnvs(envs);
        })
        .catch(() => {
          if (ativo) setProjectEnvs(null);
        });
    };
    carregarEnvs();
    window.addEventListener("agork:environments-changed", carregarEnvs);
    window.addEventListener("agork:agents-updated", carregarEnvs);
    return () => {
      ativo = false;
      window.removeEventListener("agork:environments-changed", carregarEnvs);
      window.removeEventListener("agork:agents-updated", carregarEnvs);
    };
  }, [chatOnly, projetoAtual?.root]);
  const [taskTitle, setTaskTitle] = useState("");
  const [taskGoal, setTaskGoal] = useState("");
  const [taskDoneWhen, setTaskDoneWhen] = useState("");
  const imagensAntesDaExecucao = useRef<{ root: string; paths: Set<string>; chatOnly: boolean; threadId: string | null; runId: string } | null>(null);
  const filaExecucao = useRef<PedidoEnfileirado[]>([]);
  const [queuedMessages, setQueuedMessages] = useState<Array<{ runId: string; preview: string; agentName?: string }>>([]);
  const orchestratorScope = chatOnly ? `chat:${chatId ?? "default"}` : (projetoAtual?.root ?? "global");
  const orchestratorScopeRef = useRef(orchestratorScope);
  orchestratorScopeRef.current = orchestratorScope;
  const orchestratorHydratedScopeRef = useRef<string | null>(null);

  useEffect(() => {
    let ativo = true;
    orchestratorHydratedScopeRef.current = null;
    void orchestratorGetState(orchestratorScope)
      .then((state) => {
        if (!ativo) return;
        orchestratorHydratedScopeRef.current = orchestratorScope;
        if (state.queue.length > 0 && filaExecucao.current.length === 0) {
          filaExecucao.current = state.queue.map((item) => ({
            request: item.prompt,
            selectedAgentId: item.selectedAgentId ?? undefined,
            chatOnly: item.chatOnly,
            planMode: item.planMode,
            attachments: item.attachments ?? [],
            threadId: item.threadId ?? "",
            runId: item.id,
            origin: {
              chatOnly: item.chatOnly,
              projectRoot: item.originProjectRoot ?? (item.chatOnly ? null : (projetoAtualRef.current?.root ?? null)),
              chatId: item.originChatId ?? (item.chatOnly ? (chatIdAtualRef.current ?? null) : null),
            },
          }));
          sincronizarFilaVisivel();
        }
        if (state.activeStepPlan && !stepPlanRef.current) {
          const restored = state.activeStepPlan;
          const stepThreadIds: Record<string, string> = {};
          const completedStepIds: string[] = [];
          const steps = restored.steps.map((s) => {
            const stepId = `step-${s.index + 1}`;
            if (s.threadId) stepThreadIds[stepId] = s.threadId;
            if (s.status === "done") completedStepIds.push(stepId);
            return {
              id: stepId,
              title: s.title,
              prompt: s.prompt || s.description,
            };
          });
          setStepPlan({
            planThreadId: restored.planThreadId,
            originalRequest: restored.originalRequest,
            summary: "",
            selectedAgentId: restored.selectedAgentId ?? undefined,
            attachments: restored.attachments ?? [],
            steps,
            currentIndex: restored.currentIndex,
            status: restored.status === "draft" ? "awaiting_approval" : restored.status,
            stepThreadIds,
            completedStepIds,
            changedFiles: [],
          });
        }
      })
      .catch(() => {
        if (ativo) orchestratorHydratedScopeRef.current = orchestratorScope;
      });
    return () => {
      ativo = false;
    };
  }, [orchestratorScope]);

  useEffect(() => {
    if (orchestratorHydratedScopeRef.current !== orchestratorScope) return;
    const payload: OrchestratorStepPlanState | null = stepPlan
      ? {
          planThreadId: stepPlan.planThreadId,
          originalRequest: stepPlan.originalRequest,
          selectedAgentId: stepPlan.selectedAgentId ?? null,
          attachments: stepPlan.attachments,
          steps: stepPlan.steps.map((s, index) => ({
            index,
            title: s.title,
            description: s.prompt,
            prompt: s.prompt,
            acceptance: [],
            pauseAfter: false,
            threadId: stepPlan.stepThreadIds[s.id] ?? null,
            status: stepPlan.completedStepIds.includes(s.id)
              ? "done"
              : index === stepPlan.currentIndex && stepPlan.status === "running"
                ? "running"
                : "pending",
          })),
          currentIndex: stepPlan.currentIndex,
          status: stepPlan.status,
          pausedAfterIndex: null,
        }
      : null;
    void orchestratorSetStepPlan(orchestratorScope, payload).catch(() => {});
  }, [orchestratorScope, stepPlan]);
  const sincronizarFilaVisivel = () => {
    setQueuedMessages(
      filaExecucao.current.map((item) => {
        const agent = item.selectedAgentId
          ? agentesAtuais.current.find((a) => a.id === item.selectedAgentId)
          : undefined;
        const firstLine = item.request.trim().split(/\r?\n/, 1)[0] ?? "";
        return {
          runId: item.runId,
          preview: firstLine.length > 90 ? `${firstLine.slice(0, 90)}…` : firstLine,
          agentName: agent?.name,
        };
      }),
    );
  };
  const enfileirarPedido = (pedido: PedidoEnfileirado) => {
    const comOrigem: PedidoEnfileirado = pedido.origin
      ? pedido
      : {
          ...pedido,
          origin: {
            chatOnly: pedido.chatOnly,
            projectRoot: pedido.chatOnly ? null : (projetoAtualRef.current?.root ?? null),
            chatId: pedido.chatOnly ? (chatIdAtualRef.current ?? null) : null,
          },
        };
    if (!pedido.chatOnly && comOrigem.worktreePath === undefined) {
      const root = comOrigem.origin?.projectRoot;
      const selected = root ? obterWorktreeThread(root, pedido.threadId) ?? activeWorktreeRef.current : null;
      comOrigem.worktreePath = selected?.path ?? null;
      if (root && selected) definirWorktreeThread(root, pedido.threadId, selected);
    }
    if (comOrigem.origin?.projectRoot) {
      cancelDeliveryGate(comOrigem.origin.projectRoot);
      void stopQualityFixes(comOrigem.origin.projectRoot).catch(console.error);
    }
    filaExecucao.current.push(comOrigem);
    void orchestratorEnqueue(orchestratorScopeRef.current, {
      id: comOrigem.runId,
      prompt: comOrigem.request,
      selectedAgentId: comOrigem.selectedAgentId ?? null,
      threadId: comOrigem.threadId || null,
      planMode: comOrigem.planMode,
      chatOnly: comOrigem.chatOnly,
      attachments: comOrigem.attachments,
      originProjectRoot: comOrigem.origin?.projectRoot ?? null,
      originChatId: comOrigem.origin?.chatId ?? null,
    }).catch(() => {});
    if (comOrigem.threadId && runEmExecucao.current && ![...activeRunsRef.current.values()].some(run => run.threadId === comOrigem.threadId)) {
      window.dispatchEvent(new CustomEvent("agork:thread-status", { detail: { threadId: comOrigem.threadId, status: "queued" } }));
    }
    sincronizarFilaVisivel();
  };
  const removerDaFila = (runId: string) => {
    const removed = filaExecucao.current.find(item => item.runId === runId);
    filaExecucao.current = filaExecucao.current.filter((item) => item.runId !== runId);
    void orchestratorRemoveQueued(orchestratorScopeRef.current, runId).catch(() => {});
    if (removed?.threadId && !filaExecucao.current.some(item => item.threadId === removed.threadId)
      && ![...activeRunsRef.current.values()].some(run => run.threadId === removed.threadId)) {
      window.dispatchEvent(new CustomEvent("agork:thread-status", { detail: { threadId: removed.threadId, status: "idle" } }));
    }
    sincronizarFilaVisivel();
  };
  const iniciarPedidoRef = useRef<(prompt: string, selectedAgentId?: string, chatOnly?: boolean, planMode?: boolean, attachments?: string[], runId?: string, threadId?: string, worktreePath?: string | null) => Promise<void>>(async () => {});
  const proximoDaFilaRef = useRef<() => void>(() => {});
  const mensagensAtuais = useRef(messages);
  mensagensAtuais.current = messages;
  const atualizarMensagensAtuais = useRef(setMessages);
  atualizarMensagensAtuais.current = setMessages;
  const onUpdateOriginMessagesRef = useRef(onUpdateOriginMessages);
  onUpdateOriginMessagesRef.current = onUpdateOriginMessages;
  const projetoAtualRef = useRef(projetoAtual);
  projetoAtualRef.current = projetoAtual;
  const chatIdAtualRef = useRef(chatId);
  chatIdAtualRef.current = chatId;
  const runOriginRef = useRef<{ chatOnly: boolean; projectRoot: string | null; chatId: string | null } | null>(null);
  const activeRunsRef = useRef<
    Map<
      string,
      {
        runId: string;
        threadId: string | null;
        agentId: string | null;
        chatOnly: boolean;
        origin: { chatOnly: boolean; projectRoot: string | null; chatId: string | null };
        messageId: string | null;
        agentName: string | null;
        startedAt: number;
      }
    >
  >(new Map());
  const mesmaOrigem = (
    a: { chatOnly: boolean; projectRoot: string | null; chatId: string | null },
    b: { chatOnly: boolean; projectRoot: string | null; chatId: string | null },
  ) => a.chatOnly === b.chatOnly && a.projectRoot === b.projectRoot && a.chatId === b.chatId;
  const pararExecucaoVisivel = () => {
    const origin = {
      chatOnly,
      projectRoot: chatOnly ? null : (projetoAtual?.root ?? null),
      chatId: chatOnly ? chatId : null,
    };
    const threadId = threadViewId ?? threadRespostaId;
    const active = [...activeRunsRef.current.values()].reverse().find((run) =>
      mesmaOrigem(run.origin, origin) && (!threadId || run.threadId === threadId));
    if (!active) return;
    filaExecucao.current = filaExecucao.current.filter((item) => {
      const itemOrigin = item.origin ?? {
        chatOnly: item.chatOnly,
        projectRoot: item.chatOnly ? null : (projetoAtual?.root ?? null),
        chatId: item.chatOnly ? chatId : null,
      };
      return !mesmaOrigem(itemOrigin, origin) || item.threadId !== active.threadId;
    });
    sincronizarFilaVisivel();
    setAtividadeExecucao({ titulo: "Cancelando…" });
    void cancelarExecucao(active.runId).catch((error) => setError(textoDoErro(error)));
  };
  const haExecucaoNaMesmaThreadEMesmoAgente = (
    origin: { chatOnly: boolean; projectRoot: string | null; chatId: string | null },
    threadId: string | null,
    agentId?: string | null,
  ) => {
    for (const active of activeRunsRef.current.values()) {
      if (!mesmaOrigem(active.origin, origin)) continue;
      if (active.threadId !== threadId) continue;
      if (!agentId || !active.agentId || active.agentId === agentId) return true;
    }
    return false;
  };
  const atualizarMensagensParaRun = (runId: string | undefined, update: SetStateAction<ChatMessage[]>) => {
    const active = runId ? activeRunsRef.current.get(runId) : undefined;
    if (active?.origin && onUpdateOriginMessagesRef.current) {
      onUpdateOriginMessagesRef.current(active.origin, update);
      return;
    }
    if (runOriginRef.current && onUpdateOriginMessagesRef.current) {
      onUpdateOriginMessagesRef.current(runOriginRef.current, update);
      return;
    }
    atualizarMensagensAtuais.current(update);
  };
  const atualizarMensagensDaExecucao = (update: SetStateAction<ChatMessage[]>) => {
    if (runOriginRef.current && onUpdateOriginMessagesRef.current) {
      onUpdateOriginMessagesRef.current(runOriginRef.current, update);
    } else {
      atualizarMensagensAtuais.current(update);
    }
  };
  const contextoResposta = useMemo(() => ({ agents, root: projetoAtual?.root, keepToolActivityInChat, t }),
    [agents, projetoAtual?.root, keepToolActivityInChat, t]);
  const agentesAtuais = useRef(agents);
  agentesAtuais.current = agents;
  const agenteExecucaoAtual = useRef<string | null>(null);
  const agenteIdExecucaoAtual = useRef<string | null>(null);
  const delegacaoVisitados = useRef<Set<string>>(new Set());
  const ultimoPromptExecucao = useRef<string>("");
  const ultimosAnexosExecucao = useRef<string[]>([]);
  const mensagemAgenteAtual = useRef<string | null>(null);
  const chatOnlyAtual = useRef(chatOnly);
  chatOnlyAtual.current = chatOnly;
  const extraContextAtual = useRef(extraContext);
  extraContextAtual.current = extraContext;
  const composerRef = useRef<HTMLDivElement>(null);
  const restaurarCursorComposer = useRef(false);
  const composerNeedsRender = useRef(false);
  const agentsRenderedInComposer = useRef(agents);
  const composicaoTecladoAtiva = useRef(false);
  const scrollViewportRef = useRef<HTMLDivElement>(null);
  const seguirFimDoHistorico = useRef(true);
  const paginaAnteriorAnchor = useRef<{ height: number; top: number; count: number } | null>(null);
  const [erroPaginaAnterior, setErroPaginaAnterior] = useState(false);
  useLayoutEffect(() => {
    const anchor = paginaAnteriorAnchor.current;
    const viewport = scrollViewportRef.current;
    if (!anchor || !viewport || messages.length <= anchor.count) return;
    viewport.scrollTop = anchor.top + viewport.scrollHeight - anchor.height;
    paginaAnteriorAnchor.current = null;
  }, [messages]);
  const carregarMaisAntigas = async () => {
    if (!onLoadOlder) return;
    const viewport = scrollViewportRef.current;
    seguirFimDoHistorico.current = false;
    paginaAnteriorAnchor.current = viewport
      ? { height: viewport.scrollHeight, top: viewport.scrollTop, count: messages.length } : null;
    setErroPaginaAnterior(false);
    try { await onLoadOlder(); }
    catch { paginaAnteriorAnchor.current = null; setErroPaginaAnterior(true); }
  };
  useEffect(() => { seguirFimDoHistorico.current = true; }, [threadViewId, projetoAtual?.root, chatId]);
  const fimDoHistorico = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!seguirFimDoHistorico.current) return;
    const viewport = scrollViewportRef.current;
    if (viewport) {
      requestAnimationFrame(() => {
        viewport.scrollTop = viewport.scrollHeight;
      });
    } else {
      // scrollIntoView força layout síncrono; só é usado quando não há viewport.
      fimDoHistorico.current?.scrollIntoView({ block: "end" });
    }
  }, [messages, running, atividadeExecucao, arquivosEmEdicao, pendingPlan, threadViewId]);
  // Ouvinte de `agork:inbox-decision` permanece único no bloco abaixo (#85).


  useEffect(() => {
    if (threadViewId) return;
    const threadId = threadEmExecucao.current;
    if (!threadId) return;
    if (!atividadeExecucao && arquivosEmEdicao.length === 0) {
      atividadePorThread.delete(threadId);
    } else {
      atividadePorThread.set(threadId, { atividade: atividadeExecucao, arquivos: arquivosEmEdicao });
    }
    window.dispatchEvent(new CustomEvent("agork:thread-activity", {
      detail: { threadId, atividade: atividadeExecucao, arquivos: arquivosEmEdicao },
    }));
  }, [threadViewId, atividadeExecucao, arquivosEmEdicao]);

  useEffect(() => {
    if (!threadViewId) return;
    if (externalRunning) {
      setRunning(true);
      const snapshot = atividadePorThread.get(threadViewId);
      if (snapshot?.atividade) {
        setAtividadeExecucao(snapshot.atividade);
        setArquivosEmEdicao(snapshot.arquivos);
      } else {
        setAtividadeExecucao((atual) => atual ?? { titulo: t("Agente trabalhando…") });
      }
    } else if (!runEmExecucao.current) {
      setRunning(false);
      setAtividadeExecucao(null);
      setArquivosEmEdicao([]);
    }
  }, [externalRunning, threadViewId]);

  useEffect(() => {
    if (compact && threadViewId !== null) return;
    const abrirAtividade = () => setAtividadeAberta(true);
    const fecharThread = () => setThreadAbertaId(null);
    const anunciarInicioTarefa = (event: Event) => {
      const { detail } = event as CustomEvent<{ threadId: string; taskId: string; agentId: string; agentName: string; title: string }>;
      if (!detail?.threadId || !detail.title) return;
      const taskKey = `tarefa:${detail.taskId}`;
      atualizarMensagensAtuais.current((current) => {
        if (current.some((message) => message.id === taskKey)) return current;
        const taskMessage: ChatMessage = {
          id: taskKey,
          threadId: detail.threadId,
          role: "assistant",
          text: `Iniciando tarefa: **${detail.title}**`,
          name: detail.agentName,
          agentId: detail.agentId,
        };
        const last = current.at(-1);
        if (
          last
          && last.id === mensagemAgenteAtual.current
          && !last.text.trim()
          && !last.tools?.length
          && !last.changes?.length
          && !last.images?.length
        ) {
          return [...current.slice(0, -1), taskMessage, last];
        }
        return [...current, taskMessage];
      });
    };
    const anunciarFimTarefa = (event: Event) => {
      const { detail } = event as CustomEvent<{ threadId: string; taskId: string; agentId: string; agentName: string; title: string; closingLog?: string }>;
      if (!detail?.threadId || !detail.title) return;
      const taskKey = `tarefa:${detail.taskId}:concluida`;
      atualizarMensagensAtuais.current((current) => {
        if (current.some((message) => message.id === taskKey)) return current;
        const jaTemRespostaSubstancial = current.some(
          (message) => message.threadId === detail.threadId && message.agentId === detail.agentId && message.role === "assistant" && !message.id?.startsWith("tarefa:") && message.text.trim().length > 40,
        );
        if (jaTemRespostaSubstancial) return current;
        const resumo = detail.closingLog?.trim()
          ? detail.closingLog.trim()
          : `Concluí a tarefa **${detail.title}**. Verifique as alterações e me avise se precisar de ajustes.`;
        return [...current, {
          id: taskKey,
          threadId: detail.threadId,
          role: "assistant",
          text: resumo,
          name: detail.agentName,
          agentId: detail.agentId,
        }];
      });
    };
    window.addEventListener("agork:activity-open", abrirAtividade);
    window.addEventListener("agork:thread-close", fecharThread);
    window.addEventListener("agork:thread-agent-started", anunciarInicioTarefa);
    window.addEventListener("agork:thread-agent-finished", anunciarFimTarefa);
    return () => {
      window.removeEventListener("agork:activity-open", abrirAtividade);
      window.removeEventListener("agork:thread-close", fecharThread);
      window.removeEventListener("agork:thread-agent-started", anunciarInicioTarefa);
      window.removeEventListener("agork:thread-agent-finished", anunciarFimTarefa);
    };
  }, [compact, threadViewId]);
  const agentsById = useMemo(() => new Map(agents.map((agent) => [agent.id, agent])), [agents]);
  const agentsByName = useMemo(() => new Map(agents.map((agent) => [agent.name, agent])), [agents]);
  const selectedAgent = (selectedAgentId ? agentsById.get(selectedAgentId) : undefined) ?? null;
  const threads = useMemo(
    () =>
      disableThreads
        ? messages.map((m, idx) => ({ id: m.id ?? `msg-${idx}`, root: m, replies: [] as ChatMessage[], messages: [m] }))
        : agruparThreads(messages),
    [disableThreads, messages],
  );
  const indicePorMensagem = useMemo(() => new Map(messages.map((message, index) => [message, index])), [messages]);
  const threadAberta = useMemo(() => threads.find((thread) => thread.id === threadAbertaId), [threads, threadAbertaId]);
  const alteracoesRecentes = useMemo(
    () => [...messages].reverse().flatMap((message) => message.changes?.map((change) => ({ change, threadId: message.threadId ?? message.id })) ?? []),
    [messages],
  );
  const imagensRecentes = useMemo(
    () => [...messages].reverse().flatMap((message) => message.images?.filter((image) => image.root === "chat" || image.root === "attachment" || image.root === projetoAtual?.root).map((image) => ({ ...image, threadId: message.threadId ?? message.id })) ?? []),
    [messages, projetoAtual?.root],
  );
  // Imagens de avatar não ficam na mensagem (ver avatarGuardavel): vêm do perfil ou do agente.
  const agenteDaMensagem = (message: ChatMessage) =>
    message.role === "assistant"
      ? (message.agentId ? agentsById.get(message.agentId) : undefined) ?? (message.name ? agentsByName.get(message.name) : undefined)
      : undefined;
  const avatarDaMensagem = (message: ChatMessage) =>
    message.avatar ?? (message.role === "user" ? profile.avatar : agenteDaMensagem(message)?.avatar);
  const avatarVisual = (message: ChatMessage, size = 28) => {
    const avatar = avatarDaMensagem(message);
    const agent = agenteDaMensagem(message);
    return <Avatar size={size} radius="xl" color={message.role === "user" ? "blue" : "gray"} src={avatar?.startsWith("data:image/") ? avatar : undefined}>
      {message.role === "user"
        ? message.name?.trim().slice(0, 1).toUpperCase() || <IconUser size={Math.round(size * 0.55)} stroke={1.5} />
        : agent
          ? <AgentAvatarGlyph id={avatar} size={Math.round(size * 0.55)} />
          : <IconCpu size={Math.round(size * 0.55)} stroke={1.5} />}
    </Avatar>;
  };

  useEffect(() => {
    let mounted = true;
    const refreshAgentsAndDefaults = () => {
      listarAgentes().then((list) => { if (mounted) setAgents(list); }).catch(() => { if (mounted) setAgents([]); });
      lerPadroesAgente().then((defaults) => { if (mounted) setDefaultChatAgentId(defaults.chatAgentId ?? null); }).catch(() => { if (mounted) setDefaultChatAgentId(null); });
    };
    refreshAgentsAndDefaults();
    window.addEventListener("agork:agent-defaults-updated", refreshAgentsAndDefaults);
    window.addEventListener("agork:agents-updated", refreshAgentsAndDefaults);
    return () => {
      mounted = false;
      window.removeEventListener("agork:agent-defaults-updated", refreshAgentsAndDefaults);
      window.removeEventListener("agork:agents-updated", refreshAgentsAndDefaults);
    };
  }, []);

  useEffect(() => {
    if (!chatOnly) {
      setSelectedAgentId(null);
      setActiveChatAgentId(null);
    }
  }, [chatOnly]);

  useEffect(() => {
    let mounted = true;
    const refreshProfile = () => lerPerfil().then((current) => {
      if (mounted) setProfile({ name: current.name, avatar: current.avatar ?? "" });
    }).catch(() => {});
    refreshProfile();
    window.addEventListener("agork:profile-updated", refreshProfile);
    return () => {
      mounted = false;
      window.removeEventListener("agork:profile-updated", refreshProfile);
    };
  }, []);

  useEffect(() => {
    if (!projetoAtual) {
      setProjectFiles([]);
      return;
    }
    const listarRecursivamente = async () => {
      const pendentes = [""];
      const vistos = new Set<string>();
      const entradas: FileEntry[] = [];
      while (pendentes.length > 0) {
        const pasta = pendentes.shift()!;
        if (vistos.has(pasta)) continue;
        vistos.add(pasta);
        const atuais = await listarDiretorio(pasta);
        entradas.push(...atuais);
        // Dependências e builds não são citados com @ e travariam contextos com muitos repositórios.
        pendentes.push(...atuais.filter((entry) => entry.isDir && entry.name !== "node_modules" && entry.name !== "target").map((entry) => entry.path));
      }
      return entradas;
    };
    listarRecursivamente()
      .then(setProjectFiles)
      .catch(() => setProjectFiles([]));
  }, [projetoAtual]);

  useEffect(() => {
    const atualizarSkills = () => listarSkills().then(setSkills).catch(() => setSkills([]));
    atualizarSkills();
    window.addEventListener("agork:skills-updated", atualizarSkills);
    return () => window.removeEventListener("agork:skills-updated", atualizarSkills);
  }, [projetoAtual]);

  useEffect(() => {
    if (threadViewId) {
      setEventsReady(true);
      return;
    }
    // O listen resolve depois; se a limpeza vier antes (StrictMode), remove assim que resolver.
    let unlisten: (() => void) | undefined;
    let cancelado = false;
    const deltaBuffers = new Map<string, { deltas: string; textoDelta: string; threadId?: string }>();
    const prsCriados = new Map<string, ReturnType<typeof prsDeFerramenta>>();
    const chamadasPr = new Map<string, { name: string; input?: string; summary: string }>();
    const toolMessagesByRun = new Map<string, Set<string>>();
    let frameDelta: number | null = null;
    const acrescentarParaRun = (runId: string | undefined, texto: string, separador = "\n", threadIdHint?: string) => {
      if (!texto) return;
      const activeRun = runId ? activeRunsRef.current.get(runId) : undefined;
      const capturedActiveId = activeRun?.messageId ?? mensagemAgenteAtual.current;
      const capturedThreadId = threadIdHint ?? activeRun?.threadId ?? threadEmExecucao.current ?? undefined;
      const activeAgent = activeRun?.agentName ?? agenteExecucaoAtual.current;
      atualizarMensagensParaRun(runId, (current) => {
        let activeIndex = capturedActiveId ? current.findIndex((message) => message.id === capturedActiveId) : -1;
        if (activeIndex < 0 && capturedThreadId) {
          for (let i = current.length - 1; i >= 0; i -= 1) {
            if (current[i].role === "assistant" && current[i].threadId === capturedThreadId && !current[i].id?.startsWith("tarefa:")) {
              activeIndex = i;
              if (activeRun && !activeRun.messageId) activeRun.messageId = current[i].id ?? null;
              if (!capturedActiveId) mensagemAgenteAtual.current = current[i].id ?? null;
              break;
            }
          }
        }
        if (activeIndex >= 0) {
          return current.map((message, index) => index === activeIndex
            ? appendTextPart(message, texto, separador)
            : message);
        }
        const isChatOnlyRun = activeRun ? activeRun.chatOnly : chatOnlyAtual.current;
        const fallbackThreadId = !isChatOnlyRun
          ? (capturedThreadId ?? threadEmExecucao.current ?? [...current].reverse().find((m) => m.role === "user" && !m.threadId)?.id ?? [...current].reverse().find((m) => m.threadId)?.threadId)
          : capturedThreadId ?? threadEmExecucao.current ?? undefined;
        if (!isChatOnlyRun && !fallbackThreadId) return current;
        const newId = crypto.randomUUID();
        if (activeRun) activeRun.messageId = newId;
        if (!capturedActiveId) mensagemAgenteAtual.current = newId;
        return [
          ...current,
          {
            id: newId,
            threadId: fallbackThreadId,
            role: "assistant",
            text: texto,
            partes: [{ tipo: "texto", texto }],
            name: activeAgent ?? "Agork",
          },
        ];
      });
    };
    const flushDeltas = (onlyRunId?: string) => {
      if (!onlyRunId && frameDelta !== null) {
        window.clearTimeout(frameDelta);
        frameDelta = null;
      }
      if (onlyRunId) {
        const buf = deltaBuffers.get(onlyRunId);
        if (!buf || !buf.deltas) return;
        const texto = buf.deltas;
        buf.deltas = "";
        acrescentarParaRun(onlyRunId, texto, "", buf.threadId);
        return;
      }
      for (const [key, buf] of deltaBuffers.entries()) {
        if (!buf.deltas) continue;
        const texto = buf.deltas;
        buf.deltas = "";
        acrescentarParaRun(key === "__default__" ? undefined : key, texto, "", buf.threadId);
      }
    };
    ouvirRunEvent((event: RunEvent) => {
      if (event.qualityFix) return;
      const runKey = event.runId ?? "__default__";
      let activeRun = event.runId ? activeRunsRef.current.get(event.runId) : undefined;
      const effectiveThreadId = event.threadId ?? activeRun?.threadId ?? threadEmExecucao.current ?? undefined;
      if (event.threadId && !threadEmExecucao.current && event.kind !== "done") {
        threadEmExecucao.current = event.threadId;
      }
      if (event.runId && !activeRun && event.kind !== "done") {
        activeRun = {
          runId: event.runId,
          threadId: event.threadId ?? threadEmExecucao.current ?? null,
          agentId: null,
          chatOnly: chatOnlyAtual.current,
          origin: runOriginRef.current ?? {
            chatOnly: chatOnlyAtual.current,
            projectRoot: chatOnlyAtual.current ? null : (projetoAtualRef.current?.root ?? null),
            chatId: chatOnlyAtual.current ? (chatIdAtualRef.current ?? null) : null,
          },
          messageId: null,
          agentName: null,
          startedAt: Date.now(),
        };
        activeRunsRef.current.set(event.runId, activeRun);
      }
      if (event.runId && !runEmExecucao.current && event.kind !== "done") {
        runEmExecucao.current = event.runId;
        if (!runOriginRef.current && activeRun) {
          runOriginRef.current = activeRun.origin;
        }
        setRunning(true);
      }
      if (event.kind === "log" || event.kind === "text-delta") {
        const titulo = tAtual.current("{name} está respondendo", { name: activeRun?.agentName ?? agenteExecucaoAtual.current ?? tAtual.current("Agente") });
        const novaAtividade = { titulo };
        if (effectiveThreadId) {
          const prev = atividadePorThread.get(effectiveThreadId);
          if (prev?.atividade?.titulo !== titulo) {
            atividadePorThread.set(effectiveThreadId, { atividade: novaAtividade, arquivos: prev?.arquivos ?? [] });
            window.dispatchEvent(new CustomEvent("agork:thread-activity", {
              detail: { threadId: effectiveThreadId, atividade: novaAtividade, arquivos: prev?.arquivos ?? [] },
            }));
          }
        }
        setAtividadeExecucao((atual) => atual?.titulo === titulo ? atual : novaAtividade);
        let buf = deltaBuffers.get(runKey);
        if (!buf) {
          buf = { deltas: "", textoDelta: "", threadId: effectiveThreadId };
          deltaBuffers.set(runKey, buf);
        } else if (effectiveThreadId) {
          buf.threadId = effectiveThreadId;
        }
        if (event.kind === "text-delta") {
          buf.textoDelta += event.text;
          buf.deltas += event.text;
          if (frameDelta === null) {
            frameDelta = window.setTimeout(() => {
              frameDelta = null;
              flushDeltas();
            }, 120);
          }
        } else {
          flushDeltas(event.runId);
          if (buf.textoDelta === event.text) {
            buf.textoDelta = "";
          } else {
            acrescentarParaRun(event.runId, event.text, "\n", effectiveThreadId);
          }
        }
      } else if (event.kind === "notice") {
        flushDeltas(event.runId);
        acrescentarParaRun(event.runId, textoDoAvisoAtual.current(event), "\n", effectiveThreadId);
      } else if (event.kind === "agent") {
        flushDeltas(event.runId);
        const previousMessageId = activeRun?.messageId;
        const buf = deltaBuffers.get(runKey);
        if (buf) buf.textoDelta = "";
        agenteExecucaoAtual.current = event.name;
        agenteIdExecucaoAtual.current = event.id;
        const atividadeAgente = {
          titulo: tAtual.current("{name} está trabalhando", { name: event.name }),
          detalhe: event.model ? `${event.model} · ${tAtual.current("aguardando resposta…")}` : tAtual.current("Aguardando resposta do modelo…"),
        };
        if (effectiveThreadId) {
          const prev = atividadePorThread.get(effectiveThreadId);
          atividadePorThread.set(effectiveThreadId, { atividade: atividadeAgente, arquivos: prev?.arquivos ?? [] });
          window.dispatchEvent(new CustomEvent("agork:thread-activity", {
            detail: { threadId: effectiveThreadId, atividade: atividadeAgente, arquivos: prev?.arquivos ?? [] },
          }));
        }
        setAtividadeExecucao(atividadeAgente);
        const messageId = crypto.randomUUID();
        mensagemAgenteAtual.current = messageId;
        if (activeRun) {
          activeRun.messageId = messageId;
          activeRun.agentName = event.name;
          if (!activeRun.agentId) activeRun.agentId = event.id;
        }
        atualizarMensagensParaRun(event.runId, (current) => [
          ...current.map(message => previousMessageId && message.id === previousMessageId
            ? { ...message, finishedAt: Date.now() } : message),
          { id: messageId, threadId: effectiveThreadId, role: "assistant", text: "", startedAt: Date.now(), agentId: event.id, name: event.name, avatar: avatarGuardavel(event.avatar), model: event.model, tool: event.tool, agentRole: event.role },
        ]);
      } else if (event.kind === "tool-use") {
        let toolMessages = toolMessagesByRun.get(runKey ?? "__default__");
        if (!toolMessages) { toolMessages = new Set(); toolMessagesByRun.set(runKey ?? "__default__", toolMessages); }
        const currentToolMessages = toolMessages;
        const callKey = `${event.runId ?? "__default__"}:${event.callId ?? event.name}`;
        const previousCall = chamadasPr.get(callKey);
        const call = { name: event.name || previousCall?.name || "", input: event.input ?? previousCall?.input,
          summary: event.summary || previousCall?.summary || "" };
        chamadasPr.set(callKey, call);
        const created = prsDeFerramenta(call.name, call.input, call.summary, event.output);
        if (created.length) {
          const key = event.runId ?? "__default__";
          const combined = [...(prsCriados.get(key) ?? []), ...created];
          prsCriados.set(key, [...new Map(combined.map((pr) => [`${pr.owner}/${pr.repo}#${pr.numero}`.toLowerCase(), pr])).values()]);
        }
        flushDeltas(event.runId);
        const agenteAtivo = activeRun?.agentName ?? agenteExecucaoAtual.current;
        const categoriaTool = categoriaDaFerramenta(event.name);
        const alvoTool = alvoDaFerramenta(
          { callId: event.callId ?? "", name: event.name, summary: event.summary, input: event.input },
          projetoAtual?.root,
        );
        const verboTool = verboDaFerramenta(categoriaTool, true, tAtual.current);
        const atividadeTool = {
          titulo: agenteAtivo
            ? `${agenteAtivo} · ${verboTool}`
            : verboTool,
          detalhe: alvoTool || event.summary || undefined,
          toolName: event.name,
        };
        setAtividadeExecucao(atividadeTool);
        const caminhoEditado = ehAlteracaoDeArquivo(event.name)
          ? alvoTool
          : "";
        if (effectiveThreadId) {
          const prev = atividadePorThread.get(effectiveThreadId);
          const arquivosAtualizados = caminhoEditado && !(prev?.arquivos ?? []).includes(caminhoEditado)
            ? [...(prev?.arquivos ?? []), caminhoEditado]
            : (prev?.arquivos ?? []);
          atividadePorThread.set(effectiveThreadId, { atividade: atividadeTool, arquivos: arquivosAtualizados });
          window.dispatchEvent(new CustomEvent("agork:thread-activity", {
            detail: { threadId: effectiveThreadId, atividade: atividadeTool, arquivos: arquivosAtualizados },
          }));
        }
        if (caminhoEditado) {
          setArquivosEmEdicao((atual) => (atual.includes(caminhoEditado) ? atual : [...atual, caminhoEditado]));
        }
        atualizarMensagensParaRun(event.runId, (current) => {
          const alvoId = activeRun?.messageId ?? mensagemAgenteAtual.current;
          let targetIdx = alvoId ? current.findIndex((item) => item.id === alvoId) : -1;
          if (targetIdx < 0) {
            for (let i = current.length - 1; i >= 0; i -= 1) {
              const item = current[i];
              if (
                item.role === "assistant"
                && !item.id?.startsWith("tarefa:")
                && (!effectiveThreadId || item.threadId === effectiveThreadId)
              ) {
                targetIdx = i;
                break;
              }
            }
          }
          const now = Date.now();
          const generatedCallId = event.callId || crypto.randomUUID();
          const incomingStatus = event.status ?? "unknown";
          if (targetIdx < 0) {
            const novoId = crypto.randomUUID();
            mensagemAgenteAtual.current = novoId;
            currentToolMessages.add(novoId);
            return [...current, {
              id: novoId,
              threadId: effectiveThreadId,
              role: "assistant",
              text: "",
              partes: [{ tipo: "ferramentas", callIds: [generatedCallId] }],
              agentId: agenteIdExecucaoAtual.current ?? undefined,
              name: agenteExecucaoAtual.current ?? "Agork",
              tools: [{
                callId: generatedCallId,
                name: event.name,
                summary: event.summary,
                status: incomingStatus,
                input: event.input,
                output: event.output,
                edits: event.edits,
                startedAt: now,
                finishedAt: incomingStatus === "running" ? undefined : now,
              }],
            }];
          }
          const alvo = current[targetIdx];
          if (alvo.id) currentToolMessages.add(alvo.id);
          const prevTools = alvo.tools ?? [];
          const existingIdx = event.callId
            ? prevTools.findIndex((item) => item.callId === event.callId)
            : -1;
          const nextTools: ToolActivityItem[] = existingIdx >= 0
            ? prevTools.map((item, idx) => idx === existingIdx ? {
                ...item,
                name: event.name || item.name,
                summary: event.summary || item.summary,
                status: event.status ?? item.status,
                input: event.input ?? item.input,
                output: event.output ?? item.output,
                edits: event.edits?.length ? event.edits : item.edits,
                finishedAt: event.status && event.status !== "running" ? now : item.finishedAt,
              } : item)
            : [
                ...prevTools,
                {
                  callId: generatedCallId,
                  name: event.name,
                  summary: event.summary,
                  status: incomingStatus,
                  input: event.input,
                  output: event.output,
                  edits: event.edits,
                  startedAt: now,
                  finishedAt: incomingStatus === "running" ? undefined : now,
                },
              ];
          return current.map((item, idx) => (idx === targetIdx
            ? { ...(existingIdx >= 0 ? alvo : appendToolPart(alvo, generatedCallId)), tools: nextTools } : item));
        });
      } else if (event.kind === "usage") {
        flushDeltas(event.runId);
        const alvoId = activeRun?.messageId ?? (!event.runId ? mensagemAgenteAtual.current : null);
        atualizarMensagensParaRun(event.runId, (current) => {
          const idx = alvoId ? current.findIndex((item) => item.id === alvoId) : -1;
          if (idx < 0 || current[idx]?.role !== "assistant") return current;
          const alvo = current[idx];
          const anterior = alvo.usage ?? { inputTokens: 0, outputTokens: 0 };
          // `usage` acumula o consumo total da resposta (#140); a ocupação da janela chega em `context-window`.
          const nextInputTokens =
            event.mode === "delta"
              ? anterior.inputTokens + event.inputTokens
              : Math.max(anterior.inputTokens, event.inputTokens);
          const nextOutputTokens =
            event.mode === "delta"
              ? anterior.outputTokens + event.outputTokens
              : Math.max(anterior.outputTokens, event.outputTokens);
          return current.map((item, i) => i === idx ? {
            ...item,
            usage: {
              inputTokens: nextInputTokens,
              outputTokens: nextOutputTokens,
            },
          } : item);
        });
      } else if (event.kind === "context-window") {
        flushDeltas(event.runId);
        const alvoId = activeRun?.messageId ?? (!event.runId ? mensagemAgenteAtual.current : null);
        atualizarMensagensParaRun(event.runId, (current) => {
          const idx = alvoId ? current.findIndex((item) => item.id === alvoId) : -1;
          if (idx < 0 || current[idx]?.role !== "assistant") return current;
          const alvo = current[idx];
          const prev = alvo.contextWindow;
          const usedTokens = event.usedTokens > 0 ? event.usedTokens : (prev?.usedTokens ?? 0);
          const limitTokens = event.limitTokens ?? prev?.limitTokens ?? null;
          return current.map((item, i) =>
            i === idx ? { ...item, contextWindow: { usedTokens, limitTokens } } : item,
          );
        });
      } else if (event.kind === "approval") {
        flushDeltas(event.runId);
        if (event.runId && effectiveThreadId) atualizarMensagensParaRun(event.runId, current =>
          atualizarExecucaoThread(current, effectiveThreadId, event.runId!, {
            pendencia: event.plan.trimStart().startsWith("[PERGUNTAS]") ? "pergunta" : event.stepApproval ? "autorizacao" : "aprovacao",
          }));
        setShowRejectInput(false);
        setAtividadeExecucao({
          titulo: event.stepApproval ? tAtual.current("Aguardando autorização do especialista") : tAtual.current("Aguardando sua aprovação"),
          detalhe: event.stepApproval ? tAtual.current("Autorize o agente a iniciar a tarefa.") : tAtual.current("Revise o plano para a execução continuar."),
        });
        setFeedback("");
      } else if (event.kind === "subagent-status") {
        setSubagentesAtivos((atual) => {
          const idx = atual.findIndex((item) => item.subagentRunId === event.subagentRunId);
          const nextItem = {
            subagentRunId: event.subagentRunId,
            agentId: event.agentId,
            agentName: event.agentName,
            task: event.task,
            status: event.status,
          };
          const next = idx >= 0
            ? atual.map((item, i) => (i === idx ? nextItem : item))
            : [...atual, nextItem];
          window.dispatchEvent(new CustomEvent("agork:subagent-status", {
            detail: { threadId: effectiveThreadId, items: next },
          }));
          return next;
        });
      } else if (event.kind === "task-update") {
        // A lista de tarefas acompanha este evento no nível do app.
      } else if (event.kind === "tasks-awaiting-release") {
        // A liberação é controlada pela aba de tarefas no nível do app.
      } else if (event.kind === "node-started" || event.kind === "node-finished") {
        flushDeltas();
        if (event.kind === "node-started") {
          setArquivosEmEdicao([]);
        }
        const nomeEtapa = event.nodeId.replace(/^(?:papel|agente):/, "");
        const agentId = event.kind === "node-started" ? event.agentId : null;
        const nomeAgenteEtapa = agentId ? agentesAtuais.current.find((agent) => agent.id === agentId)?.name : undefined;
        setAtividadeExecucao({
          titulo: event.kind === "node-started"
            ? nomeAgenteEtapa ? `Preparando ${nomeAgenteEtapa}` : `Iniciando etapa: ${nomeEtapa}`
            : tAtual.current("Etapa concluída: {name}", { name: nomeAgenteEtapa ?? nomeEtapa }),
        });
      } else {
        flushDeltas();
        const finalMessageId = activeRun?.messageId ?? mensagemAgenteAtual.current;
        if (finalMessageId) atualizarMensagensParaRun(event.runId, current => current.map(message =>
          message.id === finalMessageId ? { ...message, finishedAt: Date.now() } : message));
        const toolMessages = toolMessagesByRun.get(runKey ?? "__default__");
        toolMessagesByRun.delete(runKey ?? "__default__");
        if (toolMessages) atualizarMensagensParaRun(event.runId, current => current.map(message =>
          message.id != null && toolMessages.has(message.id) && message.tools?.some(tool => tool.status === "running")
            ? { ...message, tools: message.tools.map(tool => tool.status === "running"
              ? { ...tool, status: event.status === "completed" ? "unknown" as const : "interrupted" as const, finishedAt: Date.now() }
              : tool) } : message));
        const paiId = agenteIdExecucaoAtual.current;
        const paiNome = agenteExecucaoAtual.current;
        const mensagemFinalId = activeRun?.messageId ?? mensagemAgenteAtual.current;
        const created = prsCriados.get(event.runId ?? "__default__") ?? [];
        prsCriados.delete(event.runId ?? "__default__");
        for (const key of chamadasPr.keys()) if (key.startsWith(`${event.runId ?? "__default__"}:`)) chamadasPr.delete(key);
        if (created.length || activeRun?.startedAt) {
          atualizarMensagensParaRun(event.runId, (current) => {
            const parent = [...current].reverse().find((m) => m.role === "assistant"
              && m.threadId === effectiveThreadId && (!paiId || m.agentId === paiId));
            const target = parent?.id ?? mensagemFinalId;
            return current.map((m) => m.id === target ? { ...m,
              ...(created.length ? { pullRequests: created } : {}),
              pullRequestRunStartedAt: activeRun?.startedAt,
            } : m);
          });
          if (created.length) window.dispatchEvent(new CustomEvent("agork:pull-request-created", { detail: created }));
          else {
            const finalText = mensagensAtuais.current.find((m) => m.id === mensagemFinalId)?.text ?? event.text ?? "";
            const mentioned = prsParaMensagem(finalText, undefined, pullHosts);
            if (mentioned.length) window.dispatchEvent(new CustomEvent("agork:pull-request-created", { detail: mentioned }));
          }
        }
        if (event.status === "completed" && !chatOnlyExecucao.current && paiId && threadEmExecucao.current) {
          const respostaPai =
            mensagensAtuais.current.find((m) => m.id === mensagemFinalId)?.text?.trim() ||
            event.text?.trim() ||
            "";
          const filhos = agentesAtuais.current.filter((a) => a.parentId === paiId);
          if (filhos.length > 0 && respostaPai) {
            delegacaoVisitados.current.add(paiId);
            const threadDestino = threadEmExecucao.current;
            const promptOriginal = ultimoPromptExecucao.current;
            const anexosAtuais = ultimosAnexosExecucao.current;
            const idsFilhos = new Set(filhos.map((f) => f.id));
            void orchestratorResolveDelegation(respostaPai, [...delegacaoVisitados.current])
              .then((matched) => {
                if (!matched || !idsFilhos.has(matched.agentId)) return;
                if (delegacaoVisitados.current.has(matched.agentId)) return;
                delegacaoVisitados.current.add(matched.agentId);
                enfileirarPedido({
                  request: `Solicitação original do usuário:\n${promptOriginal}\n\nDelegação de @${paiNome ?? paiId}:\n${respostaPai}`,
                  selectedAgentId: matched.agentId,
                  chatOnly: false,
                  planMode: false,
                  attachments: anexosAtuais,
                  threadId: threadDestino,
                  runId: crypto.randomUUID(),
                });
                if (activeRunsRef.current.size === 0) {
                  proximoDaFilaRef.current();
                }
              })
              .catch(() => {});
          }
        }
        const outrasExecucoes = [...activeRunsRef.current.values()].filter((run) => run.runId !== event.runId);
        const outraNaThread = outrasExecucoes.some((run) => run.threadId === effectiveThreadId);
        if (!outraNaThread && !filaExecucao.current.some(item => item.threadId === effectiveThreadId)) {
          if (event.runId && effectiveThreadId) {
            const question = event.status === "completed" && event.text.trimStart().startsWith("[PERGUNTAS]")
              ? event.text.trimStart().replace(/^\[PERGUNTAS\]\s*/, "") : undefined;
            atualizarMensagensParaRun(event.runId, current => atualizarExecucaoThread(current, effectiveThreadId, event.runId!, {
              status: event.status, terminadaEm: Date.now(), agente: activeRun?.agentName ?? undefined,
              erro: event.error?.message, pendencia: undefined, pergunta: question,
            }));
            if (question) window.dispatchEvent(new CustomEvent("agork:inbox-add", { detail: {
              kind: "question", status: "pending", title: tAtual.current("O agente tem perguntas para você"),
              summary: question.slice(0, 240), body: question, projectRoot: activeRun?.origin.projectRoot ?? "",
              projectName: projetoAtualRef.current?.name ?? "Chat", threadId: effectiveThreadId,
              runId: event.runId, agentName: activeRun?.agentName ?? undefined,
            } }));
          }
        }
        if (!outrasExecucoes.length) {
          setAtividadeExecucao(null);
          setArquivosEmEdicao([]);
          setSubagentesAtivos([]);
          agenteExecucaoAtual.current = null;
          agenteIdExecucaoAtual.current = null;
          mensagemAgenteAtual.current = null;
        }
        if (effectiveThreadId && !outraNaThread) {
          window.dispatchEvent(new CustomEvent("agork:subagent-status", {
            detail: { threadId: effectiveThreadId, items: [] },
          }));
          atividadePorThread.delete(effectiveThreadId);
          window.dispatchEvent(new CustomEvent("agork:thread-activity", {
            detail: { threadId: effectiveThreadId, atividade: null, arquivos: [] },
          }));
          window.dispatchEvent(new CustomEvent("agork:thread-status", {
            detail: { threadId: effectiveThreadId, status: event.status === "completed" ? "completed" : "idle" },
          }));
        }
        if (event.status === "completed" && imagensAntesDaExecucao.current) {
          const { root, paths: anteriores, chatOnly: chatDireto, threadId: threadFinalizado, runId } = imagensAntesDaExecucao.current;
          imagensAntesDaExecucao.current = null;
          const listarNovas = invoke<FileEntry[]>("list_chat_images");
          listarNovas.then((arquivos) => {
            // A cópia de entrada fica em `attachments/`; ela não é um resultado gerado.
            // Filtrar essa pasta evita exibir a mesma imagem original como edição duplicada.
            const novas = arquivos.map((arquivo) => arquivo.path).filter((path) =>
              !anteriores.has(path)
              && !/(?:^|[\\/])attachments(?:[\\/]|$)/i.test(path)
              && Boolean(threadFinalizado && path.split(/[\\/]/).includes(threadFinalizado))
              && path.split(/[\\/]/).includes(runId),
            );
            if (novas.length) {
              const originSnapshot = runOriginRef.current;
              const aplicarImagens = (update: SetStateAction<ChatMessage[]>) => {
                if (originSnapshot && onUpdateOriginMessagesRef.current) {
                  onUpdateOriginMessagesRef.current(originSnapshot, update);
                } else {
                  atualizarMensagensAtuais.current(update);
                }
              };
              aplicarImagens((current) => {
                let index = -1;
                for (let i = current.length - 1; i >= 0; i -= 1) {
                  if (current[i].role === "assistant" && current[i].threadId === threadFinalizado) { index = i; break; }
                }
                const imagens = novas.map((path) => ({ root: chatDireto ? "chat" : root, path }));
                if (index < 0) return [...current, { id: crypto.randomUUID(), threadId: threadFinalizado ?? undefined, role: "assistant", text: "", name: "Agork", images: imagens }];
                return current.map((message, messageIndex) => messageIndex === index
                  ? { ...message, images: [...(message.images ?? []), ...imagens.filter((image) => !message.images?.some((saved) => saved.root === image.root && saved.path === image.path))] }
                  : message);
              });
            }
          }).catch(() => {});
        } else {
          imagensAntesDaExecucao.current = null;
        }
        // Conclusão normal anexa alterações na própria mensagem do agente; cancelamento, falha e avisos criam aviso.
        const changes = chatOnlyExecucao.current ? [] : event.changes;
        let idMensagemEntrega = mensagemFinalId;
        const origin = activeRun?.origin ?? runOriginRef.current;
        const updateOrigin = onUpdateOriginMessagesRef.current;
        const updateCurrent = atualizarMensagensAtuais.current;
        const compactarAlteracoes = (messageId: string) => {
          void Promise.all(changes.map(armazenarDiff)).then((compactadas) => {
            const update: SetStateAction<ChatMessage[]> = (current) => current.map((item) =>
              item.id === messageId && item.changes === changes ? { ...item, changes: compactadas } : item);
            if (origin && updateOrigin) updateOrigin(origin, update);
            else updateCurrent(update);
          }).catch((error: unknown) => console.error("agork: não foi possível armazenar o diff", error));
        };
        if (event.status === "completed" && event.warnings.length === 0 && changes.length > 0 && mensagemFinalId) {
          const fallbackId = crypto.randomUUID();
          if (!mensagemFinalId) idMensagemEntrega = fallbackId;
          atualizarMensagensDaExecucao((current) => {
            const idx = current.findIndex((item) => item.id === mensagemFinalId);
            if (idx >= 0) {
              return current.map((item, i) => {
                if (i !== idx) return item;
                const tools = completarEdicoes(item.tools ?? [], changes);
                let completed = item;
                for (const tool of tools) {
                  if (tool.callId.startsWith("command-change:")) completed = appendToolPart(completed, tool.callId);
                }
                return { ...completed, changes, tools };
              });
            }
            return [...current, { id: fallbackId, threadId: effectiveThreadId, role: "assistant", text: "", name: "Agork", changes }];
          });
          compactarAlteracoes(mensagemFinalId);
          compactarAlteracoes(fallbackId);
        } else if (event.status !== "completed" || event.warnings.length > 0 || changes.length > 0) {
          const traduzir = tAtual.current;
          let texto = event.status === "completed" && changes.length > 0 && event.warnings.length === 0
            ? ""
            : event.status === "completed"
            ? traduzir("Execução concluída")
            : event.status === "cancelled"
              ? traduzir("Execução cancelada")
              : traduzir("Execução falhou: {reason}", { reason: event.error ? textoDoErroAtual.current(event.error) : event.text });
          if (event.warnings.length > 0) texto += ` ${traduzir("(avisos: {warnings})", { warnings: event.warnings.join("; ") })}`;
          const messageId = crypto.randomUUID();
          idMensagemEntrega = messageId;
          atualizarMensagensDaExecucao((current) => [...current, { id: messageId, threadId: effectiveThreadId, role: "assistant", text: texto, name: "Agork", changes: changes.length ? changes : undefined }]);
          if (changes.length) compactarAlteracoes(messageId);
        }
        if (event.runId) {
          activeRunsRef.current.delete(event.runId);
          deltaBuffers.delete(event.runId);
        }
        if (!event.runId || runEmExecucao.current === event.runId) {
          const remaining = activeRunsRef.current.values().next().value;
          runEmExecucao.current = remaining?.runId ?? null;
          runOriginRef.current = remaining?.origin ?? null;
        }
        const qualityDelivery = origin?.projectRoot && !origin.chatOnly && event.runId
          ? processarEntrega(origin, effectiveThreadId ?? null, event.runId, event.status, changes, idMensagemEntrega)
          : Promise.resolve([] as string[]);
        if (planningRunIdRef.current && (!event.runId || event.runId === planningRunIdRef.current.runId)) {
          const meta = planningRunIdRef.current;
          planningRunIdRef.current = null;
          if (event.status === "completed") {
            const respostaPlano =
              mensagensAtuais.current.find((m) => m.id === mensagemFinalId)?.text?.trim() ||
              event.text?.trim() ||
              "";
            const parsed = extrairPlanoPorPassos(respostaPlano);
            if (parsed && parsed.steps.length > 0) {
              const plan: StepPlanExecution = {
                planThreadId: meta.planThreadId,
                originalRequest: meta.originalRequest,
                summary: parsed.summary,
                steps: parsed.steps,
                selectedAgentId: meta.selectedAgentId,
                attachments: meta.attachments,
                currentIndex: 0,
                status: "awaiting_approval",
                stepThreadIds: {},
                completedStepIds: [],
                changedFiles: [],
              };
              const planRoot = activeRun?.origin.projectRoot ?? projetoAtualRef.current?.root ?? "";
              const currentProject = projetoAtualRef.current?.root === planRoot ? projetoAtualRef.current : null;
              if (currentProject) setStepPlan(plan);
              window.dispatchEvent(new CustomEvent("agork:inbox-add", {
                detail: {
                  kind: "step-plan",
                  status: "pending",
                  title: meta.originalRequest.slice(0, 80) || "Plano por passos",
                  summary: parsed.summary,
                  body: respostaPlano,
                  projectRoot: planRoot,
                  projectName: currentProject?.appearance?.displayName || currentProject?.name || planRoot || "Projeto",
                  threadId: meta.planThreadId,
                  agentName: paiNome ?? undefined,
                  steps: parsed.steps,
                  stepPlan: plan,
                  autoOpen: true,
                },
              }));
            }
          }
        } else if (activeStepRunRef.current && (!event.runId || event.runId === activeStepRunRef.current.runId)) {
          const stepMeta = activeStepRunRef.current;
          activeStepRunRef.current = null;
          const currentPlan = stepPlanRef.current;
          if (currentPlan) {
            if (event.status === "completed") {
              const step = currentPlan.steps[stepMeta.stepIndex];
              const novosArquivos = [...new Set([...currentPlan.changedFiles, ...changes.map((c) => c.path)])];
              const completedStepIds = step && !currentPlan.completedStepIds.includes(step.id)
                ? [...currentPlan.completedStepIds, step.id]
                : currentPlan.completedStepIds;
              atualizarMensagensAtuais.current((current) =>
                current.map((msg) => (msg.id === stepMeta.stepThreadId ? { ...msg, threadStatus: "done" } : msg)),
              );
              const nextIndex = stepMeta.stepIndex + 1;
              if (currentPlan.status === "running") {
                const updatedPlan: StepPlanExecution = {
                  ...currentPlan,
                  completedStepIds,
                  changedFiles: novosArquivos,
                  currentIndex: nextIndex,
                };
                setStepPlan(updatedPlan);
                void qualityDelivery.then(waitQualityDelivery).then((blocked) => {
                  const current = stepPlanRef.current;
                  if (!current || current.planThreadId !== updatedPlan.planThreadId || current.status !== "running") return;
                  if (blocked || filaExecucao.current.some((item) => item.origin?.projectRoot === origin?.projectRoot)) {
                    setStepPlan({ ...updatedPlan, status: "paused", qualityBlockedGateId: blocked ?? undefined });
                  } else executarProximoPassoRef.current(updatedPlan, nextIndex);
                }).catch((error: unknown) => {
                  console.error(error);
                  setStepPlan({ ...updatedPlan, status: "paused" });
                });
              } else {
                setStepPlan({
                  ...currentPlan,
                  completedStepIds,
                  changedFiles: novosArquivos,
                  currentIndex: nextIndex,
                  status: nextIndex >= currentPlan.steps.length ? "completed" : currentPlan.status,
                });
              }
            } else {
              setStepPlan({
                ...currentPlan,
                status: event.status === "cancelled" ? "cancelled" : "failed",
              });
            }
          }
        }
        proximoDaFilaRef.current();
      }
    })
      .then((stop) => {
        if (cancelado) stop();
        else {
          unlisten = stop;
          setEventsReady(true);
        }
      })
      .catch((e) => {
        setError(textoDoErro(e));
        setEventsReady(false);
      });
    return () => {
      cancelado = true;
      unlisten?.();
      flushDeltas();
    };
  }, [threadViewId]);

  const solicitarRenderComposer = () => {
    composerNeedsRender.current = true;
    setComposerRevision((revision) => revision + 1);
  };

  const atualizarDraft = (update: string | ((current: string) => string), renderComposer = false) => {
    const next = typeof update === "function" ? update(draftRef.current) : update;
    draftRef.current = next;
    const nextHasDraft = Boolean(next.trim());
    setHasDraft((current) => current === nextHasDraft ? current : nextHasDraft);
    const match = next.match(/(?:^|\s)([@/])([^\s]*)$/);
    const nextToken = match ? { trigger: match[1], query: match[2] } : null;
    setToken((current) => current?.trigger === nextToken?.trigger && current?.query === nextToken?.query ? current : nextToken);
    if (renderComposer) solicitarRenderComposer();
  };

  const inserirTarefaEstruturada = () => {
    const prompt = [
      `## ${taskTitle.trim()}`,
      taskGoal.trim(),
      taskDoneWhen.trim() ? `${t("Success criteria")}:\n${taskDoneWhen.trim()}` : "",
    ].filter(Boolean).join("\n\n");
    atualizarDraft((current) => [current.trim(), prompt].filter(Boolean).join("\n\n"), true);
    setTaskFormOpen(false);
    setTaskTitle("");
    setTaskGoal("");
    setTaskDoneWhen("");
    composerRef.current?.focus();
  };

  useEffect(() => {
    if (chatOnly || compact) return;
    const preencher = (event: Event) => {
      const prompt = (event as CustomEvent<{ prompt?: string }>).detail?.prompt;
      if (!prompt) return;
      atualizarDraft((current) => [current.trim(), prompt].filter(Boolean).join("\n\n"), true);
      composerRef.current?.focus();
    };
    window.addEventListener("agork:chat-prefill", preencher);
    return () => window.removeEventListener("agork:chat-prefill", preencher);
  }, [chatOnly, compact]);

  useEffect(() => {
    setSuggestion(token ? (token.trigger === "@" ? "file" : "skill") : null);
  }, [token]);

  const queryLower = token?.query.toLowerCase() ?? "";
  const fileMatches = useMemo(
    () => (suggestion === "file" ? projectFiles.filter((file) => file.path.toLowerCase().includes(queryLower)) : []),
    [suggestion, projectFiles, queryLower],
  );
  const skillMatches = useMemo(
    () => (suggestion === "skill" ? skills.filter((skill) => skill.name.toLowerCase().includes(queryLower)) : []),
    [suggestion, skills, queryLower],
  );
  const agentMatches = useMemo(
    () => (suggestion === "file" ? agents.filter((agent) => agent.issues.length === 0 && `${agent.name} ${agent.model}`.toLowerCase().includes(queryLower)) : []),
    [suggestion, agents, queryLower],
  );
  const suggestionItems = useMemo(
    () => (!suggestion
      ? []
      : suggestion === "file"
        ? [...agentMatches.slice(0, 8).map((agent) => ({ key: `agent:${agent.id}`, label: agent.name, kind: "agent" as const, agentId: agent.id })), ...fileMatches.slice(0, 8).map((file) => ({ key: `file:${file.path}`, label: file.path, kind: "file" as const }))]
        : skillMatches.slice(0, 8).map((skill) => ({ key: `skill:${skill.name}`, label: skill.name, kind: "skill" as const }))),
    [suggestion, agentMatches, fileMatches, skillMatches],
  );

  useEffect(() => setSuggestionIndex(0), [suggestion, token?.query]);

  useLayoutEffect(() => {
    const root = composerRef.current;
    const agentesMudaram = agentsRenderedInComposer.current !== agents;
    if (agentesMudaram) {
      composerNeedsRender.current = true;
      agentsRenderedInComposer.current = agents;
    }
    if (!root || composicaoTecladoAtiva.current || !composerNeedsRender.current) return;
    const draftAtual = draftRef.current;
    const cursorOffset = (selection: Selection | null) => {
      if (!selection?.anchorNode || !root.contains(selection.anchorNode)) return draftAtual.length;
      const before = document.createRange();
      before.selectNodeContents(root);
      try { before.setEnd(selection.anchorNode, selection.anchorOffset); } catch { return draftAtual.length; }
      return before.toString().length;
    };
    const selection = window.getSelection();
    const restaurarNoFim = restaurarCursorComposer.current;
    const offset = restaurarNoFim ? draftAtual.length : cursorOffset(selection);
    root.replaceChildren(renderDraftComposer(draftAtual));
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    let node = walker.nextNode();
    let remaining = offset;
    while (node && remaining > (node.textContent?.length ?? 0)) {
      remaining -= node.textContent?.length ?? 0;
      node = walker.nextNode();
    }
    const range = document.createRange();
    if (restaurarNoFim) {
      range.selectNodeContents(root);
      range.collapse(false);
      root.focus();
      restaurarCursorComposer.current = false;
    } else {
      if (node) range.setStart(node, Math.min(remaining, node.textContent?.length ?? 0));
      else range.selectNodeContents(root), range.collapse(false);
      range.collapse(true);
    }
    selection?.removeAllRanges();
    selection?.addRange(range);
    composerNeedsRender.current = false;
  }, [composerRevision, agents]);

  const insertReference = (value: string) => {
    if (!token) return;
    restaurarCursorComposer.current = true;
    atualizarDraft((current) => {
      const next = current.replace(/(?:^|\s)([@/])([^\s]*)$/, (match) => {
        const prefix = match.startsWith(" ") ? " " : "";
        return `${prefix}${token.trigger}${value} `;
      });
      return next;
    }, true);
    setSuggestion(null);
    composerRef.current?.focus();
  };

  const escolherSugestao = (index: number) => {
    const item = suggestionItems[index];
    if (!item) return;
    if (item.kind === "agent" && item.agentId) {
      const agent = agents.find((candidate) => candidate.id === item.agentId);
      if (!token || !agent) return;
      setSelectedAgentId(agent.id);
      restaurarCursorComposer.current = true;
      atualizarDraft((current) => {
        // Keep earlier agent references in the prompt so each selected agent is
        // still visible and can be addressed when the message is submitted.
        const next = current.replace(/(?:^|\s)([@/])([^\s]*)$/, (match) => {
          const prefix = match.startsWith(" ") ? " " : "";
          return `${prefix}[[agent:${agent.id}]] `;
        });
        return next;
      }, true);
      setSuggestion(null);
      return;
    }
    insertReference(item.label);
    composerRef.current?.focus();
  };

  const agentesDoDraft = (value: string) =>
    Array.from(value.matchAll(/\[\[agent:([^\]]+)\]\]/g), (match) => match[1]);

  const textoDoDraft = (value: string) => value.replace(/\[\[agent:([^\]]+)\]\]/g, (_match, id: string) => {
    const agent = agents.find((candidate) => candidate.id === id);
    return agent ? `@${agent.name}` : "";
  });

  const atualizarDraftComposer = () => {
    const root = composerRef.current;
    if (!root) return;
    const partes: string[] = [];
    const ler = (node: Node) => {
      if (node.nodeType === Node.TEXT_NODE) { partes.push(node.textContent ?? ""); return; }
      if (!(node instanceof HTMLElement)) return;
      if (node.dataset.agentId) { partes.push(`[[agent:${node.dataset.agentId}]]`); return; }
      if (node.tagName === "BR") { partes.push("\n"); return; }
      node.childNodes.forEach(ler);
      if (node.tagName === "DIV" && node.nextSibling) partes.push("\n");
    };
    root.childNodes.forEach(ler);
    atualizarDraft(partes.join(""));
  };

  const renderDraftComposer = (value: string) => {
    const fragment = document.createDocumentFragment();
    let valorRenderizado = value;
    for (const agent of [...agents].sort((a, b) => b.name.length - a.name.length)) {
      const escapedName = agent.name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      valorRenderizado = valorRenderizado.replace(
        new RegExp(`(^|\\s)@${escapedName}(?=$|\\s|[,!?;:.])`, "gi"),
        (_match, prefix: string) => `${prefix}[[agent:${agent.id}]]`,
      );
    }
    const appendFormattedPlainText = (target: DocumentFragment, plain: string) => {
      const lines = plain.split("\n");
      lines.forEach((line, lineIdx) => {
        if (lineIdx > 0) target.append(document.createTextNode("\n"));
        if (!line) return;

        const headingMatch = line.match(/^(#{1,6}\s+)(.*)$/);
        if (headingMatch) {
          const span = document.createElement("span");
          span.className = "chat-composer-heading";
          span.textContent = line;
          target.append(span);
          return;
        }

        const quoteMatch = line.match(/^(>\s?)(.*)$/);
        if (quoteMatch) {
          const span = document.createElement("span");
          span.className = "chat-composer-quote";
          span.textContent = line;
          target.append(span);
          return;
        }

        let rest = line;
        const listMatch = line.match(/^(\s*(?:[-*+]|\d+\.)\s+)(.*)$/);
        if (listMatch) {
          const marker = document.createElement("span");
          marker.className = "chat-composer-list-marker";
          marker.textContent = listMatch[1];
          target.append(marker);
          rest = listMatch[2];
        }

        const inlineRe = /(\*\*[^*\n]+\*\*|\*[^*\n]+\*)/g;
        let lastInline = 0;
        for (const m of rest.matchAll(inlineRe)) {
          const idx = m.index ?? 0;
          if (idx > lastInline) target.append(document.createTextNode(rest.slice(lastInline, idx)));
          const token = m[0];
          const span = document.createElement("span");
          span.className = token.startsWith("**") ? "chat-composer-bold" : "chat-composer-italic";
          span.textContent = token;
          target.append(span);
          lastInline = idx + token.length;
        }
        if (lastInline < rest.length) target.append(document.createTextNode(rest.slice(lastInline)));
      });
    };

    const tokenRegex = /```[\s\S]*?```|`[^`\n]+`|\[\[agent:([^\]]+)\]\]/g;
    let ultimo = 0;
    for (const match of valorRenderizado.matchAll(tokenRegex)) {
      const index = match.index ?? 0;
      if (index > ultimo) appendFormattedPlainText(fragment, valorRenderizado.slice(ultimo, index));
      const full = match[0];
      if (full.startsWith("```") && full.endsWith("```") && full.length >= 6) {
        const block = document.createElement("span");
        block.className = "chat-composer-codeblock";
        block.textContent = full;
        fragment.append(block);
      } else if (full.startsWith("`") && full.endsWith("`")) {
        const code = document.createElement("code");
        code.className = "chat-composer-inline-code";
        code.textContent = full;
        fragment.append(code);
      } else if (match[1]) {
        const agent = agents.find((candidate) => candidate.id === match[1]);
        if (agent) {
          const pill = document.createElement("span");
          pill.className = "chat-agent-pill";
          pill.dataset.agentId = agent.id;
          pill.contentEditable = "false";
          pill.textContent = `@${agent.name}`;
          fragment.append(pill);
        } else fragment.append(document.createTextNode(`@${match[1]}`));
      }
      ultimo = index + full.length;
    }
    if (ultimo < valorRenderizado.length) appendFormattedPlainText(fragment, valorRenderizado.slice(ultimo));
    return fragment;
  };

  const attachFiles = async () => {
    try {
      const selected = await invoke<string[]>("pick_files");
      if (selected.length) setFiles((current) => [...new Set([...current, ...selected])]);
    } catch (e) {
      setError(textoDoErro(e));
    }
  };

  const pasteImages = async (event: ClipboardEvent<HTMLTextAreaElement>) => {
    const imageItems = Array.from(event.clipboardData.items).filter((item) => item.kind === "file" && item.type.startsWith("image/"));
    if (!imageItems.length) {
      const plain = event.clipboardData.getData("text/plain");
      if (!plain) return;
      event.preventDefault();
      const textToInsert = plain.replace(/\r\n?/g, "\n");
      document.execCommand("insertText", false, textToInsert);
      atualizarDraftComposer();
      return;
    }
    event.preventDefault();
    const pastedText = event.clipboardData.getData("text/plain");
    if (pastedText) {
      document.execCommand("insertText", false, pastedText.replace(/\r\n?/g, "\n"));
      atualizarDraftComposer();
    }
    try {
      const added: string[] = [];
      for (const item of imageItems) {
        const image = item.getAsFile();
        if (!image) continue;
        if (image.size > 20 * 1024 * 1024) {
          setError(t("Pasted images must be 20 MB or smaller."));
          continue;
        }
        const bytes = Array.from(new Uint8Array(await image.arrayBuffer()));
        const path = await salvarImagemColada(bytes, image.type, chatOnly, selectedAgentId ?? activeChatAgentId ?? undefined);
        added.push(path);
      }
      if (added.length) setFiles((current) => [...new Set([...current, ...added])]);
    } catch (cause) {
      setError(textoDoErro(cause));
    }
  };

  const entregasPendentes = useRef(new Map<string, Map<string, Set<string>>>());
  const processarEntrega = async (
    origin: { chatOnly: boolean; projectRoot: string | null; chatId: string | null },
    threadId: string | null, runId: string, status: string, changes: FileChange[], messageId: string | null,
  ) => {
    const projectRoot = origin.projectRoot;
    if (!projectRoot) return [];
    if (changes.length) {
      void invalidateUnfingerprintedQualityGates(projectRoot)
        .then(() => window.dispatchEvent(new Event("agork:quality-code-changed"))).catch(console.error);
    }
    if (status !== "completed") {
      entregasPendentes.current.delete(projectRoot);
      return [];
    }
    const groups = entregasPendentes.current.get(projectRoot) ?? new Map<string, Set<string>>();
    for (const change of changes) {
      const root = change.workspaceRoot || projectRoot;
      const files = groups.get(root) ?? new Set<string>();
      files.add(change.path);
      groups.set(root, files);
    }
    entregasPendentes.current.set(projectRoot, groups);
    if (filaExecucao.current.some((item) => item.origin?.projectRoot === projectRoot)
      || [...activeRunsRef.current.values()].some((run) => run.origin.projectRoot === projectRoot)) return [];
    entregasPendentes.current.delete(projectRoot);
    const generation = deliveryGeneration(projectRoot);
    const vincular = (id: string) => {
      const update: SetStateAction<ChatMessage[]> = (current) => {
        const target = current.find((message) => message.id === messageId)
          ?? [...current].reverse().find((message) => message.role === "assistant" && message.threadId === threadId);
        if (!target) return [...current, { id: crypto.randomUUID(), threadId: threadId ?? undefined,
          role: "assistant", text: "", name: "Agork", qualityGateIds: [id] }];
        return current.map((message) => message === target
          ? { ...message, qualityGateIds: [...new Set([...(message.qualityGateIds ?? []), id])] } : message);
      };
      if (onUpdateOriginMessagesRef.current) onUpdateOriginMessagesRef.current(origin, update);
      else atualizarMensagensAtuais.current(update);
    };
    return (async () => {
      const ids: string[] = [];
      for (const [workspaceRoot, files] of groups) {
        const base: GateRequest = {
          root: workspaceRoot, projectRoot, threadId, runId, trigger: "delivery",
          changedFiles: [...files], customChecks: [],
        };
        const repositories = await qualityGateRepositories(base);
        for (const repository of repositories) {
          if (deliveryGeneration(projectRoot) !== generation) return ids;
          const preferences = await loadQualityPreferences(projectRoot);
          if (preferences.autoEnabled === false) continue;
          let request: GateRequest = { ...base, ...repository, customChecks: preferences.customChecks };
          let plan;
          try { plan = await previewQualityGate(request); }
          catch (error) {
            window.dispatchEvent(new CustomEvent("agork:inbox-add", { detail: {
              kind: "quality-gate", status: "completed", title: "Regras do Quality Gate inválidas",
              summary: String((error as { message?: string })?.message ?? error), body: "",
              projectRoot, projectName: projetoAtualRef.current?.name ?? projectRoot, threadId, autoOpen: false,
            } }));
            continue;
          }
          if (!plan.checks.length || deliveryGeneration(projectRoot) !== generation) continue;
          if (preferences.approvedSignatures?.[repository.root] !== plan.signature) {
            const approved = await confirmar({
              titulo: tAtual.current("Verificar o código depois de cada entrega?"),
              texto: tAtual.current("O Agork executará os comandos abaixo neste projeto.") + "\n\n"
                + (plan.approvalCommands?.length ? plan.approvalCommands : plan.checks.map((check) => `${check.cwd}: ${check.command} ${check.args.join(" ")}`)).join("\n"),
              acao: tAtual.current("Ativar"),
            });
            if (!approved || deliveryGeneration(projectRoot) !== generation) continue;
            await saveQualityPreferences(projectRoot, {
              ...preferences, approvedSignatures: { ...preferences.approvedSignatures, [repository.root]: plan.signature },
            });
          }
          if (deliveryGeneration(projectRoot) !== generation) return ids;
          const id = await startQualityGate({ ...request, approvedSignature: plan.signature });
          if (deliveryGeneration(projectRoot) !== generation) {
            await cancelQualityGate(id);
            return ids;
          }
          registerDeliveryGate(projectRoot, id);
          ids.push(id);
          vincular(id);
          let stopTracking: (() => void) | undefined;
          stopTracking = await listenQualityGates((event) => {
            if (event.gateId !== id || event.kind !== "finished") return;
            finishDeliveryGate(projectRoot, id);
            stopTracking?.();
          });
          const current = await getQualityGate(id);
          if (current?.finishedAt) { finishDeliveryGate(projectRoot, id); stopTracking(); }
        }
      }
      return ids;
    })().catch((error: unknown) => {
      console.error("agork: quality gate", error);
      const update: SetStateAction<ChatMessage[]> = (current) => [...current, {
        id: crypto.randomUUID(), threadId: threadId ?? undefined, role: "assistant", name: "Agork",
        text: tAtual.current("Não foi possível concluir a verificação de qualidade"),
      }];
      if (onUpdateOriginMessagesRef.current) onUpdateOriginMessagesRef.current(origin, update);
      else atualizarMensagensAtuais.current(update);
      throw error;
    });
  };

  iniciarPedidoRef.current = async (prompt, agentId, isChatOnly, isPlanMode, attachments, runId = crypto.randomUUID(), threadId, worktreePath) => {
    runEmExecucao.current = runId;
    imagensAntesDaExecucao.current = isChatOnly
      ? { root: "chat", paths: new Set((await invoke<FileEntry[]>("list_chat_images")).map((image) => image.path)), chatOnly: true, threadId: threadId ?? null, runId }
      : projetoAtual
        ? { root: "chat", paths: new Set((await invoke<FileEntry[]>("list_chat_images")).map((image) => image.path)), chatOnly: false, threadId: threadId ?? null, runId }
        : null;
    const instructions = !isPlanMode
      ? "Responda como uma conversa direta. Não crie um plano de execução nem aguarde aprovação, a menos que o usuário peça claramente para planejar."
      : "";
    const agenteAlvoId =
      agentId ??
      agentesAtuais.current.find((a) => a.issues.length === 0)?.id ??
      agentesAtuais.current[0]?.id;
    const subagentesDiretos = !isChatOnly && agenteAlvoId
      ? agentesAtuais.current.filter((a) => a.parentId === agenteAlvoId)
      : [];
    const contextoSubagentes = subagentesDiretos.length > 0
      ? `[Contexto do fluxo: você tem os seguintes subagentes diretamente abaixo de você: ${subagentesDiretos
          .map((f) => `@${f.name}${f.role ? ` (${f.role})` : ""}`)
          .join(", ")}. Se a solicitação precisar deles, delegue mencionando @NomeDoAgente com instruções claras do que cada um deve fazer.]`
      : "";
    ultimoPromptExecucao.current = prompt;
    ultimosAnexosExecucao.current = attachments ?? [];
    const inboxMatches = [...new Set((prompt.match(/\bINB-\d{3,}\b/gi) ?? []).map((id) => id.toUpperCase()))];
    const contextoInbox = inboxMatches.length > 0
      ? carregarInboxItems()
          .filter((item) => inboxMatches.includes(item.id.toUpperCase()))
          .map((item) => formatarInboxItemParaAgente(item))
          .join("\n\n---\n\n")
      : "";
    // A worktree ativa vira o diretório de trabalho da execução (`worktreePath`), em vez de
    // aparecer apenas no texto do prompt (#89).
    const contextualPrompt = [extraContextAtual.current, instructions, contextoSubagentes, contextoInbox, prompt].filter(Boolean).join("\n\n");
    if (threadId) {
      atualizarMensagensDaExecucao(current => atualizarExecucaoThread(current, threadId, runId, {
        status: "running", iniciadaEm: Date.now(), terminadaEm: undefined, erro: undefined, pergunta: undefined, pendencia: undefined,
      }));
      window.dispatchEvent(new CustomEvent("agork:thread-status", {
        detail: { threadId, status: "running" },
      }));
    }
    await iniciarExecucao(contextualPrompt, agentId, isChatOnly, isPlanMode, attachments, threadId, runId, worktreePath ?? undefined);
  };

  useEffect(() => {
    if (threadViewId || chatOnly || activeStepRunRef.current || planningRunIdRef.current) return;
    const pending = decisoesPassos.find(({ item }) =>
      item.projectRoot === projetoAtual?.root && messages.some((message) => message.id === item.threadId));
    if (!pending) return;
    const decision = consumirDecisaoPassos(pending.item.id);
    if (!decision) return;
    const { item, approved, feedback, steps } = decision;
    const plan: StepPlanExecution = item.stepPlan ?? {
      planThreadId: item.threadId, originalRequest: item.title, summary: item.summary,
      steps: item.steps ?? [], attachments: [], currentIndex: 0, status: "awaiting_approval",
      stepThreadIds: {}, completedStepIds: [], changedFiles: [],
    };
    if (approved) {
      if (!iniciarPlanoUmaVez(plan.planThreadId)) return;
      const updated = { ...plan, steps: steps ?? plan.steps, status: "running" as const };
      atualizarMensagensAtuais.current((current) =>
        current.map((message) => message.id === plan.planThreadId ? { ...message, threadStatus: "done" } : message));
      const alreadyRunning = Boolean(runEmExecucao.current);
      executarProximoPassoRef.current(updated, 0);
      if (!alreadyRunning) return;
    } else {
      if (stepPlanRef.current?.planThreadId === plan.planThreadId) setStepPlan(null);
      const runId = crypto.randomUUID();
      planningRunIdRef.current = {
        runId, planThreadId: plan.planThreadId, originalRequest: plan.originalRequest,
        selectedAgentId: plan.selectedAgentId, attachments: plan.attachments,
      };
      atualizarMensagensAtuais.current((current) => [...current, {
        id: crypto.randomUUID(), threadId: plan.planThreadId, role: "user", text: feedback,
      }]);
      enfileirarPedido({
        request: montarPromptPlanejamentoPorPassos(`${plan.originalRequest}\n\nAjustes solicitados:\n${feedback}`),
        selectedAgentId: plan.selectedAgentId, chatOnly: false, planMode: false,
        attachments: plan.attachments, threadId: plan.planThreadId, runId,
      });
    }
    proximoDaFilaRef.current();
  }, [decisoesPassos, projetoAtual?.root, chatOnly, threadViewId, messages, stepPlan, running]);

  executarProximoPassoRef.current = (plan, stepIndex) => {
    if (stepIndex >= plan.steps.length) {
      setStepPlan({
        ...plan,
        currentIndex: plan.steps.length,
        status: "completed",
      });
      window.dispatchEvent(new CustomEvent("agork:inbox-add", {
        detail: {
          kind: "delivery",
          status: "completed",
          title: `${t("Entrega concluída")}: ${plan.originalRequest.slice(0, 65)}`,
          summary: plan.summary,
          body: plan.steps.map((s, idx) => `${idx + 1}. ${s.title}`).join("\n"),
          projectRoot: projetoAtual?.root ?? "",
          projectName: projetoAtual?.appearance?.displayName || projetoAtual?.name || "Projeto",
          threadId: plan.planThreadId,
          steps: plan.steps,
          changedFiles: plan.changedFiles,
          autoOpen: false,
        },
      }));
      return;
    }
    const step = plan.steps[stepIndex];
    const stepThreadId = crypto.randomUUID();
    const stepRunId = crypto.randomUUID();
    const updatedPlan: StepPlanExecution = {
      ...plan,
      status: "running",
      currentIndex: stepIndex,
      stepThreadIds: {
        ...plan.stepThreadIds,
        [step.id]: stepThreadId,
      },
    };
    setStepPlan(updatedPlan);
    activeStepRunRef.current = { runId: stepRunId, stepIndex, stepThreadId };
    atualizarMensagensAtuais.current((current) => [
      ...current,
      {
        id: stepThreadId,
        role: "user",
        text: `[Passo ${stepIndex + 1}/${plan.steps.length}] ${step.title}\n\n${step.prompt}`,
        avatar: avatarGuardavel(profile.avatar),
        name: profile.name,
        threadStatus: "in_progress",
      },
    ]);
    enfileirarPedido({
      request: montarPromptPasso(updatedPlan, stepIndex),
      selectedAgentId: updatedPlan.selectedAgentId,
      chatOnly: false,
      planMode: false,
      attachments: updatedPlan.attachments,
      threadId: stepThreadId,
      runId: stepRunId,
    });
    if (!runEmExecucao.current) {
      setRunning(true);
      setAtividadeExecucao({
        titulo: t("Executando passo {n}/{total}", { n: stepIndex + 1, total: plan.steps.length }),
        detalhe: step.title,
      });
      threadEmExecucao.current = stepThreadId;
      chatOnlyExecucao.current = false;
      proximoDaFilaRef.current();
    }
  };

  proximoDaFilaRef.current = () => {
    const idxDisponivel = filaExecucao.current.findIndex((item) => {
      const origin = item.origin ?? {
        chatOnly: item.chatOnly,
        projectRoot: item.chatOnly ? null : (projetoAtualRef.current?.root ?? null),
        chatId: item.chatOnly ? (chatIdAtualRef.current ?? null) : null,
      };
      return !haExecucaoNaMesmaThreadEMesmoAgente(origin, item.threadId, item.selectedAgentId ?? null);
    });
    const next = idxDisponivel >= 0 ? filaExecucao.current.splice(idxDisponivel, 1)[0] : undefined;
    if (next) {
      void orchestratorRemoveQueued(orchestratorScopeRef.current, next.runId).catch(() => {});
    }
    sincronizarFilaVisivel();
    if (!next) {
      if (activeRunsRef.current.size === 0) {
        threadEmExecucao.current = null;
        runEmExecucao.current = null;
        delegacaoVisitados.current.clear();
        setRunning(false);
        setAtividadeExecucao(null);
      }
      return;
    }
    const mensagensThread = mensagensAtuais.current
      .filter((message) => message.id === next.threadId || message.threadId === next.threadId)
      .filter((message) => message.role === "user" || (message.role === "assistant" && ((message.name !== t("Agork") && message.text.trim()) || message.images?.length)));
    const limitarTrecho = (texto: string, limite: number) => {
      if (texto.length <= limite) return texto;
      const ponta = Math.floor((limite - 40) / 2);
      return `${texto.slice(0, ponta)}\n…[trecho omitido]…\n${texto.slice(-ponta)}`;
    };
    const selecionadas = mensagensThread.length > 11
      ? [mensagensThread[0], ...mensagensThread.slice(-10)]
      : mensagensThread;
    const partesHistorico = selecionadas.map((message, idx) => {
      const imagens = message.images?.map((image) => {
        if (image.root === "chat" || image.path.startsWith("/")) return image.path;
        if (image.root === "attachment" && projetoAtual) return `${projetoAtual.root}/${image.path}`;
        return `${image.root}/${image.path}`;
      }) ?? [];
      const origem = message.role === "user" ? "Imagens originais anexadas" : "Imagens geradas nesta resposta";
      const anexos = imagens.length ? `\n${origem}:\n${imagens.map((path) => `- ${path}`).join("\n")}` : "";
      const textoLimitado = limitarTrecho(message.text, idx === 0 ? 2000 : 1800);
      return `${message.role === "user" ? message.name || profile.name || t("Você") : message.name || t("Agork")}:\n${textoLimitado}${anexos}`;
    });
    if (mensagensThread.length > 11 && partesHistorico.length > 1) {
      partesHistorico.splice(1, 0, `…[${mensagensThread.length - 11} mensagens intermediárias omitidas]…`);
    }
    let totalChars = 0;
    const blocosFinais: string[] = [];
    for (let i = partesHistorico.length - 1; i >= 0; i -= 1) {
      const parte = partesHistorico[i];
      if (totalChars + parte.length > 12000 && blocosFinais.length > 0) {
        blocosFinais.unshift("…[mensagens antigas omitidas para manter o contexto enxuto]…");
        break;
      }
      blocosFinais.unshift(parte);
      totalChars += parte.length;
    }
    const historico = blocosFinais.join("\n\n");
    const anexosDaConversa = mensagensAtuais.current
      .filter((message) => message.id === next.threadId || message.threadId === next.threadId)
      .flatMap((message) => message.attachments ?? []);
    const imagensDaConversa = mensagensAtuais.current
      .filter((message) => message.id === next.threadId || message.threadId === next.threadId)
      .flatMap((message) => message.images ?? [])
      .filter((image) => image.root === "chat" || image.root === "attachment" || image.root === projetoAtual?.root)
      .map((image) => {
        if (image.root === "chat" || image.path.startsWith("/")) return image.path;
        if (image.root === "attachment" && projetoAtual) return `${projetoAtual.root}/${image.path}`;
        return `${image.root}/${image.path}`;
      });
    const prompt = historico
      ? `Você está continuando uma thread. Considere todo o histórico abaixo como o contexto desta thread. Ao editar imagens, diferencie claramente imagens originais anexadas e resultados gerados em cada resposta; use como base a imagem indicada pelo usuário ou a edição mais recente da mesma thread.\n\nHistórico da thread:\n${historico}\n\nNova mensagem do usuário:\n${next.request}`
      : next.request;
    setRunning(true);
    threadEmExecucao.current = next.threadId;
    chatOnlyExecucao.current = next.chatOnly;
    const origin = next.origin ?? {
      chatOnly: next.chatOnly,
      projectRoot: next.chatOnly ? null : (projetoAtualRef.current?.root ?? null),
      chatId: next.chatOnly ? (chatIdAtualRef.current ?? null) : null,
    };
    runOriginRef.current = origin;
    activeRunsRef.current.set(next.runId, {
      runId: next.runId,
      threadId: next.threadId,
      agentId: next.selectedAgentId ?? null,
      chatOnly: next.chatOnly,
      origin,
      messageId: null,
      agentName: null,
      startedAt: Date.now(),
    });
    setAtividadeExecucao({ titulo: t("Iniciando agente…"), detalhe: next.attachments.length ? t("Preparando {count} arquivo(s) anexado(s)", { count: next.attachments.length }) : undefined });
    void iniciarPedidoRef.current(prompt, next.selectedAgentId, next.chatOnly, next.planMode, [...new Set([...next.attachments, ...anexosDaConversa, ...imagensDaConversa])], next.runId, next.threadId, next.worktreePath).catch((failure) => {
      atualizarMensagensDaExecucao(current => atualizarExecucaoThread(current, next.threadId, next.runId, {
        status: "failed", terminadaEm: Date.now(), erro: textoDoErroAtual.current(failure),
      }));
      activeRunsRef.current.delete(next.runId);
      if (runEmExecucao.current === next.runId) {
        const remaining = activeRunsRef.current.values().next().value;
        runEmExecucao.current = remaining?.runId ?? null;
        runOriginRef.current = remaining?.origin ?? null;
      }
      setError(textoDoErroAtual.current(failure));
      if (filaExecucao.current.length > 0) {
        proximoDaFilaRef.current();
      } else if (activeRunsRef.current.size === 0) {
        setRunning(false);
        setAtividadeExecucao(null);
      }
    });
  };

  // Responde à aprovação pendente. Reprovar exige comentário, que volta ao primeiro agente.
  const decide = async (approved: boolean, overrideComment?: string) => {
    const comment = (overrideComment ?? feedback).trim();
    if (!approved && !comment) return;
    if (!pendingApprovalId) return;
    setDeciding(true);
    try {
      await decidirPlano(approved, comment, pendingApprovalId, pendingApprovalRunId ?? undefined);
      const activeRun = pendingApprovalRunId ? activeRunsRef.current.get(pendingApprovalRunId) : undefined;
      const baseThreadId = pendingApprovalThreadId ?? threadViewId ?? activeRun?.threadId ?? threadEmExecucao.current ?? undefined;
      if (pendingApprovalRunId) atualizarMensagensParaRun(pendingApprovalRunId, current =>
        atualizarExecucaoThread(current, baseThreadId, pendingApprovalRunId, { pendencia: undefined }));
      const ehEntrevista = Boolean(pendingPlan?.trimStart().startsWith("[PERGUNTAS]"));
      const texto = approved ? t("Plano aprovado.") : ehEntrevista ? comment : `${t("Plano reprovado:")}\n${comment}`;
      setMessages((current) => {
        const resolvedThreadId =
          baseThreadId
          ?? [...current].reverse().find((m) => m.role === "user" && !m.threadId)?.id
          ?? [...current].reverse().find((m) => m.threadId)?.threadId;
        if (!resolvedThreadId) return current;
        return [...current, { id: crypto.randomUUID(), threadId: resolvedThreadId, role: "user", text: texto, avatar: avatarGuardavel(profile.avatar), name: profile.name }];
      });
      concluirAprovacao(pendingApprovalId);
      setShowRejectInput(false);
      setFeedback("");
      setError(null);
      window.dispatchEvent(new CustomEvent("agork:inbox-resolve", {
        detail: {
          approvalId: pendingApprovalId,
          threadId: baseThreadId,
          kind: ehEntrevista ? "question" : "workflow-approval",
          status: ehEntrevista ? "completed" : approved ? "approved" : "rejected",
        },
      }));
    } catch (e) {
      setError(textoDoErro(e));
    } finally {
      setDeciding(false);
    }
  };

  const submit = async (override?: { text: string; threadId: string; attachments?: string[]; selectedAgentId?: string; direct?: boolean; qualityCorrection?: string }) => {
    const draftAtual = override?.text ?? draftRef.current;
    if (threadViewId && !override) {
      if (!draftAtual.trim() && files.length === 0) return;
      window.dispatchEvent(new CustomEvent("agork:thread-send", {
        detail: { threadId: threadViewId, text: draftAtual, attachments: [...files] },
      }));
      atualizarDraft("", true);
      setFiles([]);
      return;
    }
    const parentThreadId = override?.threadId ?? threadRespostaId;
    const text = textoDoDraft(draftAtual).trim();
    if (!text && (override ? !override.attachments?.length : files.length === 0)) return;
    if (parentThreadId && text) window.dispatchEvent(new CustomEvent("agork:inbox-resolve", {
      detail: { threadId: parentThreadId, kind: "question", status: "completed" },
    }));
    if (pendingPlan !== null && text && !override?.direct && (!threadViewId || !pendingApprovalThreadId || threadViewId === pendingApprovalThreadId)) {
      const ehEntrevista = pendingPlan.trimStart().startsWith("[PERGUNTAS]");
      const normalizado = text.toLowerCase().replace(/[.!?]+$/g, "").trim();
      const ehAprovacao = !ehEntrevista && /^(?:aprovar|aprovado|aprovo|ok|sim|pode seguir|seguir|confirmo|approve|approved|yes)$/i.test(normalizado);
      if (!override) {
        atualizarDraft("", true);
        setFiles([]);
      }
      await decide(ehAprovacao, ehAprovacao ? "" : text);
      return;
    }
    if (!projetoAtual && !chatOnly) {
      setError(t("Abra um projeto antes de enviar uma mensagem."));
      return;
    }
    const mentionedAgent = agents.find((agent) => new RegExp(`(?:^|\\s)@${agent.name.replace(/[.*+?^${}()|[\\]\\\\]/g, "\\$&")}(?=$|\\s|[,!?;:.])`, "i").test(text));
    const referencedAgentIds = agentesDoDraft(draftAtual);
    const contextoThread = parentThreadId ? messages.filter((message) => message.id === parentThreadId || message.threadId === parentThreadId) : [];
    const agenteDaThread = [...contextoThread].reverse().find((message) => message.role === "assistant" && message.agentId)?.agentId;
    const validDefaultChatAgentId = defaultChatAgentId && agents.some((agent) => agent.id === defaultChatAgentId) ? defaultChatAgentId : undefined;
    const targetAgentId = override?.selectedAgentId ?? referencedAgentIds.at(-1) ?? mentionedAgent?.id ?? agenteDaThread ?? selectedAgentId ?? (chatOnly ? activeChatAgentId ?? validDefaultChatAgentId ?? (agents.length === 1 ? agents[0].id : undefined) : undefined) ?? undefined;
    if (chatOnly && !targetAgentId) {
      setError(t("Use @ para marcar um agente ou defina o agente padrão do chat em Configurações > Agentes."));
      return;
    }
    if (chatOnly && targetAgentId) {
      setSelectedAgentId(targetAgentId);
      setActiveChatAgentId(targetAgentId);
    }
    const anexos = override ? [...(override.attachments ?? [])] : [...files];
    const request = [text, anexos.length ? `\n\n${t("Arquivos anexados:")}\n${anexos.map((file) => `- ${file}`).join("\n")}` : ""].join("").trim();
    const usarModoPorPassos = modoPorPassos && !chatOnly && !parentThreadId && !override?.direct;
    // O modo plano só é ativado explicitamente pelo botão "Modo plano" (#102).
    const usarPlano = modoPlano && !usarModoPorPassos && !override?.direct && !chatOnly;
    const promptExecucao = usarModoPorPassos ? montarPromptPlanejamentoPorPassos(request) : request;
    const threadId = parentThreadId ?? crypto.randomUUID();
    const runId = crypto.randomUUID();
    if (usarModoPorPassos) {
      planningRunIdRef.current = {
        runId,
        planThreadId: threadId,
        originalRequest: request,
        selectedAgentId: targetAgentId,
        attachments: [...anexos],
      };
    }
    const anexosDaConversa = contextoThread.flatMap((message) => message.attachments ?? []);
    const imagensDaConversa = chatOnly
      ? contextoThread.flatMap((message) => message.images ?? []).filter((image) => image.root === "chat").map((image) => image.path)
      : [];
    const imagensAnexadas = anexos.filter((path) => /\.(?:png|jpe?g|gif|webp|bmp|avif)$/i.test(path)).map((path) => ({ root: "attachment", path }));
    setMessages((current) => [...current, { id: parentThreadId ? crypto.randomUUID() : threadId, threadId: parentThreadId ?? undefined, role: "user", text: request, qualityCorrection: override?.qualityCorrection ? { label: override.qualityCorrection } : undefined, avatar: avatarGuardavel(profile.avatar), name: profile.name, images: imagensAnexadas.length ? imagensAnexadas : undefined, attachments: anexos.length ? anexos : undefined }]);
    if (!override) {
      setThreadRespostaId(null);
      atualizarDraft("", true);
      setFiles([]);
    }
    setError(null);
    const agenteAtualObj = agenteDaThread ? agents.find((a) => a.id === agenteDaThread) : undefined;
    const novoAgenteObj = targetAgentId ? agents.find((a) => a.id === targetAgentId) : undefined;
    const ehTrocaDeAgenteNoDev = !chatOnly && Boolean(parentThreadId) && Boolean(agenteDaThread) && Boolean(targetAgentId) && agenteDaThread !== targetAgentId && !override?.direct;
    const anexosCompletos = [...new Set([...anexos, ...anexosDaConversa, ...imagensDaConversa])];

    if (threadId) {
      const querFecharThread = /\b(?:pode\s+fechar|fechar|concluir|encerrar|finalizar)\s+(?:essa|esta|a)\s+(?:thread|conversa)\b/i.test(text);
      const querReabrirThread = /\b(?:reabrir|reabra|voltar|mudar)\b.*\b(?:thread|conversa|progresso|in\s*progress|aberta)\b/i.test(text);
      if (querFecharThread || querReabrirThread) {
        const novoStatus: "in_progress" | "done" = querFecharThread ? "done" : "in_progress";
        setMessages((current) => current.map((item) => item.id === threadId ? { ...item, threadStatus: novoStatus } : item));
      }
    }

    if (ehTrocaDeAgenteNoDev && agenteAtualObj && novoAgenteObj) {
      const mensagensThread = mensagensAtuais.current.filter(
        (m) => m.id === threadId || m.threadId === threadId,
      );
      const pedidoOriginal = mensagensThread.find((m) => m.role === "user")?.text.trim() ?? "";
      const tarefasThread = (tasks ?? []).filter((tk) => tk.threadId === threadId);
      const arquivosAlterados = [...new Set([
        ...mensagensThread.flatMap((m) => m.changes?.map((c) => c.path) ?? []),
        ...mensagensThread.flatMap((m) =>
          (m.tools ?? [])
            .filter((tl) => ehAlteracaoDeArquivo(tl.name) && (tl.summary.trim() || tl.input?.trim()))
            .map((tl) => alvoDaFerramenta(tl, projetoAtual?.root))
            .filter(Boolean),
        ),
      ])].slice(0, 30);
      const entregasRecentes = mensagensThread
        .filter((m) => m.role === "assistant" && !m.id?.startsWith("tarefa:") && m.text.trim().length > 0)
        .slice(-4)
        .map((m) => {
          const autor = m.name || "Agente";
          const resumo = m.text.trim().length > 600 ? `${m.text.trim().slice(0, 600)}…` : m.text.trim();
          return `### ${autor}\n${resumo}`;
        });

      const secoesHandoff: string[] = [
        `Você está assumindo esta tarefa após @${agenteAtualObj.name}. Use o mapa estruturado abaixo sem precisar reler o histórico antigo.`,
      ];
      if (pedidoOriginal) {
        secoesHandoff.push(`## Pedido original\n${pedidoOriginal.slice(0, 1000)}`);
      }
      if (tarefasThread.length > 0) {
        const checklist = tarefasThread
          .map((tk) => {
            const box = tk.status === "completed" ? "[x]" : tk.status === "in-progress" ? "[~]" : "[ ]";
            return `- ${box} **@${tk.agentName}**: ${tk.title}`;
          })
          .join("\n");
        secoesHandoff.push(`## Mapa do plano / tarefas\n${checklist}`);
      }
      if (arquivosAlterados.length > 0) {
        secoesHandoff.push(`## Arquivos já alterados\n${arquivosAlterados.map((p) => `- \`${p}\``).join("\n")}`);
      }
      if (entregasRecentes.length > 0) {
        secoesHandoff.push(`## Resumo das últimas entregas\n${entregasRecentes.join("\n\n")}`);
      }
      secoesHandoff.push(`## Nova solicitação do usuário\n${request}`);

      const promptNovoAgente = secoesHandoff.join("\n\n");
      setMessages((current) => [
        ...current,
        {
          id: crypto.randomUUID(),
          threadId,
          role: "assistant",
          text: t("Contexto e mapa do plano passados para **@{name}**.", { name: novoAgenteObj.name }),
          name: agenteAtualObj.name,
          agentId: agenteAtualObj.id,
          avatar: avatarGuardavel(agenteAtualObj.avatar),
        },
      ]);

      enfileirarPedido({
        request: promptNovoAgente,
        selectedAgentId: novoAgenteObj.id,
        chatOnly: false,
        planMode: usarPlano,
        attachments: anexosCompletos,
        threadId,
        runId,
      });

      if (running) {
        setAtividadeExecucao({ titulo: t("{name} na fila", { name: novoAgenteObj.name }), detalhe: t("Assumirá assim que a etapa atual terminar.") });
        return;
      }
      setRunning(true);
      setAtividadeExecucao({ titulo: t("{name} está assumindo…", { name: novoAgenteObj.name }) });
      threadEmExecucao.current = threadId;
      chatOnlyExecucao.current = false;
      proximoDaFilaRef.current();
      return;
    }

    const origemAtual = {
      chatOnly,
      projectRoot: chatOnly ? null : (projetoAtualRef.current?.root ?? null),
      chatId: chatOnly ? (chatIdAtualRef.current ?? null) : null,
    };
    if (haExecucaoNaMesmaThreadEMesmoAgente(origemAtual, threadId, targetAgentId ?? null)) {
      enfileirarPedido({ request: promptExecucao, selectedAgentId: targetAgentId, chatOnly, planMode: usarPlano, attachments: anexosCompletos, threadId, runId, origin: origemAtual });
      setAtividadeExecucao({ titulo: t("Mensagem na fila"), detalhe: t("A execução atual deste agente nesta thread termina antes de iniciar esta solicitação.") });
      return;
    }
    setRunning(true);
    setAtividadeExecucao({ titulo: t("Preparando execução…"), detalhe: anexos.length ? t("Preparando {count} arquivo(s) anexado(s)", { count: anexos.length }) : undefined });
    try {
      const pedido = { request: promptExecucao, selectedAgentId: targetAgentId, chatOnly, planMode: usarPlano, attachments: anexosCompletos, threadId, runId, origin: origemAtual };
      enfileirarPedido(pedido);
      threadEmExecucao.current = threadId;
      chatOnlyExecucao.current = chatOnly;
      proximoDaFilaRef.current();
    } catch (e) {
      if (threadEmExecucao.current) {
        window.dispatchEvent(new CustomEvent("agork:thread-status", {
          detail: { threadId: threadEmExecucao.current, status: "idle" },
        }));
      }
      setRunning(false);
      setAtividadeExecucao(null);
      setError(textoDoErro(e));
    }
  };

  // Ouvinte de `agork:inbox-decision` permanece único no bloco abaixo (#85).

  useEffect(() => {
    if (threadViewId) return;
    const threadId = threadEmExecucao.current;
    if (!threadId) return;
    if (!atividadeExecucao && arquivosEmEdicao.length === 0) {
      atividadePorThread.delete(threadId);
    } else {
      atividadePorThread.set(threadId, { atividade: atividadeExecucao, arquivos: arquivosEmEdicao });
    }
    window.dispatchEvent(new CustomEvent("agork:thread-activity", {
      detail: { threadId, atividade: atividadeExecucao, arquivos: arquivosEmEdicao },
    }));
  }, [threadViewId, atividadeExecucao, arquivosEmEdicao]);

  useEffect(() => {
    if (!threadViewId) return;
    if (externalRunning) {
      setRunning(true);
      const snapshot = atividadePorThread.get(threadViewId);
      if (snapshot?.atividade) {
        setAtividadeExecucao(snapshot.atividade);
        setArquivosEmEdicao(snapshot.arquivos);
      } else {
        setAtividadeExecucao((atual) => atual ?? { titulo: t("Agente trabalhando…") });
      }
    } else if (!runEmExecucao.current) {
      setRunning(false);
      setAtividadeExecucao(null);
      setArquivosEmEdicao([]);
    }
  }, [externalRunning, threadViewId]);

  useEffect(() => {
    if (!threadViewId) return;
    const sincronizarStatusThread = (event: Event) => {
      const detail = (event as CustomEvent<{ threadId?: string; status?: "running" | "done" | "error" | "completed" | "idle" }>).detail;
      if (!detail || detail.threadId !== threadViewId) return;
      if (detail.status === "running") {
        setRunning(true);
        const snapshot = atividadePorThread.get(threadViewId);
        if (snapshot?.atividade) {
          setAtividadeExecucao(snapshot.atividade);
          setArquivosEmEdicao(snapshot.arquivos);
        } else {
          setAtividadeExecucao((atual) => atual ?? { titulo: t("Agente trabalhando…") });
        }
      } else if (!runEmExecucao.current) {
        setRunning(false);
        setAtividadeExecucao(null);
        setArquivosEmEdicao([]);
      }
    };
    const sincronizarAtividadeThread = (event: Event) => {
      const detail = (event as CustomEvent<{ threadId?: string; atividade?: { titulo: string; detalhe?: string; toolName?: string } | null; arquivos?: string[] }>).detail;
      if (!detail || detail.threadId !== threadViewId) return;
      setAtividadeExecucao(detail.atividade ?? null);
      setArquivosEmEdicao(detail.arquivos ?? []);
    };
    const sincronizarSubagentes = (event: Event) => {
      const detail = (event as CustomEvent<{ threadId?: string; items?: Array<{ subagentRunId: string; agentId: string; agentName: string; task: string; status: "running" | "completed" | "failed" | "cancelled" }> }>).detail;
      if (!detail || (detail.threadId && detail.threadId !== threadViewId)) return;
      setSubagentesAtivos(detail.items ?? []);
    };
    window.addEventListener("agork:thread-status", sincronizarStatusThread);
    window.addEventListener("agork:thread-activity", sincronizarAtividadeThread);
    window.addEventListener("agork:subagent-status", sincronizarSubagentes);
    return () => {
      window.removeEventListener("agork:thread-status", sincronizarStatusThread);
      window.removeEventListener("agork:thread-activity", sincronizarAtividadeThread);
      window.removeEventListener("agork:subagent-status", sincronizarSubagentes);
    };
  }, [threadViewId]);

  useEffect(() => {
    if (compact && threadViewId !== null) return;
    const enviarNaThread = (event: Event) => {
      const { threadId, text, attachments, selectedAgentId, direct, preserveDraft, qualityCorrection } = (event as CustomEvent<{ threadId: string; text: string; attachments?: string[]; selectedAgentId?: string; direct?: boolean; preserveDraft?: boolean; qualityCorrection?: string }>).detail ?? {};
      if (!threadId || (!text?.trim() && !attachments?.length)) return;
      setThreadAbertaId(threadId);
      if (threadViewId === threadId && !preserveDraft) {
        atualizarDraft("", true);
        setFiles([]);
      }
      void submit({ threadId, text, attachments, selectedAgentId, direct, qualityCorrection });
    };
    window.addEventListener("agork:thread-send", enviarNaThread);
    return () => window.removeEventListener("agork:thread-send", enviarNaThread);
  });

  const threadAtivaId = threadViewId ?? threadRespostaId;
  const activeContextBlock = useMemo(
    () => (chatOnly ? getActiveContextBlock(messages) : null),
    [chatOnly, messages],
  );
  const mensagensContexto = useMemo(
    () =>
      chatOnly
        ? (activeContextBlock?.messages ?? [])
        : threadAtivaId
          ? messages.filter((m) => m.id === threadAtivaId || m.threadId === threadAtivaId)
          : [],
    [chatOnly, activeContextBlock, threadAtivaId, messages],
  );
  const contextAnalysis = useMemo(
    () =>
      analyzeContextUsage({
        mensagensContexto,
        allMessages: messages,
        selectedAgent,
        resolveAgent: agenteDaMensagem,
        chatOnly,
        hasActiveThread: Boolean(threadAtivaId),
      }),
    [mensagensContexto, messages, selectedAgent, agents, chatOnly, threadAtivaId],
  );
  const canCompactContext = mensagensContexto.length > 4;
  const canGenerateReport = useMemo(
    () =>
      chatOnly
        ? splitIntoContextBlocks(messages).some((b) => b.messages.length > 0)
        : threads.length > 0,
    [chatOnly, messages, threads.length],
  );
  const developmentBatch = useMemo(() => summarizeLatestDevelopmentBatch(tasks), [tasks]);

  useEffect(() => {
    if (compact || threadViewId || !developmentBatch?.isFinished) return;
    setMessages((prev) => {
      if (prev.some((m) => m.developmentBatch?.batchId === developmentBatch.batchId)) return prev;
      return [
        ...prev,
        {
          id: `dev-batch-${developmentBatch.batchId}`,
          role: "assistant",
          name: t("Progresso do desenvolvimento"),
          text: "",
          developmentBatch: {
            batchId: developmentBatch.batchId,
            tasks: developmentBatch.tasks,
          },
        },
      ];
    });
  }, [compact, threadViewId, developmentBatch, setMessages, t]);
  const contextAlertKey = `${chatOnly ? (activeContextBlock?.id ?? "chat") : (threadAtivaId ?? "chat")}:${contextAnalysis.level}:${Math.floor(mensagensContexto.length / 4)}`;
  const horaAtualCurta = () =>
    new Date().toLocaleTimeString(idioma, { hour: "2-digit", minute: "2-digit" });
  const criarDivisorDeContexto = (kind: "new" | "split" | "report", label: string): ChatMessage => ({
    id: `ctx-boundary-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
    role: "assistant",
    text: "",
    contextBoundary: {
      blockId: `block-${Date.now()}`,
      kind,
      label,
      createdAt: horaAtualCurta(),
    },
  });
  const compactarContextoAtual = () => {
    if (mensagensContexto.length <= 4) return;
    const antigas = mensagensContexto.slice(0, -4);
    const resumoLinhas = antigas
      .map((msg) => {
        const autor = msg.role === "user" ? t("Você") : msg.name || t("Agork");
        const trecho = (msg.text ?? "").replace(/\s+/g, " ").trim().slice(0, 160);
        return trecho ? `- ${autor}: ${trecho}${msg.text && msg.text.length > 160 ? "…" : ""}` : null;
      })
      .filter(Boolean)
      .slice(-12);
    const resumoMsg: ChatMessage = {
      id: `compact-${Date.now()}`,
      role: "assistant",
      name: t("Resumo do contexto"),
      text: `[${t("Contexto compactado")} — ${antigas.length} ${t("mensagens resumidas")}]\n${resumoLinhas.join("\n")}`,
      ...(threadAtivaId && !chatOnly ? { threadId: threadAtivaId } : {}),
    };
    if (chatOnly) {
      const idsAntigas = new Set(antigas);
      setMessages((prev) => {
        const next: ChatMessage[] = [];
        let inseriuResumo = false;
        for (const msg of prev) {
          if (idsAntigas.has(msg)) {
            if (!inseriuResumo) {
              next.push(resumoMsg);
              inseriuResumo = true;
            }
            continue;
          }
          next.push(msg);
        }
        return next;
      });
    } else if (threadAtivaId) {
      const idsAntigas = new Set(antigas.map((m) => m.id).filter(Boolean));
      const primeiraRaiz = mensagensContexto[0];
      setMessages((prev) => {
        const next: ChatMessage[] = [];
        let inseriuResumo = false;
        for (const msg of prev) {
          const pertence = msg.id === threadAtivaId || msg.threadId === threadAtivaId;
          if (!pertence) {
            next.push(msg);
            continue;
          }
          if (msg.id === primeiraRaiz?.id) {
            next.push(msg);
            if (!inseriuResumo) {
              next.push(resumoMsg);
              inseriuResumo = true;
            }
            continue;
          }
          if (msg.id && idsAntigas.has(msg.id)) continue;
          next.push(msg);
        }
        return next;
      });
    }
    setContextAlertDismissedKey(contextAlertKey);
  };
  const fazerSplitDeContexto = () => {
    const recentes = mensagensContexto.slice(-4);
    const resumoLinhas = recentes
      .map((msg) => {
        const autor = msg.role === "user" ? t("Você") : msg.name || t("Agork");
        const trecho = (msg.text ?? "").replace(/\s+/g, " ").trim().slice(0, 180);
        return trecho ? `- ${autor}: ${trecho}${msg.text && msg.text.length > 180 ? "…" : ""}` : null;
      })
      .filter(Boolean);
    const promptSplit = `${t("Continuando a partir de um split do contexto anterior:")}\n${resumoLinhas.join("\n")}\n\n${t("Próximo passo:")} `;
    if (chatOnly) {
      setMessages((prev) => [...prev, criarDivisorDeContexto("split", t("Split de contexto"))]);
    } else {
      setThreadAbertaId(null);
      setThreadRespostaId(null);
    }
    atualizarDraft(promptSplit, true);
    setContextAlertDismissedKey(null);
    composerRef.current?.focus();
  };
  const iniciarNovoContexto = () => {
    if (chatOnly) {
      setMessages((prev) => [...prev, criarDivisorDeContexto("new", t("Novo contexto"))]);
    } else {
      setThreadAbertaId(null);
      setThreadRespostaId(null);
    }
    atualizarDraft("", true);
    setContextAlertDismissedKey(null);
    composerRef.current?.focus();
  };
  const gerarReportDeTodosContextos = () => {
    const grupos = chatOnly
      ? splitIntoContextBlocks(messages).map((b) => ({ label: b.label, messages: b.messages }))
      : threads.map((th, idx) => ({
          label: th.messages[0]?.threadTitle || `${t("Thread")} #${idx + 1}`,
          messages: th.messages,
        }));
    const promptReport = buildAllContextsReportPrompt(grupos, t);
    if (chatOnly) {
      setMessages((prev) => [...prev, criarDivisorDeContexto("report", t("Contexto de report"))]);
    } else {
      setThreadAbertaId(null);
      setThreadRespostaId(null);
    }
    atualizarDraft(promptReport, true);
    setContextAlertDismissedKey(null);
    composerRef.current?.focus();
  };

  return (
    <Box
      className={compact ? "chat-central chat-central--embedded" : "chat-central"}
    >
      <Modal opened={atividadeAberta} onClose={() => setAtividadeAberta(false)} title={t("Alterações recentes nas threads")} size="lg" centered>
        <Stack gap="lg">
          <Box>
            <Text size="sm" fw={600} mb="xs">{t("Arquivos alterados")}</Text>
            {alteracoesRecentes.length ? <Stack gap="xs">{alteracoesRecentes.map(({ change, threadId }, index) => <Paper key={`${threadId}:${change.path}:${index}`} p="sm" withBorder radius="md">
              <Group justify="space-between" gap="sm"><Text size="sm" fw={500} truncate>{change.path}</Text>{!disableThreads && <Button size="compact-xs" variant="light" onClick={() => window.dispatchEvent(new CustomEvent("agork:thread-open", { detail: threadId }))}>{t("Abrir thread")}</Button>}</Group>
              <Group gap="xs" mt={4}><Text size="xs" c="green">+{change.additions}</Text><Text size="xs" c="red">-{change.deletions}</Text></Group>
              {change.diffAvailable !== false && <Box component="pre" className="chat-diff-code chat-activity-diff">{linhasDoDiff(change.original, change.updated).slice(0, 24).map((line, lineIndex) => <div key={lineIndex} className={`chat-diff-line chat-diff-line--${line.tipo}`}>{line.tipo === "adicionada" ? "+ " : line.tipo === "removida" ? "− " : "  "}{line.texto || " "}</div>)}</Box>}
            </Paper>)}</Stack> : <Text size="sm" c="dimmed">{t("Nenhum arquivo alterado ainda.")}</Text>}
          </Box>
          <Box>
            <Text size="sm" fw={600} mb="xs">{t("Imagens criadas ou editadas")}</Text>
            {imagensRecentes.length ? <Group gap="sm" wrap="wrap">{imagensRecentes.map((image, index) => <UnstyledButton key={`${image.root}:${image.path}:${index}`} className="chat-activity-image" onClick={() => setImagemAtividade(image.path)}><MiniaturaAnexo path={image.path} tamanho={90} projeto={image.root === projetoAtual?.root} /><Text size="xs" truncate title={image.path}>{image.path.split(/[\\/]/).at(-1)}</Text></UnstyledButton>)}</Group> : <Text size="sm" c="dimmed">{t("Nenhuma imagem criada ou editada ainda.")}</Text>}
          </Box>
        </Stack>
      </Modal>
      <Modal opened={taskFormOpen} onClose={() => setTaskFormOpen(false)} title={t("Estruturar tarefa")} centered>
        <Stack gap="sm">
          <Text size="sm" c="dimmed">{t("Defina o objetivo e como reconhecer que a tarefa terminou. O pedido será colocado no chat para revisar antes de enviar.")}</Text>
          <TextInput autoFocus required label={t("Task title")} placeholder={t("Ex.: Corrigir fluxo de autenticação")} value={taskTitle} onChange={(event) => setTaskTitle(event.currentTarget.value)} />
          <Textarea required label={t("Task goal")} placeholder={t("O que deve ser feito? Inclua contexto e limites importantes.")} minRows={3} autosize value={taskGoal} onChange={(event) => setTaskGoal(event.currentTarget.value)} />
          <Textarea label={t("Success criteria")} placeholder={t("Uma condição por linha (opcional)")} minRows={2} autosize value={taskDoneWhen} onChange={(event) => setTaskDoneWhen(event.currentTarget.value)} />
          <Group justify="flex-end">
            <Button variant="subtle" onClick={() => setTaskFormOpen(false)}>{t("Cancelar")}</Button>
            <Button onClick={inserirTarefaEstruturada} disabled={!taskTitle.trim() || !taskGoal.trim()}>{t("Add to chat")}</Button>
          </Group>
        </Stack>
      </Modal>
      <Modal opened={imagemAtividade !== null} onClose={() => setImagemAtividade(null)} title={imagemAtividade?.split(/[\\/]/).at(-1)} size="xl" centered><Box className="chat-activity-image-full">{imagemAtividade && <ImagemCarregavel source={imagemAtividade} alt={imagemAtividade.split(/[\\/]/).at(-1) ?? t("Imagem")} escopo={messages.some((message) => message.images?.some((image) => image.path === imagemAtividade && image.root === projetoAtual?.root)) ? "projeto" : "externa"} />}</Box></Modal>
      {(() => {
        return (
          <Group
            className="agork-top-header" data-tauri-drag-region
            h={44}
            justify="space-between"
            align="center"
            px="md"
            gap="sm"
            wrap="nowrap"
            style={{
              borderBottom: "1px solid var(--mantine-color-default-border)",
              flexShrink: 0,
            }}
          >
            <Group gap="xs" align="center" wrap="nowrap" miw={0} data-tauri-drag-region>
              {!sidebarAberta && onExpandirSidebar && (
                <Tooltip label={t("Expandir sidebar")} position="bottom" withArrow>
                  <ActionIcon
                    variant="subtle"
                    color="gray"
                    size="sm"
                    onClick={onExpandirSidebar}
                    aria-label={t("Expandir sidebar")}
                  >
                    <IconLayoutSidebarLeftExpand size={16} stroke={1.7} />
                  </ActionIcon>
                </Tooltip>
              )}
              {threadViewId ? (
                <Text size="xs" fw={600} lh={1} truncate="end">{t("Thread")}</Text>
              ) : chatOnly || !projetoAtual ? (
                <Text size="xs" fw={600} lh={1} truncate="end">{t("Chat")}</Text>
              ) : (
                <>
                  <Text size="xs" fw={600} lh={1} truncate="end">
                    {projetoAtual.appearance?.displayName || projetoAtual.name}
                  </Text>
                  {branchAtual && (
                    <Tooltip label={t("Abrir controle de versão")} withinPortal>
                      <Badge
                        size="xs"
                        variant="light"
                        color="gray"
                        radius="xl"
                        tt="none"
                        leftSection={<IconGitBranch size={11} />}
                        style={{
                          fontFamily: "var(--mantine-font-family-monospace)",
                          cursor: onAbrirGit ? "pointer" : "default",
                        }}
                        onClick={onAbrirGit}
                      >
                        {branchAtual}
                      </Badge>
                    </Tooltip>
                  )}
                  {activeWorktree && (
                    <Tooltip label={t("Worktree ativa: {path} (clique para sair)", { path: activeWorktree.path })} withinPortal>
                      <Badge
                        size="xs"
                        variant="filled"
                        color="teal"
                        radius="xl"
                        tt="none"
                        rightSection={<IconX size={10} />}
                        style={{ cursor: "pointer" }}
                        onClick={() => selecionarWorktree(null)}
                      >
                        WT: {activeWorktree.branch}
                      </Badge>
                    </Tooltip>
                  )}
                  {projectEnvs && projectEnvs.environments.length > 0 && (
                    <Menu position="bottom-start" shadow="md" radius="md" withinPortal>
                      <Menu.Target>
                        <Badge
                          component="button"
                          type="button"
                          aria-label={t("Selecionar ambiente do projeto")}
                          size="xs"
                          variant="light"
                          color="teal"
                          radius="xl"
                          tt="none"
                          leftSection={<IconServer size={11} />}
                          style={{ cursor: "pointer" }}
                        >
                          {projectEnvs.environments.find((e) => e.id === projectEnvs.activeId)?.name ?? t("Ambiente")}
                        </Badge>
                      </Menu.Target>
                      <Menu.Dropdown>
                        <Menu.Label>{t("Environment")}</Menu.Label>
                        {projectEnvs.environments.map((env) => (
                          <Menu.Item
                            key={env.id}
                            rightSection={env.id === projectEnvs.activeId ? <IconCheck size={13} /> : undefined}
                            onClick={() => {
                              if (!projetoAtual?.root) return;
                              void setActiveEnvironment(env.id, projetoAtual.root)
                                .then(() => {
                                  setProjectEnvs((cur) => (cur ? { ...cur, activeId: env.id } : cur));
                                  window.dispatchEvent(new Event("agork:environments-changed"));
                                })
                                .catch(() => {});
                            }}
                          >
                            {env.name}
                          </Menu.Item>
                        ))}
                      </Menu.Dropdown>
                    </Menu>
                  )}
                </>
              )}
            </Group>
            <Group gap={8} wrap="nowrap">
              {threadViewId && <ThreadQualityStatus ids={messages.flatMap((message) => message.qualityGateIds ?? [])} />}
              {!chatOnly && projetoAtual && (
                <Button size="compact-xs" variant="subtle" color="gray"
                  leftSection={<IconShieldCheck size={15} />} onClick={() => setDevChecksOpen(true)}>
                  Quality Gate
                </Button>
              )}
              {!threadViewId && (() => {
                const pinnedMessages = messages
                  .map((item, idx) => ({ item, idx }))
                  .filter(({ item }) => Boolean(item.pinned) && (chatOnly || !item.threadId));
                return (
                  <Menu position="bottom-end" shadow="md" radius="md" width={320} withinPortal>
                    <Menu.Target>
                      <Tooltip label={pinnedMessages.length > 0 ? t("Mensagens fixadas ({count})", { count: pinnedMessages.length }) : t("Mensagens fixadas")} withinPortal>
                        <ActionIcon
                          variant={pinnedMessages.length > 0 ? "light" : "subtle"}
                          color={pinnedMessages.length > 0 ? "yellow" : "gray"}
                          size="sm"
                          aria-label={t("Mensagens fixadas")}
                          style={{ position: "relative" }}
                        >
                          {pinnedMessages.length > 0 ? <IconPinFilled size={14} /> : <IconPin size={14} />}
                          {pinnedMessages.length > 0 && (
                            <Badge
                              size="xs"
                              circle
                              color="yellow"
                              variant="filled"
                              style={{ position: "absolute", top: -5, right: -6, minWidth: 15, height: 15, padding: 0, fontSize: 10 }}
                            >
                              {pinnedMessages.length}
                            </Badge>
                          )}
                        </ActionIcon>
                      </Tooltip>
                    </Menu.Target>
                    <Menu.Dropdown>
                      <Menu.Label>{t("Mensagens fixadas")}</Menu.Label>
                      {pinnedMessages.length === 0 ? (
                        <Box px="sm" py="xs">
                          <Text size="xs" c="dimmed">{t("Nenhuma mensagem fixada neste chat.")}</Text>
                        </Box>
                      ) : (
                        <ScrollArea.Autosize mah={280}>
                          {pinnedMessages.map(({ item, idx }) => {
                            const autor = item.role === "user" ? (item.name || t("Você")) : (item.name || t("Agork"));
                            const preview = textoVisivelDaMensagem(item.text).replace(/\s+/g, " ").trim() || t("(sem texto)");
                            const targetId = `chat-msg-${item.id ?? idx}`;
                            return (
                              <Menu.Item
                                key={item.id ?? `pinned-${idx}`}
                                onClick={() => {
                                  document.getElementById(targetId)?.scrollIntoView({ behavior: "smooth", block: "center" });
                                }}
                                rightSection={
                                  <ActionIcon
                                    size="xs"
                                    variant="subtle"
                                    color="gray"
                                    aria-label={t("Desafixar mensagem")}
                                    onClick={(event) => {
                                      event.stopPropagation();
                                      setMessages((current) => current.map((m, i) => i === idx ? { ...m, pinned: false } : m));
                                    }}
                                  >
                                    <IconX size={12} />
                                  </ActionIcon>
                                }
                              >
                                <Stack gap={2} style={{ minWidth: 0 }}>
                                  <Text size="xs" fw={600} truncate>{autor}</Text>
                                  <Text size="xs" c="dimmed" lineClamp={2}>{preview}</Text>
                                </Stack>
                              </Menu.Item>
                            );
                          })}
                        </ScrollArea.Autosize>
                      )}
                    </Menu.Dropdown>
                  </Menu>
                );
              })()}
              <ContextUsageBar
                analysis={contextAnalysis}
                canCompact={canCompactContext}
                canReport={canGenerateReport}
                onCompact={compactarContextoAtual}
                onSplit={fazerSplitDeContexto}
                onNewContext={iniciarNovoContexto}
                onGenerateReport={gerarReportDeTodosContextos}
                t={t}
              />
            {onAlternarSplit && (
              <Tooltip label={splitAberto ? t("Fechar painel dividido") : t("Abrir painel dividido")} withinPortal>
                <ActionIcon
                  variant={splitAberto ? "light" : "subtle"}
                  color={splitAberto ? "blue" : "gray"}
                  size="sm"
                  onClick={onAlternarSplit}
                  aria-label={splitAberto ? t("Fechar painel dividido") : t("Abrir painel dividido")}
                  aria-pressed={splitAberto}
                >
                  {splitAberto ? <IconLayoutSidebarRightCollapse size={16} stroke={1.6} /> : <IconLayoutSidebarRightExpand size={16} stroke={1.6} />}
                </ActionIcon>
              </Tooltip>
            )}
            {onAlternarMaximizado && (
              <Tooltip label={maximizado ? t("Restaurar drawer") : t("Maximizar drawer")} withinPortal>
                <ActionIcon
                  variant={maximizado ? "light" : "subtle"}
                  color={maximizado ? "blue" : "gray"}
                  size="sm"
                  aria-label={maximizado ? t("Restaurar drawer") : t("Maximizar drawer")}
                  aria-pressed={maximizado}
                  onClick={onAlternarMaximizado}
                >
                  {maximizado ? <IconArrowsMinimize size={16} stroke={1.6} /> : <IconArrowsMaximize size={16} stroke={1.6} />}
                </ActionIcon>
              </Tooltip>
            )}
            {onFechar && (
              <Tooltip label={t("Fechar")} withinPortal>
                <ActionIcon variant="subtle" color="gray" size="sm" aria-label={t("Fechar painel")} onClick={onFechar}>
                  <IconX size={16} stroke={1.6} />
                </ActionIcon>
              </Tooltip>
            )}
            </Group>
          </Group>
        );
      })()}
      <ScrollArea className="chat-central__history" type="auto" offsetScrollbars viewportRef={scrollViewportRef}
        onScrollPositionChange={() => {
          const viewport = scrollViewportRef.current;
          if (viewport) seguirFimDoHistorico.current = viewport.scrollHeight - viewport.scrollTop - viewport.clientHeight < 80;
        }}>
        {hasOlder && !threadViewId && <Group justify="center" my="xs">
          <Button size="compact-xs" variant="light" loading={loadingOlder} onClick={() => void carregarMaisAntigas()}>
            {t("Carregar mensagens anteriores")}
          </Button>
          {erroPaginaAnterior && <Text size="xs" c="red">{t("Não foi possível carregar o histórico.")}</Text>}
        </Group>}
        {messages.length === 0 ? (
          <Stack className="chat-central__welcome" align="center" gap="sm">
            <Avatar size={52} radius="xl" color="gray" variant="light"><IconCpu size={24} stroke={1.5} /></Avatar>
            <Text size="xl" fw={600}>{t("Em que posso ajudar?")}</Text>
            <Text size="sm" c="dimmed" ta="center">{t("Descreva uma tarefa. Use @ para incluir arquivos e / para chamar uma skill.")}</Text>
          </Stack>
        ) : (
          <Stack className="chat-central__messages" gap="xs">
            {(() => {
              const allItems = threadViewId || chatOnly
                ? messages
                    .map((message, index) => ({ thread: { id: message.threadId ?? message.id ?? `msg-${index}`, messages: [message] }, message, index }))
                    .filter(({ message }) => Boolean(message.contextBoundary || message.developmentBatch) || [...activeRunsRef.current.values()].some(run => run.messageId === message.id) || message.role !== "assistant" || Boolean(message.text.trim() || message.tools?.length || message.images?.length || message.changes?.length || message.qualityGateIds?.length))
                : threads.map((thread) => ({ thread, message: thread.messages[0], index: indicePorMensagem.get(thread.messages[0]) ?? -1 }));
              const hiddenCount = Math.max(0, allItems.length - visibleHistoryCount);
              const visibleItems = hiddenCount > 0 ? allItems.slice(-visibleHistoryCount) : allItems;
              return (
                <>
                  {hiddenCount > 0 && (
                    <Group justify="center" gap="xs" my="xs">
                      <Button
                        size="compact-xs"
                        variant="light"
                        color="gray"
                        onClick={() => setVisibleHistoryCount((count) => count + 40)}
                      >
                        {t("Carregar anteriores ({count} ocultas)", { count: hiddenCount })}
                      </Button>
                      <Button
                        size="compact-xs"
                        variant="subtle"
                        color="gray"
                        onClick={() => setVisibleHistoryCount(allItems.length)}
                      >
                        {t("Mostrar tudo")}
                      </Button>
                    </Group>
                  )}
                  {visibleItems.map(({ thread, message, index }) => {
              if (message.developmentBatch) {
                const summary = summarizeLatestDevelopmentBatch(message.developmentBatch.tasks);
                if (!summary) return null;
                return (
                  <DevelopmentProgressCard
                    key={message.id ?? `dev-batch-${message.developmentBatch.batchId}`}
                    summary={summary}
                    variant="inline"
                    t={t}
                  />
                );
              }
              if (message.contextBoundary) {
                const boundary = message.contextBoundary;
                const badgeColor = boundary.kind === "report" ? "teal" : boundary.kind === "split" ? "grape" : "blue";
                return (
                  <Divider
                    key={message.id ?? `ctx-boundary-${index}`}
                    my="sm"
                    labelPosition="center"
                    label={
                      <Badge size="xs" variant="light" color={badgeColor}>
                        {boundary.createdAt ? `${boundary.label} · ${boundary.createdAt}` : boundary.label}
                      </Badge>
                    }
                  />
                );
              }
              const mostrarBotaoThread = !threadViewId && !disableThreads && (!chatOnly || (message.role === "user" && usuarioPediuThread(message.text)));
              const replies = (threadViewId || chatOnly) ? [] : thread.messages.slice(1);
              const qualityMessage = message.qualityGateIds?.length ? message
                : !threadViewId && !chatOnly ? [...thread.messages].reverse().find((item) => item.qualityGateIds?.length) : undefined;
              const aberta = threadAbertaId === thread.id;
              const agent = agenteDaMensagem(message);
              const model = message.model ?? agent?.model;
              const tool = message.tool ?? agent?.tool;
              const role = message.agentRole ?? agent?.role;
              const toolLabel = FERRAMENTAS.find((item) => item.valor === tool)?.rotulo ?? tool;
              const authorName = message.role === "user" ? message.name || t("Você") : message.name || t("Agork");
              const respostaAtiva = message.role === "assistant" && [...activeRunsRef.current.values()].some(run => run.messageId === message.id);
              const avatarContent = (
                <Tooltip label={authorName} position="top" withinPortal>
                  <span style={{ display: "inline-flex" }}>{avatarVisual(message, 26)}</span>
                </Tooltip>
              );
              return (
              <ChatMessageRow key={message.id ?? index} id={`chat-msg-${message.id ?? index}`} role={message.role}>
                <Box className="chat-message__body">
                  <Group className="chat-message__row" align="flex-start" gap={8} wrap="nowrap" w="100%">
                    <Box className="chat-message__avatar" pt={2}>
                      {agent ? (
                        <Popover position="bottom-start" shadow="md" radius="md" withArrow>
                          <Popover.Target>
                            <UnstyledButton className="chat-agent-avatar-trigger" aria-label={`${message.name}: ${t("Agent details")}`}>
                              {avatarContent}
                            </UnstyledButton>
                          </Popover.Target>
                          <Popover.Dropdown className="chat-agent-card">
                            <Stack gap="sm" align="center">
                              {avatarVisual(message, 48)}
                              <Text fw={600} ta="center">{message.name}</Text>
                            </Stack>
                            <Stack gap="xs" mt="md">
                              <Group justify="space-between" gap="md" wrap="nowrap"><Text size="xs" c="dimmed">{t("Model")}</Text><Text size="xs" ta="right">{model || "—"}</Text></Group>
                              <Group justify="space-between" gap="md" wrap="nowrap"><Text size="xs" c="dimmed">{t("Tool")}</Text><Text size="xs" ta="right">{toolLabel || "—"}</Text></Group>
                              <Group justify="space-between" gap="md" wrap="nowrap"><Text size="xs" c="dimmed">{t("Role")}</Text><Text size="xs" ta="right">{role || "—"}</Text></Group>
                            </Stack>
                          </Popover.Dropdown>
                        </Popover>
                      ) : avatarContent}
                    </Box>
                    <Box style={{ flex: 1, minWidth: 0 }}>
                  {message.role === "assistant" && <Group gap={6} wrap="nowrap" mb={4}>
                    <Text size="sm" fw={600} truncate>{authorName}</Text>
                    {model && <Text size="xs" c="dimmed" truncate>{model}</Text>}
                    {respostaAtiva && <Text size="xs" c="dimmed" role="status">{t("Trabalhando")}</Text>}
                    <ElapsedTimer running={respostaAtiva} resetKey={message.id ?? null}
                      startedAt={message.startedAt} finishedAt={message.finishedAt} />
                  </Group>}
                  {(() => {
                    const textoBolha = message.role === "assistant"
                      ? message.text.replace(/^\s*\[PERGUNTAS\]\s*/, "").replace(/\s*\[denied:[^\]]+\]/g, "")
                      : textoVisivelDaMensagem(message.text);
                    const temDenied = message.role === "assistant" && /\[denied:([^\]]+)\]/.test(message.text);
                    if (!textoBolha.trim() && !temDenied && !message.partes?.length) return null;
                    return (
                  <Box className="chat-message__bubble">
                    {message.qualityCorrection ? <details><summary>{t("Pedido de correção: {label}", { label: message.qualityCorrection.label })}</summary>
                      <TextoFormatado text={textoBolha} temProjeto={Boolean(projetoAtual)} agents={agents} />
                    </details> : message.role === "assistant" && message.partes ? <RespostaDoAgente
                      message={message}
                      contexto={contextoResposta}
                      streaming={respostaAtiva}
                      renderText={(part) => <TextoFormatado text={part.replace(/^\s*\[PERGUNTAS\]\s*/, "").replace(/\s*\[denied:[^\]]+\]/g, "")}
                        temProjeto={Boolean(projetoAtual)} agents={agents}
                        streaming={[...activeRunsRef.current.values()].some((r) => r.messageId === message.id)} />}
                      renderTools={(tools) => {
                        const visible = keepToolActivityInChat || [...activeRunsRef.current.values()].some(run => run.messageId === message.id)
                          ? tools : tools.filter(tool => Boolean(tool.edits?.length));
                        return visible.length ? <ToolActivitySequence tools={visible} projectRoot={projetoAtual?.root} t={t}
                          onCommentLine={(payload) => {
                            const snippet = payload.lineText.trim();
                            const formatted = ["Revisão inline em `" + payload.path + ":" + payload.lineNumber + "`:",
                              snippet ? "```\n" + snippet + "\n```" : "", payload.comment].filter(Boolean).join("\n\n");
                            atualizarDraft((current) => [current.trim(), formatted].filter(Boolean).join("\n\n"), true);
                            composerRef.current?.focus();
                          }} /> : null;
                      }}
                    /> : <TextoFormatado text={textoBolha} temProjeto={Boolean(projetoAtual)} agents={agents}
                      streaming={[...activeRunsRef.current.values()].some((r) => r.messageId === message.id)} />}
                    {message.role === "assistant" && (
                      <RealignmentCard
                        text={textoBolha}
                        agents={agents}
                        projectRoot={projetoAtual?.root ?? null}
                      />
                    )}
                    {temDenied && (() => {
                      const match = message.text.match(/\[denied:([^\]]+)\]/);
                      const deniedActions = (match?.[1] ?? "").split(",").map((a) => a.trim()).filter(Boolean);
                      if (!deniedActions.length) return null;
                      const threadMsgs = message.threadId
                        ? messages.filter((m) => m.id === message.threadId || m.threadId === message.threadId)
                        : messages;
                      const lastUserMsg = [...threadMsgs].reverse().find((m) => m.role === "user");
                      const targetAgent =
                        agents.find((a) => a.id === message.agentId && a.tool === "antigravity") ??
                        agents.find((a) => a.id === ([...threadMsgs].reverse().find((m) => m.role === "assistant" && m.agentId)?.agentId) && a.tool === "antigravity") ??
                        agents.find((a) => a.tool === "antigravity");
                      if (!targetAgent) return null;
                      return (
                        <Group mt="xs" gap="xs">
                          <Button
                            size="xs"
                            variant="light"
                            color="orange"
                            onClick={async () => {
                              try {
                                const currentPerms = await lerPermissoesAntigravityAgente(targetAgent.id);
                                const nextPerms = [...new Set([...currentPerms, ...deniedActions.map((a) => `${a}(*)`)])];
                                await salvarPermissoesAntigravityAgente(targetAgent.id, nextPerms);
                                if (lastUserMsg) {
                                  const targetThreadId = message.threadId ?? lastUserMsg.id ?? crypto.randomUUID();
                                  void submit({
                                    text: lastUserMsg.text,
                                    threadId: targetThreadId,
                                    attachments: lastUserMsg.attachments,
                                    selectedAgentId: targetAgent.id,
                                  });
                                }
                              } catch (err) {
                                setError(textoDoErro(err));
                              }
                            }}
                          >
                            {t("Liberar")} {deniedActions.join(", ")} {t("e tentar novamente")}
                          </Button>
                        </Group>
                      );
                    })()}
                  </Box>
                    );
                  })()}
                  {message.role === "assistant" && message.usage && (message.usage.inputTokens > 0 || message.usage.outputTokens > 0) && (() => {
                    const total = message.usage.inputTokens + message.usage.outputTokens;
                    const compacto = total >= 1000 ? `${(total / 1000).toFixed(1)}k tok` : `${total} tok`;
                    return (
                      <Group justify="flex-end" mt={4}>
                        <Tooltip
                          label={t("Entrada: {input} · Saída: {output} · Total: {total} tokens", {
                            input: message.usage.inputTokens.toLocaleString(idioma),
                            output: message.usage.outputTokens.toLocaleString(idioma),
                            total: total.toLocaleString(idioma),
                          })}
                          withinPortal
                        >
                          <Badge size="xs" variant="light" color="gray" tt="none">{compacto}</Badge>
                        </Tooltip>
                      </Group>
                    );
                  })()}
                    </Box>
                    <Group className="chat-message__actions" gap={4} wrap="nowrap" style={{ flexShrink: 0 }}>
                      <Tooltip label={t("Responder esta mensagem")} withinPortal>
                        <ActionIcon
                          variant="subtle"
                          color="gray"
                          size="xs"
                          aria-label={t("Responder esta mensagem")}
                          onClick={() => {
                            const trecho = textoVisivelDaMensagem(message.text).replace(/\s+/g, " ").trim().slice(0, 180);
                            const citacao = trecho ? `> **${authorName}**: ${trecho}${message.text.trim().length > 180 ? "…" : ""}` : `> **${authorName}**`;
                            if (!chatOnly && !disableThreads && !threadViewId && thread.id) {
                              setThreadRespostaId(thread.id);
                            }
                            atualizarDraft((current) => [citacao, current.trim()].filter(Boolean).join("\n\n"), true);
                            composerRef.current?.focus();
                          }}
                        >
                          <IconArrowBackUp size={13} />
                        </ActionIcon>
                      </Tooltip>
                      {!threadViewId && (
                        <Tooltip label={message.pinned ? t("Desafixar mensagem") : t("Fixar mensagem")} withinPortal>
                          <ActionIcon
                            variant="subtle"
                            color={message.pinned ? "yellow" : "gray"}
                            size="xs"
                            aria-label={message.pinned ? t("Desafixar mensagem") : t("Fixar mensagem")}
                            onClick={() => {
                              setMessages((current) => current.map((item, messageIndex) => messageIndex === index
                                ? { ...item, pinned: !item.pinned }
                                : item));
                            }}
                          >
                            {message.pinned ? <IconPinFilled size={13} /> : <IconPin size={13} />}
                          </ActionIcon>
                        </Tooltip>
                      )}
                      <ActionIcon variant="subtle" color="red" size="xs" aria-label={t("Excluir mensagem")} onClick={async () => {
                        const excluirEmCascata = !threadViewId || message.id === threadViewId;
                        if (!(await confirmar({ titulo: t("Excluir mensagem?"), texto: excluirEmCascata ? t("A mensagem e as respostas ligadas a ela serão apagadas. Não dá para desfazer.") : t("A mensagem será apagada. Não dá para desfazer."), acao: t("Excluir") }))) return;
                        setMessages((current) => current.filter((item, messageIndex) => excluirEmCascata
                          ? item.id !== thread.id && item.threadId !== thread.id
                          : messageIndex !== index));
                        if (excluirEmCascata && threadAbertaId === thread.id) {
                          setThreadAbertaId(null);
                          window.dispatchEvent(new Event("agork:thread-close"));
                        }
                      }}>
                        <IconTrash size={13} />
                      </ActionIcon>
                    </Group>
                  </Group>
                {message.role === "assistant" && ![...activeRunsRef.current.values()].some((r) => r.messageId === message.id)
                  && prsParaMensagem(message.text, message.pullRequests, pullHosts).map((pr) => <CartaoPullRequest
                    key={pr.url} pr={pr} projectRoot={chatOnly ? null : projetoAtual?.root ?? null} startedAt={message.pullRequestRunStartedAt} />)}
                {message.role === "assistant" && !chatOnly && !message.pullRequests?.length && message.pullRequestRunStartedAt && projetoAtual
                  && ![...activeRunsRef.current.values()].some((r) => r.messageId === message.id) && <DetectarPullRequests
                    text={message.text} startedAt={message.pullRequestRunStartedAt} projectRoot={projetoAtual.root}
                    onFound={(prs) => {
                      setMessages((current) => current.map((m, i) => i === index ? { ...m, pullRequests: prs } : m));
                      window.dispatchEvent(new CustomEvent("agork:pull-request-created", { detail: prs }));
                    }} />}
                {message.images?.filter((image) => image.root === "attachment").map((image) => <MiniaturaAnexo key={image.path} path={image.path} />)}
                {!message.partes && message.tools && message.tools.length > 0 && (
                  keepToolActivityInChat ||
                  (running && Boolean(message.id && mensagemAgenteAtual.current === message.id)) ||
                  message.tools.some((tool) => tool.status === "running")
                ) && (
                  <ToolActivitySequence tools={message.tools} projectRoot={projetoAtual?.root} t={t}
                    onCommentLine={(payload) => {
                      const snippet = payload.lineText.trim();
                      const formatted = [
                        `Revisão inline em \`${payload.path}:${payload.lineNumber}\`:`,
                        snippet ? `\`\`\`\n${snippet}\n\`\`\`` : "",
                        payload.comment,
                      ].filter(Boolean).join("\n\n");
                      atualizarDraft((current) => [current.trim(), formatted].filter(Boolean).join("\n\n"), true);
                      composerRef.current?.focus();
                    }} />
                )}
                {!chatOnly && message.changes && message.changes.length > 0 && <ChangesCard
                  changes={message.changes}
                  onUndo={async () => {
                    await restaurarArquivos(await Promise.all(message.changes!.map(carregarDiff)));
                    const paths = message.changes!.map(change => change.path);
                    setMessages((current) => current.map((item, messageIndex) => messageIndex === index
                      ? { ...item, changes: undefined, tools: marcarEdicoesRevertidas(item.tools, paths) } : item));
                    listarDiretorio("").then((entries) => setProjectFiles(entries.filter((entry) => !entry.isDir))).catch(() => {});
                  }}
                  onUndoFile={async (change) => {
                    await restaurarArquivos([await carregarDiff(change)]);
                    setMessages((current) => current.map((item, messageIndex) => {
                      if (messageIndex !== index) return item;
                      const remaining = (item.changes ?? []).filter((c) => c.path !== change.path);
                      return { ...item, changes: remaining.length ? remaining : undefined,
                        tools: marcarEdicoesRevertidas(item.tools, [change.path]) };
                    }));
                    listarDiretorio("").then((entries) => setProjectFiles(entries.filter((entry) => !entry.isDir))).catch(() => {});
                  }}
                  onCommentLine={(payload) => {
                    const snippet = payload.lineText.trim();
                    const formatted = [
                      `Revisão inline em \`${payload.path}:${payload.lineNumber}\`:`,
                      snippet ? `\`\`\`\n${snippet}\n\`\`\`` : "",
                      payload.comment,
                    ].filter(Boolean).join("\n");
                    atualizarDraft((current) => [current.trim(), formatted].filter(Boolean).join("\n\n"), true);
                    composerRef.current?.focus();
                  }}
                />}
                {message.role === "assistant" && message.text.trimStart().startsWith("[PERGUNTAS]") &&
                  <Paper p="sm" mt="xs" withBorder radius="md">
                    <Text size="sm" fw={600}>{t("{name} tem perguntas para você", { name: authorName })}</Text>
                    <Button mt="xs" size="compact-xs" variant="light" onClick={() => composerRef.current?.focus()}>{t("Responder")}</Button>
                  </Paper>}
                {!chatOnly && qualityMessage?.qualityGateIds?.length ? <CartaoQualityGate
                  ids={qualityMessage.qualityGateIds}
                  onOpen={() => setDevChecksOpen(true)}
                  onAddGate={(id, previousId) => setMessages((current) => current.map((item) => item.id === qualityMessage.id
                    ? { ...item, qualityGateIds: (item.qualityGateIds ?? []).map((old) => old === previousId ? id : old) } : item))}
                  onFix={(prompt, label) => window.dispatchEvent(new CustomEvent("agork:thread-send", {
                    detail: { threadId: qualityMessage.threadId ?? thread.id, text: prompt, selectedAgentId: qualityMessage.agentId,
                      direct: true, preserveDraft: true, qualityCorrection: label },
                  }))}
                /> : null}
                {message.images?.filter((image) => image.root === projetoAtual?.root || image.root === "chat").map((image) => <ImagemDoProjeto key={`${image.root}:${image.path}`} path={image.path} />)}
                {mostrarBotaoThread && <Group className="chat-thread-actions" gap="xs">
                  <ThreadQualityStatus ids={thread.messages.flatMap((item) => item.qualityGateIds ?? [])} />
                  {(() => {
                    const estado = estadoDaThread({ raiz: message,
                      executando: [...activeRunsRef.current.values()].some(run => run.threadId === thread.id),
                      naFila: filaExecucao.current.some(item => item.threadId === thread.id),
                      pendencia: pendingApprovalThreadId === thread.id && pendingPlan !== null ? "aprovacao" : null,
                      ultimaMensagem: thread.messages.at(-1),
                    });
                    const action = estado === "sua_vez" ? "Concluir conversa" : estado === "concluida" ? "Reabrir" : null;
                    return <Group gap={4}><IconeEstadoThread estado={estado} /><Text size="xs" c="dimmed">{t(rotuloEstadoThread(estado))}</Text>
                      {action && <Button size="compact-xs" variant="subtle" onClick={() => setMessages(current => current.map(item =>
                        item.id === thread.id ? { ...item, threadStatus: estado === "concluida" ? "in_progress" : "done" } : item))}>{t(action)}</Button>}
                      {(estado === "falhou" || estado === "cancelada") && <Button size="compact-xs" variant="subtle"
                        onClick={() => void submit({ text: message.text, threadId: thread.id, direct: true })}>{t("Tentar novamente")}</Button>}
                    </Group>;
                  })()}
                  <Button size="compact-xs" variant={aberta ? "light" : "subtle"} leftSection={<IconMessageCircle size={14} />} onClick={() => {
                    if (aberta) {
                      setThreadAbertaId(null);
                      window.dispatchEvent(new Event("agork:thread-close"));
                    } else {
                      setThreadAbertaId(thread.id);
                      window.dispatchEvent(new CustomEvent("agork:thread-open", { detail: thread.id }));
                    }
                  }}>
                    {aberta ? t("Fechar thread") : t("Abrir thread")} · {replies.length}
                  </Button>
                  {[...new Map(thread.messages.filter((m) => m.role === "assistant")
                    .flatMap((m) => prsParaMensagem(m.text, m.pullRequests, pullHosts))
                    .map((pr) => [pr.url.toLowerCase(), pr])).values()].map((pr) =>
                    <LinkExterno key={pr.url} url={pr.url} ariaLabel={t("Abrir PR {number} de {repo} no navegador", {
                      number: pr.numero, repo: `${pr.owner}/${pr.repo}`,
                    })}><Button component="span" size="compact-xs" variant="subtle">PR #{pr.numero}</Button></LinkExterno>)}
                  {(() => {
                    const input = thread.messages.reduce((acc, item) => acc + (item.usage?.inputTokens ?? 0), 0);
                    const output = thread.messages.reduce((acc, item) => acc + (item.usage?.outputTokens ?? 0), 0);
                    const total = input + output;
                    if (total <= 0) return null;
                    const compacto = total >= 1000 ? `${(total / 1000).toFixed(1)}k tok` : `${total} tok`;
                    return (
                      <Tooltip
                        label={t("Entrada: {input} · Saída: {output} · Total: {total} tokens", {
                          input: input.toLocaleString(idioma),
                          output: output.toLocaleString(idioma),
                          total: total.toLocaleString(idioma),
                        })}
                        withinPortal
                      >
                        <Badge size="xs" variant="light" color="gray" tt="none">{compacto}</Badge>
                      </Tooltip>
                    );
                  })()}
                  {aberta && <Button size="compact-xs" variant="subtle" leftSection={<IconArrowBackUp size={14} />} onClick={() => { setThreadRespostaId(thread.id); composerRef.current?.focus(); }}>{t("Responder nesta thread")}</Button>}
                </Group>}
                </Box>
              </ChatMessageRow>
              );
                  })}
                </>
              );
            })()}
          </Stack>
        )}
        {running && (chatOnly || disableThreads || Boolean(threadViewId)) &&
          ![...activeRunsRef.current.values()].some(run => Boolean(run.messageId)) && (
          <Group className="chat-central__activity" gap="xs" align="flex-start" role="status" aria-live="polite">
            <Loader size={16} color="blue" mt={2} />
            <Stack gap={4} style={{ minWidth: 0, flex: 1 }}>
              <Group gap={6} wrap="nowrap">
                {atividadeExecucao?.toolName && (() => {
                  const ToolIcon = iconeDaCategoria(categoriaDaFerramenta(atividadeExecucao.toolName));
                  return (
                    <Box component="span" aria-hidden="true" style={{ display: "inline-flex", color: "var(--mantine-color-dimmed)", flexShrink: 0 }}>
                      <ToolIcon size={14} aria-hidden="true" />
                    </Box>
                  );
                })()}
                <Text size="sm" c="dimmed" truncate>{atividadeExecucao?.titulo ?? t("Iniciando agente…")}</Text>
                <ElapsedTimer running={running} resetKey={threadViewId} />
              </Group>
              {atividadeExecucao?.detalhe && <Text size="xs" c="dimmed">{atividadeExecucao.detalhe}</Text>}
              {arquivosEmEdicao.length > 0 && (
                <Group gap={6} wrap="wrap">
                  <Text size="xs" c="dimmed">{t("Alterando:")}</Text>
                  {arquivosEmEdicao.map((arquivo) => (
                    <Badge key={arquivo} size="xs" variant="light" color="blue" leftSection={<IconFile size={11} />} tt="none">
                      {arquivo}
                    </Badge>
                  ))}
                </Group>
              )}
            </Stack>
          </Group>
        )}
        <div ref={fimDoHistorico} aria-hidden="true" />
      </ScrollArea>

      <Box className="chat-central__composer-wrap">
        {threadAberta && (
          <Group className="chat-thread-reply-bar" justify="space-between" gap="xs" wrap="nowrap">
            <Group gap="xs" wrap="nowrap" style={{ minWidth: 0 }}>
              {avatarVisual(threadAberta.messages[0], 22)}
              <Text size="xs" truncate>{t("Thread aberta: {name}", { name: threadAberta.messages[0].name || (threadAberta.messages[0].role === "user" ? t("Você") : t("Agork")) })}</Text>
            </Group>
            <Group gap={4} wrap="nowrap">
              <Button size="compact-xs" variant="light" leftSection={<IconArrowBackUp size={14} />} onClick={() => { setThreadRespostaId(threadAberta.id); composerRef.current?.focus(); }}>{t("Responder nesta thread")}</Button>
              <ActionIcon size="sm" variant="subtle" aria-label={t("Fechar thread")} onClick={() => { setThreadAbertaId(null); setThreadRespostaId((current) => current === threadAberta.id ? null : current); }}><IconX size={14} /></ActionIcon>
            </Group>
          </Group>
        )}
        {error && <Alert color="red" mb="sm" withCloseButton onClose={() => setError(null)}>{error}</Alert>}
        {!compact && !threadViewId && contextAnalysis.level !== "normal" && contextAlertDismissedKey !== contextAlertKey && (
          <ContextHighConsumptionBanner
            analysis={contextAnalysis}
            canCompact={canCompactContext}
            onCompact={compactarContextoAtual}
            onSplit={fazerSplitDeContexto}
            onNewContext={iniciarNovoContexto}
            onDismiss={() => setContextAlertDismissedKey(contextAlertKey)}
            t={t}
          />
        )}
        {!compact && !threadViewId && developmentBatch && !developmentBatch.isFinished && (
          <DevelopmentProgressCard key={developmentBatch.batchId} summary={developmentBatch} variant="docked" t={t} />
        )}
        {pendingPlan?.trimStart().startsWith("[PERGUNTAS]") && (!threadViewId || !pendingApprovalThreadId || threadViewId === pendingApprovalThreadId) &&
          <Paper p="sm" mb="xs" withBorder radius="md">
            <Text size="sm" fw={600}>{t("O agente tem perguntas para você")}</Text>
            <TextoFormatado text={pendingPlan.trimStart().replace(/^\[PERGUNTAS\]\s*/, "")} temProjeto={Boolean(projetoAtual)} agents={agents} />
            <Button size="compact-xs" mt="xs" onClick={() => composerRef.current?.focus()}>{t("Responder")}</Button>
          </Paper>}
        {pendingPlan !== null && !pendingPlan.trimStart().startsWith("[PERGUNTAS]") && (!threadViewId || !pendingApprovalThreadId || threadViewId === pendingApprovalThreadId) && (
          <Paper className="chat-approval" p="sm" radius="lg" withBorder mb="sm">
            <Group gap="xs" mb="xs">
              <IconClipboardCheck size={18} />
              <Text size="sm" fw={600}>
                {pendingStepApproval ? t("Autorização para iniciar tarefa") : t("O plano aguarda sua aprovação")}
              </Text>
            </Group>
            {pendingStepApproval && (
              <ScrollArea.Autosize mah={240} type="auto" mb="xs">
                <TextoFormatado text={pendingPlan} temProjeto={Boolean(projetoAtual)} agents={agents} />
              </ScrollArea.Autosize>
            )}
            {showRejectInput && (
              <Textarea
                autosize
                minRows={1}
                maxRows={5}
                autoFocus
                placeholder={t("Comentário para reprovar (o primeiro agente refaz o plano com ele)")}
                value={feedback}
                onChange={(event) => setFeedback(event.currentTarget.value)}
                disabled={deciding}
              />
            )}
            <Group justify="flex-end" gap="xs" mt="xs">
              {showRejectInput ? (
                <>
                  <Button size="xs" variant="subtle" color="gray" onClick={() => { setShowRejectInput(false); setFeedback(""); }} disabled={deciding}>
                    {t("Cancelar")}
                  </Button>
                  <Button size="xs" variant="default" color="red" leftSection={<IconX size={14} />} onClick={() => void decide(false)} disabled={!feedback.trim()} loading={deciding}>
                    {t("Confirmar reprovação")}
                  </Button>
                </>
              ) : (
                <Button size="xs" variant="default" color="red" leftSection={<IconX size={14} />} onClick={() => setShowRejectInput(true)} disabled={deciding}>
                  {t("Reprovar")}
                </Button>
              )}
              <Button size="xs" leftSection={<IconCheck size={14} />} onClick={() => void decide(true, "")} loading={deciding}>
                {t("Aprovar")}
              </Button>
            </Group>
          </Paper>
        )}
        {stepPlan !== null && (!threadViewId || threadViewId === stepPlan.planThreadId) && (
          <Paper className="chat-approval" p="sm" radius="lg" withBorder mb="sm">
            <Group justify="space-between" gap="xs" mb="xs">
              <Group gap="xs">
                <IconListCheck size={18} />
                <Text size="sm" fw={600}>
                  {t("Plano por passos")} ({stepPlan.completedStepIds.length}/{stepPlan.steps.length})
                </Text>
              </Group>
              <Badge
                size="xs"
                variant="light"
                color={
                  stepPlan.status === "completed" ? "green"
                    : stepPlan.status === "running" ? "blue"
                      : stepPlan.status === "failed" ? "red"
                        : stepPlan.status === "paused" ? "yellow"
                          : "gray"
                }
              >
                {stepPlan.status === "awaiting_approval"
                  ? t("Aguardando aprovação")
                  : stepPlan.status === "running"
                    ? t("Executando")
                    : stepPlan.status === "paused"
                      ? t("Pausado")
                      : stepPlan.status === "completed"
                        ? t("Concluído")
                        : stepPlan.status === "failed"
                          ? t("Falhou")
                          : t("Cancelado")}
              </Badge>
            </Group>
            <Text size="xs" c="dimmed" mb="xs">{stepPlan.summary}</Text>
            <ScrollArea.Autosize mah={200} type="auto" mb="xs">
              <Stack gap={4}>
                {stepPlan.steps.map((step, index) => {
                  const isDone = stepPlan.completedStepIds.includes(step.id);
                  const isRunning = stepPlan.status === "running" && stepPlan.currentIndex === index;
                  const stepThreadId = stepPlan.stepThreadIds[step.id];
                  return (
                    <Group key={step.id} justify="space-between" gap="xs" wrap="nowrap">
                      <Group gap={6} wrap="nowrap" style={{ minWidth: 0 }}>
                        {isRunning ? (
                          <Loader size={12} />
                        ) : isDone ? (
                          <IconCircleCheck size={14} color="var(--mantine-color-green-6)" />
                        ) : (
                          <Text size="xs" c="dimmed" fw={600}>{index + 1}.</Text>
                        )}
                        <Text size="xs" truncate td={isDone ? "line-through" : undefined} c={isDone ? "dimmed" : undefined}>
                          {step.title}
                        </Text>
                      </Group>
                      {stepThreadId && (
                        <Button
                          size="compact-xs"
                          variant="subtle"
                          color="gray"
                          onClick={() => window.dispatchEvent(new CustomEvent("agork:thread-open", { detail: stepThreadId }))}
                        >
                          {t("Abrir thread")}
                        </Button>
                      )}
                    </Group>
                  );
                })}
              </Stack>
            </ScrollArea.Autosize>
            <Group justify="flex-end" gap="xs">
              {stepPlan.status === "awaiting_approval" && (
                <>
                  <Button
                    size="xs"
                    variant="default"
                    color="red"
                    leftSection={<IconX size={14} />}
                    onClick={() => {
                      if (!iniciarPlanoUmaVez(stepPlan.planThreadId)) return;
                      window.dispatchEvent(new CustomEvent("agork:inbox-resolve", {
                        detail: { threadId: stepPlan.planThreadId, kind: "step-plan", status: "rejected" },
                      }));
                      setStepPlan(null);
                    }}
                  >
                    {t("Cancelar")}
                  </Button>
                  <Button
                    size="xs"
                    leftSection={<IconPlayerPlay size={14} />}
                    onClick={() => {
                      if (!iniciarPlanoUmaVez(stepPlan.planThreadId)) return;
                      window.dispatchEvent(new CustomEvent("agork:inbox-resolve", {
                        detail: { threadId: stepPlan.planThreadId, kind: "step-plan", status: "approved" },
                      }));
                      atualizarMensagensAtuais.current((current) =>
                        current.map((msg) => (msg.id === stepPlan.planThreadId ? { ...msg, threadStatus: "done" } : msg)),
                      );
                      executarProximoPassoRef.current({ ...stepPlan, status: "running" }, 0);
                    }}
                  >
                    {t("Aprovar e executar passos")}
                  </Button>
                </>
              )}
              {stepPlan.status === "running" && (
                <>
                  <Button
                    size="xs"
                    variant="default"
                    leftSection={<IconPlayerPause size={14} />}
                    onClick={() => setStepPlan((current) => (current ? { ...current, status: "paused" } : null))}
                  >
                    {t("Pausar após este passo")}
                  </Button>
                  <Button
                    size="xs"
                    variant="default"
                    color="red"
                    leftSection={<IconPlayerStop size={14} />}
                    onClick={() => {
                      setStepPlan((current) => (current ? { ...current, status: "cancelled" } : null));
                      const runId = activeStepRunRef.current?.runId;
                      if (runId) void cancelarExecucao(runId).catch((error) => setError(textoDoErro(error)));
                    }}
                  >
                    {t("Cancelar sequência")}
                  </Button>
                </>
              )}
              {(stepPlan.status === "paused" || stepPlan.status === "failed") && (
                <>
                  {stepPlan.qualityBlockedGateId && <>
                    <Button size="xs" onClick={() => {
                      const id = stepPlan.qualityBlockedGateId!;
                      void continueQualityFix(id).then(() => waitQualityDelivery([id])).then((blocked) => {
                        if (!blocked) executarProximoPassoRef.current({ ...stepPlan, status: "running", qualityBlockedGateId: undefined }, stepPlan.currentIndex);
                      }).catch((error) => setError(textoDoErroAtual.current(error)));
                    }}>{t("Corrigir")}</Button>
                    <Button size="xs" variant="light" onClick={() => {
                      const id = stepPlan.qualityBlockedGateId!;
                      void getQualityGate(id).then(async (gate) => {
                        if (!gate?.originRunId) return;
                        const profile = await lerPerfil();
                        await acceptQualityFix(gate.originRunId, gate.repoPath, profile.name);
                        executarProximoPassoRef.current({ ...stepPlan, status: "running", qualityBlockedGateId: undefined }, stepPlan.currentIndex);
                      }).catch((error) => setError(textoDoErroAtual.current(error)));
                    }}>{t("Seguir assim mesmo")}</Button>
                    <Button size="xs" variant="default" onClick={() => setStepPlan({ ...stepPlan, status: "cancelled" })}>{t("Parar")}</Button>
                  </>}
                  <Button size="xs" variant="default" onClick={() => setStepPlan(null)}>
                    {t("Fechar")}
                  </Button>
                  {!stepPlan.qualityBlockedGateId && <Button
                    size="xs"
                    leftSection={<IconPlayerPlay size={14} />}
                    onClick={() => executarProximoPassoRef.current({ ...stepPlan, status: "running" }, stepPlan.currentIndex)}
                  >
                    {t("Retomar do passo")} {stepPlan.currentIndex + 1}
                  </Button>}
                </>
              )}
              {(stepPlan.status === "completed" || stepPlan.status === "cancelled") && (
                <Button size="xs" variant="default" onClick={() => setStepPlan(null)}>
                  {t("Fechar")}
                </Button>
              )}
            </Group>
          </Paper>
        )}
        {queuedMessages.length > 0 && (
          <Paper p="xs" mb="xs" radius="md" withBorder>
            <Stack gap={4}>
              <Group justify="space-between" gap="xs">
                <Text size="xs" fw={600} c="dimmed">
                  {t("Na fila")} ({queuedMessages.length})
                </Text>
                <Button
                  size="compact-xs"
                  variant="subtle"
                  color="gray"
                  onClick={() => {
                    for (const item of [...filaExecucao.current]) removerDaFila(item.runId);
                  }}
                >
                  {t("Limpar fila")}
                </Button>
              </Group>
              {queuedMessages.map((item, idx) => (
                <Group key={item.runId} justify="space-between" gap="xs" wrap="nowrap">
                  <Text size="xs" truncate style={{ flex: 1 }}>
                    {idx + 1}. {item.agentName ? `@${item.agentName}: ` : ""}
                    {item.preview || t("Mensagem na fila")}
                  </Text>
                  <ActionIcon
                    size="xs"
                    variant="subtle"
                    color="gray"
                    aria-label={t("Remover da fila")}
                    onClick={() => removerDaFila(item.runId)}
                  >
                    <IconX size={12} />
                  </ActionIcon>
                </Group>
              ))}
            </Stack>
          </Paper>
        )}
        {threadViewId && (() => {
          const raiz = messages.find(message => message.id === threadViewId);
          if (!raiz) return null;
          const active = [...activeRunsRef.current.values()].find(run => run.threadId === threadViewId);
          const estado = estadoDaThread({ raiz, executando: Boolean(active || externalRunning),
            naFila: filaExecucao.current.some(item => item.threadId === threadViewId),
            pendencia: pendingApprovalThreadId === threadViewId && pendingPlan !== null
              ? pendingPlan.trimStart().startsWith("[PERGUNTAS]") ? "pergunta" : "aprovacao" : null,
            ultimaMensagem: messages.at(-1),
          });
          const exec = raiz.ultimaExecucao;
          const seconds = exec?.terminadaEm ? Math.max(0, Math.floor((exec.terminadaEm - exec.iniciadaEm) / 1000)) : 0;
          const duracao = seconds ? seconds >= 60 ? `${Math.floor(seconds / 60)}m ${seconds % 60}s` : `${seconds}s` : undefined;
          return <EstadoThreadBarra estado={estado} agente={exec?.agente} motivo={motivoDaThread(raiz)} duracao={duracao}
            onAction={() => {
              if (estado === "sua_vez" || estado === "concluida") setMessages(current => current.map(item => item.id === threadViewId
                ? { ...item, threadStatus: estado === "concluida" ? "in_progress" : "done" } : item));
              else if (estado === "falhou" || estado === "cancelada") void submit({ text: raiz.text, threadId: threadViewId, direct: true });
              else if (estado === "trabalhando") pararExecucaoVisivel();
              else if (estado === "na_fila") {
                const queued = filaExecucao.current.find(item => item.threadId === threadViewId);
                if (queued) removerDaFila(queued.runId);
              }
              else composerRef.current?.focus();
            }} />;
        })()}
        <Paper className="chat-composer" p="sm" radius="lg" withBorder>
          {selectedAgent && (
            <Group gap="xs" mb="xs" className="chat-agent-selection">
              <Avatar size={28} radius="xl" color="gray" src={selectedAgent.avatar.startsWith("data:image/") ? selectedAgent.avatar : undefined}>
                <AgentAvatarGlyph id={selectedAgent.avatar} size={16} />
              </Avatar>
              <Text size="xs" c="dimmed">{selectedAgent.name} · {selectedAgent.model}</Text>
              <ActionIcon size="xs" variant="subtle" color="gray" aria-label={t("Remover agente") } onClick={() => { setSelectedAgentId(null); setActiveChatAgentId(null); }}><IconX size={12} /></ActionIcon>
            </Group>
          )}
          {files.length > 0 && (
            <Group gap="xs" mb="xs" wrap="wrap">
              {files.map((file) => (
                /\.(?:png|jpe?g|gif|webp|bmp|avif)$/i.test(file)
                  ? <Box key={file} className="chat-attachment-preview"><MiniaturaAnexo path={file} /><ActionIcon className="chat-attachment-preview__remove" size="xs" color="red" variant="filled" aria-label={t("Remover anexo")} onClick={() => setFiles((current) => current.filter((item) => item !== file))}><IconX size={12} /></ActionIcon></Box>
                  : <Button key={file} size="compact-xs" variant="light" leftSection={<IconFile size={13} />} onClick={() => setFiles((current) => current.filter((item) => item !== file))}>{file.split(/[\\/]/).at(-1)} ×</Button>
              ))}
            </Group>
          )}
          <Box
            ref={composerRef}
            className="chat-composer__input chat-composer__editable"
            contentEditable={Boolean(projetoAtual || chatOnly) && eventsReady}
            suppressContentEditableWarning
            role="textbox"
            aria-multiline="true"
            aria-label={t("Mensagem para o agente")}
            data-placeholder={threadViewId ? (() => {
              const raiz = messages.find(message => message.id === threadViewId);
              const estado = raiz ? estadoDaThread({ raiz }) : null;
              return estado === "precisa_de_voce" ? t("Responda ao agente…") : estado === "sua_vez" ? t("Continuar a conversa…") : t("Escreva uma mensagem nesta thread…");
            })() : chatOnly ? t("Escreva sua mensagem e use @ para escolher um agente…") : projetoAtual ? t("Envie uma mensagem para o Agork…") : t("Abra um projeto para começar")}
            onInput={() => {
              atualizarDraftComposer();
              const hasAgentMention = agents.some((agent) => new RegExp(`(?:^|\\s)@${agent.name.replace(/[.*+?^${}()|[\\]\\\\]/g, "\\$&")}(?=$|\\s|[,!?;:.])`, "i").test(draftRef.current));
              const hasFormattedNodes = Boolean(composerRef.current?.querySelector(".chat-composer-inline-code, .chat-composer-codeblock, .chat-composer-heading, .chat-composer-quote, .chat-composer-list-marker, .chat-composer-bold, .chat-composer-italic"));
              if (hasAgentMention || hasMarkdownSyntax(draftRef.current) || hasFormattedNodes) {
                solicitarRenderComposer();
              }
            }}
            onCompositionStart={() => { composicaoTecladoAtiva.current = true; }}
            onCompositionEnd={() => {
              composicaoTecladoAtiva.current = false;
              atualizarDraftComposer();
            }}
            onPaste={(event) => void pasteImages(event as unknown as ClipboardEvent<HTMLTextAreaElement>)}
            onKeyDown={(event) => {
              if (event.key === "Tab" && !suggestion) {
                event.preventDefault();
                if (!event.shiftKey) {
                  document.execCommand("insertText", false, "  ");
                  atualizarDraftComposer();
                }
                return;
              }
              if (suggestion && suggestionItems.length > 0 && (event.key === "ArrowDown" || event.key === "ArrowUp")) {
                event.preventDefault();
                setSuggestionIndex((current) => (current + (event.key === "ArrowDown" ? 1 : -1) + suggestionItems.length) % suggestionItems.length);
                return;
              }
              if (suggestion && suggestionItems.length > 0 && event.key === "Enter" && !event.shiftKey) {
                event.preventDefault();
                escolherSugestao(suggestionIndex);
                return;
              }
              if (event.key === "Enter" && !event.shiftKey && !suggestion) {
                event.preventDefault();
                void submit();
              }
              if (event.key === "Escape") setSuggestion(null);
            }}
          />

          {suggestion && token && (
            <Paper className="chat-suggestions" shadow="md" withBorder>
              <Text className="chat-suggestions__heading" size="xs" c="dimmed">{suggestion === "file" ? t("Agentes e arquivos") : t("Skills disponíveis")}</Text>
              <ScrollArea mah={220} type="auto">
                <Stack gap={2}>
                  {suggestion === "file" && agentMatches.length > 0 && <Text px="sm" pt="xs" size="xs" c="dimmed">{t("Agentes")}</Text>}
                  {suggestion === "file" && agentMatches.slice(0, 8).map((agent, index) => (
                    <Button key={agent.id} variant={suggestionIndex === index ? "light" : "subtle"} color="gray" justify="flex-start" size="compact-sm" leftSection={<IconUser size={15} />} onMouseDown={(event) => event.preventDefault()} onMouseEnter={() => setSuggestionIndex(index)} onClick={() => escolherSugestao(index)}>
                      {agent.name}<Text size="xs" c="dimmed" ml="xs">{agent.model}</Text>
                    </Button>
                  ))}
                  {suggestion === "file" && fileMatches.length > 0 && <Text px="sm" pt="xs" size="xs" c="dimmed">{t("Arquivos e diretórios do projeto")}</Text>}
                  {suggestion === "file" ? fileMatches.slice(0, 8).map((file, index) => (
                    <Button key={file.path} variant={suggestionIndex === agentMatches.slice(0, 8).length + index ? "light" : "subtle"} color="gray" justify="flex-start" size="compact-sm" leftSection={file.isDir ? <IconFolder size={15} /> : <IconFile size={15} />} onMouseDown={(event) => event.preventDefault()} onMouseEnter={() => setSuggestionIndex(agentMatches.slice(0, 8).length + index)} onClick={() => insertReference(file.path)}>{file.path}{file.isDir && <Text size="xs" c="dimmed" ml="xs">{t("Diretório")}</Text>}</Button>
                  )) : skillMatches.slice(0, 8).map((skill, index) => (
                    <Button key={skill.name} variant={suggestionIndex === index ? "light" : "subtle"} color="gray" justify="flex-start" size="compact-sm" leftSection={<IconSlash size={15} />} onMouseDown={(event) => event.preventDefault()} onMouseEnter={() => setSuggestionIndex(index)} onClick={() => insertReference(skill.name)}>{skill.name}<Text size="xs" c="dimmed" ml="xs">{skill.description}</Text></Button>
                  ))}
                  {((suggestion === "file" && fileMatches.length === 0 && agentMatches.length === 0) || (suggestion === "skill" && skillMatches.length === 0)) && <Text px="sm" py="xs" size="sm" c="dimmed">{t("Nenhum resultado encontrado")}</Text>}
                </Stack>
              </ScrollArea>
            </Paper>
          )}

          {subagentesAtivos.length > 0 && (
            <Stack gap={4} mb="xs">
              {subagentesAtivos.map((sub) => (
                <Group key={sub.subagentRunId} justify="space-between" gap="xs" wrap="nowrap" px="xs" py={4} style={{ borderRadius: 6, background: "var(--mantine-color-default-hover)" }}>
                  <Group gap={6} wrap="nowrap" style={{ minWidth: 0 }}>
                    {sub.status === "running" && <Loader size={12} />}
                    <Badge size="xs" variant="light" color={sub.status === "running" ? "blue" : sub.status === "completed" ? "green" : sub.status === "cancelled" ? "gray" : "red"}>
                      @{sub.agentName}
                    </Badge>
                    <Text size="xs" c="dimmed" truncate>{sub.task}</Text>
                  </Group>
                  {sub.status === "running" && (
                    <ActionIcon
                      size="xs"
                      color="red"
                      variant="subtle"
                      aria-label={t("Parar subagente")}
                      onClick={() => void cancelarSubagente(sub.subagentRunId).catch((e) => setError(textoDoErro(e)))}
                    >
                      <IconPlayerStop size={14} />
                    </ActionIcon>
                  )}
                </Group>
              ))}
            </Stack>
          )}
          <Group justify="space-between" mt="xs">
            <Group gap={4}>
              <ActionIcon variant="subtle" color="gray" aria-label={t("Anexar arquivos")} onClick={() => void attachFiles()} disabled={!chatOnly && !projetoAtual}>
                <IconPaperclip size={18} />
              </ActionIcon>
              <Menu shadow="md" width={230}>
                <Menu.Target><ActionIcon variant="subtle" color="gray" aria-label={t("Inserir referência")}><IconPlus size={18} /></ActionIcon></Menu.Target>
                <Menu.Dropdown>
                  <Menu.Item leftSection={<IconAt size={16} />} onClick={() => { restaurarCursorComposer.current = true; atualizarDraft((current) => `${current}${current && !current.endsWith(" ") ? " " : ""}@`, true); composerRef.current?.focus(); }}>{t("Referenciar arquivo")}</Menu.Item>
                  <Menu.Item leftSection={<IconSlash size={16} />} onClick={() => { restaurarCursorComposer.current = true; atualizarDraft((current) => `${current}${current && !current.endsWith(" ") ? " " : ""}/`, true); composerRef.current?.focus(); }}>{t("Usar uma skill")}</Menu.Item>
                  <Menu.Item leftSection={<IconClipboardCheck size={16} />} onClick={() => setTaskFormOpen(true)} disabled={!projetoAtual && !chatOnly}>{t("Estruturar tarefa")}</Menu.Item>
                  {!chatOnly && (
                    <Menu.Item leftSection={<IconPlus size={16} />} onClick={() => setImportSessionOpen(true)} disabled={!projetoAtual}>
                      {t("Importar sessão local")}
                    </Menu.Item>
                  )}
                </Menu.Dropdown>
              </Menu>
              {!chatOnly && !threadViewId && (
                <>
                  <Tooltip label={t("Ativa o fluxo de planejamento e aprovação antes de executar")} withArrow>
                    <Button
                      size="compact-xs"
                      variant={modoPlano ? "light" : "subtle"}
                      color={modoPlano ? "violet" : "gray"}
                      leftSection={<IconListCheck size={14} />}
                      onClick={() => {
                        setModoPlano((current) => {
                          const next = !current;
                          if (next) setModoPorPassos(false);
                          return next;
                        });
                      }}
                      disabled={!projetoAtual}
                    >
                      {t("Modo plano")}
                    </Button>
                  </Tooltip>
                  <Tooltip label={t("Planeja nesta thread e cria uma nova thread limpa para cada passo")} withArrow>
                    <Button
                      size="compact-xs"
                      variant={modoPorPassos ? "light" : "subtle"}
                      color={modoPorPassos ? "blue" : "gray"}
                      leftSection={<IconListCheck size={14} />}
                      onClick={() => {
                        setModoPorPassos((current) => {
                          const next = !current;
                          if (next) setModoPlano(false);
                          return next;
                        });
                      }}
                      disabled={!projetoAtual}
                    >
                      {t("Por passos")}
                    </Button>
                  </Tooltip>
                </>
              )}
              <Text size="xs" c="dimmed">{threadRespostaId ? `${t("Respondendo na thread")} · ${t("@ arquivos · / skills")}` : t("@ arquivos · / skills")}</Text>
            </Group>
            <Group gap={6} wrap="nowrap">
              {running && (chatOnly || disableThreads || Boolean(threadViewId)) && (
                <ActionIcon color="red" variant="subtle" aria-label={t("Parar")} onClick={pararExecucaoVisivel}>
                  <IconPlayerStop size={18} />
                </ActionIcon>
              )}
              {(!running || hasDraft || files.length > 0) && (
                <ActionIcon color="blue" variant="filled" aria-label={t("Enviar")} onClick={() => void submit()} disabled={(!hasDraft && files.length === 0) || !eventsReady}>
                  <IconSend2 size={18} />
                </ActionIcon>
              )}
            </Group>
          </Group>
        </Paper>
      </Box>
      <DevChecksModal
        opened={devChecksOpen}
        projectRoot={projetoAtual?.root ?? null}
        projectName={projetoAtual?.appearance?.displayName || projetoAtual?.name || ""}
        activeWorktreePath={activeWorktree?.path ?? null}
        onSelectWorktree={selecionarWorktree}
        onClose={() => setDevChecksOpen(false)}
        onSendFailuresToAgent={(prompt) => {
          atualizarDraft((current) => [current.trim(), prompt].filter(Boolean).join("\n\n"), true);
          composerRef.current?.focus();
        }}
        onQualityFix={(prompt, label, gate) => {
          const target = [...messages].reverse().find((message) => message.qualityGateIds?.includes(gate.id));
          const targetThread = gate.threadId ?? threadViewId ?? threadRespostaId;
          if (!targetThread) {
            setError(t("Selecione uma thread para enviar a correção."));
            return;
          }
          window.dispatchEvent(new CustomEvent("agork:thread-send", { detail: {
            threadId: targetThread, text: prompt, selectedAgentId: target?.agentId,
            direct: true, preserveDraft: true, qualityCorrection: label,
          }}));
        }}
      />
      <ImportLocalSessionModal
        opened={importSessionOpen}
        onClose={() => setImportSessionOpen(false)}
        onImport={(session) => {
          const newThreadId = `import-${session.source}-${Date.now()}`;
          const importedMessages: ChatMessage[] = session.messages.map((m, idx) => ({
            id: `${newThreadId}-${idx}`,
            threadId: idx === 0 ? undefined : newThreadId,
            role: m.role === "assistant" ? "assistant" : "user",
            text: m.text,
            name: m.role === "assistant" ? (session.source === "claude" ? "Claude Code" : "Codex") : undefined,
            threadStatus: idx === 0 ? "in_progress" : undefined,
          }));
          if (importedMessages.length > 0) {
            importedMessages[0].id = newThreadId;
            setMessages((current) => [...current, ...importedMessages]);
          }
        }}
      />
    </Box>
  );
}
