import { Fragment, useEffect, useLayoutEffect, useRef, useState, type ClipboardEvent, type Dispatch, type SetStateAction } from "react";
import {
  ActionIcon,
  Alert,
  Accordion,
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
  UnstyledButton,
} from "@mantine/core";
import {
  IconAt,
  IconCheck,
  IconClipboardCheck,
  IconFile,
  IconFolder,
  IconPaperclip,
  IconPlayerStop,
  IconPlus,
  IconSend2,
  IconSlash,
  IconSparkles,
  IconTerminal2,
  IconUser,
  IconX,
  IconTrash,
  IconArrowBackUp,
  IconMessageCircle,
} from "@tabler/icons-react";
import { invoke } from "@tauri-apps/api/core";
import { lerImagemDoProjeto, listarDiretorio, restaurarArquivos } from "../api/project";
import { listarSkills, type SkillInfo } from "../api/skills";
import { cancelarExecucao, decidirPlano, iniciarExecucao, ouvirRunEvent, salvarImagemColada } from "../api/run";
import { lerPerfil } from "../api/settings";
import { FERRAMENTAS, type Agent, type FileChange, type FileEntry, type ProjectInfo, type RunEvent } from "../api/types";
import { listarAgentes } from "../api/agents";
import { useT, useTextoDoAviso, useTextoDoErro } from "./i18n";
import type { ReactNode } from "react";
import type { CSSProperties } from "react";
import { avatarGuardavel, type ChatMessage } from "./chat-types";

interface Props {
  projetoAtual: ProjectInfo | null;
  chatOnly: boolean;
  compact?: boolean;
  threadViewId?: string | null;
  extraContext?: string;
  messages: ChatMessage[];
  setMessages: Dispatch<SetStateAction<ChatMessage[]>>;
}

interface PedidoEnfileirado { request: string; selectedAgentId?: string; chatOnly: boolean; planMode: boolean; attachments: string[]; threadId: string; runId: string }

