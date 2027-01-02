import { chaveChat, chaveProjeto, mensagensStore, mudaramMetadadosThreads } from "./ui/mensagens-store";
import { estadoDaThread, motivoDaThread } from "./ui/estado-thread";
import { lazy, memo, Suspense, useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type Dispatch, type KeyboardEvent, type PointerEvent, type SetStateAction } from "react";
import { AppShell, Alert, Box, Modal } from "@mantine/core";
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
import { salvarPerfil, setupInicialPendente } from "./api/settings";
import { decidirPlano } from "./api/run";
import { concluirAprovacao, concluirAprovacoesDaExecucao, registrarAprovacao, useRunApprovals } from "./ui/run-approvals";
import { publicarDecisaoPassos } from "./ui/inbox-decisions";
import { useQualityOverview } from "./ui/use-quality-overview";
import { acoesDeQualidade } from "./ui/estado-quality-gate";
import { qualityCheckName } from "./ui/quality-output";
import { acceptQualityGate, continueQualityFix, getQualityGate, getQualityFixCycle, montarPedidoDeCorrecao } from "./api/quality-gate";
import { lerPerfil } from "./api/settings";
import { CartaoQualityGate } from "./ui/CartaoQualityGate";
import type { PlannedStep } from "./ui/step-plan";
import { carregarHistoricoChat, carregarHistoricoLegado, salvarHistoricoChat } from "./api/chat";
import { temPaginaAnterior } from "./api/history-store";
import { carregarHistoricoCompleto } from "./ui/history-ui";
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
import { getProjectLocalSettings, hasProjectLocalSettings, loadProfiles } from "./ui/project-settings-store";
import { saveProjectWorkProfile } from "./api/work-profiles";
import { BotoesDoPainel } from "./ui/BotoesDoPainel";
import { PainelAmbiente } from "./ui/PainelAmbiente";
import { PainelRevisar } from "./ui/PainelRevisar";
import { obterWorktreeThread } from "./ui/thread-worktrees";
import { PainelLateral } from "./ui/PainelLateral";
import type { SkillSelection } from "./ui/SkillEditorWorkspace";
import { carregarMensagensProjeto, gerarTituloThread, salvarMensagensProjeto, semImagensEmbutidas, type ChatMessage, type ChatSession } from "./ui/chat-types";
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
const ArtifactsWorkspace = lazy(() => import("./ui/ArtifactsWorkspace").then((module) => ({ default: module.ArtifactsWorkspace })));
const ArtifactConversas = lazy(() => import("./ui/ArtifactConversas").then((module) => ({ default: module.ArtifactConversas })));
const ChatCentralConectado = lazy(() => import("./ui/ChatCentralConectado").then((module) => ({ default: module.ChatCentralConectado })));

// Cabe o cabeçalho da coluna ao lado dos botões nativos do macOS.
const MIN_SIDEBAR_WIDTH = 220;
const MAX_SIDEBAR_WIDTH = 480;
const MIN_PANEL_WIDTH = 280;
const MAX_PANEL_WIDTH = 1600;
const RELEASES_PAGE = "https://github.com/agork-work/agork-desktop/releases/latest";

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

// Layout: sidebar à esquerda cobrindo do topo ao rodapé; cabeçalho com breadcrumb à direita dela.
function threadsDoHistorico(messages: ChatMessage[]): ProjectThreadItem[] {
  const ultimas = new Map<string, ChatMessage>();
  for (const message of messages) if (message.threadId) ultimas.set(message.threadId, message);
  return messages.filter(message => message.role === "user" && !message.threadId && message.id && message.text.trim())
    .map(message => ({
      id: message.id!, title: gerarTituloThread(message.text, message.threadTitle),
      status: message.threadStatus === "done" ? "done" as const : "in_progress" as const,
      estado: estadoDaThread({ raiz: message, ultimaMensagem: ultimas.get(message.id!) }),
      motivo: motivoDaThread(message),
    })).reverse();
}

