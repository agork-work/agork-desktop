import { useEffect, useState, type Dispatch, type KeyboardEvent, type PointerEvent, type SetStateAction } from "react";
import { AppShell, Alert, Box } from "@mantine/core";
import { useDisclosure } from "@mantine/hooks";
import { useMantineColorScheme } from "@mantine/core";
import { abrirProjetoPorCaminho, listarProjetos, projetoAtual as buscarProjetoAtual, removerProjetoRecente } from "./api/project";
import { verificarRtk, type RtkStatus } from "./api/agents";
import { salvarPerfil, setupInicialPendente } from "./api/settings";
import type { Profile, ProjectInfo } from "./api/types";
import { BarraLateral } from "./ui/BarraLateral";
import { Cabecalho, type PainelId } from "./ui/Cabecalho";
import { PainelLateral } from "./ui/PainelLateral";
import { PainelTerminal } from "./ui/PainelTerminal";
import { PainelExplorador } from "./ui/PainelExplorador";
import { PainelDocumento } from "./ui/PainelDocumento";
import { PainelWorkflow } from "./ui/PainelWorkflow";
import { SkillEditorWorkspace, type SkillSelection } from "./ui/SkillEditorWorkspace";
import { NovoProjetoModal } from "./ui/NovoProjetoModal";
import { InitialSetupWizard } from "./ui/InitialSetupWizard";
import { ChatCentral } from "./ui/ChatCentral";
import { carregarMensagensProjeto, salvarMensagensProjeto, semImagensEmbutidas, type ChatMessage, type ChatSession } from "./ui/chat-types";
import { DEFAULT_PREFERENCES, SettingsModal, type AppPreferences, type AppTheme } from "./ui/SettingsModal";
import { I18nProvider, TextoDoErro, useT, type Language } from "./ui/i18n";
import "./ui/chat-central.css";