function agruparThreads(messages: ChatMessage[]) {
  const threads: { id: string; messages: ChatMessage[] }[] = [];
  for (const [index, message] of messages.entries()) {
    if (message.role === "user" && !message.threadId) {
      threads.push({ id: message.id ?? `legacy-${index}`, messages: [message] });
    } else {
      const id = message.threadId ?? threads.at(-1)?.id ?? `legacy-${index}`;
      const thread = threads.find((item) => item.id === id);
      if (thread) thread.messages.push(message);
      else threads.push({ id, messages: [message] });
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

function formatarInline(text: string, temProjeto: boolean): ReactNode[] {
  // Capture links even when the model inserts spaces inside `file://` or the path.
  const partes = text.split(/(!?\[[^\]]*\]\([^\n]*?\)|`[^`]+`|\*\*[^*]+\*\*|__[^_]+__|~~[^~]+~~|\*[^*]+\*|_[^_]+_|\[[^\]]+\]\([^)]+\))/gi);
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
    if (part.startsWith("`") && part.endsWith("`")) return <code key={index}>{part.slice(1, -1)}</code>;
    if ((part.startsWith("**") && part.endsWith("**")) || (part.startsWith("__") && part.endsWith("__"))) return <strong key={index}>{part.slice(2, -2)}</strong>;
    if (part.startsWith("~~") && part.endsWith("~~")) return <del key={index}>{part.slice(2, -2)}</del>;
    if ((part.startsWith("*") && part.endsWith("*")) || (part.startsWith("_") && part.endsWith("_"))) return <em key={index}>{part.slice(1, -1)}</em>;
    const link = part.match(/^\[([^\]]+)\]\(([^)]+)\)$/);
    if (link) {
      if (/^file:\/\//i.test(link[2]) && /\.(png|jpe?g|gif|webp|bmp|avif)(?:\?.*)?$/i.test(link[2])) {
        try { return <ImagemExterna key={index} source={decodeURIComponent(new URL(link[2]).pathname)} alt={link[1]} />; } catch { return link[1]; }
      }
      const allowed = /^(https?:\/\/|mailto:)/i.test(link[2]);
      return allowed ? <a key={index} href={link[2]} target="_blank" rel="noreferrer" onClick={(event) => { event.preventDefault(); void invoke("open_external_url", { url: link[2] }).catch(() => {}); }}>{link[1]}</a> : part;
    }
    return part;
  });
}

function ImagemExterna({ source, alt }: { source: string; alt: string }) {
  return <ImagemCarregavel source={source} alt={alt} escopo="externa" />;
}

function ImagemCarregavel({ source, alt, escopo, miniatura = false, tamanho }: { source: string; alt: string; escopo: "externa" | "projeto"; miniatura?: boolean; tamanho?: number }) {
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
        {erroImagem ? <><Text size="xs">Não foi possível carregar a imagem.</Text><Button size="compact-xs" variant="subtle" onClick={() => setTentativaImagem((valor) => valor + 1)}>Tentar novamente</Button></> : <><Loader size={16} /><Text size="xs">Carregando imagem…</Text></>}
      </span>;
}

function ImagemVisualizavel({ src, alt, miniatura = false, tamanho }: { src: string; alt: string; miniatura?: boolean; tamanho?: number }) {
  const [aberta, setAberta] = useState(false);
  return <>
    <UnstyledButton className="chat-image-button" aria-label={`Abrir imagem em tela cheia: ${alt}`} onClick={() => setAberta(true)}>
      <img className={miniatura ? "chat-image chat-image--thumbnail" : tamanho ? "chat-image chat-image--activity" : "chat-image"} style={tamanho ? { width: tamanho, height: tamanho } : undefined} src={src} alt={alt} />
    </UnstyledButton>
    <Modal fullScreen opened={aberta} onClose={() => setAberta(false)} title={alt}>
      <img className="chat-image-fullscreen" src={src} alt={alt} />
    </Modal>
  </>;
}

function MiniaturaAnexo({ path, tamanho = 120, projeto = false }: { path: string; tamanho?: number; projeto?: boolean }) {
  // Anexo colado num projeto volta como caminho relativo (`attachments/...`), que só o projeto resolve.
  const absoluto = path.startsWith("/") || /^[A-Za-z]:\\/.test(path);
  return <ImagemCarregavel source={path} alt={path.split(/[\\/]/).at(-1) ?? "Imagem anexada"} escopo={projeto || !absoluto ? "projeto" : "externa"} miniatura={tamanho === 120} tamanho={tamanho} />;
}

function TextoFormatado({ text, temProjeto }: { text: string; temProjeto: boolean }) {
  const linhas = textoVisivelDaResposta(text).split("\n");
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
      const content = formatarInline(heading[2], temProjeto);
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
      blocos.push(<blockquote key={`quote-${index}`}>{quote.map((value, i) => <Fragment key={i}>{formatarInline(value, temProjeto)}{i < quote.length - 1 && <br />}</Fragment>)}</blockquote>);
      continue;
    }
    if (/^\s*\|/.test(line) && index + 1 < linhas.length && /^\s*\|?\s*:?-{3,}:?\s*(\|\s*:?-{3,}:?\s*)+\|?\s*$/.test(linhas[index + 1])) {
      const cells = (value: string) => value.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map((cell) => cell.trim());
      const headers = cells(line);
      index += 2;
      const rows: string[][] = [];
      while (index < linhas.length && /^\s*\|/.test(linhas[index])) rows.push(cells(linhas[index++]));
      blocos.push(<Box className="chat-table-wrap" key={`table-${index}`}><table><thead><tr>{headers.map((cell, i) => <th key={i}>{formatarInline(cell, temProjeto)}</th>)}</tr></thead><tbody>{rows.map((row, rowIndex) => <tr key={rowIndex}>{headers.map((_, i) => <td key={i}>{formatarInline(row[i] ?? "", temProjeto)}</td>)}</tr>)}</tbody></table></Box>);
      continue;
    }
    const unordered = line.match(/^\s*[-*+]\s+(.+)$/);
    const ordered = line.match(/^\s*\d+[.)]\s+(.+)$/);
    if (unordered || ordered) {
      const isOrdered = Boolean(ordered);
      const items: string[] = [];
      while (index < linhas.length) {
        const item = linhas[index].match(isOrdered ? /^\s*\d+[.)]\s+(.+)$/ : /^\s*[-*+]\s+(.+)$/);
        if (!item) break;
        items.push(item[1]);
        index += 1;
        while (index < linhas.length && /^\s{2,}\S/.test(linhas[index]) && !/^\s{2,}[-*+]\s+/.test(linhas[index])) {
          items[items.length - 1] += ` ${linhas[index].trim()}`;
          index += 1;
        }
      }
      const content = items.map((item, i) => <li key={i}>{formatarInline(item, temProjeto)}</li>);
      blocos.push(isOrdered ? <ol key={`list-${index}`}>{content}</ol> : <ul key={`list-${index}`}>{content}</ul>);
      continue;
    }
    if (!line.trim()) { index += 1; continue; }
    const paragraph: string[] = [];
    // Tabelas válidas já foram tratadas acima. Uma barra vertical em texto comum não
    // pode interromper o parágrafo, senão o loop não avança e trava a janela.
    while (index < linhas.length && linhas[index].trim() && !/^\s*(#{1,6}\s|```|>|[-*+]\s+|\d+[.)]\s+)/.test(linhas[index])) paragraph.push(linhas[index++]);
    // Parseie o parágrafo como um fluxo único: respostas podem quebrar um Markdown
    // de imagem entre linhas, inclusive dentro do caminho file://.
    const marcadorDeQuebra = "\u0000AGORK_BREAK\u0000";
    const textoDoParagrafo = paragraph.map((value, i) => {
      const quebraExplicita = /(?: {2,}|\\)$/.test(value);
      const texto = value.replace(/(?: {2,}|\\)$/, "");
      return `${texto}${i < paragraph.length - 1 ? quebraExplicita ? marcadorDeQuebra : " " : ""}`;
    }).join("");
    const partesDoParagrafo = textoDoParagrafo.split(marcadorDeQuebra);
    blocos.push(<p key={`p-${index}`}>{partesDoParagrafo.map((parte, i) => <Fragment key={i}>{formatarInline(parte, temProjeto)}{i < partesDoParagrafo.length - 1 && <br />}</Fragment>)}</p>);
  }
  return <div className="chat-formatted">{blocos}</div>;
}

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

