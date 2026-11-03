import { lazy, Suspense, useEffect, useRef, useState, type Dispatch, type KeyboardEvent, type PointerEvent, type SetStateAction } from "react";
import { AppShell, Alert, Box, Button, Group, Modal, Text } from "@mantine/core";
import { useDisclosure } from "@mantine/hooks";
import { useMantineColorScheme } from "@mantine/core";
import { invoke } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";
import { listen } from "@tauri-apps/api/event";
import { abrirProjetoPorCaminho, listarProjetos, projetoAtual as buscarProjetoAtual, removerProjetoRecente } from "./api/project";
import { verificarRtk, type RtkStatus } from "./api/agents";
import { salvarPerfil, setupInicialPendente } from "./api/settings";
import { carregarHistoricoChat, salvarHistoricoChat } from "./api/chat";
import type { Profile, ProjectInfo, RunEvent, WorkflowTask } from "./api/types";
import { BarraLateral } from "./ui/BarraLateral";
import { Cabecalho, type PainelId } from "./ui/Cabecalho";
import { PainelLateral } from "./ui/PainelLateral";
import type { SkillSelection } from "./ui/SkillEditorWorkspace";
import { carregarMensagensProjeto, salvarMensagensProjeto, semImagensEmbutidas, type ChatMessage, type ChatSession } from "./ui/chat-types";
import { DEFAULT_PREFERENCES, type AppPreferences, type AppTheme } from "./ui/app-preferences";
import { I18nProvider, TextoDoErro, useT, type Language } from "./ui/i18n";
import "./ui/chat-central.css";

const PainelTerminal = lazy(() => import("./ui/PainelTerminal").then((module) => ({ default: module.PainelTerminal })));
const PainelExplorador = lazy(() => import("./ui/PainelExplorador").then((module) => ({ default: module.PainelExplorador })));
const PainelDocumento = lazy(() => import("./ui/PainelDocumento").then((module) => ({ default: module.PainelDocumento })));
const PainelWorkflow = lazy(() => import("./ui/PainelWorkflow").then((module) => ({ default: module.PainelWorkflow })));
const PainelTarefas = lazy(() => import("./ui/PainelTarefas").then((module) => ({ default: module.PainelTarefas })));
const PainelGit = lazy(() => import("./ui/PainelGit").then((module) => ({ default: module.PainelGit })));
const GoogleDocsPanel = lazy(() => import("./ui/GoogleDocsPanel").then((module) => ({ default: module.GoogleDocsPanel })));
const SkillEditorWorkspace = lazy(() => import("./ui/SkillEditorWorkspace").then((module) => ({ default: module.SkillEditorWorkspace })));
const NovoProjetoModal = lazy(() => import("./ui/NovoProjetoModal").then((module) => ({ default: module.NovoProjetoModal })));
const InitialSetupWizard = lazy(() => import("./ui/InitialSetupWizard").then((module) => ({ default: module.InitialSetupWizard })));
const SettingsModal = lazy(() => import("./ui/SettingsModal").then((module) => ({ default: module.SettingsModal })));
const ChatCentral = lazy(() => import("./ui/ChatCentral").then((module) => ({ default: module.ChatCentral })));