export default function App() {
  const [sidebarAberta, { toggle: alternarSidebar }] = useDisclosure(true);
  const [novoAberto, { open: abrirNovo, close: fecharNovo }] = useDisclosure(false);
  const [projetoParaEditar, setProjetoParaEditar] = useState<ProjectInfo | null>(null);
  const [reportArtifactProject, setReportArtifactProject] = useState<ProjectInfo | null>(null);
  const [settingsAberto, { open: abrirSettings, close: fecharSettingsModal }] = useDisclosure(false);

  // Preenchida no fim do render, onde a navegação já existe.
  const trocarProjetoRef = useRef<(posicao: number) => void>(() => {});
  useEffect(() => {
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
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
  }, [abrirSettings, alternarSidebar]);
  const [settingsInitialSection, setSettingsInitialSection] = useState<"mcp" | "tools" | "vault" | "projects" | undefined>();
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
  const projetosRef = useRef(projetos);
  projetosRef.current = projetos;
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
        runId?: string;
        steps?: InboxItem["steps"];
        stepPlan?: InboxItem["stepPlan"];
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
        !reportArtifactProject &&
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
        runId: detail.runId,
        steps: detail.steps,
        stepPlan: detail.stepPlan,
        changedFiles: detail.changedFiles,
        createdAt: now,
        updatedAt: now,
      };
      setInboxItems((atual) => detail.approvalId && atual.some((item) =>
        item.approvalId === detail.approvalId && item.kind === detail.kind)
        ? atual : [novoItem, ...atual]);
      if (shouldAutoOpen) {
        setInboxAtivo(true);
        setInboxSelecionadoId(novoItem.id);
      }
    };
    const onInboxResolve = (event: Event) => {
      const detail = (event as CustomEvent<{
        approvalId?: string;
        runId?: string;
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
            !detail.approvalId && !detail.runId &&
            detail.threadId &&
            item.threadId === detail.threadId &&
            (!detail.kind || item.kind === detail.kind),
          );
          const matchesRun = Boolean(!detail.approvalId && detail.runId && item.runId === detail.runId);
          if (!matchesApproval && !matchesRun && !matchesThread) return item;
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
  }, [settingsAberto, workflowAtivo, skillsAtivo, reportArtifactProject, projetoAtual?.root]);
  const [navHistory, setNavHistory] = useState<
    { mode: "chat" | "project" | "workflow" | "skills" | "report"; projectRoot?: string | null }[]
  >([{ mode: "chat", projectRoot: null }]);
  const [navIndex, setNavIndex] = useState(0);
  const navegandoHistorico = useRef(false);

  const currentNavMode: "chat" | "project" | "workflow" | "skills" | "report" = reportArtifactProject ? "report" : workflowAtivo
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
    const entry = { mode: currentNavMode, projectRoot: reportArtifactProject?.root ?? projetoAtual?.root ?? null };
    setNavHistory((prev) => {
      const current = prev[navIndex];
      if (current && current.mode === entry.mode && (!["project", "report"].includes(entry.mode) || current.projectRoot === entry.projectRoot)) {
        return prev;
      }
      const next = [...prev.slice(0, navIndex + 1), entry].slice(-40);
      setNavIndex(next.length - 1);
      return next;
    });
  }, [currentNavMode, projetoAtual?.root, reportArtifactProject?.root]);

  const aplicarNavEntry = (entry: { mode: "chat" | "project" | "workflow" | "skills" | "report"; projectRoot?: string | null }) => {
    navegandoHistorico.current = true;
    setThreadSelecionadaId(null);
    setWorkflowAtivo(entry.mode === "workflow");
    setSkillsAtivo(entry.mode === "skills");
    setReportArtifactProject(null);
    setChatOnly(entry.mode === "chat");
    if ((entry.mode === "project" || entry.mode === "report") && entry.projectRoot) {
      const found = projetos.find((p) => p.root === entry.projectRoot);
      if (found) {
        if (entry.mode === "report") setReportArtifactProject(found);
        void abrir(found);
      }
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
  const [chats, setChats] = useState<ChatSession[]>([]);
  const [historicoChatCarregado, setHistoricoChatCarregado] = useState(false);
  const historicoChatCarregadoRef = useRef(false);
  historicoChatCarregadoRef.current = historicoChatCarregado;
  const salvarHistoricoEmFila = useRef(Promise.resolve());
  const temporizadorHistorico = useRef<ReturnType<typeof setTimeout> | null>(null);
  const chatsAtuaisRef = useRef(chats);
  chatsAtuaisRef.current = chats;
  const [chatAtualId, setChatAtualId] = useState<string | null>(() => chats[0]?.id ?? null);
  const setMensagensProjeto = useCallback((update: SetStateAction<ChatMessage[]>) => {
    if (projetoAtual?.root) mensagensStore.set(chaveProjeto(projetoAtual.root), update);
  }, [projetoAtual?.root]);
  const [historicoProjetoCarregado, setHistoricoProjetoCarregado] = useState<string | null>(null);
  // Guardado cru: o App fica fora do provedor de idioma, então traduz ao mostrar (TextoDoErro).
  const [erro, setErro] = useState<unknown>(null);
  const [skillsSyncWarning, setSkillsSyncWarning] = useState(false);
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
  const [skillEditor, setSkillEditor] = useState<SkillSelection | null>(null);
  const [painelPedido, setPainelAberto] = useState<PainelId | null>(null);
  const [gitInitialRepo, setGitInitialRepo] = useState<string | null>(null);
  useEffect(() => {
    const open = (event: Event) => {
      const path = (event as CustomEvent<string>).detail;
      if (!path) return;
      setGitInitialRepo(path);
      setPainelAberto("git");
    };
    window.addEventListener("agork:open-git-repository", open);
    return () => window.removeEventListener("agork:open-git-repository", open);
  }, []);
  const [maximizado, setMaximizado] = useState(false);
  const [threadSelecionadaId, setThreadSelecionadaId] = useState<string | null>(null);
  // A thread ocupa a área do chat; outra tela aberta fica na frente dela.
  const threadNaTela = threadSelecionadaId && !reportArtifactProject && !inboxAtivo && !workflowAtivo && !skillsAtivo && !skillEditor
    ? threadSelecionadaId : null;
  const painelAberto = painelPedido === "revisar" && !threadNaTela ? null : painelPedido;
  // O chat principal marca qual thread está aberta; avisa quando ela sai por qualquer caminho.
  useEffect(() => {
    if (!threadSelecionadaId) window.dispatchEvent(new Event("agork:thread-close"));
  }, [threadSelecionadaId]);
  const jira = useJira();
  // Repositório que o painel Git deve abrir; `seq` repete o pedido ao clicar de novo.
  const [repoDoPainel, setRepoDoPainel] = useState<{ path: string; seq: number } | null>(null);
  const [threadsPorProjeto, setThreadsPorProjeto] = useState<Record<string, ProjectThreadItem[]>>({});
  const threadsPorProjetoRef = useRef(threadsPorProjeto);
  threadsPorProjetoRef.current = threadsPorProjeto;
  const [mensagensPorProjeto, setMensagensPorProjeto] = useState<Record<string, ChatMessage[]>>({});
  const [threadStatusPorId, setThreadStatusPorId] = useState<Record<string, "running" | "completed" | "queued">>({});
  const [skillsLista, setSkillsLista] = useState<SkillInfo[]>([]);
  const [novaSkillAberto, setNovaSkillAberto] = useState(false);
  const [agenteWorkflowParaEditar, setAgenteWorkflowParaEditar] = useState<string | null>(null);
  const [terminalCommandRequest, setTerminalCommandRequest] = useState<TerminalCommandRequest | null>(null);
  const [rtkStatus, setRtkStatus] = useState<RtkStatus | null>(null);
  const [setupInicial, setSetupInicial] = useState(false);
  const [appVersion, setAppVersion] = useState<string | null>(releaseNotes?.version ?? null);
  const [updateVersion, setUpdateVersion] = useState<string | null>(null);
  const [updateCheckError, setUpdateCheckError] = useState<string | null>(null);
  const [pendingUpdate, setPendingUpdate] = useState<Update | null>(null);
  const [updateModalOpen, setUpdateModalOpen] = useState(false);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [quadrosPorRun, setQuadrosPorRun] = useState<Record<string, { root: string; batchId: string | null; tasks: WorkflowTask[] }>>({});
  const quadroTarefas = {
    tasks: Object.values(quadrosPorRun).filter((quadro) => quadro.root === projetoAtual?.root).flatMap((quadro) => quadro.tasks),
  };
  const excluirTarefas = (ids: string[]) => {
    const remover = new Set(ids);
    setQuadrosPorRun((atual) => Object.fromEntries(Object.entries(atual).map(([runId, quadro]) => [
      runId, quadro.root === projetoAtual?.root ? { ...quadro, tasks: quadro.tasks.filter((task) => !remover.has(task.id)) } : quadro,
    ])));
  };
  const [execucoesAgentes, setExecucoesAgentes] = useState<TrackedAgentRun[]>([]);
  const [tarefasProjetoCarregado, setTarefasProjetoCarregado] = useState<string | null>(null);
  const aprovacoes = useRunApprovals();
  const liberacaoTarefas = aprovacoes.find((item) => item.kind === "tasks" && (
    quadrosPorRun[item.runId]?.root === projetoAtual?.root ||
    Boolean(item.threadId && (threadsPorProjeto[projetoAtual?.root ?? ""] ?? []).some((thread) => thread.id === item.threadId))
  ));
  const tarefasAguardandoLiberacao = Boolean(liberacaoTarefas);
  const [_tarefaSelecionadaId, setTarefaSelecionadaId] = useState<string | null>(null);
  const tarefasAnunciadas = useRef(new Set<string>());

  useEffect(() => {
    const root = projetoAtual?.root ?? null;
    if (!root) {
      setTarefasProjetoCarregado(null);
      return;
    }
    try {
      const raw = localStorage.getItem(`agork.tasks:${root}`);
      const parsed = raw ? JSON.parse(raw) as { batchId?: string | null; tasks?: WorkflowTask[]; runs?: Record<string, { root: string; batchId: string | null; tasks: WorkflowTask[] }> } : null;
      const saved = parsed?.runs ?? (Array.isArray(parsed?.tasks) && parsed.tasks.length
        ? { [`legacy:${root}`]: { root, batchId: parsed.batchId ?? null, tasks: parsed.tasks } } : {});
      setQuadrosPorRun((atual) => ({ ...saved, ...atual }));
    } catch {
      // Mantém os quadros de outras execuções.
    }
    setTarefasProjetoCarregado(root);
  }, [projetoAtual?.root]);

  useEffect(() => {
    const root = projetoAtual?.root ?? null;
    if (!root || tarefasProjetoCarregado !== root) return;
    try {
      const runs = Object.fromEntries(Object.entries(quadrosPorRun).filter(([, quadro]) => quadro.root === root));
      localStorage.setItem(`agork.tasks:${root}`, JSON.stringify({ runs }));
    } catch {
      // ignora erro de cota do storage
    }
  }, [quadrosPorRun, projetoAtual?.root, tarefasProjetoCarregado]);

  useEffect(() => {
    let cancelado = false;
    let parar: (() => void) | undefined;
    listen<RunEvent>("run-event", ({ payload }) => {
      if (payload.kind === "approval") {
        const ehEntrevista = payload.plan.trimStart().startsWith("[PERGUNTAS]");
        registrarAprovacao({
          plan: payload.plan, stepApproval: Boolean(payload.stepApproval),
          approvalId: payload.approvalId, runId: payload.runId ?? payload.approvalId,
          threadId: payload.threadId ?? null, kind: "plan",
        });
        if (!ehEntrevista) {
          const root = Object.entries(threadsPorProjetoRef.current)
            .find(([, threads]) => threads.some((thread) => thread.id === payload.threadId))?.[0] ?? "";
          const project = projetosRef.current.find((item) => item.root === root);
          window.dispatchEvent(new CustomEvent("agork:inbox-add", { detail: {
            kind: "workflow-approval", status: "pending",
            title: traduzir(preferencias.language, payload.stepApproval ? "Autorização de etapa" : "Plano aguardando aprovação"),
            summary: payload.plan.slice(0, 240), body: payload.plan,
            projectRoot: root, projectName: project?.appearance?.displayName || project?.name || "Chat",
            threadId: payload.threadId ?? "", approvalId: payload.approvalId, runId: payload.runId, autoOpen: true,
          } }));
        } else {
          const root = Object.entries(threadsPorProjetoRef.current)
            .find(([, threads]) => threads.some(thread => thread.id === payload.threadId))?.[0] ?? "";
          const project = projetosRef.current.find(item => item.root === root);
          window.dispatchEvent(new CustomEvent("agork:inbox-add", { detail: {
            kind: "question", status: "pending", title: traduzir(preferencias.language, "O agente tem perguntas para você"),
            summary: payload.plan.slice(0, 240), body: payload.plan.trimStart().replace(/^\[PERGUNTAS\]\s*/, ""),
            projectRoot: root, projectName: project?.appearance?.displayName || project?.name || "Chat",
            threadId: payload.threadId ?? "", approvalId: payload.approvalId, runId: payload.runId,
          } }));
        }
        invoke("send_os_notification", {
          title: traduzir(preferencias.language, "Agork · Aprovação necessária"),
          body: ehEntrevista
            ? traduzir(preferencias.language, "O agente tem perguntas para você.")
            : traduzir(preferencias.language, "Um plano ou etapa aguarda sua aprovação."),
        }).catch(() => {});
        if (payload.stepApproval || ehEntrevista) return;
        setTarefaSelecionadaId(null);
        invoke<string>("save_plan", { content: payload.plan }).catch(() => {});
        return;
      }
      if (payload.kind === "tasks-awaiting-release") {
        registrarAprovacao({
          plan: "", stepApproval: false, approvalId: payload.approvalId,
          runId: payload.runId ?? payload.approvalId, threadId: payload.threadId ?? null, kind: "tasks",
        });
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
              runId: payload.runId,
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
              runId: payload.runId,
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
            if (atual[i].status === "running" && payload.runId && atual[i].runId === payload.runId) {
              targetIdx = i;
              break;
            }
          }
          if (targetIdx < 0) return atual;
          return atual.map((item, i) =>
            i === targetIdx
              ? { ...item, lastTool: label, lastToolName: payload.name, lastToolSummary: payload.summary }
              : item,
          );
        });
        return;
      }
      if (payload.kind === "done") {
        if (!document.hasFocus()) void invoke("send_os_notification", {
          title: traduzir(preferencias.language, "Agork · Execução encerrada"),
          body: traduzir(preferencias.language, payload.status === "failed" ? "A execução falhou" : "A execução terminou"),
        }).catch(() => {});
        const doneRunId = payload.runId;
        concluirAprovacoesDaExecucao(doneRunId);
        // Só limpa a aprovação pendente se pertencer à execução que terminou (#86).
        setInboxItems((atual) => {
          return atual.map((item) =>
            item.status === "pending" &&
            item.kind === "workflow-approval" &&
            Boolean(doneRunId && item.runId === doneRunId)
              ? { ...item, status: "completed", read: true, updatedAt: Date.now() }
              : item,
          );
        });
        const finalStatus = payload.status === "completed" ? "completed" : payload.status === "cancelled" ? "cancelled" : "failed";
        setExecucoesAgentes((atual) =>
          atual.map((item) =>
            item.status === "running" && Boolean(doneRunId && item.runId === doneRunId)
              ? { ...item, status: finalStatus, finishedAt: Date.now() }
              : item,
          ),
        );
        return;
      }
      if (payload.kind !== "task-update") return;
      const taskKey = `${payload.runId ?? payload.batchId}:${payload.taskId}`;
      if (payload.status === "in-progress" && !tarefasAnunciadas.current.has(taskKey)) {
        tarefasAnunciadas.current.add(taskKey);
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
      setQuadrosPorRun((atual) => {
        const runId = payload.runId ?? payload.batchId;
        const root = atual[runId]?.root ?? Object.entries(threadsPorProjetoRef.current)
          .find(([, threads]) => threads.some((thread) => thread.id === payload.threadId))?.[0]
          ?? projetoAtualRef.current?.root ?? "";
        const previous = atual[runId];
        const base = previous?.batchId === payload.batchId ? previous.tasks : [];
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
        return { ...atual, [runId]: { root, batchId: payload.batchId, tasks } };
      });
    }).then((unlisten) => { if (cancelado) unlisten(); else parar = unlisten; }).catch(() => {});
    return () => { cancelado = true; parar?.(); };
  }, []);

  const verificarAtualizacao = async (isCancelled?: () => boolean) => {
    setCheckingUpdate(true);
    setUpdateCheckError(null);
    try {
      try {
        const instalada = await getVersion();
        if (!isCancelled?.()) setAppVersion(instalada);
      } catch {
        // A prévia web não disponibiliza a versão do runtime Tauri.
      }

      const update = await check();
      if (isCancelled?.()) return;
      if (update?.available) {
        setPendingUpdate(update);
        setUpdateVersion(update.version.replace(/^v/, ""));
      } else {
        setPendingUpdate(null);
        setUpdateVersion(null);
      }
    } catch (err) {
      if (!isCancelled?.()) {
        setPendingUpdate(null);
        setUpdateVersion(null);
        const msg = err instanceof Error ? err.message : String(err);
        setUpdateCheckError(msg);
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
      const conversas = persistido.sort((a, b) => b.updatedAt - a.updatedAt);
      setChats(conversas);
      const selecionada = conversas.find((chat) => chat.id === chatAtualId) ?? conversas[0];
      setChatAtualId(selecionada?.id ?? null);
      for (const chat of conversas) mensagensStore.hydrate(chaveChat(chat.id), chat.messages);
      setHistoricoChatCarregado(true);
    }).catch((failure) => {
      console.error("agork: não foi possível restaurar o histórico do disco", failure);
      setErro({ code: "history.load_failed", params: {}, message: "Não foi possível carregar o histórico de conversas salvo no disco." });
      void carregarHistoricoLegado().then((legacy) => {
        if (!ativo) return;
        setChats(legacy);
        setChatAtualId(legacy[0]?.id ?? null);
        for (const chat of legacy) mensagensStore.hydrate(chaveChat(chat.id), chat.messages);
      }).catch(() => {});
    });
    return () => { ativo = false; };
  }, []);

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
    setPainelAberto(null);
    setMaximizado(false);
  };
  const alternarPainelRef = useRef(alternarPainel);
  alternarPainelRef.current = alternarPainel;
  const alternarPainelEstavel = useCallback((painel: PainelId) => alternarPainelRef.current(painel), []);
  const voltarAoChat = useCallback(() => setThreadSelecionadaId(null), []);
  const abrirRevisao = useCallback(() => setPainelAberto("revisar"), []);

  useEffect(() => {
    const abrirThread = (event: Event) => {
      const threadId = (event as CustomEvent<string>).detail;
      if (!threadId) return;
      setThreadSelecionadaId(threadId);
      setMaximizado(false);
    };
    const fecharThread = () => setThreadSelecionadaId(null);
    const atualizarStatusThread = (event: Event) => {
      const { threadId, status } = (event as CustomEvent<{ threadId?: string; status?: "running" | "completed" | "queued" | "idle" }>).detail ?? {};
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
    window.addEventListener("agork:thread-open", abrirThread);
    window.addEventListener("agork:thread-close", fecharThread);
    window.addEventListener("agork:thread-status", atualizarStatusThread);
    return () => {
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
    revisar: "Revisar",
    ambiente: "Ambiente",
    agents: "Agentes e subagentes",
    tickets: "Tickets",
  };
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
    if (!chatOnly || !painelAberto) return;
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

  useEffect(() => {
    void invoke("save_work_profiles", { profiles: loadProfiles(), onlyIfAbsent: true })
      .catch(() => { /* A seção Profiles informa falhas de persistência. */ });
  }, []);

  useEffect(() => {
    for (const project of projetos) {
      if (hasProjectLocalSettings(project.root)) {
        void saveProjectWorkProfile(project.root, getProjectLocalSettings(project.root).focus, true)
          .catch(() => { /* O projeto pode estar indisponível. */ });
      }
      const legacy = getProjectLocalSettings(project.root).enabledAgentIds;
      if (legacy === undefined) continue;
      void invoke<string[] | null>("get_project_agent_selection", { projectRoot: project.root })
        .then((saved) => saved === null
          ? invoke("save_project_agent_selection", { projectRoot: project.root, agentIds: legacy, onlyIfAbsent: true })
          : undefined)
        .catch(() => { /* O projeto pode estar indisponível. */ });
    }
  }, [projetos]);

  const mensagensProjetoPorRootRef = useRef<Map<string, ChatMessage[]>>(new Map());
  const timersHistoricoProjeto = useRef(new Map<string, number>());
  const chatAtualIdRef = useRef<string | null>(chatAtualId);
  chatAtualIdRef.current = chatAtualId;
  const projetoAtualRef = useRef<ProjectInfo | null>(projetoAtual);
  projetoAtualRef.current = projetoAtual;
  const historicoProjetoCarregadoRef = useRef<string | null>(historicoProjetoCarregado);
  historicoProjetoCarregadoRef.current = historicoProjetoCarregado;

  useEffect(() => {
    const onPage = (event: Event) => {
      const { key, messages } = (event as CustomEvent<{ key: string; messages: ChatMessage[] }>).detail;
      if (key.startsWith("project:")) {
        const root = key.slice(8);
        mensagensProjetoPorRootRef.current.set(root, messages);
        const threads = threadsDoHistorico(messages);
        threadsPorProjetoRef.current = { ...threadsPorProjetoRef.current, [root]: threads };
        setThreadsPorProjeto(threadsPorProjetoRef.current);
        setMensagensPorProjeto(old => ({ ...old, [root]: messages }));
      } else if (key.startsWith("chat:")) {
        setChats(old => old.map(chat => chat.id === key.slice(5) ? { ...chat, messages } : chat));
      }
    };
    window.addEventListener("agork:history-page", onPage);
    return () => window.removeEventListener("agork:history-page", onPage);
  }, []);

  const carregarCompletoProjeto = useCallback(async (root: string) => {
    const key = chaveProjeto(root);
    if (!mensagensStore.has(key)) {
      const messages = mensagensProjetoPorRootRef.current.get(root) ?? await carregarMensagensProjeto(root);
      if (!mensagensStore.has(key)) mensagensStore.hydrate(key, messages);
    }
    await carregarHistoricoCompleto(key);
  }, []);
  const buscaHistoricoPendente = useRef<Promise<void> | null>(null);
  const carregarHistoricoBusca = useCallback(() => {
    if (buscaHistoricoPendente.current) return;
    const request = Promise.all([
      ...projetos.filter(project => project.kind !== "google-drive").map(project => carregarCompletoProjeto(project.root)),
      ...chatsAtuaisRef.current.map(chat => carregarHistoricoCompleto(chaveChat(chat.id))),
    ]).then(() => undefined);
    buscaHistoricoPendente.current = request;
    void request.catch(setErro).finally(() => { if (buscaHistoricoPendente.current === request) buscaHistoricoPendente.current = null; });
  }, [projetos, carregarCompletoProjeto]);
  const [relatorioCompleto, setRelatorioCompleto] = useState<string | null>(null);
  useEffect(() => {
    if (!reportArtifactProject) return;
    let active = true;
    const root = reportArtifactProject.root;
    void carregarCompletoProjeto(root).then(() => { if (active) setRelatorioCompleto(root); })
      .catch(error => { if (active) setErro(error); });
    return () => { active = false; };
  }, [reportArtifactProject, carregarCompletoProjeto]);

  useEffect(() => {
    const root = projetoAtual?.root;
    if (!root || projetoAtual?.kind === "google-drive") {
      setMensagensProjeto([]);
      setHistoricoProjetoCarregado(null);
      return;
    }
    const emMemoria = mensagensProjetoPorRootRef.current.get(root);
    if (emMemoria) {
      setMensagensProjeto(emMemoria);
      setHistoricoProjetoCarregado(root);
      return;
    }
    let ativo = true;
    setHistoricoProjetoCarregado(null);
    carregarMensagensProjeto(root).then((messages) => {
      if (!ativo) return;
      mensagensProjetoPorRootRef.current.set(root, messages);
      setMensagensProjeto(messages);
      setHistoricoProjetoCarregado(root);
    }).catch((failure) => {
      if (!ativo) return;
      console.error("agork: não foi possível restaurar o histórico do projeto", failure);
      setMensagensProjeto([]);
      setHistoricoProjetoCarregado(null);
      setErro({ code: "history.load_failed", params: {}, message: "Não foi possível carregar o histórico do projeto." });
    });
    return () => { ativo = false; };
  }, [projetoAtual?.root, projetoAtual?.kind]);

  const agendarHistoricoChat = useCallback(() => {
    if (!historicoChatCarregadoRef.current || temporizadorHistorico.current) return;
    temporizadorHistorico.current = setTimeout(() => {
      temporizadorHistorico.current = null;
      const historico = chatsAtuaisRef.current.map(chat => ({
        ...chat, messages: semImagensEmbutidas(mensagensStore.has(chaveChat(chat.id)) ? mensagensStore.get(chaveChat(chat.id)) : chat.messages),
      }));
      salvarHistoricoEmFila.current = salvarHistoricoEmFila.current.catch(() => undefined)
        .then(() => salvarHistoricoChat(historico)).catch(failure => {
          console.error("agork: falha ao salvar chat", failure);
          setErro(failure && typeof failure === "object" && "code" in failure && failure.code === "messages_db.conflict"
            ? failure
            : { code: "history.save_failed", params: {}, message: "Não foi possível salvar o histórico de conversas no disco." });
        });
    }, 1000);
  }, []);
  useEffect(() => {
    if (historicoChatCarregado) agendarHistoricoChat();
  }, [chats, historicoChatCarregado, agendarHistoricoChat]);
  useEffect(() => () => {
    if (temporizadorHistorico.current) clearTimeout(temporizadorHistorico.current);
  }, []);

  // A persistência e os resumos observam o store sem renderizar o App a cada trecho.
  useEffect(() => {
    const timersBusca = new Map<string, ReturnType<typeof setTimeout>>();
    const timerBusca = (key: string, action: () => void) => {
      const old = timersBusca.get(key);
      if (old) clearTimeout(old);
      timersBusca.set(key, setTimeout(() => { timersBusca.delete(key); action(); }, 1200));
    };
    const unsubscribe = mensagensStore.subscribeAll((key, atuais, anteriores) => {
      if (key.startsWith("project:")) {
        const root = key.slice(8);
        mensagensProjetoPorRootRef.current.set(root, atuais);
        if (mudaramMetadadosThreads(anteriores, atuais)) {
          const threads = threadsDoHistorico(atuais);
          const old = threadsPorProjetoRef.current[root] ?? [];
          if (old.length !== threads.length || !old.every((item, i) =>
            item.id === threads[i].id && item.title === threads[i].title && item.status === threads[i].status
            && item.estado === threads[i].estado && item.motivo === threads[i].motivo)) {
            const next = { ...threadsPorProjetoRef.current, [root]: threads };
            threadsPorProjetoRef.current = next;
            setThreadsPorProjeto(next);
            setMensagensPorProjeto(old => ({ ...old, [root]: atuais }));
          }
        }
        if (!timersHistoricoProjeto.current.has(root)) {
          const timer = window.setTimeout(() => {
            timersHistoricoProjeto.current.delete(root);
            void salvarMensagensProjeto(root, mensagensStore.get(key)).catch(failure => {
              console.error("agork: falha ao salvar histórico", failure);
              setErro(failure && typeof failure === "object" && "code" in failure && failure.code === "messages_db.conflict"
                ? failure
                : { code: "history.save_failed", params: {}, message: "Não foi possível salvar o histórico do projeto neste dispositivo." });
            });
          }, 1000);
          timersHistoricoProjeto.current.set(root, timer);
        }
        timerBusca(key, () => setMensagensPorProjeto(old => ({ ...old, [root]: mensagensStore.get(key) })));
      } else if (key.startsWith("chat:")) {
        const id = key.slice(5);
        agendarHistoricoChat();
        const first = atuais.find(m => m.role === "user")?.text.trim() ?? "";
        const title = (first.replace(/(?:^|\s)@[^\s]+/g, " ").replace(/\s+/g, " ").trim() || first).slice(0, 52);
        const chat = chatsAtuaisRef.current.find(item => item.id === id);
        if (chat && !temPaginaAnterior(key) && chat.title !== title) {
          setChats(old => old.map(item => item.id === id ? { ...item, title } : item));
        }
        timerBusca(key, () => {
          const first = mensagensStore.get(key).find(m => m.role === "user")?.text.trim() ?? "";
          const title = (first.replace(/(?:^|\s)@[^\s]+/g, " ").replace(/\s+/g, " ").trim() || first).slice(0, 52);
          setChats(old => old.map(chat => chat.id === id
            ? { ...chat, title: temPaginaAnterior(key) ? chat.title : title, messages: mensagensStore.get(key), updatedAt: Date.now() } : chat));
        });
      }
    });
    return () => { unsubscribe(); for (const timer of timersBusca.values()) clearTimeout(timer); };
  }, [agendarHistoricoChat]);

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
        const msgs = await carregarMensagensProjeto(projeto.root).catch((failure) => {
          console.error("agork: não foi possível carregar o histórico do projeto", failure);
          return null;
        });
        if (!msgs) return null;
        mensagensProjetoPorRootRef.current.set(projeto.root, msgs);
        const threads = threadsDoHistorico(msgs);
        return [projeto.root, threads, msgs] as const;
      }),
    ).then((resultados) => {
      const pares = resultados.filter((item): item is NonNullable<typeof item> => item !== null);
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
    void carregarCompletoProjeto(projeto.root)
      .then(() => {
        const msgs = mensagensStore.get(chaveProjeto(projeto.root));
        const atualizadas = msgs.map((msg) => (msg.id === threadId ? { ...msg, threadTitle: limpo } : msg));
        mensagensStore.hydrate(chaveProjeto(projeto.root), atualizadas);
        mensagensProjetoPorRootRef.current.set(projeto.root, atualizadas);
        setMensagensPorProjeto((atual) => ({ ...atual, [projeto.root]: atualizadas }));
        setThreadsPorProjeto((atual) => ({
          ...atual,
          [projeto.root]: threadsDoHistorico(atualizadas),
        }));
        return salvarMensagensProjeto(projeto.root, atualizadas);
      })
      .catch(() => {});
  };

  const atualizarMensagensProjeto: Dispatch<SetStateAction<ChatMessage[]>> = (update) => {
    if (!projetoAtual || projetoAtual.kind === "google-drive" || historicoProjetoCarregado !== projetoAtual.root) return;
    const root = projetoAtual.root;
    setMensagensProjeto((atuais) => {
      const proximo = typeof update === "function" ? update(atuais) : update;
      mensagensProjetoPorRootRef.current.set(root, proximo);
      return proximo;
    });
  };

  const atualizarMensagensDeOrigem = (
    origin: { chatOnly: boolean; projectRoot: string | null; chatId: string | null },
    update: SetStateAction<ChatMessage[]>,
  ) => {
    if (origin.chatOnly) {
      mensagensStore.set(chaveChat(origin.chatId), update);
      return;
    }
    const root = origin.projectRoot;
    if (!root) {
      atualizarMensagensProjeto(update);
      return;
    }
    if (projetoAtualRef.current?.root === root && historicoProjetoCarregadoRef.current === root) {
      setMensagensProjeto((atuais) => {
        const proximo = typeof update === "function" ? update(atuais) : update;
        mensagensProjetoPorRootRef.current.set(root, proximo);
        return proximo;
      });
      return;
    }
    const atuais = mensagensProjetoPorRootRef.current.get(root) ?? [];
    const proximo = typeof update === "function" ? update(atuais) : update;
    mensagensStore.set(chaveProjeto(root), proximo);
    mensagensProjetoPorRootRef.current.set(root, proximo);

  };

  const abrir = async (projeto: ProjectInfo) => {
    if (projetoAtualRef.current?.root !== projeto.root) setThreadSelecionadaId(null);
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

  useEffect(() => {
    const suggest = (event: Event) => {
      const root = (event as CustomEvent<{ projectRoot: string }>).detail?.projectRoot;
      const project = projetos.find(p => p.root === root);
      if (!project) return;
      fecharSettings();
      setInboxAtivo(false); setWorkflowAtivo(false); setSkillsAtivo(false); setSkillEditor(null);
      void abrir(project).then(() => {
        window.setTimeout(() => window.dispatchEvent(new CustomEvent("agork:chat-prefill", { detail: {
          prompt: "Leia os workflows de CI em .github/workflows deste projeto e proponha um agork.quality.json equivalente, versão 1. Inclua comandos, momentos, obrigatoriedade e caminhos. Mostre o JSON proposto e um diff para revisão. Não grave arquivos nem execute comandos. Vou revisar e colar a proposta nas configurações.",
        } })), 200);
      });
    };
    window.addEventListener("agork:quality-suggest", suggest);
    return () => window.removeEventListener("agork:quality-suggest", suggest);
  }, [projetos, fecharSettings]);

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

  const decisoesInboxEmAndamento = useRef(new Set<string>());
  const decidirItemInbox = async (item: InboxItem, approved: boolean, feedback: string, steps?: PlannedStep[]) => {
    if (item.status !== "pending" || decisoesInboxEmAndamento.current.has(item.id)) return;
    decisoesInboxEmAndamento.current.add(item.id);
    try {
      if (item.kind === "workflow-approval" && item.approvalId) {
        await decidirPlano(approved, feedback, item.approvalId, item.runId);
        concluirAprovacao(item.approvalId);
      } else if (item.kind === "step-plan") {
        const projeto = projetosRef.current.find((p) => p.root === item.projectRoot);
        if (!projeto) throw new Error("Projeto do plano não encontrado.");
        await abrir(projeto);
        if (!publicarDecisaoPassos({ item, approved, feedback, steps })) return;
      } else {
        return;
      }
      setInboxItems((atual) => atual.map((entry) => entry.id === item.id
        ? { ...entry, status: approved ? "approved" : "rejected", read: true, feedback: feedback || undefined, steps: steps ?? entry.steps, updatedAt: Date.now() }
        : entry));
      setInboxAtivo(false);
    } catch (error) {
      setErro(error);
    } finally {
      decisoesInboxEmAndamento.current.delete(item.id);
    }
  };

  const editarConfiguracaoProjeto = (projeto: ProjectInfo) => {
    setProjetoParaEditar(projeto);
    abrirNovo();
  };

  const criarChat = () => {
    const chat: ChatSession = { id: crypto.randomUUID(), title: "", messages: [], updatedAt: Date.now() };
    setChats((atual) => [chat, ...atual]);
    setChatAtualId(chat.id);
    mensagensStore.set(chaveChat(chat.id), []);
    setChatOnly(true);
    setErro(null);
  };

  const mudarModoChat = (ativo: boolean) => {
    setSkillEditor(null);
    setThreadSelecionadaId(null);
    setChatOnly(ativo);
    if (!ativo) return;
    if (chatAtualId && chats.some((chat) => chat.id === chatAtualId)) return;
    const maisRecente = chats[0];
    if (maisRecente) {
      setChatAtualId(maisRecente.id);
      if (!mensagensStore.has(chaveChat(maisRecente.id))) mensagensStore.set(chaveChat(maisRecente.id), maisRecente.messages);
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
    setMaximizado(false);
  };

  const abrirChat = (chat: ChatSession) => {
    setThreadSelecionadaId(null);
    setChatAtualId(chat.id);
    if (!mensagensStore.has(chaveChat(chat.id))) mensagensStore.set(chaveChat(chat.id), chat.messages);
    setChatOnly(true);
    setErro(null);
  };

  const excluirChat = (chat: ChatSession) => {
    const restantes = chats.filter((item) => item.id !== chat.id);
    setChats(restantes);
    mensagensStore.delete(chaveChat(chat.id));
    if (chatAtualId !== chat.id) return;
    const proximo = restantes[0];
    setChatAtualId(proximo?.id ?? null);
    if (proximo && !mensagensStore.has(chaveChat(proximo.id))) mensagensStore.set(chaveChat(proximo.id), proximo.messages);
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
      .catch(() => { /* Sem cópia embutida: só o resultado do download decide o aviso. */ })
      .then(() => {
        carregarSkills();
        return sincronizarSkillsPadrao(true);
      })
      .then(() => { setSkillsSyncWarning(false); carregarSkills(); })
      .catch(() => { setSkillsSyncWarning(true); carregarSkills(); });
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

  const spotlightHandlersRef = useRef({
    abrirProjeto: (projeto: ProjectInfo) => {
      setSkillEditor(null);
      setThreadSelecionadaId(null);
      void abrir(projeto);
    },
    abrirThread: (projeto: ProjectInfo, threadId: string) => {
      setSkillEditor(null);
      void abrirThreadDoProjeto(projeto, threadId);
    },
    abrirChat: (chat: ChatSession) => {
      setSkillEditor(null);
      abrirChat(chat);
    },
    abrirSkill: (skill: SkillInfo) => {
      if (skill.path) editarSkill({ path: skill.path, name: skill.name });
    },
  });
  spotlightHandlersRef.current = {
    abrirProjeto: (projeto: ProjectInfo) => {
      setSkillEditor(null);
      setThreadSelecionadaId(null);
      void abrir(projeto);
    },
    abrirThread: (projeto: ProjectInfo, threadId: string) => {
      setSkillEditor(null);
      void abrirThreadDoProjeto(projeto, threadId);
    },
    abrirChat: (chat: ChatSession) => {
      setSkillEditor(null);
      abrirChat(chat);
    },
    abrirSkill: (skill: SkillInfo) => {
      if (skill.path) editarSkill({ path: skill.path, name: skill.name });
    },
  };
  const onSpotlightAbrirProjeto = useCallback((projeto: ProjectInfo) => {
    spotlightHandlersRef.current.abrirProjeto(projeto);
  }, []);
  const onSpotlightAbrirThread = useCallback((projeto: ProjectInfo, threadId: string) => {
    spotlightHandlersRef.current.abrirThread(projeto, threadId);
  }, []);
  const onSpotlightAbrirChat = useCallback((chat: ChatSession) => {
    spotlightHandlersRef.current.abrirChat(chat);
  }, []);
  const onSpotlightAbrirSkill = useCallback((skill: SkillInfo) => {
    spotlightHandlersRef.current.abrirSkill(skill);
  }, []);
  const repositorios = useRepositorios(
    projetoAtual,
    Object.entries(threadStatusPorId).filter(([, status]) => status === "running").map(([id]) => id).join(),
  );
  const reposUsados = useMemo(
    () => reposDaConversa(
      // Continua valendo com o painel Git aberto a partir da conversa.
      threadSelecionadaId
        ? (mensagensPorProjeto[projetoAtual?.root ?? ""] ?? []).filter((message) => message.id === threadSelecionadaId || message.threadId === threadSelecionadaId)
        : [],
      repositorios,
      projetoAtual?.root ?? "",
    ),
    [threadSelecionadaId, mensagensPorProjeto, repositorios, projetoAtual?.root],
  );

  // Sair de qualquer tela cheia antes de navegar pela coluna lateral.
  const sairDasTelas = () => {
    if (settingsAberto) fecharSettings();
    setInboxAtivo(false);
    setWorkflowAtivo(false);
    setSkillsAtivo(false);
    setSkillEditor(null);
    setReportArtifactProject(null);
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
  const quality = useQualityOverview(projetos.map((p) => p.root));
  const [qualityGateId, setQualityGateId] = useState<string | null>(null);
  const qualityNotified = useRef<{ key: string; ids: Set<string> } | null>(null);
  useEffect(() => {
    if (!quality.loaded) return;
    const candidates = acoesDeQualidade(quality.results).filter((g) =>
      !(threadsPorProjeto[g.projectRoot] ?? []).some((t) => t.id === g.threadId && ["done", "completed"].includes(t.status ?? "")));
    const byThread = new Map<string, typeof candidates[number]>();
    for (const gate of candidates) byThread.set(JSON.stringify([gate.projectRoot, gate.threadId]), gate);
    const ids = new Set([...byThread.values()].map((g) => g.fixGateId ?? g.id));
    const previous = qualityNotified.current;
    if (previous?.key === quality.key && !document.hasFocus()) {
      for (const gate of byThread.values()) {
        if (previous.ids.has(gate.fixGateId ?? gate.id)) continue;
        const current = quality.results.find((g) => g.id === gate.fixGateId) ?? gate;
        const check = current.checks.find((c) => ["failed", "timed_out"].includes(c.status));
        const thread = (threadsPorProjeto[gate.projectRoot] ?? []).find((t) => t.id === gate.threadId);
        void invoke("send_os_notification", {
          title: traduzir(preferencias.language, "Agork · Quality Gate"),
          body: traduzir(preferencias.language, "{check} falhou em {thread}", {
            check: traduzir(preferencias.language, qualityCheckName(check?.kind ?? "")), thread: thread?.title ?? gate.threadId ?? "",
          }),
        }).catch(() => {});
      }
    }
    qualityNotified.current = { key: quality.key, ids };
    setInboxItems((items) => {
      let changed = false;
      const next = items.map((item) => {
        if (item.kind !== "quality-gate") return item;
        const candidate = byThread.get(JSON.stringify([item.projectRoot, item.threadId]));
        if (!candidate && item.status === "pending") {
          changed = true;
          return { ...item, status: "completed" as const, read: true, updatedAt: Date.now() };
        }
        return item;
      });
      for (const gate of byThread.values()) {
        const id = gate.fixGateId ?? gate.id;
        const current = quality.results.find((g) => g.id === id) ?? gate;
        const check = current.checks.find((c) => ["failed", "timed_out"].includes(c.status));
        const project = projetos.find((p) => p.root === gate.projectRoot);
        if (!project || !gate.threadId) continue;
        const index = next.findIndex((i) => i.kind === "quality-gate" && i.projectRoot === gate.projectRoot && i.threadId === gate.threadId);
        if (index >= 0 && next[index].gateId === id) continue;
        const now = Date.now();
        const entry: InboxItem = {
          id: index >= 0 ? next[index].id : gerarProximoInboxId(), kind: "quality-gate", status: "pending", read: false,
          title: traduzir(preferencias.language, "Falha no Quality Gate"),
          summary: traduzir(preferencias.language, qualityCheckName(check?.kind ?? "")),
          body: current.firstError?.slice(0, 3000) ?? "", projectRoot: gate.projectRoot,
          projectName: project.appearance?.displayName || project.name, threadId: gate.threadId, gateId: id,
          createdAt: index >= 0 ? next[index].createdAt : now, updatedAt: now,
        };
        if (index >= 0) next[index] = entry; else next.unshift(entry);
        changed = true;
      }
      return changed ? next : items;
    });
  }, [quality.results, quality.loaded, quality.key, threadsPorProjeto, projetos, preferencias.language]);

  const abrirRepositorio = (path: string) => {
    sairDasTelas();
    setChatOnly(false);
    setRepoDoPainel((atual) => ({ path, seq: (atual?.seq ?? 0) + 1 }));
    setPainelAberto("git");
    setMaximizado(false);
  };

  const ladoPainel = painelAberto === "terminal" || painelAberto === "workflow" || painelAberto === "git" ? preferencias.panelSides[painelAberto] : "right";

  // Cada pasta tem seus terminais, que continuam rodando com o painel escondido.
  const raizDoTerminal = projetoAtual?.root ?? null;
  const worktreeDoTerminal = raizDoTerminal && threadNaTela ? obterWorktreeThread(raizDoTerminal, threadNaTela)?.path ?? null : null;
  const chaveDoTerminal = JSON.stringify([raizDoTerminal, worktreeDoTerminal]);
  const terminalVisivel = painelAberto === "terminal" && !skillEditor;
  const [terminais, setTerminais] = useState<{ chave: string; worktree: string | null }[]>([]);
  useEffect(() => {
    if (!terminalVisivel) return;
    setTerminais((atual) => atual.some((item) => item.chave === chaveDoTerminal) ? atual : [...atual, { chave: chaveDoTerminal, worktree: worktreeDoTerminal }]);
  }, [terminalVisivel, chaveDoTerminal, worktreeDoTerminal]);

  const larguraDoPainel = painelAberto === "revisar" ? preferencias.reviewPanelWidth : preferencias.panelWidth;
  const alcaDoPainel = !maximizado && (
    <PanelResizeHandle
      side={ladoPainel}
      width={larguraDoPainel}
      onResize={(width) => setPreferencias((atual) => ({ ...atual, [painelAberto === "revisar" ? "reviewPanelWidth" : "panelWidth"]: width }))}
    />
  );
  const classeDoPainel = `workspace-side-panel${maximizado ? " workspace-side-panel--maximized" : ""}`;
  const estiloDoPainel = { width: maximizado ? undefined : `min(${larguraDoPainel}px, 100%)` };

  const painelDoTerminal = terminais.length > 0 && (
    <Box className={classeDoPainel} style={{ ...estiloDoPainel, display: terminalVisivel ? undefined : "none" }}>
      {terminais.map(({ chave, worktree }) => {
        const visivel = terminalVisivel && chave === chaveDoTerminal;
        return (
          <Box key={chave} h="100%" style={{ display: visivel ? undefined : "none" }}>
            <PainelTerminal
              visivel={visivel}
              worktreePath={worktree}
              commandRequest={visivel ? terminalCommandRequest : null}
              maximizado={maximizado}
              onAlternarMaximizado={alternarMaximizado}
              onFechar={fecharPainel}
              onEncerrar={() => { fecharPainel(); setTerminais((atual) => atual.filter((item) => item.chave !== chave)); }}
              onCommandSent={(id) => setTerminalCommandRequest((current) => current?.id === id ? null : current)}
            />
          </Box>
        );
      })}
      {alcaDoPainel}
    </Box>
  );

  const painel = !skillEditor && painelAberto && painelAberto !== "terminal" && (
    <Box className={classeDoPainel} style={estiloDoPainel}>
      <PainelLateral
        key={`${painelAberto}:${projetoAtual?.root ?? "sem-projeto"}`}
        titulo={titulosPainel[painelAberto]}
        ocultarCabecalho={painelAberto === "git"}
        onFechar={fecharPainel}
        maximizado={maximizado}
        onAlternarMaximizado={alternarMaximizado}
      >
        {painelAberto === "revisar" && projetoAtual && threadNaTela && (
          <PainelRevisar key={threadNaTela} projectRoot={projetoAtual.root} messageKey={chaveProjeto(projetoAtual.root)} threadId={threadNaTela} />
        )}
        {painelAberto === "ambiente" && projetoAtual && (
          <PainelAmbiente
            projectRoot={projetoAtual.root}
            repositorios={repositorios}
            reposDaConversa={reposUsados}
            onAbrirRepositorio={abrirRepositorio}
            jira={jira}
            onAbrirTickets={() => alternarPainel("tickets")}
            onAbrirModulos={() => { setInboxAtivo(false); if (!skillsAtivo) void abrirSkills(); }}
          />
        )}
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
          excluirTarefas(ids);
          setTarefaSelecionadaId((atual) => (atual && remover.has(atual) ? null : atual));
        }} onSelectTask={(task) => {
          setTarefaSelecionadaId(task.id);
        }} onLiberar={async () => {
          if (!liberacaoTarefas) return;
          await decidirPlano(true, "", liberacaoTarefas.approvalId, liberacaoTarefas.runId);
          concluirAprovacao(liberacaoTarefas.approvalId);
        }} />}
        {painelAberto === "tickets" && <PainelTickets jira={jira} onComecar={projetoAtual ? (ticket) => {
          setChatOnly(false);
          setThreadSelecionadaId(null);
          // Depois do render: o chat do projeto precisa estar montado para receber o texto.
          window.setTimeout(() => window.dispatchEvent(new CustomEvent("agork:chat-prefill", {
            detail: { prompt: `Vamos trabalhar no ticket ${ticket.key} do Jira: ${ticket.summary}\n${ticket.url}` },
          })), 0);
        } : undefined} />}
        {painelAberto === "git" && <PainelGit repoAlvo={repoDoPainel} maximizado={maximizado} onAlternarMaximizado={alternarMaximizado} onFechar={fecharPainel} initialRepo={gitInitialRepo} />}
        {painelAberto === "agents" && (
          <PainelAgentes
            runs={execucoesAgentes}
            tasks={quadroTarefas.tasks}
            onClearFinished={() => setExecucoesAgentes((atual) => atual.filter((item) => item.status === "running"))}
          />
        )}
      </PainelLateral>
      {alcaDoPainel}
    </Box>
  );

  const raizDosBotoes = !chatOnly && projetoAtual && projetoAtual.kind !== "google-drive" ? projetoAtual.root : null;
  const botoesDoChat = useMemo(() => raizDosBotoes && (
    <BotoesDoPainel projectRoot={raizDosBotoes} messageKey={chaveProjeto(raizDosBotoes)} threadId={null} aberto={painelAberto} onAlternar={alternarPainelEstavel} />
  ), [raizDosBotoes, painelAberto, alternarPainelEstavel]);
  const botoesDaThread = useMemo(() => raizDosBotoes && threadNaTela && (
    <BotoesDoPainel projectRoot={raizDosBotoes} messageKey={chaveProjeto(raizDosBotoes)} threadId={threadNaTela} aberto={painelAberto} onAlternar={alternarPainelEstavel} />
  ), [raizDosBotoes, threadNaTela, painelAberto, alternarPainelEstavel]);

  const propsSidebar = {
    projetos,
    qualityResults: quality.results,
    onOpenQuality: setQualityGateId,
    chats,
    chatAtualId,
    projetoAtual,
    threadsPorProjeto,
    reportArtifactProjectRoot: reportArtifactProject?.root ?? null,
    onAbrirReportArtifact: (projeto: ProjectInfo) => {
      sairDasTelas();
      setSkillEditor(null);
      setReportArtifactProject(projeto);
      void abrir(projeto);
    },
    showCompletedThreads: preferencias.showCompletedThreadsInSidebar,
    threadStatusPorId,
    threadSelecionadaId: threadNaTela,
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
    tickets: jira.conectado ? jira.tickets.length : null,
    onAbrirTickets: () => {
      sairDasTelas();
      alternarPainel("tickets");
    },
    onAbrirProjeto: (projeto: ProjectInfo) => {
      sairDasTelas();
      if (chatOnly) mudarModoChat(false);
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

  const onSpotlightVerifyQuality = useCallback(() => {
    if (projetoAtual) void abrir(projetoAtual).then(() => window.dispatchEvent(new Event("agork:open-quality")));
  }, [projetoAtual]);
  const onSpotlightViewQuality = useCallback(() => {
    if (!projetoAtual) return;
    const gate = acoesDeQualidade(quality.results).find(g => g.projectRoot === projetoAtual.root);
    if (gate) setQualityGateId(gate.fixGateId ?? gate.id);
    else void abrir(projetoAtual).then(() => window.dispatchEvent(new Event("agork:open-quality")));
  }, [projetoAtual, quality.results]);

  return (
    <I18nProvider language={preferencias.language}>
    <Suspense fallback={null}><ArtifactConversas /></Suspense>
    <ConfirmacaoProvider>
      <SudoPrompt />
    <UpdateModal
      opened={updateModalOpen}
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
          repositorios={repositorios}
          reposDaConversa={reposUsados}
          onAbrirRepositorio={abrirRepositorio}
          qualityResults={quality.results}
          onOpenQuality={setQualityGateId}
          onAbrirProjeto={(projeto) => void abrir(projeto)}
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
        <Box className={`app-content-frame${painelAberto && !skillEditor ? ` app-content-frame--panel-${ladoPainel}${maximizado ? " app-content-frame--maximized" : ""}${painelAberto === "terminal" || painelAberto === "revisar" || painelAberto === "git" || painelAberto === "tasks" ? " app-content-frame--terminal" : ""}` : ""}`} style={{ position: "relative", width: "100%", height: "100%", minWidth: 0, minHeight: 0 }}>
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
              {skillsSyncWarning && (
                <Alert className="agork-top-alert" color="yellow" variant="light" withCloseButton onClose={() => setSkillsSyncWarning(false)} mb="sm">
                  {traduzir(preferencias.language, "Não foi possível atualizar as skills padrão. As skills locais disponíveis foram preservadas. Verifique o acesso ao repositório em Módulos.")}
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
                  onApprove={(item, editedSteps) => void decidirItemInbox(item, true, "", editedSteps)}
                  onReject={(item, feedbackText) => void decidirItemInbox(item, false, feedbackText)}
                  onOpenInChat={(item) => {
                    setInboxAtivo(false);
                    const proj = projetos.find((p) => p.root === item.projectRoot);
                    if (proj) {
                      void abrirThreadDoProjeto(proj, item.threadId);
                    }
                  }}
                  onQualityAction={(item, action) => {
                    if (!item.gateId) return;
                    void (async () => {
                      const gate = await getQualityGate(item.gateId!);
                      if (!gate) throw new Error("Verificação não encontrada.");
                      if (action === "accept") {
                        const profile = await lerPerfil();
                        await acceptQualityGate(gate.id, profile.name);
                        return;
                      }
                      const project = projetosRef.current.find((p) => p.root === item.projectRoot);
                      if (!project) throw new Error("Projeto não encontrado.");
                      const cycle = gate.originRunId ? await getQualityFixCycle(gate.originRunId, gate.repoPath) : null;
                      if (cycle && ["review", "exhausted", "interrupted", "stopped"].includes(cycle.state)) {
                        await continueQualityFix(gate.id);
                        setInboxAtivo(false);
                        await abrirThreadDoProjeto(project, item.threadId);
                        return;
                      }
                      setInboxAtivo(false);
                      await abrirThreadDoProjeto(project, item.threadId);
                      const prompt = await montarPedidoDeCorrecao(gate);
                      window.dispatchEvent(new CustomEvent("agork:thread-send", { detail: {
                        threadId: item.threadId, text: prompt, direct: true, preserveDraft: true, qualityCorrection: "Quality Gate",
                      } }));
                    })().catch(setErro);
                  }}
                  onDelete={(id) => {
                    setInboxItems((atual) => atual.filter((i) => i.id !== id));
                    setInboxSelecionadoId((atual) => (atual === id ? null : atual));
                  }}
                />
              )}
              {reportArtifactProject && projetoAtual?.root === reportArtifactProject.root && !inboxAtivo && !workflowAtivo && !skillsAtivo && !skillEditor && (
                <Suspense fallback={null}>
                  <Box style={{ flex: 1, minHeight: 0, overflow: "hidden" }}>
                    <ArtifactsWorkspace
                      project={reportArtifactProject}
                      keepToolActivityInChat={preferencias.keepToolActivityInChat !== false}
                      qualityResults={quality.results}
                      threads={threadsPorProjeto[reportArtifactProject.root] ?? []}
                      messages={mensagensPorProjeto[reportArtifactProject.root] ?? []}
                      loaded={relatorioCompleto === reportArtifactProject.root}
                      onOpenThread={(id) => { sairDasTelas(); void abrirThreadDoProjeto(reportArtifactProject, id); }}
                      onOpenChat={() => { sairDasTelas(); setPainelAberto(null); setThreadSelecionadaId(null); setChatOnly(false); }}
                      onConnectGitHub={() => { setSettingsInitialSection("projects"); abrirSettings(); }}
                    />
                  </Box>
                </Suspense>
              )}
              <Box style={{ flex: 1, minHeight: 0, display: !threadNaTela && !reportArtifactProject && !inboxAtivo && !workflowAtivo && !skillsAtivo && !skillEditor ? "flex" : "none", flexDirection: "column" }}>
                <ChatCentralConectado
                  key="main-chat"
                  projetoAtual={chatOnly ? null : projetoAtual}
                  chatOnly={chatOnly}
                  chatId={chatOnly ? chatAtualId : null}
                  onUpdateOriginMessages={atualizarMensagensDeOrigem}
                  messageKey={chatOnly ? chaveChat(chatAtualId) : chaveProjeto(projetoAtual?.root)}
                  tasks={chatOnly ? undefined : quadroTarefas.tasks}
                  keepToolActivityInChat={preferencias.keepToolActivityInChat !== false}
                  acoesCabecalho={botoesDoChat}
                  branchAtual={chatOnly ? null : branchAtual}
                  onAbrirGit={chatOnly ? undefined : () => alternarPainel("git")}
                />
              </Box>
              {threadNaTela && (
                <Box style={{ flex: 1, minHeight: 0, display: "flex", flexDirection: "column" }}>
                  <ChatCentralConectado
                    key={`thread:${threadNaTela}`}
                    compact
                    threadViewId={threadNaTela}
                    messageKey={chatOnly ? chaveChat(chatAtualId) : chaveProjeto(projetoAtual?.root)}
                    externalRunning={threadStatusPorId[threadNaTela] === "running"}
                    projetoAtual={chatOnly ? null : projetoAtual}
                    chatOnly={chatOnly}
                    keepToolActivityInChat={preferencias.keepToolActivityInChat !== false}
                    acoesCabecalho={botoesDaThread}
                    onVoltarAoChat={voltarAoChat}
                    onRevisar={abrirRevisao}
                  />
                </Box>
              )}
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
          {painelDoTerminal}
        </Box>
        </Suspense>
      </AppShell.Main>

      <Suspense fallback={null}>
      <NovoProjetoModal aberto={novoAberto} onFechar={() => { fecharNovo(); setProjetoParaEditar(null); }} onCriado={aoCriar} projetoParaEditar={projetoParaEditar} />
      </Suspense>
      <Suspense fallback={null}>
      <InitialSetupWizard
        opened={setupInicial}
        rtkStatus={rtkStatus}
        onCheckRtk={verificarRtkNovamente}
        preferences={preferencias}
        onPreferencesChange={setPreferencias}
        onComplete={concluirSetupInicial}
      />
      </Suspense>
      <Suspense fallback={null}>
      <SettingsModal
        opened={settingsAberto}
        onClose={fecharSettings}
        editAgentId={agenteWorkflowParaEditar}
        onAgentEditHandled={() => setAgenteWorkflowParaEditar(null)}
        preferences={preferencias}
        onPreferencesChange={setPreferencias}
        projects={projetos.filter((project) => project.kind !== "google-drive")}
        onEditProject={(project) => {
          fecharSettings();
          editarConfiguracaoProjeto(project);
        }}
        onNewProject={() => {
          fecharSettings();
          abrirNovo();
        }}
        initialSection={settingsInitialSection}
      />
      </Suspense>
      <Suspense fallback={null}>
      <NovaSkillModal
        opened={novaSkillAberto}
        onClose={() => setNovaSkillAberto(false)}
        onCreated={editarSkill}
      />
      </Suspense>
    </AppShell>
    <Modal opened={Boolean(qualityGateId)} onClose={() => setQualityGateId(null)} title="Quality Gate" size="lg">
      {qualityGateId && <CartaoQualityGate ids={[qualityGateId]} showOpen={false} onOpen={() => {}}
        onAddGate={(id) => setQualityGateId(id)} onFix={(prompt, label, gate) => {
          const project = projetosRef.current.find((p) => p.root === gate.projectRoot);
          if (!project || !gate.threadId) return;
          setQualityGateId(null);
          void abrirThreadDoProjeto(project, gate.threadId).then(() => {
            window.dispatchEvent(new CustomEvent("agork:thread-send", { detail: {
              threadId: gate.threadId, text: prompt, direct: true, preserveDraft: true, qualityCorrection: label,
            } }));
          }).catch(setErro);
        }} />}
    </Modal>
    <GlobalSpotlight
      projetos={projetos}
      threadsPorProjeto={threadsPorProjeto}
      mensagensPorProjeto={mensagensPorProjeto}
      chats={chats}
      onCarregarHistorico={carregarHistoricoBusca}
      skills={skillsLista}
      onAbrirProjeto={onSpotlightAbrirProjeto}
      onAbrirThread={onSpotlightAbrirThread}
      onAbrirChat={onSpotlightAbrirChat}
      onAbrirSkill={onSpotlightAbrirSkill}
      onVerifyQuality={projetoAtual ? onSpotlightVerifyQuality : undefined}
      onViewQuality={projetoAtual ? onSpotlightViewQuality : undefined}
    />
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
  onVerifyQuality,
  onViewQuality,
  onCarregarHistorico,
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
  onVerifyQuality?: () => void;
  onViewQuality?: () => void;
  onCarregarHistorico: () => void;
}) {
  const t = useT();
  const grupos = useMemo<SpotlightActionGroupData[]>(() => {
  const grupos: SpotlightActionGroupData[] = [];
  if (onVerifyQuality && onViewQuality) grupos.push({ group: t("Quality Gate"), actions: [
    { id: "quality:verify", label: t("Verificar código do projeto"), onClick: onVerifyQuality },
    { id: "quality:failures", label: t("Ver falhas do Quality Gate"), onClick: onViewQuality },
  ] });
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
  }, [projetos, threadsPorProjeto, mensagensPorProjeto, chats, skills, t, onAbrirProjeto, onAbrirThread, onAbrirChat, onAbrirSkill, onVerifyQuality, onViewQuality]);
  return (
    <Spotlight
      actions={grupos}
      onQueryChange={query => { if (query.trim()) onCarregarHistorico(); }}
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