function ChangesCard({ changes, onUndo }: { changes: FileChange[]; onUndo: () => Promise<void> }) {
  const t = useT();
  const [expanded, setExpanded] = useState(false);
  const [selected, setSelected] = useState<FileChange | null>(null);
  const [undoing, setUndoing] = useState(false);
  const additions = changes.reduce((sum, change) => sum + change.additions, 0);
  const deletions = changes.reduce((sum, change) => sum + change.deletions, 0);
  const undo = async () => { setUndoing(true); try { await onUndo(); } finally { setUndoing(false); } };
  return (
    <Paper className="chat-changes" withBorder radius="md" mt="sm">
      <Group justify="space-between" p="sm" wrap="nowrap">
        <Stack gap={2}>
          <Text size="sm" fw={600}>{t("Edited {count} files", { count: changes.length })}</Text>
          <Group gap="xs"><Text size="xs" c="green">+{additions}</Text><Text size="xs" c="red">-{deletions}</Text></Group>
        </Stack>
        <Group gap="xs" wrap="nowrap">
          <Button size="xs" variant="subtle" color="gray" leftSection={<IconArrowBackUp size={14} />} onClick={() => void undo()} loading={undoing} disabled={changes.some((change) => change.diffAvailable === false)}>{t("Undo")}</Button>
          <Button size="xs" variant="default" onClick={() => setSelected(changes[0] ?? null)}>{t("View changes")}</Button>
        </Group>
      </Group>
      <Divider />
      {(expanded ? changes : changes.slice(0, 3)).map((change) => (
        <UnstyledButton key={change.path} className="chat-changes__file" onClick={() => setSelected(change)}>
          <Text size="xs" truncate>{change.path}</Text>
          <Group gap={6} wrap="nowrap"><Text size="xs" c="green">+{change.additions}</Text><Text size="xs" c="red">-{change.deletions}</Text></Group>
        </UnstyledButton>
      ))}
      {changes.length > 3 && <Button variant="subtle" color="gray" size="compact-xs" px="sm" onClick={() => setExpanded((value) => !value)}>{expanded ? t("Show fewer files") : t("Show {count} more files", { count: changes.length - 3 })}</Button>}
      <Modal opened={selected !== null} onClose={() => setSelected(null)} title={selected?.path} size="xl" centered>
        {selected && (selected.diffAvailable === false
          ? <Text size="sm" c="dimmed">{t("Diff is available until this chat is closed.")}</Text>
          : <Box component="pre" className="chat-diff-code">{linhasDoDiff(selected.original, selected.updated).map((line, index) => <div key={index} className={`chat-diff-line chat-diff-line--${line.tipo}`}>{line.tipo === "adicionada" ? "+ " : line.tipo === "removida" ? "− " : "  "}{line.texto || " "}</div>)}</Box>)}
      </Modal>
    </Paper>
  );
}