const MIN_SIDEBAR_WIDTH = 180;
const MAX_SIDEBAR_WIDTH = 480;
const MIN_PANEL_WIDTH = 280;
const MAX_PANEL_WIDTH = 1000;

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
  const [settingsAberto, { open: abrirSettings, close: fecharSettingsModal }] = useDisclosure(false);
  // Agentes, papéis e ordem mudam nas configurações; o canvas recarrega quando ela fecha.
  const [versaoConfiguracoes, setVersaoConfiguracoes] = useState(0);
  const fecharSettings = () => {
    fecharSettingsModal();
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
  const [skillEditor, setSkillEditor] = useState<SkillSelection | null>(null);
  const [agenteWorkflowParaEditar, setAgenteWorkflowParaEditar] = useState<string | null>(null);
  const [arquivoAberto, setArquivoAberto] = useState<string | null>(null);
  const [rtkStatus, setRtkStatus] = useState<RtkStatus | null>(null);
  const [setupInicial, setSetupInicial] = useState(false);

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

  // Um erro aqui, sem try, desmontava a tela inteira (ex.: cota do localStorage excedida).
  useEffect(() => {
    try {
      localStorage.setItem("agork.chats", JSON.stringify(chats.map((chat) => ({ ...chat, messages: semImagensEmbutidas(chat.messages) }))));
    } catch (falha) {
      console.error("agork: não foi possível salvar o histórico de conversas", falha);
      setErro({ code: "history.save_failed", params: {}, message: "Não foi possível salvar o histórico de conversas: o armazenamento está cheio. Exclua conversas antigas." });
    }
  }, [chats]);

  useEffect(() => {
    if (!chatAtualId) return;
    const primeiraMensagem = mensagensChat.find((mensagem) => mensagem.role === "user")?.text.trim() ?? "";
    setChats((atual) => atual.map((chat) => chat.id === chatAtualId
      ? { ...chat, title: primeiraMensagem.slice(0, 52), messages: mensagensChat, updatedAt: Date.now() }
      : chat));
  }, [mensagensChat, chatAtualId]);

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

  const titulosPainel: Record<PainelId, string> = {
    terminal: "Terminal",
    documento: "Documento",
    explorador: "Explorador de arquivos",
    workflow: "Workflow",
  };
  const ladoPainel = painelAberto ? preferencias.panelSides[painelAberto] : "right";

  const painel = !skillEditor && painelAberto && (
    <Box
      style={{
        position: "absolute",
        // O Main não tem padding no topo; o painel começa abaixo do cabeçalho fixo.
        top: "var(--app-shell-header-offset, 0px)",
        bottom: 0,
        [ladoPainel]: 0,
        width: maximizado ? "100%" : `min(${preferencias.panelWidth}px, 100%)`,
        zIndex: 5,
      }}
    >
      <PainelLateral
        key={`${painelAberto}:${projetoAtual?.root ?? "sem-projeto"}`}
        titulo={titulosPainel[painelAberto]}
        lado={ladoPainel}
        onFechar={fecharPainel}
      >
        {painelAberto === "terminal" && <PainelTerminal />}
        {painelAberto === "explorador" && (
          <PainelExplorador projetoAberto={projetoAtual !== null} onAbrirArquivo={abrirArquivo} />
        )}
        {painelAberto === "documento" && <PainelDocumento caminho={arquivoAberto} />}
        {painelAberto === "workflow" && <PainelWorkflow versao={versaoConfiguracoes} onEditAgent={editarAgenteWorkflow} />}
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
    if (!root) {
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
  }, [projetoAtual?.root]);

  useEffect(() => {
    const root = projetoAtual?.root;
    if (!root || historicoProjetoCarregado !== root) return;
    salvarMensagensProjeto(root, mensagensProjeto).catch((failure) => {
      console.error("agork: não foi possível salvar o histórico do projeto", failure);
      setErro({ code: "history.save_failed", params: {}, message: "Não foi possível salvar as mensagens do projeto neste dispositivo." });
    });
  }, [mensagensProjeto, projetoAtual?.root, historicoProjetoCarregado]);

  const atualizarMensagensProjeto: Dispatch<SetStateAction<ChatMessage[]>> = (update) => {
    if (!projetoAtual || historicoProjetoCarregado !== projetoAtual.root) return;
    setMensagensProjeto(update);
  };

  const abrir = async (projeto: ProjectInfo) => {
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
          onAbrirProjeto={(projeto) => void abrir(projeto)}
          painelAberto={painelAberto}
          onAlternarPainel={alternarPainel}
          maximizado={maximizado}
          onAlternarMaximizado={alternarMaximizado}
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

      <AppShell.Main pt={0} pb={0}>
        {/* Altura explícita: com o painel maximizado o chat sai e nada mais dá altura à caixa. */}
        <Box className="app-content-frame" style={{ position: "relative", width: "100%", height: "100dvh", minWidth: 0 }}>
          {!maximizado && (
            <Box style={{
              width: "100%",
              minWidth: 0,
              height: "100%",
              padding: skillEditor
                ? "calc(var(--app-shell-header-offset, 48px) + var(--mantine-spacing-md)) var(--mantine-spacing-md) var(--mantine-spacing-md) 0"
                : "var(--mantine-spacing-md) var(--mantine-spacing-md) var(--mantine-spacing-md) 0",
            }}>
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
              ) : (
                <ChatCentral
                  key={chatOnly ? chatAtualId ?? "chat" : projetoAtual?.root ?? "project"}
                  projetoAtual={chatOnly ? null : projetoAtual}
                  chatOnly={chatOnly}
                  messages={chatOnly ? mensagensChat : mensagensProjeto}
                  setMessages={chatOnly ? setMensagensChat : atualizarMensagensProjeto}
                />
              )}
            </Box>
          )}
          {painel}
        </Box>
      </AppShell.Main>

      <NovoProjetoModal aberto={novoAberto} onFechar={fecharNovo} onCriado={aoCriar} />
      <InitialSetupWizard
        opened={setupInicial}
        rtkStatus={rtkStatus}
        onCheckRtk={verificarRtkNovamente}
        preferences={preferencias}
        onPreferencesChange={setPreferencias}
        onComplete={concluirSetupInicial}
      />
      <SettingsModal
        opened={settingsAberto}
        onClose={fecharSettings}
        onEditSkill={editarSkill}
        editAgentId={agenteWorkflowParaEditar}
        onAgentEditHandled={() => setAgenteWorkflowParaEditar(null)}
        preferences={preferencias}
        onPreferencesChange={setPreferencias}
      />
    </AppShell>
    </I18nProvider>
  );
}
