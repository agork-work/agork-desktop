import { lazy, memo, Suspense, useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type Dispatch, type KeyboardEvent, type PointerEvent, type SetStateAction } from "react";
import { AppShell, Alert, Box } from "@mantine/core";
import { Spotlight, type SpotlightActionGroupData } from "@mantine/spotlight";
import { IconFolder, IconMessage, IconPuzzle, IconSearch } from "@tabler/icons-react";
import { useDisclosure } from "@mantine/hooks";
import { useMantineColorScheme } from "@mantine/core";
import { invoke } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";
import { listen } from "@tauri-apps/api/event";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { abrirProjetoPorCaminho, listarProjetos, projetoAtual as buscarProjetoAtual, removerProjetoRecente } from "./api/project";
import { carregarStatusDoRepositorio } from "./api/git";
import { verificarRtk, type RtkStatus } from "./api/agents";
import { avisoBanco as carregarAvisoBanco, salvarPerfil, setupInicialPendente } from "./api/settings";
import { decidirPlano } from "./api/run";
import { carregarHistoricoChat, salvarHistoricoChat } from "./api/chat";
import { listarSkills, type SkillInfo } from "./api/skills";
import { sincronizarSkillsPadrao } from "./api/defaultSkills";
import type { Profile, ProjectInfo, RunEvent, WorkflowTask } from "./api/types";
import { BarraLateral, type ProjectThreadItem } from "./ui/BarraLateral";
import { Cabecalho, type PainelId } from "./ui/Cabecalho";
import { ALTURA_BARRA_JANELA, BarraJanela, BotaoReabrirColuna } from "./ui/BarraJanela";
import { plataforma } from "./ui/plataforma";
import { useJira } from "./ui/jira";
import { PainelTickets } from "./ui/PainelTickets";
import { reposDaConversa, useRepositorios } from "./ui/repositorios";
import { lerFixados, ordenarProjetos } from "./ui/projetos-fixados";
import { SplitWorkspaceView } from "./ui/SplitWorkspaceView";
import { PainelLateral } from "./ui/PainelLateral";
import type { SkillSelection } from "./ui/SkillEditorWorkspace";
import { carregarMensagensProjeto, gerarTituloThread, salvarMensagensProjeto, semImagensEmbutidas, type ChatMessage, type ChatSession } from "./ui/chat-types";
import { getChatMessages, initializeChatMessages, replaceChatMessages, updateChatMessages } from "./ui/chat-message-store";
import { carregarInboxItems, gerarProximoInboxId, salvarInboxItems, type InboxItem } from "./ui/inbox-types";
import releaseNotes from "./generated/release-notes.json";
import { InboxWorkspace } from "./ui/InboxWorkspace";
import { SudoPrompt } from "./ui/SudoPrompt";
import { UpdateModal } from "./ui/UpdateModal";
import { DEFAULT_PREFERENCES, type AppPreferences, type AppTheme } from "./ui/app-preferences";
import { ConfirmacaoProvider } from "./ui/Confirmacao";
import { I18nProvider, TextoDoErro, useT, type Language, traduzir } from "./ui/i18n";
import "./ui/chat-central.css";

const PainelTerminal = lazy(() => import("./ui/PainelTerminal").then((module) => ({ default: module.PainelTerminal })));
const PainelWorkflow = lazy(() => import("./ui/PainelWorkflow").then((module) => ({ default: module.PainelWorkflow })));
const PainelTarefas = lazy(() => import("./ui/PainelTarefas").then((module) => ({ default: module.PainelTarefas })));
const PainelAgentes = lazy(() => import("./ui/PainelAgentes").then((module) => ({ default: module.PainelAgentes })));
import type { TrackedAgentRun } from "./ui/PainelAgentes";
import { PainelGit } from "./ui/PainelGit";
const SkillEditorWorkspace = lazy(() => import("./ui/SkillEditorWorkspace").then((module) => ({ default: module.SkillEditorWorkspace })));
const SkillsMarketplaceWorkspace = lazy(() => import("./ui/SkillsMarketplaceWorkspace").then((module) => ({ default: module.SkillsMarketplaceWorkspace })));
const NovoProjetoModal = lazy(() => import("./ui/NovoProjetoModal").then((module) => ({ default: module.NovoProjetoModal })));
const NovaSkillModal = lazy(() => import("./ui/NovaSkillModal").then((module) => ({ default: module.NovaSkillModal })));
const InitialSetupWizard = lazy(() => import("./ui/InitialSetupWizard").then((module) => ({ default: module.InitialSetupWizard })));
const SettingsModal = lazy(() => import("./ui/SettingsModal").then((module) => ({ default: module.SettingsModal })));
const ChatCentral = lazy(() => import("./ui/ChatCentral").then((module) => ({ default: module.ChatCentral })));

// Cabe o cabeçalho da coluna ao lado dos botões nativos do macOS.
const MIN_SIDEBAR_WIDTH = 220;
const MAX_SIDEBAR_WIDTH = 480;
const MIN_PANEL_WIDTH = 280;
const MAX_PANEL_WIDTH = 1600;
const RELEASES_API = "https://api.github.com/repos/agork-work/agork-desktop/releases/latest";
const RELEASES_PAGE = "https://github.com/agork-work/agork-desktop/releases/latest";

function compararVersoes(a: string, b: string): number {
  const partesA = a.replace(/^v/, "").split(".").map(Number);
  const partesB = b.replace(/^v/, "").split(".").map(Number);
  for (let i = 0; i < Math.max(partesA.length, partesB.length); i += 1) {
    const diferenca = (partesA[i] ?? 0) - (partesB[i] ?? 0);
    if (diferenca !== 0) return diferenca;
  }
  return 0;
}

interface TerminalCommandRequest {
  id: string;
  command: string;
}

function SidebarResizeHandle({
  side,
  width,
  onResize,
}: {
  side: "left" | "right";
  width: number;
  onResize: (width: number) => void;
}) {
  const t = useT();
  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    event.currentTarget.setPointerCapture(event.pointerId);
    event.preventDefault();
  };
  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    if (!event.currentTarget.hasPointerCapture(event.pointerId)) return;
    onResize(side === "left" ? event.clientX : window.innerWidth - event.clientX);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    const grows = (side === "left" && event.key === "ArrowRight") || (side === "right" && event.key === "ArrowLeft");
    onResize(width + (grows ? 12 : -12));
  };

  return (
    <div
      className="sidebar-resize-handle"
      role="separator"
      aria-orientation="vertical"
      aria-label={t("Resize sidebar")}
      aria-valuemin={MIN_SIDEBAR_WIDTH}
      aria-valuemax={MAX_SIDEBAR_WIDTH}
      aria-valuenow={width}
      tabIndex={0}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={(event) => event.currentTarget.releasePointerCapture(event.pointerId)}
      onKeyDown={onKeyDown}
      style={{ [side === "left" ? "right" : "left"]: -4 }}
    >
      <span />
    </div>
  );
}

function PanelResizeHandle({ side, width, onResize }: { side: "left" | "right"; width: number; onResize: (width: number) => void }) {
  const t = useT();
  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    event.currentTarget.setPointerCapture(event.pointerId);
    event.preventDefault();
  };
  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    if (!event.currentTarget.hasPointerCapture(event.pointerId)) return;
    const frame = event.currentTarget.closest(".app-content-frame");
    if (!frame) return;
    const bounds = frame.getBoundingClientRect();
    const maxAllowed = Math.max(MIN_PANEL_WIDTH, Math.min(MAX_PANEL_WIDTH, bounds.width - 280));
    const requested = side === "left" ? event.clientX - bounds.left : bounds.right - event.clientX;
    onResize(Math.max(MIN_PANEL_WIDTH, Math.min(maxAllowed, requested)));
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    const grows = (side === "left" && event.key === "ArrowRight") || (side === "right" && event.key === "ArrowLeft");
    onResize(Math.max(MIN_PANEL_WIDTH, Math.min(MAX_PANEL_WIDTH, width + (grows ? 12 : -12))));
  };

  return (
    <div
      className="sidebar-resize-handle panel-resize-handle"
      role="separator"
      aria-orientation="vertical"
      aria-label={t("Redimensionar painel")}
      aria-valuemin={MIN_PANEL_WIDTH}
      aria-valuemax={MAX_PANEL_WIDTH}
      aria-valuenow={width}
      tabIndex={0}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={(event) => event.currentTarget.releasePointerCapture(event.pointerId)}
      onKeyDown={onKeyDown}
      style={{ [side === "left" ? "right" : "left"]: -4 }}
    >
      <span />
    </div>
  );
}

function AvisoBancoEmMemoria({ aviso }: { aviso: string | null }) {
  const t = useT();
  if (!aviso) return null;
  return (
    <Alert
      color="red"
      variant="filled"
      title={t("Banco em memória")}
      role="alert"
      style={{ position: "fixed", top: 12, left: 12, right: 12, zIndex: 10000, boxShadow: "var(--mantine-shadow-md)" }}
    >
      {t("O banco de dados não abriu. O Agork está em modo somente leitura; alterações estão bloqueadas e não serão salvas.")}
      <br />
      {aviso}
    </Alert>
  );
}