const MIN_SIDEBAR_WIDTH = 180;
const MAX_SIDEBAR_WIDTH = 480;
const MIN_PANEL_WIDTH = 280;
const MAX_PANEL_WIDTH = 1000;
const RELEASES_API = "https://api.github.com/repos/gilsonmontanhajr/agork/releases/latest";
const RELEASES_PAGE = "https://github.com/gilsonmontanhajr/agork/releases/latest";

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
    const requested = side === "left" ? event.clientX - bounds.left : bounds.right - event.clientX;
    onResize(Math.max(MIN_PANEL_WIDTH, Math.min(MAX_PANEL_WIDTH, bounds.width, requested)));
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
export default function App() {
  const [sidebarAberta, { toggle: alternarSidebar }] = useDisclosure(true);
  const [novoAberto, { open: abrirNovo, close: fecharNovo }] = useDisclosure(false);
  const [projetoParaEditar, setProjetoParaEditar] = useState<ProjectInfo | null>(null);
  const [settingsAberto, { open: abrirSettings, close: fecharSettingsModal }] = useDisclosure(false);
  const [settingsInitialSection, setSettingsInitialSection] = useState<"plugins" | undefined>();
  const [googleDrivePluginEnabled, setGoogleDrivePluginEnabled] = useState(false);
  // Agentes, papéis e ordem mudam nas configurações; o canvas recarrega quando ela fecha.
  const [versaoConfiguracoes, setVersaoConfiguracoes] = useState(0);
  const fecharSettings = () => {
    fecharSettingsModal();
    setSettingsInitialSection(undefined);
    setVersaoConfiguracoes((versao) => versao + 1);
  };
  const editarAgenteWorkflow = (agentId: string) => {
    setAgenteWorkflowParaEditar(agentId);
    abrirSettings();
  };
  const editarSkill = (skill: SkillSelection) => {
    fecharSettings();
    setSkillEditor(skill);
    setPainelAberto(null);
    setMaximizado(false);
  };
  const [projetos, setProjetos] = useState<ProjectInfo[]>([]);
  const [projetoAtual, setProjetoAtual] = useState<ProjectInfo | null>(null);
  const [chatOnly, setChatOnly] = useState(false);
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
  const [busca, setBusca] = useState("");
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
          documento: legacySide ?? DEFAULT_PREFERENCES.panelSides.documento,
          explorador: legacySide ?? DEFAULT_PREFERENCES.panelSides.explorador,
          workflow: legacySide ?? DEFAULT_PREFERENCES.panelSides.workflow,
          git: DEFAULT_PREFERENCES.panelSides.git,
          "google-docs": DEFAULT_PREFERENCES.panelSides["google-docs"],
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
  const [skillEditor, setSkillEditor] = useState<SkillSelection | null>(null);
  const [agenteWorkflowParaEditar, setAgenteWorkflowParaEditar] = useState<string | null>(null);
  const [arquivoAberto, setArquivoAberto] = useState<string | null>(null);
  const [terminalCommandRequest, setTerminalCommandRequest] = useState<TerminalCommandRequest | null>(null);
  const [rtkStatus, setRtkStatus] = useState<RtkStatus | null>(null);
  const [setupInicial, setSetupInicial] = useState(false);
  const [pedidoAcessoEditor, setPedidoAcessoEditor] = useState(false);
  const [pedidoAcessoPreferenciasEditor, setPedidoAcessoPreferenciasEditor] = useState(false);
  const [updateVersion, setUpdateVersion] = useState<string | null>(null);
  const [quadroTarefas, setQuadroTarefas] = useState<{ batchId: string | null; tasks: WorkflowTask[] }>({ batchId: null, tasks: [] });

  useEffect(() => {
    let cancelado = false;
    let parar: (() => void) | undefined;
    listen<RunEvent>("run-event", ({ payload }) => {
      if (payload.kind !== "task-update") return;
      setQuadroTarefas((atual) => {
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
        const existente = base.findIndex((item) => item.id === tarefa.id);
        const tasks = existente < 0 ? [...base, tarefa] : base.map((item, index) => index === existente ? tarefa : item);
        return { batchId: payload.batchId, tasks };
      });
    }).then((unlisten) => { if (cancelado) unlisten(); else parar = unlisten; }).catch(() => {});
    return () => { cancelado = true; parar?.(); };
  }, []);

  useEffect(() => {
    let cancelado = false;
    const verificar = async () => {
      try {
        const [instalada, response] = await Promise.all([
          getVersion(),
          fetch(RELEASES_API, { headers: { Accept: "application/vnd.github+json" } }),
        ]);
        if (!response.ok) return;
        const release = await response.json() as { tag_name?: unknown; draft?: unknown; prerelease?: unknown };
        if (cancelado || release.draft || release.prerelease || typeof release.tag_name !== "string") return;
        const remota = release.tag_name.replace(/^v/, "");
        // Releases são versionadas por execução (0.1.N); releases de outra linha não são compatíveis.
        if (!/^\d+\.\d+\.\d+$/.test(remota) || remota.split(".").slice(0, 2).join(".") !== instalada.split(".").slice(0, 2).join(".")) return;
        setUpdateVersion(compararVersoes(remota, instalada) > 0 ? remota : null);
      } catch {
        // Falhas de rede não devem afetar o uso do app.
      }
    };
    void verificar();
    const interval = window.setInterval(() => void verificar(), 6 * 60 * 60 * 1000);
    return () => { cancelado = true; window.clearInterval(interval); };
  }, []);

  useEffect(() => {
    let cancelado = false;
    const parar: (() => void)[] = [];
    void listen("editor-access-request", () => { if (!cancelado) setPedidoAcessoEditor(true); })
      .then((unlisten) => { if (cancelado) unlisten(); else parar.push(unlisten); });
    void listen("editor-settings-access-request", () => { if (!cancelado) setPedidoAcessoPreferenciasEditor(true); })
      .then((unlisten) => { if (cancelado) unlisten(); else parar.push(unlisten); });
    return () => { cancelado = true; parar.forEach((unlisten) => unlisten()); };
  }, []);

  const decidirAcessoEditor = async (permitir: boolean) => {
    try {
      await invoke("editor_bridge_set_consent", { allowed: permitir });
      setPedidoAcessoEditor(false);
    } catch (error) { setErro(error); }
  };

  const decidirAcessoPreferenciasEditor = async (permitir: boolean) => {
    try {
      await invoke("editor_bridge_set_settings_consent", { allowed: permitir });
      setPedidoAcessoPreferenciasEditor(false);
    } catch (error) { setErro(error); }
  };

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
    const historico = chats.map((chat) => ({ ...chat, messages: semImagensEmbutidas(chat.messages) }));
    try {
      localStorage.setItem("agork.chats", JSON.stringify(historico));
    } catch (falha) {
      console.warn("agork: não foi possível atualizar o cache local do histórico", falha);
    }
    if (temporizadorHistorico.current) clearTimeout(temporizadorHistorico.current);
    temporizadorHistorico.current = setTimeout(() => {
      salvarHistoricoEmFila.current = salvarHistoricoEmFila.current
        .catch(() => undefined)
        .then(() => salvarHistoricoChat(historico))
        .catch((failure) => {
          console.error("agork: não foi possível salvar o histórico de conversas no disco", failure);
          setErro({ code: "history.save_failed", params: {}, message: "Não foi possível salvar o histórico de conversas no disco." });
        });
    }, 400);
  }, [chats, historicoChatCarregado]);

  useEffect(() => {
    if (!historicoChatCarregado || !chatAtualId) return;
    const primeiraMensagem = mensagensChat.find((mensagem) => mensagem.role === "user")?.text.trim() ?? "";
    setChats((atual) => atual.map((chat) => chat.id === chatAtualId
      ? { ...chat, title: primeiraMensagem.slice(0, 52), messages: mensagensChat, updatedAt: Date.now() }
      : chat));
  }, [mensagensChat, chatAtualId, historicoChatCarregado]);

  const alternarPainel = (painel: PainelId) => {
    // O botão de topo seleciona o painel do split. Clicar no mesmo botão apenas
    // mantém o painel existente; só o botão Fechar do painel encerra o split.
    if (painelAberto === painel) return;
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
      setPainelAberto((atual) => atual === "thread" ? null : atual);
    };
    window.addEventListener("agork:thread-open", abrirThread);
    window.addEventListener("agork:thread-close", fecharThread);
    return () => {
      window.removeEventListener("agork:thread-open", abrirThread);
      window.removeEventListener("agork:thread-close", fecharThread);
    };
  }, []);

  const abrirArquivo = (caminho: string) => {
    setArquivoAberto(caminho);
    setPainelAberto("documento");
  };

  useEffect(() => {
    const abrirPlano = (event: Event) => {
      const caminho = (event as CustomEvent<string>).detail;
      if (typeof caminho !== "string") return;
      setArquivoAberto(caminho);
      setPainelAberto("documento");
    };
    window.addEventListener("agork:plan-open", abrirPlano);
    return () => window.removeEventListener("agork:plan-open", abrirPlano);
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
    documento: "Documento",
    explorador: "Explorador de arquivos",
    workflow: "Workflow",
    tasks: "Task list",
    git: "Git",
    "google-docs": "Google Docs",
    thread: "Thread",
  };
  const ladoPainel = painelAberto && painelAberto !== "thread" && painelAberto !== "tasks" ? preferencias.panelSides[painelAberto] : "right";

  const painel = !skillEditor && painelAberto && (
    <Box className={`workspace-side-panel${maximizado ? " workspace-side-panel--maximized" : ""}`} style={{ width: maximizado ? undefined : `min(${preferencias.panelWidth}px, 100%)` }}>
      <PainelLateral
        key={`${painelAberto}:${projetoAtual?.root ?? "sem-projeto"}`}
        titulo={titulosPainel[painelAberto]}
        onFechar={fecharPainel}
        maximizado={maximizado}
        onAlternarMaximizado={alternarMaximizado}
      >
        {painelAberto === "terminal" && <PainelTerminal commandRequest={terminalCommandRequest} onCommandSent={(id) => setTerminalCommandRequest((current) => current?.id === id ? null : current)} />}
        {painelAberto === "explorador" && (
          <PainelExplorador projetoAberto={projetoAtual !== null} onAbrirArquivo={abrirArquivo} />
        )}
        {painelAberto === "documento" && <PainelDocumento caminho={arquivoAberto} />}
        {painelAberto === "workflow" && <PainelWorkflow versao={versaoConfiguracoes} onEditAgent={editarAgenteWorkflow} />}
        {painelAberto === "tasks" && <PainelTarefas tasks={quadroTarefas.tasks} />}
        {painelAberto === "git" && <PainelGit />}
        {painelAberto === "google-docs" && <GoogleDocsPanel />}
        {painelAberto === "thread" && threadSelecionadaId && (() => {
          const mensagensAtuais = chatOnly ? mensagensChat : mensagensProjeto;
          const mensagensDaThread = mensagensAtuais.filter((message) => message.id === threadSelecionadaId || message.threadId === threadSelecionadaId);
          const atualizarThread = (atualizar: SetStateAction<ChatMessage[]>) => {
            const atualizarMensagens = chatOnly ? setMensagensChat : atualizarMensagensProjeto;
            atualizarMensagens((atuais) => {
              const outrasMensagens = atuais.filter((message) => message.id !== threadSelecionadaId && message.threadId !== threadSelecionadaId);
              const threadAtual = atuais.filter((message) => message.id === threadSelecionadaId || message.threadId === threadSelecionadaId);
              const threadAtualizada = typeof atualizar === "function" ? atualizar(threadAtual) : atualizar;
              return [...outrasMensagens, ...threadAtualizada];
            });
          };
          return <ChatCentral key={`thread:${threadSelecionadaId}`} compact threadViewId={threadSelecionadaId} projetoAtual={chatOnly ? null : projetoAtual} chatOnly={chatOnly} messages={mensagensDaThread} setMessages={atualizarThread} />;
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

  useEffect(() => {
    localStorage.setItem("agork.preferences", JSON.stringify(preferencias));
    void invoke("cache_editor_preferences", { preferences: preferencias }).catch(() => {});
    const theme = preferencias.theme as AppTheme;
    const colorScheme = theme === "default" ? "auto" : theme.endsWith("dark") || theme === "dark" || theme === "sublime-mariana" ? "dark" : "light";
    setColorScheme(colorScheme);
    document.documentElement.dataset.agorkTheme = theme;
    document.documentElement.style.setProperty("--agork-font-family", `\"${preferencias.appFont}\", sans-serif`);
    document.documentElement.style.setProperty("--agork-font-size", `${preferencias.appFontSize}px`);
    document.documentElement.style.setProperty("--agork-terminal-font", `\"${preferencias.terminalFont}\", monospace`);
    document.documentElement.style.setProperty("--agork-terminal-font-size", `${preferencias.terminalFontSize}px`);
    window.dispatchEvent(new Event("agork:preferences-updated"));
  }, [preferencias, setColorScheme]);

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
    const root = projetoAtual?.root;
    if (!root || projetoAtual?.kind === "google-drive") {
      setMensagensProjeto([]);
      setHistoricoProjetoCarregado(null);
      return;
    }
    let ativo = true;
    setHistoricoProjetoCarregado(null);
    carregarMensagensProjeto(root).then((messages) => {
      if (!ativo) return;
      setMensagensProjeto(messages);
      setHistoricoProjetoCarregado(root);
    }).catch((failure) => {
      if (!ativo) return;
      console.error("agork: não foi possível restaurar o histórico do projeto", failure);
      setMensagensProjeto([]);
      setHistoricoProjetoCarregado(root);
    });
    return () => { ativo = false; };
  }, [projetoAtual?.root, projetoAtual?.kind]);

  useEffect(() => {
    const root = projetoAtual?.root;
    if (!root || projetoAtual?.kind === "google-drive" || historicoProjetoCarregado !== root) return;
    salvarMensagensProjeto(root, mensagensProjeto).catch((failure) => {
      console.error("agork: não foi possível salvar o histórico do projeto", failure);
      setErro({ code: "history.save_failed", params: {}, message: "Não foi possível salvar as mensagens do projeto neste dispositivo." });
    });
  }, [mensagensProjeto, projetoAtual?.root, projetoAtual?.kind, historicoProjetoCarregado]);

  const atualizarMensagensProjeto: Dispatch<SetStateAction<ChatMessage[]>> = (update) => {
    if (!projetoAtual || projetoAtual.kind === "google-drive" || historicoProjetoCarregado !== projetoAtual.root) return;
    setMensagensProjeto(update);
  };

  const abrir = async (projeto: ProjectInfo) => {
    if (projeto.kind === "google-drive") {
      await ativarProjeto(projeto);
      setPainelAberto(null);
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
  };

  const ativarProjeto = async (projeto: ProjectInfo) => {
    setProjetoAtual(projeto);
    setArquivoAberto(null);
    setChatOnly(false);
    setErro(null);
    await recarregarProjetos();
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
    if (chatOnly) criarChat();
    else abrirNovoProjeto();
  };

  useEffect(() => {
    const criarProjeto = () => abrirNovoProjeto();
    window.addEventListener("agork:project-create", criarProjeto);
    return () => window.removeEventListener("agork:project-create", criarProjeto);
  }, []);

  useEffect(() => {
    const atualizarPluginDrive = (event: Event) => {
      const enabled = Boolean((event as CustomEvent<boolean>).detail);
      setGoogleDrivePluginEnabled(enabled);
      void recarregarProjetos();
      if (!enabled && painelAberto === "google-docs") setPainelAberto(null);
      if (!enabled && projetoAtual?.kind === "google-drive") {
        setProjetoAtual(null);
        setPainelAberto(null);
      }
    };
    const abrirConfiguracaoPlugins = () => {
      fecharNovo();
      setProjetoParaEditar(null);
      setSettingsInitialSection("plugins");
      abrirSettings();
    };
    const fecharConexaoDrive = () => {
      if (projetoAtual?.kind === "google-drive") setProjetoAtual(null);
      if (painelAberto === "google-docs") setPainelAberto(null);
    };
    window.addEventListener("agork:google-drive-plugin-changed", atualizarPluginDrive);
    window.addEventListener("agork:settings-plugins", abrirConfiguracaoPlugins);
    window.addEventListener("agork:google-drive-account-disconnected", fecharConexaoDrive);
    void invoke<{ enabled: boolean }>("google_docs_status").then((status) => setGoogleDrivePluginEnabled(status.enabled)).catch(() => {});
    return () => {
      window.removeEventListener("agork:google-drive-plugin-changed", atualizarPluginDrive);
      window.removeEventListener("agork:settings-plugins", abrirConfiguracaoPlugins);
      window.removeEventListener("agork:google-drive-account-disconnected", fecharConexaoDrive);
    };
  }, [projetoAtual?.kind, painelAberto]);

  return (
    <I18nProvider language={preferencias.language}>
    <AppShell
      layout="alt"
      header={{ height: 48 }}
      navbar={{
        width: preferencias.sidebarWidth,
        breakpoint: 0,
        collapsed: { desktop: !sidebarAberta || preferencias.sidebarSide !== "left", mobile: !sidebarAberta || preferencias.sidebarSide !== "left" },
      }}
      aside={{
        width: preferencias.sidebarWidth,
        breakpoint: 0,
        collapsed: { desktop: !sidebarAberta || preferencias.sidebarSide !== "right", mobile: !sidebarAberta || preferencias.sidebarSide !== "right" },
      }}
      data-agork-theme={preferencias.theme}
      style={{ fontFamily: "var(--agork-font-family)", fontSize: "var(--agork-font-size)" }}
    >
      <AppShell.Header>
        <Cabecalho
          sidebarAberta={sidebarAberta}
          onAlternarSidebar={alternarSidebar}
          projetoAtual={projetoAtual}
          projetos={projetos}
          googleDrivePluginEnabled={googleDrivePluginEnabled}
          modoChatAtivo={chatOnly}
          onAbrirProjeto={(projeto) => void abrir(projeto)}
          onEditarProjeto={editarConfiguracaoProjeto}
          painelAberto={painelAberto}
          onAlternarPainel={alternarPainel}
          onAbrirAtividade={() => window.dispatchEvent(new Event("agork:activity-open"))}
          updateVersion={updateVersion}
          updateUrl={updateVersion ? RELEASES_PAGE : null}
          taskCount={quadroTarefas.tasks.filter((task) => task.status === "pending" || task.status === "in-progress").length}
        />
      </AppShell.Header>

      <AppShell.Navbar p="md">
        <BarraLateral
          projetos={projetos}
          chats={chats}
          chatAtualId={chatAtualId}
          projetoAtual={projetoAtual}
          busca={busca}
          onBusca={setBusca}
          onMudarModo={mudarModoChat}
          onAdicionar={adicionarItem}
          modoChatAtivo={chatOnly}
          onAbrirProjeto={abrir}
          onAbrirChat={abrirChat}
          onExcluirChat={excluirChat}
          onExcluirProjeto={(projeto) => void excluirProjeto(projeto)}
          onConfiguracoes={abrirSettings}
        />
        <SidebarResizeHandle
          side="left"
          width={preferencias.sidebarWidth}
          onResize={(width) => setPreferencias((atual) => ({ ...atual, sidebarWidth: Math.min(MAX_SIDEBAR_WIDTH, Math.max(MIN_SIDEBAR_WIDTH, width)) }))}
        />
      </AppShell.Navbar>

      {preferencias.sidebarSide === "right" && (
        <AppShell.Aside p="md">
          <BarraLateral
            projetos={projetos}
            chats={chats}
            chatAtualId={chatAtualId}
            projetoAtual={projetoAtual}
            busca={busca}
            onBusca={setBusca}
            onMudarModo={mudarModoChat}
            onAdicionar={adicionarItem}
            modoChatAtivo={chatOnly}
            onAbrirProjeto={abrir}
            onAbrirChat={abrirChat}
            onExcluirChat={excluirChat}
            onExcluirProjeto={(projeto) => void excluirProjeto(projeto)}
            onConfiguracoes={abrirSettings}
          />
          <SidebarResizeHandle
            side="right"
            width={preferencias.sidebarWidth}
            onResize={(width) => setPreferencias((atual) => ({ ...atual, sidebarWidth: Math.min(MAX_SIDEBAR_WIDTH, Math.max(MIN_SIDEBAR_WIDTH, width)) }))}
          />
        </AppShell.Aside>
      )}

      <AppShell.Main pt={0} pb={0} style={{ position: "relative", height: "100dvh", minHeight: 0, overflow: "hidden" }}>
        <Suspense fallback={null}>
        <Box className={`app-content-frame${painelAberto && !skillEditor ? ` app-content-frame--panel-${ladoPainel}${maximizado ? " app-content-frame--maximized" : ""}` : ""}`} style={{ position: "relative", width: "100%", height: "100%", minWidth: 0, minHeight: 0 }}>
          <Box className={`workspace-main${painelAberto && !skillEditor && !maximizado ? " workspace-main--split" : ""}`} style={{
            minWidth: 0,
            height: "100%",
            display: "flex",
            flexDirection: "column",
            boxSizing: "border-box",
            padding: skillEditor
              ? "calc(var(--app-shell-header-offset, 48px) + var(--mantine-spacing-md)) var(--mantine-spacing-md) var(--mantine-spacing-md) 0"
              : "calc(var(--app-shell-header-offset, 48px) + var(--mantine-spacing-md)) 0 0",
          }}>
              {!maximizado && <>
              {erro !== null && (
                <Alert color="red" variant="light" withCloseButton onClose={() => setErro(null)} mb="sm">
                  <TextoDoErro erro={erro} />
                </Alert>
              )}
              {skillEditor ? (
                <SkillEditorWorkspace
                  key={skillEditor.path}
                  initialSkill={skillEditor}
                  onClose={() => setSkillEditor(null)}
                />
              ) : !chatOnly && projetoAtual?.kind === "google-drive" ? (
                <GoogleDocsPanel key={projetoAtual.root} />
              ) : (
                <ChatCentral
                  key={chatOnly ? chatAtualId ?? "chat" : projetoAtual?.root ?? "project"}
                  projetoAtual={chatOnly ? null : projetoAtual}
                  chatOnly={chatOnly}
                  messages={chatOnly ? mensagensChat : mensagensProjeto}
                  setMessages={chatOnly ? setMensagensChat : atualizarMensagensProjeto}
                />
              )}
              </>}
          </Box>
          {painel}
        </Box>
        </Suspense>
      </AppShell.Main>

      <Suspense fallback={null}>
      <NovoProjetoModal aberto={novoAberto} onFechar={() => { fecharNovo(); setProjetoParaEditar(null); }} onCriado={aoCriar} projetoParaEditar={projetoParaEditar} googleDrivePluginEnabled={googleDrivePluginEnabled} />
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
        onEditSkill={editarSkill}
        editAgentId={agenteWorkflowParaEditar}
        onAgentEditHandled={() => setAgenteWorkflowParaEditar(null)}
        preferences={preferencias}
        onPreferencesChange={setPreferencias}
        projects={projetos.filter((project) => project.kind !== "google-drive")}
        initialSection={settingsInitialSection}
      />
      </Suspense>
      <Modal opened={pedidoAcessoEditor} onClose={() => void decidirAcessoEditor(false)} title="Acesso do Agork Editor" centered>
        <Text size="sm" mb="md">O Agork Editor está solicitando acesso à lista de agentes e às preferências básicas do Agork (nome, avatar, tema e fontes) para oferecer assistência por IA e importar sua aparência. Os agentes serão executados em modo de planejamento no projeto selecionado pelo Editor; alterações em arquivos só serão aplicadas depois da aprovação no Editor.</Text>
        <Group justify="flex-end"><Button variant="default" onClick={() => void decidirAcessoEditor(false)}>Não permitir</Button><Button onClick={() => void decidirAcessoEditor(true)}>Permitir acesso</Button></Group>
      </Modal>
      <Modal opened={pedidoAcessoPreferenciasEditor} onClose={() => void decidirAcessoPreferenciasEditor(false)} title="Importar preferências do Agork" centered>
        <Text size="sm" mb="md">O Agork Editor solicita acesso ao nome, avatar, tema e fontes deste perfil para você importar essas preferências. Essa autorização é separada do acesso aos agentes e pode ser revogada ao desativar o plugin.</Text>
        <Group justify="flex-end"><Button variant="default" onClick={() => void decidirAcessoPreferenciasEditor(false)}>Não permitir</Button><Button onClick={() => void decidirAcessoPreferenciasEditor(true)}>Permitir importação</Button></Group>
      </Modal>
    </AppShell>
    </I18nProvider>
  );
}