export function ChatCentral({ projetoAtual, chatOnly, compact = false, threadViewId = null, extraContext = "", messages, setMessages }: Props) {
  const t = useT();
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
  const [selectedAgentId, setSelectedAgentId] = useState<string | null>(null);
  const [activeChatAgentId, setActiveChatAgentId] = useState<string | null>(null);
  const [threadAbertaId, setThreadAbertaId] = useState<string | null>(null);
  const [threadRespostaId, setThreadRespostaId] = useState<string | null>(null);
  const [atividadeAberta, setAtividadeAberta] = useState(false);
  const [imagemAtividade, setImagemAtividade] = useState<string | null>(null);
  const threadEmExecucao = useRef<string | null>(null);
  const chatOnlyExecucao = useRef(false);
  const [running, setRunning] = useState(false);
  const [atividadeExecucao, setAtividadeExecucao] = useState<{ titulo: string; detalhe?: string } | null>(null);
  const [eventsReady, setEventsReady] = useState(false);
  const [profile, setProfile] = useState<{ name: string; avatar: string }>({ name: "", avatar: "" });
  const [error, setError] = useState<string | null>(null);
  const [suggestion, setSuggestion] = useState<"file" | "skill" | null>(null);
  const [suggestionIndex, setSuggestionIndex] = useState(0);
  const [pendingPlan, setPendingPlan] = useState<string | null>(null);
  const [feedback, setFeedback] = useState("");
  const [deciding, setDeciding] = useState(false);
  const [taskFormOpen, setTaskFormOpen] = useState(false);
  const [taskTitle, setTaskTitle] = useState("");
  const [taskGoal, setTaskGoal] = useState("");
  const [taskDoneWhen, setTaskDoneWhen] = useState("");
  const imagensAntesDaExecucao = useRef<{ root: string; paths: Set<string>; chatOnly: boolean; threadId: string | null; runId: string } | null>(null);
  const filaExecucao = useRef<PedidoEnfileirado[]>([]);
  const iniciarPedidoRef = useRef<(prompt: string, selectedAgentId?: string, chatOnly?: boolean, planMode?: boolean, attachments?: string[], runId?: string) => Promise<void>>(async () => {});
  const proximoDaFilaRef = useRef<() => void>(() => {});
  const mensagensAtuais = useRef(messages);
  mensagensAtuais.current = messages;
  const atualizarMensagensAtuais = useRef(setMessages);
  atualizarMensagensAtuais.current = setMessages;
  const agentesAtuais = useRef(agents);
  agentesAtuais.current = agents;
  const agenteExecucaoAtual = useRef<string | null>(null);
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
  const fimDoHistorico = useRef<HTMLDivElement>(null);
  useEffect(() => {
    fimDoHistorico.current?.scrollIntoView({ block: "end", behavior: "smooth" });
  }, [messages, running]);
  useEffect(() => {
    if (compact) return;
    const abrirAtividade = () => setAtividadeAberta(true);
    const fecharThread = () => setThreadAbertaId(null);
    window.addEventListener("agork:activity-open", abrirAtividade);
    window.addEventListener("agork:thread-close", fecharThread);
    return () => {
      window.removeEventListener("agork:activity-open", abrirAtividade);
      window.removeEventListener("agork:thread-close", fecharThread);
    };
  }, [compact]);
  const selectedAgent = agents.find((agent) => agent.id === selectedAgentId) ?? null;
  const threads = agruparThreads(messages);
  const threadAberta = threads.find((thread) => thread.id === threadAbertaId);
  const alteracoesRecentes = [...messages].reverse().flatMap((message) => message.changes?.map((change) => ({ change, threadId: message.threadId ?? message.id })) ?? []);
  const imagensRecentes = [...messages].reverse().flatMap((message) => message.images?.filter((image) => image.root === "chat" || image.root === "attachment" || image.root === projetoAtual?.root).map((image) => ({ ...image, threadId: message.threadId ?? message.id })) ?? []);
  // Imagens de avatar não ficam na mensagem (ver avatarGuardavel): vêm do perfil ou do agente.
  const agenteDaMensagem = (message: ChatMessage) =>
    message.role === "assistant"
      ? agents.find((agent) => agent.id === message.agentId) ?? agents.find((agent) => agent.name === message.name)
      : undefined;
  const avatarDaMensagem = (message: ChatMessage) =>
    message.avatar ?? (message.role === "user" ? profile.avatar : agenteDaMensagem(message)?.avatar);
  const avatarVisual = (message: ChatMessage, size = 28) => {
    const avatar = avatarDaMensagem(message);
    const agent = agenteDaMensagem(message);
    const builtIn = avatar && !avatar.startsWith("data:image/")
      ? ({ robot: "🤖", fox: "🦊", owl: "🦉", cat: "🐱", astronaut: "👩‍🚀", alien: "👽", plant: "🌱", lightning: "⚡️" } as Record<string, string>)[avatar]
      : undefined;
    return <Avatar size={size} radius="xl" color={message.role === "user" ? "blue" : "grape"} src={avatar?.startsWith("data:image/") ? avatar : undefined}>
      {message.role === "user"
        ? message.name?.trim().slice(0, 1).toUpperCase() || <IconUser size={Math.round(size * 0.55)} />
        : agent
          ? builtIn ?? message.name?.trim().slice(0, 1).toUpperCase()
          : <IconSparkles size={Math.round(size * 0.55)} />}
    </Avatar>;
  };

  useEffect(() => {
    listarAgentes().then(setAgents).catch(() => setAgents([]));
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
        pendentes.push(...atuais.filter((entry) => entry.isDir).map((entry) => entry.path));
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
    // Texto do modelo e avisos do Agork entram na última mensagem do assistente.
    const acrescentar = (texto: string, separador = "\n") =>
      atualizarMensagensAtuais.current((current) => {
        const activeId = mensagemAgenteAtual.current;
        const activeIndex = activeId ? current.findIndex((message) => message.id === activeId) : -1;
        if (activeIndex >= 0) {
          return current.map((message, index) => index === activeIndex
            ? { ...message, text: `${message.text}${message.text ? separador : ""}${texto}` }
            : message);
        }
        return [...current, { id: crypto.randomUUID(), threadId: threadEmExecucao.current ?? undefined, role: "assistant", text: texto, name: "Agork" }];
      });
    ouvirRunEvent((event: RunEvent) => {
      if (event.kind === "log" || event.kind === "text-delta") {
        // Só troca o estado quando o título muda: deltas chegam em rajada e não devem re-renderizar à toa.
        const titulo = `${agenteExecucaoAtual.current ?? "O agente"} está respondendo`;
        setAtividadeExecucao((atual) => atual?.titulo === titulo ? atual : { titulo });
        // Logs são blocos completos, separados por quebra de linha; deltas são pedaços da mesma frase.
        acrescentar(event.text, event.kind === "log" ? "\n" : "");
      } else if (event.kind === "notice") {
        acrescentar(textoDoAvisoAtual.current(event));
      } else if (event.kind === "agent") {
        agenteExecucaoAtual.current = event.name;
        setAtividadeExecucao({ titulo: `${event.name} está trabalhando` });
        const messageId = crypto.randomUUID();
        mensagemAgenteAtual.current = messageId;
        atualizarMensagensAtuais.current((current) => [...current, { id: messageId, threadId: threadEmExecucao.current ?? undefined, role: "assistant", text: "", agentId: event.id, name: event.name, avatar: avatarGuardavel(event.avatar), model: event.model, tool: event.tool, agentRole: event.role }]);
      } else if (event.kind === "tool-use") {
        const agenteAtivo = agenteExecucaoAtual.current;
        setAtividadeExecucao({ titulo: agenteAtivo ? `${agenteAtivo} está usando ${event.name}` : `Executando ${event.name}`, detalhe: event.summary || undefined });
        atualizarMensagensAtuais.current((current) => {
          const last = current.at(-1);
          if (!last || last.role !== "assistant") return current;
          return [...current.slice(0, -1), { ...last, tools: [...(last.tools ?? []), { name: event.name, summary: event.summary }] }];
        });
      } else if (event.kind === "approval") {
        setAtividadeExecucao({ titulo: "Aguardando sua aprovação", detalhe: "Revise o plano para a execução continuar." });
        if (!chatOnlyAtual.current) {
          invoke<string>("save_plan", { content: event.plan }).then((path) => {
            window.dispatchEvent(new CustomEvent("agork:plan-open", { detail: path }));
          }).catch((failure) => setError(textoDoErroAtual.current(failure)));
        }
        setPendingPlan(event.plan);
        setFeedback("");
      } else if (event.kind === "task-update") {
        // A lista de tarefas acompanha este evento no nível do app.
      } else if (event.kind === "node-started" || event.kind === "node-finished") {
        if (event.kind === "node-started") {
          mensagemAgenteAtual.current = null;
        }
        const nomeEtapa = event.nodeId.replace(/^(?:papel|agente):/, "");
        const agentId = event.kind === "node-started" ? event.agentId : null;
        const nomeAgenteEtapa = agentId ? agentesAtuais.current.find((agent) => agent.id === agentId)?.name : undefined;
        setAtividadeExecucao({
          titulo: event.kind === "node-started"
            ? nomeAgenteEtapa ? `Preparando ${nomeAgenteEtapa}` : `Iniciando etapa: ${nomeEtapa}`
            : `Etapa concluída: ${nomeAgenteEtapa ?? nomeEtapa}`,
        });
      } else {
        setPendingPlan(null);
        setAtividadeExecucao(null);
        agenteExecucaoAtual.current = null;
        mensagemAgenteAtual.current = null;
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
              atualizarMensagensAtuais.current((current) => {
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
        // Conclusão normal não precisa de mensagem; cancelamento, falha e avisos sim.
        const changes = chatOnlyExecucao.current ? [] : event.changes;
        if (event.status !== "completed" || event.warnings.length > 0 || changes.length > 0) {
          const traduzir = tAtual.current;
          let texto = event.status === "completed" && changes.length > 0 && event.warnings.length === 0
            ? ""
            : event.status === "completed"
            ? traduzir("Execução concluída")
            : event.status === "cancelled"
              ? traduzir("Execução cancelada")
              : traduzir("Execução falhou: {reason}", { reason: event.error ? textoDoErroAtual.current(event.error) : event.text });
          if (event.warnings.length > 0) texto += ` ${traduzir("(avisos: {warnings})", { warnings: event.warnings.join("; ") })}`;
          atualizarMensagensAtuais.current((current) => [...current, { id: crypto.randomUUID(), threadId: threadEmExecucao.current ?? undefined, role: "assistant", text: texto, name: "Agork", changes: changes.length ? changes : undefined }]);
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
    setSuggestion(token ? (token.trigger === "@" ? "file" : "skill") : null);
  }, [token]);

  const fileMatches = projectFiles.filter((file) => file.path.toLowerCase().includes(token?.query.toLowerCase() ?? ""));
  const skillMatches = skills.filter((skill) => skill.name.toLowerCase().includes(token?.query.toLowerCase() ?? ""));
  const agentMatches = agents.filter((agent) => agent.issues.length === 0 && `${agent.name} ${agent.model}`.toLowerCase().includes(token?.query.toLowerCase() ?? ""));
  const suggestionItems = suggestion === "file"
    ? [...agentMatches.slice(0, 8).map((agent) => ({ key: `agent:${agent.id}`, label: agent.name, kind: "agent" as const, agentId: agent.id })), ...fileMatches.slice(0, 8).map((file) => ({ key: `file:${file.path}`, label: file.path, kind: "file" as const }))]
    : skillMatches.slice(0, 8).map((skill) => ({ key: `skill:${skill.name}`, label: skill.name, kind: "skill" as const }));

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
    const regex = /\[\[agent:([^\]]+)\]\]/g;
    let ultimo = 0;
    for (const match of value.matchAll(regex)) {
      const index = match.index ?? 0;
      if (index > ultimo) fragment.append(document.createTextNode(value.slice(ultimo, index)));
      const agent = agents.find((candidate) => candidate.id === match[1]);
      if (agent) {
        const pill = document.createElement("span");
        pill.className = "chat-agent-pill";
        pill.dataset.agentId = agent.id;
        pill.contentEditable = "false";
        pill.textContent = `${agent.avatar && !agent.avatar.startsWith("data:") ? ({ robot: "🤖", fox: "🦊", owl: "🦉", cat: "🐱", astronaut: "👩‍🚀", alien: "👽", plant: "🌱", lightning: "⚡️" } as Record<string, string>)[agent.avatar] ?? "" : ""} ${agent.name}`;
        fragment.append(pill);
      } else fragment.append(document.createTextNode(`@${match[1]}`));
      ultimo = index + match[0].length;
    }
    if (ultimo < value.length) fragment.append(document.createTextNode(value.slice(ultimo)));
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
    if (!imageItems.length) return;
    event.preventDefault();
    const pastedText = event.clipboardData.getData("text/plain");
    if (pastedText) {
      const selection = window.getSelection();
      const cursor = selection?.anchorOffset ?? draftRef.current.length;
      atualizarDraft((current) => `${current.slice(0, cursor)}${pastedText}${current.slice(cursor)}`, true);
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

  iniciarPedidoRef.current = async (prompt, agentId, isChatOnly, isPlanMode, attachments, runId = crypto.randomUUID()) => {
    imagensAntesDaExecucao.current = isChatOnly
      ? { root: "chat", paths: new Set((await invoke<FileEntry[]>("list_chat_images")).map((image) => image.path)), chatOnly: true, threadId: threadEmExecucao.current, runId }
      : projetoAtual
        ? { root: "chat", paths: new Set((await invoke<FileEntry[]>("list_chat_images")).map((image) => image.path)), chatOnly: false, threadId: threadEmExecucao.current, runId }
        : null;
    const instructions = !isPlanMode
      ? "Responda como uma conversa direta. Não crie um plano de execução nem aguarde aprovação, a menos que o usuário peça claramente para planejar."
      : "";
    const contextualPrompt = [extraContextAtual.current, instructions, prompt].filter(Boolean).join("\n\n");
    await iniciarExecucao(contextualPrompt, agentId, isChatOnly, isPlanMode, attachments, threadEmExecucao.current ?? undefined, runId);
  };

  proximoDaFilaRef.current = () => {
    const next = filaExecucao.current.shift();
      if (!next) {
      threadEmExecucao.current = null;
      setRunning(false);
      setAtividadeExecucao(null);
      return;
    }
    const historico = mensagensAtuais.current.filter((message) => message.id === next.threadId || message.threadId === next.threadId)
        .filter((message) => message.role === "user" || (message.role === "assistant" && ((message.name !== t("Agork") && message.text.trim()) || message.images?.length)))
        .map((message) => {
          const imagens = message.images?.map((image) => {
            if (image.root === "chat" || image.path.startsWith("/")) return image.path;
            if (image.root === "attachment" && projetoAtual) return `${projetoAtual.root}/${image.path}`;
            return `${image.root}/${image.path}`;
          }) ?? [];
          const origem = message.role === "user" ? "Imagens originais anexadas" : "Imagens geradas nesta resposta";
          const anexos = imagens.length ? `\n${origem}:\n${imagens.map((path) => `- ${path}`).join("\n")}` : "";
          return `${message.role === "user" ? message.name || profile.name || t("Você") : message.name || t("Agork")}:\n${message.text}${anexos}`;
        })
        .join("\n\n");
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
    setAtividadeExecucao({ titulo: "Iniciando agente…", detalhe: next.attachments.length ? `Preparando ${next.attachments.length} arquivo(s) anexado(s)` : undefined });
    void iniciarPedidoRef.current(prompt, next.selectedAgentId, next.chatOnly, next.planMode, [...new Set([...next.attachments, ...anexosDaConversa, ...imagensDaConversa])], next.runId).catch((failure) => {
      filaExecucao.current = [];
      setRunning(false);
      setAtividadeExecucao(null);
      setError(textoDoErroAtual.current(failure));
    });
  };

  // Responde à aprovação pendente. Reprovar exige comentário, que volta ao primeiro agente.
  const decide = async (approved: boolean) => {
    const comment = feedback.trim();
    if (!approved && !comment) return;
    setDeciding(true);
    try {
      await decidirPlano(approved, comment);
      const threadId = threadEmExecucao.current;
      const texto = approved ? t("Plano aprovado.") : `${t("Plano reprovado:")}\n${comment}`;
      setMessages((current) => [...current, { id: crypto.randomUUID(), threadId: threadId ?? undefined, role: "user", text: texto, avatar: avatarGuardavel(profile.avatar), name: profile.name }]);
      setPendingPlan(null);
      setFeedback("");
      setError(null);
    } catch (e) {
      setError(textoDoErro(e));
    } finally {
      setDeciding(false);
    }
  };

  const submit = async (override?: { text: string; threadId: string; attachments?: string[]; selectedAgentId?: string; direct?: boolean }) => {
    const draftAtual = override?.text ?? draftRef.current;
    if (threadViewId && !override) {
      if (!draftAtual.trim() && files.length === 0) return;
      window.dispatchEvent(new CustomEvent("agork:thread-send", { detail: { threadId: threadViewId, text: draftAtual, attachments: files } }));
      atualizarDraft("", true);
      setFiles([]);
      return;
    }
    const parentThreadId = override?.threadId ?? threadRespostaId;
    const text = textoDoDraft(draftAtual).trim();
    if (!text && (override ? !override.attachments?.length : files.length === 0)) return;
    if (!projetoAtual && !chatOnly) {
      setError(t("Abra um projeto antes de enviar uma mensagem."));
      return;
    }
    const mentionedAgent = agents.find((agent) => new RegExp(`(?:^|\\s)@${agent.name.replace(/[.*+?^${}()|[\\]\\\\]/g, "\\$&")}(?=$|\\s|[,!?;:.])`, "i").test(text));
    const referencedAgentIds = agentesDoDraft(draftAtual);
    const targetAgentId = override?.selectedAgentId ?? referencedAgentIds.at(-1) ?? mentionedAgent?.id ?? selectedAgentId ?? (chatOnly ? activeChatAgentId ?? (agents.length === 1 ? agents[0].id : undefined) : undefined) ?? undefined;
    if (chatOnly && !targetAgentId) {
      setError(t("Use @ para marcar o agente com quem deseja conversar."));
      return;
    }
    if (chatOnly && targetAgentId) {
      setSelectedAgentId(targetAgentId);
      setActiveChatAgentId(targetAgentId);
    }
    const anexos = override ? [...(override.attachments ?? [])] : [...files];
    const request = [text, anexos.length ? `\n\n${t("Arquivos anexados:")}\n${anexos.map((file) => `- ${file}`).join("\n")}` : ""].join("").trim();
    // Conversas independentes são diretas; tarefas no workspace seguem o workflow:
    // planejamento, aprovação humana e execução pelo próximo agente configurado.
    const usarPlano = override?.direct ? false : !chatOnly;
    const threadId = parentThreadId ?? crypto.randomUUID();
    const runId = crypto.randomUUID();
    const contextoThread = parentThreadId ? messages.filter((message) => message.id === threadId || message.threadId === threadId) : [];
    const anexosDaConversa = contextoThread.flatMap((message) => message.attachments ?? []);
    const imagensDaConversa = chatOnly
      ? contextoThread.flatMap((message) => message.images ?? []).filter((image) => image.root === "chat").map((image) => image.path)
      : [];
    const imagensAnexadas = anexos.filter((path) => /\.(?:png|jpe?g|gif|webp|bmp|avif)$/i.test(path)).map((path) => ({ root: "attachment", path }));
    setMessages((current) => [...current, { id: parentThreadId ? crypto.randomUUID() : threadId, threadId: parentThreadId ?? undefined, role: "user", text: request, avatar: avatarGuardavel(profile.avatar), name: profile.name, images: imagensAnexadas.length ? imagensAnexadas : undefined, attachments: anexos.length ? anexos : undefined }]);
    if (!override) {
      setThreadRespostaId(null);
      atualizarDraft("", true);
      setFiles([]);
    }
    setError(null);
    if (running) {
      filaExecucao.current.push({ request, selectedAgentId: targetAgentId, chatOnly, planMode: usarPlano, attachments: [...new Set([...anexos, ...anexosDaConversa, ...imagensDaConversa])], threadId, runId });
      setAtividadeExecucao({ titulo: "Mensagem na fila", detalhe: "A execução atual termina antes de iniciar esta solicitação." });
      return;
    }
    setRunning(true);
    setAtividadeExecucao({ titulo: "Preparando execução…", detalhe: anexos.length ? `Preparando ${anexos.length} arquivo(s) anexado(s)` : undefined });
    try {
      const pedido = { request, selectedAgentId: targetAgentId, chatOnly, planMode: usarPlano, attachments: [...new Set([...anexos, ...anexosDaConversa, ...imagensDaConversa])], threadId, runId };
      filaExecucao.current.push(pedido);
      threadEmExecucao.current = threadId;
      chatOnlyExecucao.current = chatOnly;
      proximoDaFilaRef.current();
    } catch (e) {
      setRunning(false);
      setAtividadeExecucao(null);
      setError(textoDoErro(e));
    }
  };

  useEffect(() => {
    if (compact) return;
    const enviarNaThread = (event: Event) => {
      const { threadId, text, attachments, selectedAgentId, direct } = (event as CustomEvent<{ threadId: string; text: string; attachments?: string[]; selectedAgentId?: string; direct?: boolean }>).detail ?? {};
      if (!threadId || (!text?.trim() && !attachments?.length)) return;
      setThreadAbertaId(threadId);
      void submit({ threadId, text, attachments, selectedAgentId, direct });
    };
    window.addEventListener("agork:thread-send", enviarNaThread);
    return () => window.removeEventListener("agork:thread-send", enviarNaThread);
  });

  return (
    <Box
      className={`${compact ? "chat-central chat-central--embedded" : "chat-central"}${projetoAtual?.appearance?.chatTheme ? " chat-central--project-theme" : ""}`}
      style={projetoAtual?.appearance?.chatTheme ? {
        "--agork-project-accent": ({ blue: "#228be6", cyan: "#15aabf", grape: "#be4bdb", green: "#40c057", orange: "#fd7e14", pink: "#e64980", red: "#fa5252", teal: "#12b886", violet: "#7950f2", yellow: "#fab005" } as const)[projetoAtual.appearance.color],
      } as CSSProperties : undefined}
    >
      <Modal opened={atividadeAberta} onClose={() => setAtividadeAberta(false)} title={t("Alterações recentes nas threads")} size="lg" centered>
        <Stack gap="lg">
          <Box>
            <Text size="sm" fw={600} mb="xs">{t("Arquivos alterados")}</Text>
            {alteracoesRecentes.length ? <Stack gap="xs">{alteracoesRecentes.map(({ change, threadId }, index) => <Paper key={`${threadId}:${change.path}:${index}`} p="sm" withBorder radius="md">
              <Group justify="space-between" gap="sm"><Text size="sm" fw={500} truncate>{change.path}</Text><Button size="compact-xs" variant="light" onClick={() => window.dispatchEvent(new CustomEvent("agork:thread-open", { detail: threadId }))}>{t("Abrir thread")}</Button></Group>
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
      <Modal opened={imagemAtividade !== null} onClose={() => setImagemAtividade(null)} title={imagemAtividade?.split(/[\\/]/).at(-1)} size="xl" centered><Box className="chat-activity-image-full">{imagemAtividade && <ImagemCarregavel source={imagemAtividade} alt={imagemAtividade.split(/[\\/]/).at(-1) ?? "Imagem"} escopo={messages.some((message) => message.images?.some((image) => image.path === imagemAtividade && image.root === projetoAtual?.root)) ? "projeto" : "externa"} />}</Box></Modal>
      <ScrollArea className="chat-central__history" type="auto" offsetScrollbars>
        {messages.length === 0 ? (
          <Stack className="chat-central__welcome" align="center" gap="sm">
            <Avatar size={52} radius="xl" color="blue" variant="light"><IconSparkles size={24} /></Avatar>
            <Text size="xl" fw={600}>{t("Em que posso ajudar?")}</Text>
            <Text size="sm" c="dimmed" ta="center">{t("Descreva uma tarefa. Use @ para incluir arquivos e / para chamar uma skill.")}</Text>
          </Stack>
        ) : (
          <Stack className="chat-central__messages" gap="lg">
            {(threadViewId
              ? messages.map((message, index) => ({ thread: { id: threadViewId, messages: [message] }, message, index }))
              : threads.map((thread) => ({ thread, message: thread.messages[0], index: messages.indexOf(thread.messages[0]) })))
              .map(({ thread, message, index }) => {
              const replies = threadViewId ? [] : thread.messages.slice(1);
              const aberta = threadAbertaId === thread.id;
              const agent = agenteDaMensagem(message);
              const model = message.model ?? agent?.model;
              const tool = message.tool ?? agent?.tool;
              const role = message.agentRole ?? agent?.role;
              const toolLabel = FERRAMENTAS.find((item) => item.valor === tool)?.rotulo ?? tool;
              const avatarContent = avatarVisual(message);
              return (
              <Paper component="blockquote" key={index} className={`chat-message chat-message--${message.role}`}>
                <Group justify="space-between" gap={6} mb={6}>
                  <Group gap={6}>
                  {agent ? (
                    <Popover position="bottom-start" shadow="md" radius="md" withArrow>
                      <Popover.Target>
                        <UnstyledButton className="chat-agent-avatar-trigger" aria-label={`${message.name}: ${t("Agent details")}`}>
                          {avatarContent}
                        </UnstyledButton>
                      </Popover.Target>
                      <Popover.Dropdown className="chat-agent-card">
                        <Stack gap="sm" align="center">
                          {avatarVisual(message, 56)}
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
                  <Text size="xs" c="dimmed">{message.role === "user" ? message.name || t("Você") : message.name || t("Agork")}</Text>
                  </Group>
                  <ActionIcon variant="subtle" color="red" size="sm" aria-label={t("Excluir mensagem")} onClick={() => setMessages((current) => current.filter((item, messageIndex) => threadViewId && message.id === threadViewId
                    ? item.id !== thread.id && item.threadId !== thread.id
                    : messageIndex !== index))}>
                    <IconTrash size={14} />
                  </ActionIcon>
                </Group>
                {message.role === "assistant" ? <TextoFormatado text={message.text} temProjeto={Boolean(projetoAtual)} /> : <Text size="sm" style={{ whiteSpace: "pre-wrap", overflowWrap: "break-word", wordBreak: "normal" }}>{textoVisivelDaMensagem(message.text)}</Text>}
                {message.images?.filter((image) => image.root === "attachment").map((image) => <MiniaturaAnexo key={image.path} path={image.path} />)}
                {!chatOnly && message.changes && message.changes.length > 0 && <ChangesCard changes={message.changes} onUndo={async () => {
                  await restaurarArquivos(message.changes!);
                  setMessages((current) => current.map((item, messageIndex) => messageIndex === index ? { ...item, changes: undefined } : item));
                  listarDiretorio("").then((entries) => setProjectFiles(entries.filter((entry) => !entry.isDir))).catch(() => {});
                }} />}
                {message.images?.filter((image) => image.root === projetoAtual?.root || image.root === "chat").map((image) => <ImagemDoProjeto key={`${image.root}:${image.path}`} path={image.path} />)}
                {message.tools && message.tools.length > 0 && (
                  <Accordion className="chat-tool-accordion" variant="default" radius="md" mt="sm">
                    <Accordion.Item value="tools">
                      <Accordion.Control>
                        <Group gap="xs" wrap="nowrap">
                          <IconTerminal2 size={15} stroke={1.7} />
                          <Text size="xs" fw={600}>{t("Atividade de ferramentas")}</Text>
                          <Badge size="xs" variant="light" color="gray">{message.tools.length}</Badge>
                        </Group>
                      </Accordion.Control>
                      <Accordion.Panel>
                        <Stack gap={0}>
                          {message.tools.map((tool, toolIndex) => (
                            <Box className="chat-tool-item" key={`${tool.name}-${toolIndex}`}>
                              <Group gap={6} wrap="nowrap">
                                <Text size="xs" fw={600}>{tool.name}</Text>
                                {/^(?:mcp__|mcp:)/i.test(tool.name) && <Badge size="xs" variant="light" color="teal">MCP</Badge>}
                              </Group>
                              {tool.summary && <Text size="xs" className="chat-tool-summary">{tool.summary}</Text>}
                            </Box>
                          ))}
                        </Stack>
                      </Accordion.Panel>
                    </Accordion.Item>
                  </Accordion>
                )}
                {!threadViewId && <Group className="chat-thread-actions">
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
                  {aberta && <Button size="compact-xs" variant="subtle" leftSection={<IconArrowBackUp size={14} />} onClick={() => { setThreadRespostaId(thread.id); composerRef.current?.focus(); }}>{t("Responder nesta thread")}</Button>}
                </Group>}
              </Paper>
              );
            })}
          </Stack>
        )}
        {running && (
          <Group className="chat-central__activity" gap="xs" role="status" aria-live="polite">
            <Loader size={16} color="blue" />
            <Stack gap={0}>
              <Text size="sm" c="dimmed">{atividadeExecucao?.titulo ?? "Iniciando agente…"}</Text>
              {atividadeExecucao?.detalhe && <Text size="xs" c="dimmed">{atividadeExecucao.detalhe}</Text>}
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
        {pendingPlan !== null && (
          <Paper className="chat-approval" p="sm" radius="lg" withBorder mb="sm">
            <Group gap="xs" mb="xs">
              <IconClipboardCheck size={18} />
              <Text size="sm" fw={600}>{t("O plano aguarda sua aprovação")}</Text>
            </Group>
            <Textarea
              autosize
              minRows={1}
              maxRows={5}
              placeholder={t("Comentário para reprovar (o primeiro agente refaz o plano com ele)")}
              value={feedback}
              onChange={(event) => setFeedback(event.currentTarget.value)}
              disabled={deciding}
            />
            <Group justify="flex-end" gap="xs" mt="xs">
              <Button size="xs" variant="default" color="red" leftSection={<IconX size={14} />} onClick={() => void decide(false)} disabled={!feedback.trim()} loading={deciding}>
                {t("Reprovar")}
              </Button>
              <Button size="xs" leftSection={<IconCheck size={14} />} onClick={() => void decide(true)} loading={deciding}>
                {t("Aprovar")}
              </Button>
            </Group>
          </Paper>
        )}
        <Paper className="chat-composer" p="sm" radius="lg" withBorder>
          {selectedAgent && (
            <Group gap="xs" mb="xs" className="chat-agent-selection">
              <Avatar size={28} radius="xl" color="grape" src={selectedAgent.avatar.startsWith("data:image/") ? selectedAgent.avatar : undefined}>
                {selectedAgent.avatar && !selectedAgent.avatar.startsWith("data:image/")
                  ? ({ robot: "🤖", fox: "🦊", owl: "🦉", cat: "🐱", astronaut: "👩‍🚀", alien: "👽", plant: "🌱", lightning: "⚡️" } as Record<string, string>)[selectedAgent.avatar] ?? selectedAgent.name.slice(0, 1)
                  : selectedAgent.name.slice(0, 1)}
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
            data-placeholder={threadViewId ? t("Escreva uma mensagem nesta thread…") : chatOnly ? t("Escreva sua mensagem e use @ para escolher um agente…") : projetoAtual ? t("Envie uma mensagem para o Agork…") : t("Abra um projeto para começar")}
            onInput={atualizarDraftComposer}
            onCompositionStart={() => { composicaoTecladoAtiva.current = true; }}
            onCompositionEnd={() => {
              composicaoTecladoAtiva.current = false;
              atualizarDraftComposer();
            }}
            onPaste={(event) => void pasteImages(event as unknown as ClipboardEvent<HTMLTextAreaElement>)}
            onKeyDown={(event) => {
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
                </Menu.Dropdown>
              </Menu>
              <Text size="xs" c="dimmed">{threadRespostaId ? `${t("Respondendo na thread")} · ${t("@ arquivos · / skills")}` : t("@ arquivos · / skills")}</Text>
            </Group>
            {running && (
              <ActionIcon color="red" variant="subtle" aria-label={t("Parar")} onClick={() => { filaExecucao.current = []; void cancelarExecucao().catch((e) => setError(textoDoErro(e))); }}>
                <IconPlayerStop size={18} />
              </ActionIcon>
            )}
            {(!running || hasDraft || files.length > 0) && (
              <ActionIcon color="blue" variant="filled" aria-label={t("Enviar")} onClick={() => void submit()} disabled={(!hasDraft && files.length === 0) || !eventsReady}>
                <IconSend2 size={18} />
              </ActionIcon>
            )}
          </Group>
        </Paper>
      </Box>
    </Box>
  );
}