// Layout: sidebar à esquerda cobrindo do topo ao rodapé; cabeçalho com breadcrumb à direita dela.
export default function App() {
  const [avisoBancoAtual, setAvisoBancoAtual] = useState<string | null>(null);
  const [bancoVerificado, setBancoVerificado] = useState(false);
  useEffect(() => {
    let ativo = true;
    void carregarAvisoBanco()
      .then((aviso) => { if (ativo) setAvisoBancoAtual(aviso); })
      .catch((erro) => { if (ativo) setAvisoBancoAtual(String(erro)); })
      .finally(() => { if (ativo) setBancoVerificado(true); });
    return () => { ativo = false; };
  }, []);

  const [sidebarAberta, { toggle: alternarSidebar }] = useDisclosure(true);
  const [novoAberto, { open: abrirNovo, close: fecharNovo }] = useDisclosure(false);
  const [projetoParaEditar, setProjetoParaEditar] = useState<ProjectInfo | null>(null);
  const [settingsAberto, { open: abrirSettings, close: fecharSettingsModal }] = useDisclosure(false);

  // Preenchida no fim do render, onde a navegação já existe.
  const trocarProjetoRef = useRef<(posicao: number) => void>(() => {});
  useEffect(() => {
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (!bancoVerificado || avisoBancoAtual) return;
      if ((event.metaKey || event.ctrlKey) && !event.altKey && !event.shiftKey && event.key === ",") {
        event.preventDefault();
        abrirSettings();
        return;
      }
      // No terminal, Ctrl+B pertence ao shell (é o prefixo do tmux).
      const comando = plataforma() === "macos" ? event.metaKey : event.ctrlKey;
      const noTerminal = event.target instanceof Element && event.target.closest(".xterm");
      if (comando && !event.altKey && !event.shiftKey && /^[1-9]$/.test(event.key) && !noTerminal) {
        event.preventDefault();
        trocarProjetoRef.current(Number(event.key) - 1);
        return;
      }
      if (comando && !event.altKey && !event.shiftKey && event.key.toLowerCase() === "b" && !noTerminal) {
        event.preventDefault();
        alternarSidebar();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [abrirSettings, alternarSidebar, bancoVerificado, avisoBancoAtual]);
  const [settingsInitialSection, setSettingsInitialSection] = useState<"mcp" | "tools" | "vault" | undefined>();
  // Agentes, papéis e ordem mudam nas configurações; o canvas recarrega quando ela fecha.
  const [versaoConfiguracoes, setVersaoConfiguracoes] = useState(0);
  const fecharSettings = () => {
    fecharSettingsModal();
    setSettingsInitialSection(undefined);
    setVersaoConfiguracoes((versao) => versao + 1);
    window.dispatchEvent(new Event("agork:agents-updated"));
  };
  const editarAgenteWorkflow = (agentId: string) => {
    setAgenteWorkflowParaEditar(agentId);
    abrirSettings();
  };
  const editarSkill = (skill: SkillSelection) => {
    fecharSettings();
    setSkillsAtivo(true);
    setSkillEditor(skill);
    setPainelAberto(null);
    setMaximizado(false);
  };
  const [skillsAtivo, setSkillsAtivo] = useState(false);
  const [workflowAtivo, setWorkflowAtivo] = useState(false);

  const abrirSkills = async () => {
    setWorkflowAtivo(false);
    if (skillsAtivo) {
      setSkillsAtivo(false);
      setSkillEditor(null);
      return;
    }
    setSkillEditor(null);
    setPainelAberto(null);
    setMaximizado(false);
    setSkillsAtivo(true);
  };
  const [projetos, setProjetos] = useState<ProjectInfo[]>([]);
  const [projetoAtual, setProjetoAtual] = useState<ProjectInfo | null>(null);
  const [branchAtual, setBranchAtual] = useState<string | null>(null);
  const [chatOnly, setChatOnly] = useState(true);
  const [inboxAtivo, setInboxAtivo] = useState(false);
  const [inboxItems, setInboxItems] = useState<InboxItem[]>(() => carregarInboxItems());
  const [inboxSelecionadoId, setInboxSelecionadoId] = useState<string | null>(null);

  useEffect(() => {
    salvarInboxItems(inboxItems);
  }, [inboxItems]);

  // Entrega automaticamente as notas da versão na Caixa de Entrada (1 linha por versão, atualizando em builds da mesma versão).
  useEffect(() => {
    try {
      const lastSeen = localStorage.getItem("agork.lastSeenBuildId");
      if (releaseNotes?.buildId && lastSeen !== releaseNotes.buildId) {
        localStorage.setItem("agork.lastSeenBuildId", releaseNotes.buildId);
        const now = Date.now();
        const idioma = preferencias.language;
        const versionTag = `v${releaseNotes.version}`;
        const title = `${traduzir(idioma, "Notas da versão")} ${versionTag}`;
        const summary = idioma === "pt-BR"
          ? releaseNotes.summary
          : traduzir(idioma, "Versão gerada em {data}.", { data: new Date(releaseNotes.builtAt).toLocaleString(idioma) });
        const body = ["Notas da versão", "O que mudou", "Commits incluídos", "Prévia das mudanças de UI"].reduce(
          (texto, titulo) => texto.replace(`# ${titulo}`, `# ${traduzir(idioma, titulo)}`),
          releaseNotes.body,
        );

        setInboxItems((prev) => {
          // Remove duplicatas antigas da mesma versão e mantém apenas 1 entrada por versão.
          const existing = prev.find(
            (item) => item.kind === "release-notes" && item.title.includes(versionTag),
          );
          const withoutSameVersion = prev.filter(
            (item) => !(item.kind === "release-notes" && item.title.includes(versionTag)),
          );
          const noteItem: InboxItem = {
            id: existing?.id ?? gerarProximoInboxId(),
            kind: "release-notes",
            status: "completed",
            read: false,
            title,
            summary,
            body,
            projectRoot: "",
            projectName: "Agork",
            threadId: "",
            createdAt: existing?.createdAt ?? now,
            updatedAt: now,
          };
          return [noteItem, ...withoutSameVersion];
        });
      }
    } catch {
      // ignora erro de localStorage
    }
  }, []);

  useEffect(() => {
    const onInboxAdd = (event: Event) => {
      const detail = (event as CustomEvent<{
        kind: InboxItem["kind"];
        status?: InboxItem["status"];
        title: string;
        summary: string;
        body: string;
        projectRoot: string;
        projectName: string;
        threadId: string;
        agentName?: string;
        approvalId?: string;
        steps?: InboxItem["steps"];
        changedFiles?: string[];
        autoOpen?: boolean;
      }>).detail;
      if (!detail) return;
      const now = Date.now();
      const shouldAutoOpen = Boolean(
        detail.autoOpen &&
        !settingsAberto &&
        !workflowAtivo &&
        !skillsAtivo &&
        (!detail.projectRoot || projetoAtual?.root === detail.projectRoot),
      );
      const novoItem: InboxItem = {
        id: gerarProximoInboxId(),
        kind: detail.kind,
        status: detail.status ?? "pending",
        read: shouldAutoOpen,
        title: detail.title,
        summary: detail.summary,
        body: detail.body,
        projectRoot: detail.projectRoot,
        projectName: detail.projectName,
        threadId: detail.threadId,
        agentName: detail.agentName,
        approvalId: detail.approvalId,
        steps: detail.steps,
        changedFiles: detail.changedFiles,
        createdAt: now,
        updatedAt: now,
      };
      setInboxItems((atual) => [novoItem, ...atual]);
      if (shouldAutoOpen) {
        setInboxAtivo(true);
        setInboxSelecionadoId(novoItem.id);
      }
    };
    const onInboxResolve = (event: Event) => {
      const detail = (event as CustomEvent<{
        approvalId?: string;
        threadId?: string;
        kind?: InboxItem["kind"];
        status: Exclude<InboxItem["status"], "pending">;
      }>).detail;
      if (!detail) return;
      setInboxItems((atual) =>
        atual.map((item) => {
          if (item.status !== "pending") return item;
          const matchesApproval = Boolean(detail.approvalId && item.approvalId === detail.approvalId);
          const matchesThread = Boolean(
            detail.threadId &&
            item.threadId === detail.threadId &&
            (!detail.kind || item.kind === detail.kind),
          );
          if (!matchesApproval && !matchesThread) return item;
          return { ...item, status: detail.status, read: true, updatedAt: Date.now() };
        }),
      );
    };
    window.addEventListener("agork:inbox-add", onInboxAdd);
    window.addEventListener("agork:inbox-resolve", onInboxResolve);
    return () => {
      window.removeEventListener("agork:inbox-add", onInboxAdd);
      window.removeEventListener("agork:inbox-resolve", onInboxResolve);
    };
  }, [settingsAberto, workflowAtivo, skillsAtivo, projetoAtual?.root]);
  const [navHistory, setNavHistory] = useState<
    { mode: "chat" | "project" | "workflow" | "skills"; projectRoot?: string | null }[]
  >([{ mode: "chat", projectRoot: null }]);
  const [navIndex, setNavIndex] = useState(0);
  const navegandoHistorico = useRef(false);

  const currentNavMode: "chat" | "project" | "workflow" | "skills" = workflowAtivo
    ? "workflow"
    : skillsAtivo
      ? "skills"
      : chatOnly
        ? "chat"
        : "project";

  useEffect(() => {
    if (navegandoHistorico.current) {
      navegandoHistorico.current = false;
      return;
    }
    const entry = { mode: currentNavMode, projectRoot: projetoAtual?.root ?? null };
    setNavHistory((prev) => {
      const current = prev[navIndex];
      if (current && current.mode === entry.mode && (entry.mode !== "project" || current.projectRoot === entry.projectRoot)) {
        return prev;
      }
      const next = [...prev.slice(0, navIndex + 1), entry].slice(-40);
      setNavIndex(next.length - 1);
      return next;
    });
  }, [currentNavMode, projetoAtual?.root]);

  const aplicarNavEntry = (entry: { mode: "chat" | "project" | "workflow" | "skills"; projectRoot?: string | null }) => {
    navegandoHistorico.current = true;
    setWorkflowAtivo(entry.mode === "workflow");
    setSkillsAtivo(entry.mode === "skills");
    setChatOnly(entry.mode === "chat");
    if (entry.mode === "project" && entry.projectRoot) {
      const found = projetos.find((p) => p.root === entry.projectRoot);
      if (found) setProjetoAtual(found);
    }
  };

  const voltarNavegacao = () => {
    if (navIndex <= 0) return;
    const nextIdx = navIndex - 1;
    setNavIndex(nextIdx);
    aplicarNavEntry(navHistory[nextIdx]);
  };

  const avancarNavegacao = () => {
    if (navIndex >= navHistory.length - 1) return;
    const nextIdx = navIndex + 1;
    setNavIndex(nextIdx);
    aplicarNavEntry(navHistory[nextIdx]);
  };
  const [chats, setChats] = useState<ChatSession[]>(() => {
    try {
      const stored = JSON.parse(localStorage.getItem("agork.chats") ?? "[]") as ChatSession[];
      return Array.isArray(stored)
        ? stored
          .filter((chat) => chat && typeof chat.id === "string" && Array.isArray(chat.messages))
          .map((chat) => ({ ...chat, messages: semImagensEmbutidas(chat.messages) }))
        : [];
    } catch {
      return [];
    }
  });
  const [historicoChatCarregado, setHistoricoChatCarregado] = useState(false);
  const salvarHistoricoEmFila = useRef(Promise.resolve());
  const temporizadorHistorico = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [chatAtualId, setChatAtualId] = useState<string | null>(() => chats[0]?.id ?? null);
  const [mensagensChat, setMensagensChat] = useState<ChatMessage[]>(() => chats[0]?.messages ?? []);
  const [mensagensProjeto, setMensagensProjeto] = useState<ChatMessage[]>([]);
  const [historicoProjetoCarregado, setHistoricoProjetoCarregado] = useState<string | null>(null);
  // Guardado cru: o App fica fora do provedor de idioma, então traduz ao mostrar (TextoDoErro).
  const [erro, setErro] = useState<unknown>(null);
  const [preferencias, setPreferencias] = useState<AppPreferences>(() => {
    try {
      const stored = JSON.parse(localStorage.getItem("agork.preferences") ?? "{}") as Partial<AppPreferences> & { panelSide?: AppPreferences["sidebarSide"] };
      const legacySide = stored.panelSide;
      return {
        ...DEFAULT_PREFERENCES,
        ...stored,
        language: ["pt-BR", "es-US", "en-US"].includes(stored.language as string) ? stored.language as Language : DEFAULT_PREFERENCES.language,
        sidebarWidth: Math.min(MAX_SIDEBAR_WIDTH, Math.max(MIN_SIDEBAR_WIDTH, Number(stored.sidebarWidth) || DEFAULT_PREFERENCES.sidebarWidth)),
        panelWidth: Math.max(MIN_PANEL_WIDTH, Math.min(MAX_PANEL_WIDTH, Number(stored.panelWidth) || DEFAULT_PREFERENCES.panelWidth)),
        panelSides: {
          terminal: legacySide ?? DEFAULT_PREFERENCES.panelSides.terminal,
          workflow: legacySide ?? DEFAULT_PREFERENCES.panelSides.workflow,
          git: DEFAULT_PREFERENCES.panelSides.git,
          ...stored.panelSides,
        },
      };
    } catch {
      return DEFAULT_PREFERENCES;
    }
  });
  const { setColorScheme } = useMantineColorScheme();
  const [painelAberto, setPainelAberto] = useState<PainelId | null>(null);
  const [maximizado, setMaximizado] = useState(false);
  const [threadSelecionadaId, setThreadSelecionadaId] = useState<string | null>(null);
  const jira = useJira();
  // Repositório que o painel Git deve abrir; `seq` repete o pedido ao clicar de novo.
  const [repoDoPainel, setRepoDoPainel] = useState<{ path: string; seq: number } | null>(null);
  const [threadsPorProjeto, setThreadsPorProjeto] = useState<Record<string, ProjectThreadItem[]>>({});
  const [mensagensPorProjeto, setMensagensPorProjeto] = useState<Record<string, ChatMessage[]>>({});
  const [threadStatusPorId, setThreadStatusPorId] = useState<Record<string, "running" | "completed">>({});
  const [skillEditor, setSkillEditor] = useState<SkillSelection | null>(null);
  const [skillsLista, setSkillsLista] = useState<SkillInfo[]>([]);
  const [novaSkillAberto, setNovaSkillAberto] = useState(false);
  const [agenteWorkflowParaEditar, setAgenteWorkflowParaEditar] = useState<string | null>(null);
  const [terminalCommandRequest, setTerminalCommandRequest] = useState<TerminalCommandRequest | null>(null);
  const [rtkStatus, setRtkStatus] = useState<RtkStatus | null>(null);
  const [setupInicial, setSetupInicial] = useState(false);
  const [appVersion, setAppVersion] = useState<string | null>(releaseNotes?.version ?? null);
  const [updateVersion, setUpdateVersion] = useState<string | null>(null);
  const [pendingUpdate, setPendingUpdate] = useState<Update | null>(null);
  const [updateModalOpen, setUpdateModalOpen] = useState(false);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updateCheckError, setUpdateCheckError] = useState<string | null>(null);
  const [quadroTarefas, setQuadroTarefas] = useState<{ batchId: string | null; tasks: WorkflowTask[] }>({ batchId: null, tasks: [] });
  const [execucoesAgentes, setExecucoesAgentes] = useState<TrackedAgentRun[]>([]);
  const tarefasProjetoCarregado = useRef<string | null>(null);
  const [tarefasAguardandoLiberacao, setTarefasAguardandoLiberacao] = useState(false);
  const [_planoPendente, setPlanoPendente] = useState<string | null>(null);
  const [approvalIdPendente, setApprovalIdPendente] = useState<string | null>(null);
  const [_tarefaSelecionadaId, setTarefaSelecionadaId] = useState<string | null>(null);
  const tarefasAnunciadas = useRef(new Set<string>());

  useEffect(() => {
    const root = projetoAtual?.root ?? null;
    if (!root) {
      tarefasProjetoCarregado.current = null;
      setQuadroTarefas({ batchId: null, tasks: [] });
      return;
    }
    try {
      const raw = localStorage.getItem(`agork.tasks:${root}`);
      const parsed = raw ? JSON.parse(raw) as { batchId?: string | null; tasks?: WorkflowTask[] } : null;
      setQuadroTarefas({
        batchId: parsed?.batchId ?? null,
        tasks: Array.isArray(parsed?.tasks) ? parsed.tasks : [],
      });
    } catch {
      setQuadroTarefas({ batchId: null, tasks: [] });
    }
    tarefasProjetoCarregado.current = root;
  }, [projetoAtual?.root]);

  useEffect(() => {
    const root = projetoAtual?.root ?? null;
    if (!root || tarefasProjetoCarregado.current !== root) return;
    try {
      localStorage.setItem(`agork.tasks:${root}`, JSON.stringify(quadroTarefas));
    } catch {
      // ignora erro de cota do storage
    }
  }, [quadroTarefas, projetoAtual?.root]);

  useEffect(() => {
    let cancelado = false;
    let parar: (() => void) | undefined;
    listen<RunEvent>("run-event", ({ payload }) => {
      if (payload.kind === "approval") {
        const ehEntrevista = payload.plan.trimStart().startsWith("[PERGUNTAS]");
        window.dispatchEvent(new CustomEvent("agork:approval-state", {
          detail: {
            plan: payload.plan,
            stepApproval: Boolean(payload.stepApproval),
            approvalId: payload.approvalId,
            runId: payload.runId ?? null,
            threadId: payload.threadId ?? null,
          },
        }));
        setApprovalIdPendente(payload.approvalId);
        invoke("send_os_notification", {
          title: traduzir(preferencias.language, "Agork · Aprovação necessária"),
          body: ehEntrevista
            ? traduzir(preferencias.language, "O agente tem perguntas para você.")
            : traduzir(preferencias.language, "Um plano ou etapa aguarda sua aprovação."),
        }).catch(() => {});
        if (payload.stepApproval || ehEntrevista) return;
        setPlanoPendente(payload.plan);
        setTarefaSelecionadaId(null);
        invoke<string>("save_plan", { content: payload.plan }).catch(() => {});
        return;
      }
      if (payload.kind === "tasks-awaiting-release") {
        setTarefasAguardandoLiberacao(true);
        setApprovalIdPendente(payload.approvalId);
        setPainelAberto("tasks");
        invoke("send_os_notification", {
          title: traduzir(preferencias.language, "Agork · Tarefas aguardando liberação"),
          body: traduzir(preferencias.language, "Revise e libere o quadro de tarefas para continuar."),
        }).catch(() => {});
        return;
      }
      if (payload.kind === "agent") {
        setExecucoesAgentes((atual) => {
          const isSubagentRunning = atual.some((item) => item.kind === "subagent" && item.agentId === payload.id && item.status === "running");
          if (isSubagentRunning) return atual;
          const runKey = `coord:${payload.runId ?? "current"}:${payload.id}`;
          const exists = atual.some((item) => item.id === runKey);
          if (exists) return atual;
          return [
            ...atual,
            {
              id: runKey,
              kind: "coordinator",
              agentId: payload.id,
              agentName: payload.name,
              threadId: payload.threadId,
              task: payload.role || "Executando tarefa principal",
              status: "running",
              startedAt: Date.now(),
            },
          ];
        });
        return;
      }
      if (payload.kind === "subagent-status") {
        setExecucoesAgentes((atual) => {
          const idx = atual.findIndex((item) => item.id === payload.subagentRunId);
          const finishedAt = payload.status === "running" ? undefined : Date.now();
          if (idx >= 0) {
            return atual.map((item, i) =>
              i === idx ? { ...item, status: payload.status, finishedAt: finishedAt ?? item.finishedAt } : item,
            );
          }
          return [
            ...atual,
            {
              id: payload.subagentRunId,
              kind: "subagent",
              agentId: payload.agentId,
              agentName: payload.agentName,
              parentAgentId: payload.parentAgentId,
              threadId: payload.threadId,
              task: payload.task,
              status: payload.status,
              startedAt: Date.now(),
              finishedAt,
            },
          ];
        });
        return;
      }
      if (payload.kind === "tool-use") {
        const label = payload.summary ? `${payload.name}: ${payload.summary}` : payload.name;
        setExecucoesAgentes((atual) => {
          let targetIdx = -1;
          for (let i = atual.length - 1; i >= 0; i -= 1) {
            if (atual[i].status === "running") {
              targetIdx = i;
              break;
            }
          }
          if (targetIdx < 0) return atual;
          return atual.map((item, i) => (i === targetIdx ? { ...item, lastTool: label } : item));
        });
        return;
      }
      if (payload.kind === "done") {
        setTarefasAguardandoLiberacao(false);
        setPlanoPendente(null);
        setApprovalIdPendente(null);
        window.dispatchEvent(new CustomEvent("agork:approval-state", { detail: null }));
        setInboxItems((atual) =>
          atual.map((item) =>
            item.status === "pending" && item.kind === "workflow-approval"
              ? { ...item, status: "completed", read: true, updatedAt: Date.now() }
              : item,
          ),
        );
        const finalStatus = payload.status === "completed" ? "completed" : payload.status === "cancelled" ? "cancelled" : "failed";
        setExecucoesAgentes((atual) =>
          atual.map((item) =>
            item.status === "running" ? { ...item, status: finalStatus, finishedAt: Date.now() } : item,
          ),
        );
        return;
      }
      if (payload.kind !== "task-update") return;
      if (payload.status === "in-progress" && !tarefasAnunciadas.current.has(payload.taskId)) {
        tarefasAnunciadas.current.add(payload.taskId);
        window.dispatchEvent(new CustomEvent("agork:thread-agent-started", {
          detail: {
            threadId: payload.threadId,
            taskId: payload.taskId,
            agentId: payload.agentId,
            agentName: payload.agentName,
            title: payload.title,
          },
        }));
      }
      if (payload.status === "completed") {
        window.dispatchEvent(new CustomEvent("agork:thread-agent-finished", {
          detail: {
            threadId: payload.threadId,
            taskId: payload.taskId,
            agentId: payload.agentId,
            agentName: payload.agentName,
            title: payload.title,
            closingLog: payload.closingLog,
          },
        }));
      }
      setQuadroTarefas((atual) => {
        // Novo lote (retry) substitui o anterior, evitando barras lado a lado.
        const base = atual.batchId === payload.batchId ? atual.tasks : [];
        const tarefa: WorkflowTask = {
          batchId: payload.batchId,
          threadId: payload.threadId,
          id: payload.taskId,
          title: payload.title,
          description: payload.description,
          context: payload.context,
          agentId: payload.agentId,
          agentName: payload.agentName,
          status: payload.status,
          progress: payload.progress,
          closingLog: payload.closingLog,
        };
        const existente = base.findIndex((item) => item.id === tarefa.id && item.batchId === tarefa.batchId);
        const tasks = existente < 0 ? [...base, tarefa] : base.map((item, index) => index === existente ? tarefa : item);
        return { batchId: payload.batchId, tasks };
      });
    }).then((unlisten) => { if (cancelado) unlisten(); else parar = unlisten; }).catch(() => {});
    return () => { cancelado = true; parar?.(); };
  }, []);

  const verificarAtualizacao = async (isCancelled?: () => boolean) => {
    setCheckingUpdate(true);
    setUpdateCheckError(null);
    setPendingUpdate(null);
    setUpdateVersion(null);
    let erroUpdater: string | null = null;
    try {
      let instalada = releaseNotes?.version ?? null;
      try {
        instalada = await getVersion();
        if (!isCancelled?.()) setAppVersion(instalada);
      } catch {
        // Fora do runtime Tauri (ex.: preview web) usa releaseNotes.version.
      }

      try {
        const update = await check();
        if (isCancelled?.()) return;
        if (update?.available) {
          setPendingUpdate(update);
          setUpdateVersion(update.version.replace(/^v/, ""));
          setUpdateCheckError(null);
          return;
        }
        setPendingUpdate(null);
        setUpdateVersion(null);
        setUpdateCheckError(null);
        return;
      } catch (erro) {
        if (!isCancelled?.()) setPendingUpdate(null);
        erroUpdater = erro instanceof Error ? erro.message : String(erro);
      }

      if (!instalada) throw new Error(erroUpdater ?? "A versão instalada não pôde ser identificada.");
      const response = await fetch(RELEASES_API, { headers: { Accept: "application/vnd.github+json" } });
      if (!response.ok) throw new Error(`GitHub respondeu HTTP ${response.status} ao consultar a release mais recente.`);
      if (isCancelled?.()) return;
      const release = await response.json() as { tag_name?: unknown; draft?: unknown; prerelease?: unknown };
      if (isCancelled?.()) return;
      if (release.draft || release.prerelease || typeof release.tag_name !== "string") {
        throw new Error("GitHub não retornou uma release estável válida.");
      }
      const remota = release.tag_name.replace(/^v/, "");
      if (!/^\d+\.\d+\.\d+$/.test(remota)) throw new Error("A versão da release retornada pelo GitHub é inválida.");
      setUpdateVersion(compararVersoes(remota, instalada) > 0 ? remota : null);
      setUpdateCheckError(erroUpdater);
    } catch (erro) {
      if (!isCancelled?.()) {
        const fallback = erro instanceof Error ? erro.message : String(erro);
        setUpdateCheckError(erroUpdater ? `${erroUpdater} · ${fallback}` : fallback);
      }
    } finally {
      if (!isCancelled?.()) setCheckingUpdate(false);
    }
  };

  useEffect(() => {
    let cancelado = false;
    void verificarAtualizacao(() => cancelado);
    const interval = window.setInterval(() => void verificarAtualizacao(() => cancelado), 6 * 60 * 60 * 1000);
    return () => { cancelado = true; window.clearInterval(interval); };
  }, []);

  useEffect(() => {
    void verificarRtk()
      .then(setRtkStatus)
      .catch(() => setRtkStatus({ installed: false, version: null }));
    void setupInicialPendente()
      .then(setSetupInicial)
      .catch((e) => setErro(e));
  }, []);

  const verificarRtkNovamente = async () => {
    try {
      const status = await verificarRtk();
      setRtkStatus(status);
      return status;
    } catch (error) {
      const status = { installed: false, version: null };
      setRtkStatus(status);
      throw error;
    }
  };

  const concluirSetupInicial = async (profile: Profile) => {
    await salvarPerfil(profile);
    setSetupInicial(false);
  };

  useEffect(() => {
    let ativo = true;
    carregarHistoricoChat().then((persistido) => {
      if (!ativo) return;
      let local: ChatSession[] = [];
      try {
        const valor = JSON.parse(localStorage.getItem("agork.chats") ?? "[]");
        if (Array.isArray(valor)) local = valor;
      } catch { /* O histórico em disco continua disponível. */ }
      const porId = new Map<string, ChatSession>();
      for (const chat of [...persistido, ...local]) {
        if (!chat || typeof chat.id !== "string" || !Array.isArray(chat.messages)) continue;
        const anterior = porId.get(chat.id);
        if (!anterior || Number(chat.updatedAt) >= Number(anterior.updatedAt)) {
          porId.set(chat.id, { ...chat, messages: semImagensEmbutidas(chat.messages) });
        }
      }
      const conversas = [...porId.values()].sort((a, b) => b.updatedAt - a.updatedAt);
      setChats(conversas);
      const selecionada = conversas.find((chat) => chat.id === chatAtualId) ?? conversas[0];
      setChatAtualId(selecionada?.id ?? null);
      setMensagensChat(selecionada?.messages ?? []);
      setHistoricoChatCarregado(true);
    }).catch((failure) => {
      console.error("agork: não foi possível restaurar o histórico do disco", failure);
      setErro({ code: "history.load_failed", params: {}, message: "Não foi possível carregar o histórico de conversas salvo no disco." });
      setHistoricoChatCarregado(true);
    });
    return () => { ativo = false; };
  }, []);

  // O localStorage permanece como cache rápido; o histórico autoritativo fica em ~/.agork.
  useEffect(() => {
    if (!historicoChatCarregado) return;
    if (temporizadorHistorico.current) clearTimeout(temporizadorHistorico.current);
    temporizadorHistorico.current = setTimeout(() => {
      const historico = chats.map((chat) => ({ ...chat, messages: semImagensEmbutidas(chat.messages) }));
      try {
        localStorage.setItem("agork.chats", JSON.stringify(historico));
      } catch (falha) {
        console.warn("agork: não foi possível atualizar o cache local do histórico", falha);
      }
      salvarHistoricoEmFila.current = salvarHistoricoEmFila.current
        .catch(() => undefined)
        .then(() => salvarHistoricoChat(historico))
        .catch((failure) => {
          console.error("agork: não foi possível salvar o histórico de conversas no disco", failure);
          setErro({ code: "history.save_failed", params: {}, message: "Não foi possível salvar o histórico de conversas no disco." });
        });
    }, 1000);
    return () => {
      if (temporizadorHistorico.current) clearTimeout(temporizadorHistorico.current);
    };
  }, [chats, historicoChatCarregado]);

  useEffect(() => {
    if (!historicoChatCarregado || !chatAtualId) return;
    const primeiraBruta = mensagensChat.find((mensagem) => mensagem.role === "user")?.text.trim() ?? "";
    const primeiraMensagem = primeiraBruta.replace(/(?:^|\s)@[^\s]+/g, " ").replace(/\s+/g, " ").trim();
    setChats((atual) => atual.map((chat) => chat.id === chatAtualId
      ? { ...chat, title: (primeiraMensagem || primeiraBruta).slice(0, 52), messages: mensagensChat, updatedAt: Date.now() }
      : chat));
  }, [mensagensChat, chatAtualId, historicoChatCarregado]);

  const alternarPainel = (painel: PainelId) => {
    if (painelAberto === painel) {
      fecharPainel();
      return;
    }
    setPainelAberto(painel);
    setMaximizado(false);
  };

  const alternarMaximizado = () => setMaximizado((atual) => !atual);

  const fecharPainel = () => {
    window.dispatchEvent(new Event("agork:thread-close"));
    setPainelAberto(null);
    setMaximizado(false);
    setThreadSelecionadaId(null);
  };

  useEffect(() => {
    const abrirThread = (event: Event) => {
      const threadId = (event as CustomEvent<string>).detail;
      if (!threadId) return;
      setThreadSelecionadaId(threadId);
      setPainelAberto("thread");
      setMaximizado(false);
    };
    const fecharThread = () => {
      setThreadSelecionadaId(null);
      setPainelAberto((atual) => {
        if (atual === "thread") {
          setMaximizado(false);
          return null;
        }
        return atual;
      });
    };
    const atualizarStatusThread = (event: Event) => {
      const { threadId, status } = (event as CustomEvent<{ threadId?: string; status?: "running" | "completed" | "idle" }>).detail ?? {};
      if (!threadId || !status) return;
      setThreadStatusPorId((atual) => {
        if (status === "idle") {
          const proximo = { ...atual };
          delete proximo[threadId];
          return proximo;
        }
        return { ...atual, [threadId]: status };
      });
    };
    const limparPlano = (event: Event) => {
      const detail = (event as CustomEvent<{ plan: string; stepApproval: boolean } | null>).detail;
      if (detail === null) {
        setPlanoPendente(null);
        setApprovalIdPendente(null);
      }
    };
    window.addEventListener("agork:approval-state", limparPlano);
    window.addEventListener("agork:thread-open", abrirThread);
    window.addEventListener("agork:thread-close", fecharThread);
    window.addEventListener("agork:thread-status", atualizarStatusThread);
    return () => {
      window.removeEventListener("agork:approval-state", limparPlano);
      window.removeEventListener("agork:thread-open", abrirThread);
      window.removeEventListener("agork:thread-close", fecharThread);
      window.removeEventListener("agork:thread-status", atualizarStatusThread);
    };
  }, []);

  useEffect(() => {
    const abrirTerminalComComando = (event: Event) => {
      const command = (event as CustomEvent<string>).detail;
      if (typeof command !== "string" || !command.trim()) return;
      setTerminalCommandRequest({ id: crypto.randomUUID(), command });
      fecharSettings();
      setPainelAberto("terminal");
      setMaximizado(false);
    };
    window.addEventListener("agork:terminal-command", abrirTerminalComComando);
    return () => window.removeEventListener("agork:terminal-command", abrirTerminalComComando);
  }, []);

  const titulosPainel: Record<PainelId, string> = {
    terminal: "Terminal",
    workflow: "Workflow",
    tasks: "Task list",
    git: "Git",
    thread: "Thread",
    split: "Painel dividido",
    agents: "Agentes e subagentes",
    tickets: "Tickets",
  };
  const ladoPainel = painelAberto && painelAberto !== "thread" && painelAberto !== "tasks" && painelAberto !== "split" && painelAberto !== "agents" && painelAberto !== "tickets" ? preferencias.panelSides[painelAberto] : "right";

  const painel = !skillEditor && painelAberto && (
    <Box className={`workspace-side-panel${maximizado ? " workspace-side-panel--maximized" : ""}${painelAberto === "split" ? " workspace-side-panel--split-tabs" : ""}`} style={{ width: maximizado ? undefined : `min(${preferencias.panelWidth}px, 100%)` }}>
      <PainelLateral
        key={`${painelAberto}:${projetoAtual?.root ?? "sem-projeto"}`}
        titulo={titulosPainel[painelAberto]}
        ocultarCabecalho={painelAberto === "terminal" || painelAberto === "git" || painelAberto === "split" || painelAberto === "thread"}
        onFechar={fecharPainel}
        maximizado={maximizado}
        onAlternarMaximizado={alternarMaximizado}
      >
        {painelAberto === "split" && (
          <SplitWorkspaceView
            renderComponent={(kind) => {
              if (kind === "terminal") {
                return <PainelTerminal ocultarBarra commandRequest={terminalCommandRequest} maximizado={maximizado} onAlternarMaximizado={alternarMaximizado} onFechar={fecharPainel} onCommandSent={(id) => setTerminalCommandRequest((current) => current?.id === id ? null : current)} />;
              }
              if (kind === "workflow") {
                return <PainelWorkflow
                  versao={versaoConfiguracoes}
                  onEditAgent={editarAgenteWorkflow}
                  activeRuns={execucoesAgentes}
                  onOpenThread={(threadId) => {
                    setWorkflowAtivo(false);
                    setPainelAberto((atual) => (atual === "workflow" ? null : atual));
                    const projetoDaThread = projetos.find((p) => (threadsPorProjeto[p.root] ?? []).some((t) => t.id === threadId)) ?? projetoAtual;
                    if (projetoDaThread) void abrirThreadDoProjeto(projetoDaThread, threadId);
                  }}
                />;
              }
              if (kind === "tasks") {
                return (
                  <PainelTarefas
                    tasks={quadroTarefas.tasks}
                    aguardandoLiberacao={tarefasAguardandoLiberacao}
                    onDeleteTasks={(ids) => {
                      const remover = new Set(ids);
                      setQuadroTarefas((atual) => ({ ...atual, tasks: atual.tasks.filter((item) => !remover.has(item.id)) }));
                      setTarefaSelecionadaId((atual) => (atual && remover.has(atual) ? null : atual));
                    }}
                    onSelectTask={(task) => {
                      setTarefaSelecionadaId(task.id);
                    }}
                    onLiberar={async () => {
                      if (!approvalIdPendente) return;
                      await decidirPlano(true, "", approvalIdPendente);
                      setApprovalIdPendente(null);
                      setTarefasAguardandoLiberacao(false);
                    }}
                  />
                );
              }
              if (kind === "agents") {
                return (
                  <PainelAgentes
                    runs={execucoesAgentes}
                    tasks={quadroTarefas.tasks}
                    onClearFinished={() => setExecucoesAgentes((atual) => atual.filter((item) => item.status === "running"))}
                  />
                );
              }
              if (kind === "git") {
                return <PainelGit repoAlvo={repoDoPainel} maximizado={maximizado} onAlternarMaximizado={alternarMaximizado} onFechar={fecharPainel} />;
              }
              return null;
            }}
          />
        )}
        {painelAberto === "terminal" && <PainelTerminal commandRequest={terminalCommandRequest} maximizado={maximizado} onAlternarMaximizado={alternarMaximizado} onFechar={fecharPainel} onCommandSent={(id) => setTerminalCommandRequest((current) => current?.id === id ? null : current)} />}
        {painelAberto === "workflow" && <PainelWorkflow
                  versao={versaoConfiguracoes}
                  onEditAgent={editarAgenteWorkflow}
                  activeRuns={execucoesAgentes}
                  onOpenThread={(threadId) => {
                    setWorkflowAtivo(false);
                    setPainelAberto((atual) => (atual === "workflow" ? null : atual));
                    const projetoDaThread = projetos.find((p) => (threadsPorProjeto[p.root] ?? []).some((t) => t.id === threadId)) ?? projetoAtual;
                    if (projetoDaThread) void abrirThreadDoProjeto(projetoDaThread, threadId);
                  }}
                />}
        {painelAberto === "tasks" && <PainelTarefas tasks={quadroTarefas.tasks} aguardandoLiberacao={tarefasAguardandoLiberacao} onDeleteTasks={(ids) => {
          const remover = new Set(ids);
          setQuadroTarefas((atual) => ({
            ...atual,
            tasks: atual.tasks.filter((item) => !remover.has(item.id)),
          }));
          setTarefaSelecionadaId((atual) => (atual && remover.has(atual) ? null : atual));
        }} onSelectTask={(task) => {
          setTarefaSelecionadaId(task.id);
        }} onLiberar={async () => {
          if (!approvalIdPendente) return;
          await decidirPlano(true, "", approvalIdPendente);
          setApprovalIdPendente(null);
          setTarefasAguardandoLiberacao(false);
        }} />}
        {painelAberto === "tickets" && <PainelTickets jira={jira} onComecar={projetoAtual ? (ticket) => {
          setChatOnly(false);
          setThreadSelecionadaId(null);
          // Depois do render: o chat do projeto precisa estar montado para receber o texto.
          window.setTimeout(() => window.dispatchEvent(new CustomEvent("agork:chat-prefill", {
            detail: { prompt: `Vamos trabalhar no ticket ${ticket.key} do Jira: ${ticket.summary}\n${ticket.url}` },
          })), 0);
        } : undefined} />}
        {painelAberto === "git" && <PainelGit repoAlvo={repoDoPainel} maximizado={maximizado} onAlternarMaximizado={alternarMaximizado} onFechar={fecharPainel} />}
        {painelAberto === "agents" && (
          <PainelAgentes
            runs={execucoesAgentes}
            tasks={quadroTarefas.tasks}
            onClearFinished={() => setExecucoesAgentes((atual) => atual.filter((item) => item.status === "running"))}
          />
        )}
        {painelAberto === "thread" && threadSelecionadaId && (() => {
          const mensagensAtuais = chatOnly ? mensagensChat : mensagensProjeto;
          const atualizarThread = (atualizar: SetStateAction<ChatMessage[]>) => {
            const atualizarMensagens = chatOnly ? atualizarMensagensChat : atualizarMensagensProjeto;
            atualizarMensagens((atuais) => {
              const outrasMensagens = atuais.filter((message) => message.id !== threadSelecionadaId && message.threadId !== threadSelecionadaId);
              const threadAtual = atuais.filter((message) => message.id === threadSelecionadaId || message.threadId === threadSelecionadaId);
              const threadAtualizada = typeof atualizar === "function" ? atualizar(threadAtual) : atualizar;
              return [...outrasMensagens, ...threadAtualizada];
            });
          };
          return <ChatCentral key={`thread:${threadSelecionadaId}`} compact threadViewId={threadSelecionadaId} externalRunning={threadStatusPorId[threadSelecionadaId] === "running"} projetoAtual={chatOnly ? null : projetoAtual} chatOnly={chatOnly} messageStoreKey={chatOnly ? (chatAtualId ? `chat:${chatAtualId}` : null) : projetoAtual && historicoProjetoCarregado === projetoAtual.root ? `project:${projetoAtual.root}` : null} messages={mensagensAtuais} setMessages={atualizarThread} keepToolActivityInChat={preferencias.keepToolActivityInChat !== false} maximizado={maximizado} onAlternarMaximizado={alternarMaximizado} onFechar={fecharPainel} />;
        })()}
      </PainelLateral>
      {!maximizado && (
        <PanelResizeHandle
          side={ladoPainel}
          width={preferencias.panelWidth}
          onResize={(width) => setPreferencias((atual) => ({ ...atual, panelWidth: width }))}
        />
      )}
    </Box>
  );

  // Arrastar o divisor muda a largura a cada pixel: a gravação fica agendada para não
  // disparar IPC e escrita em localStorage em cada movimento do mouse.
  useEffect(() => {
    const temporizador = window.setTimeout(() => {
      localStorage.setItem("agork.preferences", JSON.stringify(preferencias));
      void invoke("cache_editor_preferences", { preferences: preferencias }).catch(() => {});
      window.dispatchEvent(new Event("agork:preferences-updated"));
    }, 300);
    return () => window.clearTimeout(temporizador);
  }, [preferencias]);

  // Tema e fontes são aplicados só quando mudam, não a cada ajuste de largura.
  useEffect(() => {
    const theme = preferencias.theme as AppTheme;
    const colorScheme = theme === "default" ? "auto" : theme.endsWith("dark") || theme === "dark" || theme === "sublime-mariana" ? "dark" : "light";
    setColorScheme(colorScheme);
    document.documentElement.dataset.agorkTheme = theme;
    document.documentElement.style.setProperty("--agork-font-family", `\"${preferencias.appFont}\", sans-serif`);
    const baseSize = preferencias.appFontSize;
    document.documentElement.style.setProperty("--agork-font-size", `${baseSize}px`);
    document.documentElement.style.setProperty("--mantine-font-size-xs", `${Math.max(10, Math.round(baseSize * 0.86))}px`);
    document.documentElement.style.setProperty("--mantine-font-size-sm", `${baseSize}px`);
    document.documentElement.style.setProperty("--mantine-font-size-md", `${baseSize}px`);
    document.documentElement.style.setProperty("--mantine-font-size-lg", `${Math.round(baseSize * 1.15)}px`);
    document.documentElement.style.setProperty("--agork-terminal-font", `\"${preferencias.terminalFont}\", monospace`);
    document.documentElement.style.setProperty("--agork-terminal-font-size", `${preferencias.terminalFontSize}px`);
  }, [preferencias.theme, preferencias.appFont, preferencias.appFontSize, preferencias.terminalFont, preferencias.terminalFontSize, setColorScheme]);

  useEffect(() => {
    if (!chatOnly || !painelAberto || painelAberto === "thread") return;
    setPainelAberto(null);
    setMaximizado(false);
  }, [chatOnly, painelAberto]);

  const recarregarProjetos = async () => {
    try {
      setProjetos(await listarProjetos());
    } catch (e) {
      setErro(e);
    }
  };

  useEffect(() => {
    recarregarProjetos();
    buscarProjetoAtual()
      .then(setProjetoAtual)
      .catch((e) => setErro(e));
  }, []);

  const mensagensProjetoPorRootRef = useRef<Map<string, ChatMessage[]>>(new Map());
  const chatAtualIdRef = useRef<string | null>(chatAtualId);
  chatAtualIdRef.current = chatAtualId;
  const chatsRef = useRef(chats);
  chatsRef.current = chats;
  const mensagensChatRef = useRef(mensagensChat);
  mensagensChatRef.current = mensagensChat;
  const mensagensProjetoRef = useRef(mensagensProjeto);
  mensagensProjetoRef.current = mensagensProjeto;
  const sincronizarMensagensProjetoTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const sincronizarMensagensChatTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const salvarMensagensProjetoTimers = useRef<Map<string, ReturnType<typeof setTimeout>>>(new Map());
  const sincronizarChatsTimers = useRef<Map<string, ReturnType<typeof setTimeout>>>(new Map());
  const projetoAtualRef = useRef<ProjectInfo | null>(projetoAtual);
  projetoAtualRef.current = projetoAtual;
  const historicoProjetoCarregadoRef = useRef<string | null>(historicoProjetoCarregado);
  historicoProjetoCarregadoRef.current = historicoProjetoCarregado;

  useEffect(() => {
    const root = projetoAtual?.root;
    if (!root || projetoAtual?.kind === "google-drive") {
      setMensagensProjeto([]);
      setHistoricoProjetoCarregado(null);
      return;
    }
    const emMemoria = mensagensProjetoPorRootRef.current.get(root);
    if (emMemoria) {
      initializeChatMessages(`project:${root}`, emMemoria);
      setMensagensProjeto(emMemoria);
      setHistoricoProjetoCarregado(root);
      return;
    }
    let ativo = true;
    setHistoricoProjetoCarregado(null);
    carregarMensagensProjeto(root).then((messages) => {
      if (!ativo) return;
      mensagensProjetoPorRootRef.current.set(root, messages);
      replaceChatMessages(`project:${root}`, messages);
      setMensagensProjeto(messages);
      setHistoricoProjetoCarregado(root);
    }).catch((failure) => {
      if (!ativo) return;
      console.error("agork: não foi possível restaurar o histórico do projeto", failure);
      replaceChatMessages(`project:${root}`, []);
      setMensagensProjeto([]);
      setHistoricoProjetoCarregado(root);
    });
    return () => { ativo = false; };
  }, [projetoAtual?.root, projetoAtual?.kind]);

  useEffect(() => {
    const root = projetoAtual?.root;
    if (!root || projetoAtual?.kind === "google-drive" || historicoProjetoCarregado !== root) return;
    mensagensProjetoPorRootRef.current.set(root, mensagensProjeto);
    const novasThreads: ProjectThreadItem[] = mensagensProjeto
      .filter((msg) => msg.role === "user" && !msg.threadId && msg.id && msg.text.trim())
      .map((msg) => ({
        id: msg.id!,
        title: gerarTituloThread(msg.text, msg.threadTitle),
        status: msg.threadStatus === "done" ? ("done" as const) : ("in_progress" as const),
      }))
      .reverse();
    setThreadsPorProjeto((atual) => {
      const anteriores = atual[root] ?? [];
      if (
        anteriores.length === novasThreads.length
        && anteriores.every((item, idx) => item.id === novasThreads[idx].id && item.title === novasThreads[idx].title && item.status === novasThreads[idx].status)
      ) {
        return atual;
      }
      return { ...atual, [root]: novasThreads };
    });
    const timer = window.setTimeout(() => {
      setMensagensPorProjeto((atual) => ({ ...atual, [root]: mensagensProjeto }));
      salvarMensagensProjeto(root, mensagensProjeto).catch((failure) => {
        console.error("agork: não foi possível salvar o histórico do projeto", failure);
        setErro({ code: "history.save_failed", params: {}, message: "Não foi possível salvar as mensagens do projeto neste dispositivo." });
      });
    }, 1000);
    return () => {
      window.clearTimeout(timer);
    };
  }, [mensagensProjeto, projetoAtual?.root, projetoAtual?.kind, historicoProjetoCarregado]);

  useEffect(() => {
    const projetosParaCarregar = projetos.filter(
      (projeto) =>
        projeto.kind !== "google-drive" &&
        !mensagensProjetoPorRootRef.current.has(projeto.root),
    );
    if (projetosParaCarregar.length === 0) return;

    let ativo = true;
    void Promise.all(
      projetosParaCarregar.map(async (projeto) => {
        const msgs = await carregarMensagensProjeto(projeto.root).catch(() => []);
        mensagensProjetoPorRootRef.current.set(projeto.root, msgs);
        initializeChatMessages(`project:${projeto.root}`, msgs);
        const threads: ProjectThreadItem[] = msgs
          .filter((msg) => msg.role === "user" && !msg.threadId && msg.id && msg.text.trim())
          .map((msg) => ({
            id: msg.id!,
            title: gerarTituloThread(msg.text, msg.threadTitle),
            status: msg.threadStatus === "done" ? ("done" as const) : ("in_progress" as const),
          }))
          .reverse();
        return [projeto.root, threads, msgs] as const;
      }),
    ).then((pares) => {
      if (!ativo || pares.length === 0) return;
      setThreadsPorProjeto((atual) => {
        const proximo = { ...atual };
        for (const [root, threads] of pares) {
          if (projetoAtualRef.current?.root === root && atual[root]) continue;
          proximo[root] = threads;
        }
        return proximo;
      });
      setMensagensPorProjeto((atual) => {
        const proximo = { ...atual };
        for (const [root, , msgs] of pares) {
          if (projetoAtualRef.current?.root === root && atual[root]) continue;
          proximo[root] = msgs;
        }
        return proximo;
      });
    });
    return () => { ativo = false; };
  }, [projetos]);

  const renomearThread = (projeto: ProjectInfo, threadId: string, novoTitulo: string) => {
    const limpo = novoTitulo.trim();
    if (!limpo) return;
    if (projetoAtual?.root === projeto.root) {
      atualizarMensagensProjeto((atuais) =>
        atuais.map((msg) => (msg.id === threadId ? { ...msg, threadTitle: limpo } : msg)),
      );
      return;
    }
    void carregarMensagensProjeto(projeto.root)
      .then((msgs) => {
        const atualizadas = msgs.map((msg) => (msg.id === threadId ? { ...msg, threadTitle: limpo } : msg));
        mensagensProjetoPorRootRef.current.set(projeto.root, atualizadas);
        setMensagensPorProjeto((atual) => ({ ...atual, [projeto.root]: atualizadas }));
        setThreadsPorProjeto((atual) => ({
          ...atual,
          [projeto.root]: atualizadas
            .filter((msg) => msg.role === "user" && !msg.threadId && msg.id && msg.text.trim())
            .map((msg) => ({
              id: msg.id!,
              title: gerarTituloThread(msg.text, msg.threadTitle),
              status: msg.threadStatus === "done" ? ("done" as const) : ("in_progress" as const),
            }))
            .reverse(),
        }));
        return salvarMensagensProjeto(projeto.root, atualizadas);
      })
      .catch(() => {});
  };

  const atualizarMensagensProjeto = useCallback<Dispatch<SetStateAction<ChatMessage[]>>>((update) => {
    const root = projetoAtualRef.current?.root;
    if (!root || projetoAtualRef.current?.kind === "google-drive" || historicoProjetoCarregadoRef.current !== root) return;
    const key = `project:${root}`;
    initializeChatMessages(key, mensagensProjetoPorRootRef.current.get(root) ?? mensagensProjetoRef.current);
    const proximo = updateChatMessages(key, update);
    mensagensProjetoPorRootRef.current.set(root, proximo);
    if (sincronizarMensagensProjetoTimer.current) clearTimeout(sincronizarMensagensProjetoTimer.current);
    sincronizarMensagensProjetoTimer.current = setTimeout(() => {
      sincronizarMensagensProjetoTimer.current = null;
      const latest = getChatMessages(key);
      if (projetoAtualRef.current?.root === root) {
        setMensagensProjeto(latest);
      } else {
        void salvarMensagensProjeto(root, latest).catch(() => {});
      }
    }, 1000);
  }, []);

  const atualizarMensagensChat = useCallback<Dispatch<SetStateAction<ChatMessage[]>>>((update) => {
    const id = chatAtualIdRef.current;
    if (!id) return;
    const key = `chat:${id}`;
    const chat = chatsRef.current.find((item) => item.id === id);
    initializeChatMessages(key, mensagensChatRef.current.length ? mensagensChatRef.current : chat?.messages ?? []);
    updateChatMessages(key, update);
    if (sincronizarMensagensChatTimer.current) clearTimeout(sincronizarMensagensChatTimer.current);
    sincronizarMensagensChatTimer.current = setTimeout(() => {
      sincronizarMensagensChatTimer.current = null;
      const latest = getChatMessages(key);
      if (chatAtualIdRef.current === id) setMensagensChat(latest);
      setChats((current) => current.map((item) => item.id === id
        ? { ...item, messages: latest, updatedAt: Date.now() }
        : item));
    }, 1000);
  }, []);

  const atualizarMensagensDeOrigem = (
    origin: { chatOnly: boolean; projectRoot: string | null; chatId: string | null },
    update: SetStateAction<ChatMessage[]>,
  ) => {
    if (origin.chatOnly) {
      if (origin.chatId && origin.chatId === chatAtualIdRef.current) {
        atualizarMensagensChat(update);
      } else if (origin.chatId) {
        const id = origin.chatId;
        const chat = chatsRef.current.find((item) => item.id === id);
        if (!chat) return;
        const key = `chat:${id}`;
        initializeChatMessages(key, chat.messages);
        updateChatMessages(key, update);
        const existing = sincronizarChatsTimers.current.get(id);
        if (existing) clearTimeout(existing);
        sincronizarChatsTimers.current.set(id, setTimeout(() => {
          sincronizarChatsTimers.current.delete(id);
          const latest = getChatMessages(key);
          setChats((atual) => atual.map((item) => item.id === id
            ? { ...item, messages: latest, updatedAt: Date.now() }
            : item));
        }, 1000));
      } else {
        atualizarMensagensChat(update);
      }
      return;
    }
    const root = origin.projectRoot;
    if (!root) {
      atualizarMensagensProjeto(update);
      return;
    }
    if (projetoAtualRef.current?.root === root && historicoProjetoCarregadoRef.current === root) {
      atualizarMensagensProjeto(update);
      return;
    }
    const key = `project:${root}`;
    initializeChatMessages(key, mensagensProjetoPorRootRef.current.get(root) ?? []);
    const proximo = updateChatMessages(key, update);
    mensagensProjetoPorRootRef.current.set(root, proximo);
    const existing = salvarMensagensProjetoTimers.current.get(root);
    if (existing) clearTimeout(existing);
    salvarMensagensProjetoTimers.current.set(root, setTimeout(() => {
      salvarMensagensProjetoTimers.current.delete(root);
      void salvarMensagensProjeto(root, getChatMessages(key)).catch(() => {});
    }, 1000));
  };

  const abrir = async (projeto: ProjectInfo) => {
    if (projeto.kind === "google-drive") {
      await ativarProjeto(projeto);
      setPainelAberto(null);
      return;
    }
    if (projetoAtualRef.current?.root === projeto.root) {
      setChatOnly(false);
      setErro(null);
      return;
    }
    try {
      const aberto = await abrirProjetoPorCaminho(projeto.root);
      await ativarProjeto(aberto);
    } catch (e) {
      setErro(e);
    }
  };

  const aoCriar = async (projeto: ProjectInfo) => {
    await ativarProjeto(projeto);
    await recarregarProjetos();
  };

  const ativarProjeto = async (projeto: ProjectInfo) => {
    setProjetoAtual(projeto);
    setProjetos((atuais) =>
      atuais.some((p) => p.root === projeto.root)
        ? atuais.map((p) => (p.root === projeto.root ? projeto : p))
        : [projeto, ...atuais],
    );
    setChatOnly(false);
    setErro(null);
  };

  const abrirNovoProjeto = () => {
    setChatOnly(false);
    setProjetoParaEditar(null);
    abrirNovo();
  };

  const editarConfiguracaoProjeto = (projeto: ProjectInfo) => {
    setProjetoParaEditar(projeto);
    abrirNovo();
  };

  const criarChat = () => {
    const chat: ChatSession = { id: crypto.randomUUID(), title: "", messages: [], updatedAt: Date.now() };
    setChats((atual) => [chat, ...atual]);
    setChatAtualId(chat.id);
    setMensagensChat([]);
    setChatOnly(true);
    setErro(null);
  };

  const mudarModoChat = (ativo: boolean) => {
    setSkillEditor(null);
    setChatOnly(ativo);
    if (!ativo) return;
    if (chatAtualId && chats.some((chat) => chat.id === chatAtualId)) return;
    const maisRecente = chats[0];
    if (maisRecente) {
      setChatAtualId(maisRecente.id);
      setMensagensChat(maisRecente.messages);
    } else {
      criarChat();
    }
  };

  const abrirThreadDoProjeto = async (projeto: ProjectInfo, threadId: string) => {
    if (projetoAtual?.root !== projeto.root) {
      await abrir(projeto);
    } else {
      setChatOnly(false);
    }
    setThreadSelecionadaId(threadId);
    setPainelAberto("thread");
  };

  const abrirChat = (chat: ChatSession) => {
    setChatAtualId(chat.id);
    setMensagensChat(chat.messages);
    setChatOnly(true);
    setErro(null);
  };

  const excluirChat = (chat: ChatSession) => {
    const restantes = chats.filter((item) => item.id !== chat.id);
    setChats(restantes);
    if (chatAtualId !== chat.id) return;
    const proximo = restantes[0];
    setChatAtualId(proximo?.id ?? null);
    setMensagensChat(proximo?.messages ?? []);
    if (!proximo) criarChat();
  };

  const excluirProjeto = async (projeto: ProjectInfo) => {
    try {
      await removerProjetoRecente(projeto.root);
      setProjetos((atuais) => atuais.filter((item) => item.root !== projeto.root));
      if (projetoAtual?.root === projeto.root) setProjetoAtual(null);
    } catch (e) {
      setErro(e);
    }
  };

  const adicionarItem = () => {
    if (skillEditor !== null) setNovaSkillAberto(true);
    else if (chatOnly) criarChat();
    else abrirNovoProjeto();
  };

  useEffect(() => {
    const carregarSkills = () => {
      void listarSkills().then(setSkillsLista).catch(() => setSkillsLista([]));
    };
    carregarSkills();
    // Instala a cópia embutida (offline) e depois busca a versão mais recente das skills padrão.
    void sincronizarSkillsPadrao(false)
      .catch(() => undefined)
      .then(() => {
        carregarSkills();
        return sincronizarSkillsPadrao(true);
      })
      .then(carregarSkills)
      .catch(() => undefined);
    window.addEventListener("agork:skills-updated", carregarSkills);
    return () => window.removeEventListener("agork:skills-updated", carregarSkills);
  }, []);

  useEffect(() => {
    const criarProjeto = () => abrirNovoProjeto();
    window.addEventListener("agork:project-create", criarProjeto);
    return () => window.removeEventListener("agork:project-create", criarProjeto);
  }, []);

  useEffect(() => {
    const abrirConfiguracaoMcp = () => {
      fecharNovo();
      setProjetoParaEditar(null);
      setSettingsInitialSection("mcp");
      abrirSettings();
    };
    const abrirConfiguracaoTools = () => {
      fecharNovo();
      setProjetoParaEditar(null);
      setSettingsInitialSection("tools");
      abrirSettings();
    };
    const abrirConfiguracaoVault = () => {
      fecharNovo();
      setProjetoParaEditar(null);
      setSettingsInitialSection("vault");
      abrirSettings();
    };
    window.addEventListener("agork:settings-plugins", abrirConfiguracaoMcp);
    window.addEventListener("agork:settings-mcp", abrirConfiguracaoMcp);
    window.addEventListener("agork:settings-tools", abrirConfiguracaoTools);
    window.addEventListener("agork:settings-vault", abrirConfiguracaoVault);
    return () => {
      window.removeEventListener("agork:settings-plugins", abrirConfiguracaoMcp);
      window.removeEventListener("agork:settings-mcp", abrirConfiguracaoMcp);
      window.removeEventListener("agork:settings-tools", abrirConfiguracaoTools);
      window.removeEventListener("agork:settings-vault", abrirConfiguracaoVault);
    };
  }, []);

  useEffect(() => {
    if (!projetoAtual || projetoAtual.kind === "google-drive") {
      setBranchAtual(null);
      return;
    }
    let canceled = false;
    carregarStatusDoRepositorio()
      .then((status) => { if (!canceled) setBranchAtual(status.branch || null); })
      .catch(() => { if (!canceled) setBranchAtual(null); });
    return () => { canceled = true; };
  }, [projetoAtual?.root]);

  const repositorios = useRepositorios(
    projetoAtual,
    Object.entries(threadStatusPorId).filter(([, status]) => status === "running").map(([id]) => id).join(),
  );
  const reposUsados = useMemo(
    () => reposDaConversa(
      // Continua valendo com o painel Git aberto a partir da conversa.
      threadSelecionadaId
        ? mensagensProjeto.filter((message) => message.id === threadSelecionadaId || message.threadId === threadSelecionadaId)
        : [],
      repositorios,
      projetoAtual?.root ?? "",
    ),
    [threadSelecionadaId, mensagensProjeto, repositorios, projetoAtual?.root],
  );

  // Sair de qualquer tela cheia antes de navegar pela coluna lateral.
  const sairDasTelas = () => {
    if (settingsAberto) fecharSettings();
    setInboxAtivo(false);
    setWorkflowAtivo(false);
    setSkillsAtivo(false);
  };
  const linux = plataforma() === "linux";
  const colunaEsquerda = sidebarAberta && preferencias.sidebarSide === "left";
  const colunaDireita = sidebarAberta && preferencias.sidebarSide === "right";
  // Só o Linux tem faixa própria, para os botões da janela. No macOS e no Windows o primeiro
  // cabeçalho do conteúdo abre espaço para os botões nativos e para o de reabrir a coluna.
  const mostrarBarraJanela = linux;
  const mostrarReabrir = !linux && !sidebarAberta && !settingsAberto;
  const recuoDoTopo = linux || settingsAberto
    ? 0
    : plataforma() === "macos"
      ? colunaEsquerda ? 0 : sidebarAberta ? 88 : 120
      : sidebarAberta ? 0 : 44;
  const propsSidebar = {
    projetos,
    chats,
    chatAtualId,
    projetoAtual,
    threadsPorProjeto,
    showCompletedThreads: preferencias.showCompletedThreadsInSidebar,
    threadStatusPorId,
    threadSelecionadaId: painelAberto === "thread" ? threadSelecionadaId : null,
    busca: "",
    onMudarModo: (chat: boolean) => {
      sairDasTelas();
      mudarModoChat(chat);
    },
    onAdicionar: () => {
      sairDasTelas();
      adicionarItem();
    },
    modoChatAtivo: chatOnly,
    skillsAtivo: skillEditor !== null,
    modulesAtivo: skillsAtivo,
    skills: skillsLista,
    skillSelecionadaPath: skillEditor?.path ?? null,
    onAbrirSkills: () => {
      if (settingsAberto) fecharSettings();
      setInboxAtivo(false);
      void abrirSkills();
    },
    onAbrirSkill: (skill: SkillInfo) => {
      if (skill.path) editarSkill({ path: skill.path, name: skill.name });
    },
    workflowAtivo,
    onAbrirWorkflow: () => {
      sairDasTelas();
      setWorkflowAtivo(true);
      setSkillEditor(null);
    },
    inboxAtivo,
    inboxNaoLidas: inboxItems.filter((item) => !item.read).length,
    onAbrirInbox: () => {
      sairDasTelas();
      setInboxAtivo(true);
      setSkillEditor(null);
    },
    inboxItems,
    inboxSelecionadoId,
    onSelecionarInboxItem: (item: InboxItem) => {
      sairDasTelas();
      setInboxSelecionadoId(item.id);
      setInboxAtivo(true);
      setSkillEditor(null);
      if (!item.read) {
        setInboxItems((atual) => atual.map((i) => (i.id === item.id ? { ...i, read: true } : i)));
      }
    },
    onLimparInboxLidas: () => {
      setInboxItems((atual) => {
        const restantes = atual.filter((i) => !i.read);
        setInboxSelecionadoId((selecionado) =>
          selecionado && restantes.some((i) => i.id === selecionado) ? selecionado : null,
        );
        return restantes;
      });
    },
    repositorios,
    reposDaConversa: reposUsados,
    onAbrirRepositorio: (path: string) => {
      sairDasTelas();
      setChatOnly(false);
      setRepoDoPainel((atual) => ({ path, seq: (atual?.seq ?? 0) + 1 }));
      setPainelAberto("git");
      setMaximizado(false);
    },
    tickets: jira.conectado ? jira.tickets.length : null,
    onAbrirTickets: () => {
      sairDasTelas();
      alternarPainel("tickets");
    },
    onAbrirProjeto: (projeto: ProjectInfo) => {
      sairDasTelas();
      if (painelAberto === "thread") {
        setPainelAberto(null);
        setMaximizado(false);
      }
      setThreadSelecionadaId(null);
      void abrir(projeto);
    },
    onAbrirThread: (projeto: ProjectInfo, threadId: string) => {
      sairDasTelas();
      void abrirThreadDoProjeto(projeto, threadId);
    },
    onRenomearThread: renomearThread,
    onAbrirChat: (chat: ChatSession) => {
      sairDasTelas();
      abrirChat(chat);
    },
    onExcluirChat: excluirChat,
    onExcluirProjeto: (projeto: ProjectInfo) => void excluirProjeto(projeto),
    onEditarProjeto: editarConfiguracaoProjeto,
    settingsAtivo: settingsAberto,
    onConfiguracoes: () => {
      if (settingsAberto) fecharSettings();
      else abrirSettings();
    },
    appVersion,
    updateVersion,
    updateCheckError,
    onOpenUpdate: () => setUpdateModalOpen(true),
    onMinimizarSidebar: alternarSidebar,
    podeVoltar: navIndex > 0,
    podeAvancar: navIndex < navHistory.length - 1,
    onVoltar: voltarNavegacao,
    onAvancar: avancarNavegacao,
  };

  trocarProjetoRef.current = (posicao) => {
    const projeto = ordenarProjetos(projetos, lerFixados())[posicao];
    if (projeto) propsSidebar.onAbrirProjeto(projeto);
  };

  const globalSpotlightHandlers = useRef({
    abrirProjeto: (_projeto: ProjectInfo) => {},
    abrirThread: (_projeto: ProjectInfo, _threadId: string) => {},
    abrirChat: (_chat: ChatSession) => {},
    abrirSkill: (_skill: SkillInfo) => {},
  });
  globalSpotlightHandlers.current = {
    abrirProjeto: (projeto) => {
      setSkillEditor(null);
      if (painelAberto === "thread") setPainelAberto(null);
      setThreadSelecionadaId(null);
      void abrir(projeto);
    },
    abrirThread: (projeto, threadId) => {
      setSkillEditor(null);
      void abrirThreadDoProjeto(projeto, threadId);
    },
    abrirChat: (chat) => {
      setSkillEditor(null);
      abrirChat(chat);
    },
    abrirSkill: (skill) => {
      if (skill.path) editarSkill({ path: skill.path, name: skill.name });
    },
  };
  const abrirProjetoNoSpotlight = useCallback((projeto: ProjectInfo) => globalSpotlightHandlers.current.abrirProjeto(projeto), []);
  const abrirThreadNoSpotlight = useCallback((projeto: ProjectInfo, threadId: string) => globalSpotlightHandlers.current.abrirThread(projeto, threadId), []);
  const abrirChatNoSpotlight = useCallback((chat: ChatSession) => globalSpotlightHandlers.current.abrirChat(chat), []);
  const abrirSkillNoSpotlight = useCallback((skill: SkillInfo) => globalSpotlightHandlers.current.abrirSkill(skill), []);
  const mainMessageStoreKey = chatOnly
    ? (chatAtualId ? `chat:${chatAtualId}` : null)
    : projetoAtual && projetoAtual.kind !== "google-drive" && historicoProjetoCarregado === projetoAtual.root
      ? `project:${projetoAtual.root}`
      : null;
  const mainMessagesSeedRef = useRef<{ key: string | null; messages: ChatMessage[] }>({ key: null, messages: [] });
  if (mainMessagesSeedRef.current.key !== mainMessageStoreKey) {
    mainMessagesSeedRef.current = { key: mainMessageStoreKey, messages: chatOnly ? mensagensChat : mensagensProjeto };
  }
  const mainMessagesSeed = mainMessagesSeedRef.current.messages;
  const atualizarMensagensDeOrigemRef = useRef(atualizarMensagensDeOrigem);
  atualizarMensagensDeOrigemRef.current = atualizarMensagensDeOrigem;
  const atualizarOrigemEstavel = useCallback((origin: { chatOnly: boolean; projectRoot: string | null; chatId: string | null }, update: SetStateAction<ChatMessage[]>) => {
    atualizarMensagensDeOrigemRef.current(origin, update);
  }, []);
  const alternarPainelRef = useRef(alternarPainel);
  alternarPainelRef.current = alternarPainel;
  const alternarSplitEstavel = useCallback(() => alternarPainelRef.current("split"), []);
  const abrirGitEstavel = useCallback(() => alternarPainelRef.current("git"), []);

  return (
    <I18nProvider language={preferencias.language}>
    <ConfirmacaoProvider>
    <Box inert={!bancoVerificado || Boolean(avisoBancoAtual)} style={{ height: "100dvh" }}>
      <SudoPrompt />
    <UpdateModal
      opened={updateModalOpen && !avisoBancoAtual}
      onClose={() => setUpdateModalOpen(false)}
      currentVersion={appVersion}
      updateVersion={updateVersion}
      pendingUpdate={pendingUpdate}
      releaseUrl={RELEASES_PAGE}
      checking={checkingUpdate}
      checkError={updateCheckError}
      onCheckAgain={() => verificarAtualizacao()}
    />
    <AppShell
      className="agork-shell"
      layout="alt"
      transitionDuration={240}
      transitionTimingFunction="cubic-bezier(0.22, 1, 0.36, 1)"
      header={{ height: 52, collapsed: !skillEditor }}
      navbar={{
        width: preferencias.sidebarWidth,
        breakpoint: 0,
        collapsed: {
          desktop: !sidebarAberta || preferencias.sidebarSide !== "left",
          mobile: !sidebarAberta || preferencias.sidebarSide !== "left",
        },
      }}
      aside={{
        width: preferencias.sidebarWidth,
        breakpoint: 0,
        collapsed: {
          desktop: !sidebarAberta || preferencias.sidebarSide !== "right",
          mobile: !sidebarAberta || preferencias.sidebarSide !== "right",
        },
      }}
      data-agork-theme={preferencias.theme}
      data-top-inset={recuoDoTopo > 0 || undefined}
      data-skill-header={skillEditor ? true : undefined}
      style={{
        fontFamily: "var(--agork-font-family)",
        fontSize: "var(--agork-font-size)",
        "--agork-titlebar-height": `${mostrarBarraJanela ? ALTURA_BARRA_JANELA : 0}px`,
        "--agork-top-inset": `${recuoDoTopo}px`,
      } as CSSProperties}
    >
      {mostrarReabrir && <BotaoReabrirColuna onClick={alternarSidebar} />}
      {mostrarBarraJanela && (
        <BarraJanela
          esquerda={colunaEsquerda && !settingsAberto ? preferencias.sidebarWidth : 0}
          direita={colunaDireita && !settingsAberto ? preferencias.sidebarWidth : 0}
          controles={linux && !(colunaDireita && !settingsAberto)}
          onExpandirSidebar={!sidebarAberta && !settingsAberto ? alternarSidebar : undefined}
        />
      )}
      <AppShell.Header inert={!skillEditor}>
        <Cabecalho
          sidebarAberta
          sidebarSide={preferencias.sidebarSide}
          onAlternarSidebar={alternarSidebar}
          podeVoltar={navIndex > 0}
          podeAvancar={navIndex < navHistory.length - 1}
          onVoltar={voltarNavegacao}
          onAvancar={avancarNavegacao}
          projetoAtual={projetoAtual}
          branchAtual={branchAtual}
          projetos={projetos}
          modoChatAtivo={chatOnly}
          onAbrirProjeto={(projeto) => void abrir(projeto)}
          onEditarProjeto={editarConfiguracaoProjeto}
          painelAberto={painelAberto}
          onAlternarPainel={alternarPainel}
          onAbrirAtividade={() => window.dispatchEvent(new Event("agork:activity-open"))}
          updateVersion={updateVersion}
          updateUrl={updateVersion ? RELEASES_PAGE : null}
          taskCount={quadroTarefas.tasks.filter((task) => task.status === "pending" || task.status === "in-progress").length}
          activeAgentCount={execucoesAgentes.filter((item) => item.status === "running").length}
        />
      </AppShell.Header>

      <AppShell.Navbar inert={!sidebarAberta || preferencias.sidebarSide !== "left"} pt="md" pb="md" pl={8} pr={4} bg="var(--agork-sidebar-bg)">
        <BarraLateral {...propsSidebar} controlesJanela={false} />
        {sidebarAberta && (
          <SidebarResizeHandle
            side="left"
            width={preferencias.sidebarWidth}
            onResize={(width) => setPreferencias((atual) => ({ ...atual, sidebarWidth: Math.min(MAX_SIDEBAR_WIDTH, Math.max(MIN_SIDEBAR_WIDTH, width)) }))}
          />
        )}
      </AppShell.Navbar>

      {preferencias.sidebarSide === "right" && (
        <AppShell.Aside inert={!sidebarAberta} pt="md" pb="md" pl={4} pr={8} bg="var(--agork-sidebar-bg)">
          <BarraLateral {...propsSidebar} ladoDireito controlesJanela={linux && !settingsAberto} />
          <SidebarResizeHandle
            side="right"
            width={preferencias.sidebarWidth}
            onResize={(width) => setPreferencias((atual) => ({ ...atual, sidebarWidth: Math.min(MAX_SIDEBAR_WIDTH, Math.max(MIN_SIDEBAR_WIDTH, width)) }))}
          />
        </AppShell.Aside>
      )}

      <AppShell.Main pt="var(--agork-titlebar-height)" pb={0} style={{ position: "relative", height: "100dvh", boxSizing: "border-box", minHeight: 0, overflow: "hidden" }}>
        <Suspense fallback={null}>
        <Box className={`app-content-frame${painelAberto && !skillEditor ? ` app-content-frame--panel-${ladoPainel}${maximizado ? " app-content-frame--maximized" : ""}${painelAberto === "terminal" || painelAberto === "thread" || painelAberto === "git" || painelAberto === "tasks" || painelAberto === "split" ? " app-content-frame--terminal" : ""}` : ""}`} style={{ position: "relative", width: "100%", height: "100%", minWidth: 0, minHeight: 0 }}>
          <Box className={`workspace-main${painelAberto && !skillEditor && !maximizado ? " workspace-main--split" : ""}`} style={{
            minWidth: 0,
            height: "100%",
            display: maximizado && painelAberto && !skillEditor ? "none" : "flex",
            flexDirection: "column",
            boxSizing: "border-box",
            padding: "var(--app-shell-header-offset, 52px) 0 0",
          }}>
              {erro !== null && (
                <Alert className="agork-top-alert" color="red" variant="light" withCloseButton onClose={() => setErro(null)} mb="sm">
                  <TextoDoErro erro={erro} />
                </Alert>
              )}
              <Box className="chat-central" style={{ flex: 1, minHeight: 0, display: workflowAtivo ? "flex" : "none", flexDirection: "column" }}>
                <PainelWorkflow
                  versao={versaoConfiguracoes}
                  onEditAgent={editarAgenteWorkflow}
                  activeRuns={execucoesAgentes}
                  onOpenThread={(threadId) => {
                    setWorkflowAtivo(false);
                    setPainelAberto((atual) => (atual === "workflow" ? null : atual));
                    const projetoDaThread = projetos.find((p) => (threadsPorProjeto[p.root] ?? []).some((t) => t.id === threadId)) ?? projetoAtual;
                    if (projetoDaThread) void abrirThreadDoProjeto(projetoDaThread, threadId);
                  }}
                />
              </Box>
              {inboxAtivo && (
                <InboxWorkspace
                  item={inboxItems.find((i) => i.id === inboxSelecionadoId) ?? inboxItems[0] ?? null}
                  onToggleRead={(id) => {
                    setInboxItems((atual) => atual.map((i) => (i.id === id ? { ...i, read: !i.read } : i)));
                  }}
                  onUpdateSteps={(id, steps) => {
                    setInboxItems((atual) => atual.map((i) => (i.id === id ? { ...i, steps, updatedAt: Date.now() } : i)));
                  }}
                  onApprove={(item, editedSteps) => {
                    setInboxItems((atual) => atual.map((i) => (
                      i.id === item.id
                        ? { ...i, status: "approved", read: true, steps: editedSteps ?? i.steps, updatedAt: Date.now() }
                        : i
                    )));
                    window.dispatchEvent(new CustomEvent("agork:inbox-decision", {
                      detail: { item, approved: true, editedSteps, feedback: "" },
                    }));
                    setInboxAtivo(false);
                    const proj = projetos.find((p) => p.root === item.projectRoot);
                    if (proj && projetoAtual?.root !== proj.root) void abrir(proj);
                  }}
                  onReject={(item, feedbackText) => {
                    setInboxItems((atual) => atual.map((i) => (
                      i.id === item.id
                        ? { ...i, status: "rejected", read: true, feedback: feedbackText, updatedAt: Date.now() }
                        : i
                    )));
                    window.dispatchEvent(new CustomEvent("agork:inbox-decision", {
                      detail: { item, approved: false, feedback: feedbackText },
                    }));
                    setInboxAtivo(false);
                    const proj = projetos.find((p) => p.root === item.projectRoot);
                    if (proj && projetoAtual?.root !== proj.root) void abrir(proj);
                  }}
                  onOpenInChat={(item) => {
                    setInboxAtivo(false);
                    const proj = projetos.find((p) => p.root === item.projectRoot);
                    if (proj) {
                      void abrirThreadDoProjeto(proj, item.threadId);
                    }
                  }}
                  onDelete={(id) => {
                    setInboxItems((atual) => atual.filter((i) => i.id !== id));
                    setInboxSelecionadoId((atual) => (atual === id ? null : atual));
                  }}
                />
              )}
              <Box style={{ flex: 1, minHeight: 0, display: !inboxAtivo && !workflowAtivo && !skillsAtivo && !skillEditor ? "flex" : "none", flexDirection: "column" }}>
                <ChatCentral
                  key="main-chat"
                  projetoAtual={chatOnly ? null : projetoAtual}
                  chatOnly={chatOnly}
                  chatId={chatOnly ? chatAtualId : null}
                  onUpdateOriginMessages={atualizarOrigemEstavel}
                  messageStoreKey={mainMessageStoreKey}
                  messages={mainMessagesSeed}
                  setMessages={chatOnly ? atualizarMensagensChat : atualizarMensagensProjeto}
                  tasks={chatOnly ? undefined : quadroTarefas.tasks}
                  keepToolActivityInChat={preferencias.keepToolActivityInChat !== false}
                  splitAberto={painelAberto === "split"}
                  onAlternarSplit={alternarSplitEstavel}
                  branchAtual={chatOnly ? null : branchAtual}
                  onAbrirGit={chatOnly ? undefined : abrirGitEstavel}
                />
              </Box>
              {inboxAtivo || workflowAtivo ? null : skillsAtivo ? (
                <SkillsMarketplaceWorkspace
                  installedSkills={skillsLista}
                  editingSkill={skillEditor}
                  onEditSkill={setSkillEditor}
                  onOpenNewSkillModal={() => setNovaSkillAberto(true)}
                />
              ) : skillEditor ? (
                <SkillEditorWorkspace
                  key={skillEditor.path}
                  initialSkill={skillEditor}
                  onClose={() => setSkillEditor(null)}
                />
              ) : null}
          </Box>
          {painel}
        </Box>
        </Suspense>
      </AppShell.Main>

      <Suspense fallback={null}>
      <NovoProjetoModal aberto={novoAberto && !avisoBancoAtual} onFechar={() => { fecharNovo(); setProjetoParaEditar(null); }} onCriado={aoCriar} projetoParaEditar={projetoParaEditar} />
      </Suspense>
      <Suspense fallback={null}>
      <InitialSetupWizard
        opened={setupInicial && !avisoBancoAtual}
        rtkStatus={rtkStatus}
        onCheckRtk={verificarRtkNovamente}
        preferences={preferencias}
        onPreferencesChange={setPreferencias}
        onComplete={concluirSetupInicial}
      />
      </Suspense>
      <Suspense fallback={null}>
      <SettingsModal
        opened={settingsAberto && !avisoBancoAtual}
        onClose={fecharSettings}
        editAgentId={agenteWorkflowParaEditar}
        onAgentEditHandled={() => setAgenteWorkflowParaEditar(null)}
        preferences={preferencias}
        onPreferencesChange={setPreferencias}
        projects={projetos.filter((project) => project.kind !== "google-drive")}
        initialSection={settingsInitialSection}
      />
      </Suspense>
      <Suspense fallback={null}>
      <NovaSkillModal
        opened={novaSkillAberto && !avisoBancoAtual}
        onClose={() => setNovaSkillAberto(false)}
        onCreated={editarSkill}
      />
      </Suspense>
    </AppShell>
    {bancoVerificado && !avisoBancoAtual && <GlobalSpotlight
      projetos={projetos}
      threadsPorProjeto={threadsPorProjeto}
      mensagensPorProjeto={mensagensPorProjeto}
      chats={chats}
      skills={skillsLista}
      onAbrirProjeto={abrirProjetoNoSpotlight}
      onAbrirThread={abrirThreadNoSpotlight}
      onAbrirChat={abrirChatNoSpotlight}
      onAbrirSkill={abrirSkillNoSpotlight}
    />}
    </Box>
    <AvisoBancoEmMemoria aviso={avisoBancoAtual} />
    </ConfirmacaoProvider>
    </I18nProvider>
  );
}

const GlobalSpotlight = memo(function GlobalSpotlight({
  projetos,
  threadsPorProjeto,
  mensagensPorProjeto,
  chats,
  skills,
  onAbrirProjeto,
  onAbrirThread,
  onAbrirChat,
  onAbrirSkill,
}: {
  projetos: ProjectInfo[];
  threadsPorProjeto: Record<string, ProjectThreadItem[]>;
  mensagensPorProjeto: Record<string, ChatMessage[]>;
  chats: ChatSession[];
  skills: SkillInfo[];
  onAbrirProjeto: (projeto: ProjectInfo) => void;
  onAbrirThread: (projeto: ProjectInfo, threadId: string) => void;
  onAbrirChat: (chat: ChatSession) => void;
  onAbrirSkill: (skill: SkillInfo) => void;
}) {
  const t = useT();
  const grupos = useMemo<SpotlightActionGroupData[]>(() => {
  const grupos: SpotlightActionGroupData[] = [];
  if (projetos.length > 0) {
    grupos.push({
      group: t("Projetos"),
      actions: projetos.map((projeto) => ({
        id: `project:${projeto.root}`,
        label: projeto.appearance?.displayName || projeto.name,
        description: projeto.root,
        leftSection: <IconFolder size={16} />,
        onClick: () => onAbrirProjeto(projeto),
      })),
    });
  }
  const threadActions = projetos.flatMap((projeto) =>
    (threadsPorProjeto[projeto.root] ?? []).map((thread) => ({
      id: `thread:${projeto.root}:${thread.id}`,
      label: thread.title,
      description: projeto.appearance?.displayName || projeto.name,
      leftSection: <IconMessage size={16} />,
      onClick: () => onAbrirThread(projeto, thread.id),
    })),
  );
  if (threadActions.length > 0) {
    grupos.push({ group: "Threads", actions: threadActions });
  }
  const projectMessageActions = projetos.flatMap((projeto) => {
    const msgs = mensagensPorProjeto[projeto.root] ?? [];
    const tituloPorThread = new Map<string, string>();
    for (const msg of msgs) {
      if (msg.role === "user" && !msg.threadId && msg.id) {
        tituloPorThread.set(msg.id, gerarTituloThread(msg.text, msg.threadTitle));
      }
    }
    const projectName = projeto.appearance?.displayName || projeto.name;
    return msgs
      .filter((msg) => msg.text.trim().length > 0 && (msg.threadId || msg.id))
      .slice(-120)
      .reverse()
      .map((msg, idx) => {
        const targetThreadId = msg.threadId ?? msg.id!;
        const threadTitle = tituloPorThread.get(targetThreadId) ?? gerarTituloThread(msg.text);
        const snippet = msg.text.replace(/\s+/g, " ").trim().slice(0, 120);
        const author = msg.name || (msg.role === "user" ? t("Você") : "Agork");
        return {
          id: `msg:${projeto.root}:${msg.id ?? idx}`,
          label: `${threadTitle} · ${author}`,
          description: `${projectName} — ${snippet}`,
          keywords: [msg.text, threadTitle, projectName, author],
          leftSection: <IconMessage size={16} />,
          onClick: () => onAbrirThread(projeto, targetThreadId),
        };
      });
  });
  const chatMessageActions = chats.flatMap((chat) =>
    chat.messages
      .filter((msg) => msg.text.trim().length > 0)
      .slice(-60)
      .reverse()
      .map((msg, idx) => {
        const chatTitle = chat.title || t("Novo chat");
        const snippet = msg.text.replace(/\s+/g, " ").trim().slice(0, 120);
        const author = msg.name || (msg.role === "user" ? t("Você") : "Agork");
        return {
          id: `chatmsg:${chat.id}:${msg.id ?? idx}`,
          label: `${chatTitle} · ${author}`,
          description: snippet,
          keywords: [msg.text, chatTitle, author],
          leftSection: <IconMessage size={16} />,
          onClick: () => onAbrirChat(chat),
        };
      }),
  );
  const allMessageActions = [...projectMessageActions, ...chatMessageActions];
  if (allMessageActions.length > 0) {
    grupos.push({ group: t("Mensagens"), actions: allMessageActions });
  }
  if (chats.length > 0) {
    grupos.push({
      group: t("Histórico de mensagens"),
      actions: chats.map((chat) => ({
        id: `chat:${chat.id}`,
        label: chat.title || t("Novo chat"),
        leftSection: <IconMessage size={16} />,
        onClick: () => onAbrirChat(chat),
      })),
    });
  }
  const skillsComCaminho = skills.filter((skill) => Boolean(skill.path));
  if (skillsComCaminho.length > 0) {
    grupos.push({
      group: t("Skills"),
      actions: skillsComCaminho.map((skill) => ({
        id: `skill:${skill.source}:${skill.path}`,
        label: skill.name,
        description: skill.description || (skill.source === "project" ? t("Projeto") : t("Global")),
        leftSection: <IconPuzzle size={16} stroke={1.5} />,
        onClick: () => onAbrirSkill(skill),
      })),
    });
  }
  return grupos;
  }, [projetos, threadsPorProjeto, mensagensPorProjeto, chats, skills, t, onAbrirProjeto, onAbrirThread, onAbrirChat, onAbrirSkill]);
  return (
    <Spotlight
      actions={grupos}
      shortcut={["mod + K", "/"]}
      nothingFound={t("Nenhum resultado")}
      scrollable
      maxHeight={420}
      searchProps={{
        leftSection: <IconSearch size={18} stroke={1.6} />,
        placeholder: t("Buscar threads, chats e mensagens…"),
      }}
    />
  );
});
