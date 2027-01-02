import { useCallback, useEffect, useMemo, useRef, useState, type ComponentProps, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  Alert,
  Badge,
  Box,
  Button,
  Group,
  Loader,
  Modal,
  Paper,
  Select,
  Stack,
  Text,
  Textarea,
  TextInput,
  Title,
  UnstyledButton,
} from "@mantine/core";
import { useElementSize } from "@mantine/hooks";
import {
  IconArrowLeft,
  IconFileCode,
  IconMessageCircle,
  IconPin,
  IconPlus,
  IconRefresh,
  IconSearch,
  IconTrash,
} from "@tabler/icons-react";
import { listarAgentes } from "../api/agents";
import {
  criarArtifact,
  excluirArtifact,
  lerHtmlArtifact,
  listarArtifacts,
  ouvirArtifacts,
  type ArtifactRecord,
} from "../api/artifacts";
import { cancelarExecucao } from "../api/run";
import { lerPadroesAgente } from "../api/settings";
import type { Agent } from "../api/types";
import { chaveArtifact, raizDaConversa } from "./artifact-conversa";
import {
  carregarConversaDoArtifact, enviarAoArtifact, esvaziarFilaDoArtifact, excluirConversaDoArtifact, repetirNoArtifact,
  useExecucaoDoArtifact,
} from "./ArtifactConversas";
import { montarPagina, temaDaPagina } from "./artifact-pagina";
import { ordenarPorUso, registrarAbertura, type UsoDosArtifacts } from "./artifact-uso";
import type { ConversaExterna } from "./ChatCentral";
import { ChatCentralConectado } from "./ChatCentralConectado";
import { useConfirmar } from "./Confirmacao";
import { useLanguage, useT, useTextoDoErro } from "./i18n";
import { ProjectReportDashboard } from "./ProjectReportDashboard";

type ArtifactsWorkspaceProps = ComponentProps<typeof ProjectReportDashboard> & { keepToolActivityInChat?: boolean };

const CHAVE_COLUNA = "agork.artifacts.chatOpen";

const CHAVE_USO = "agork.artifacts.usage";
/** Cards do topo além do Project report. */
const CARDS_EM_DESTAQUE = 4;

function lerUso(): UsoDosArtifacts {
  try {
    const uso: unknown = JSON.parse(localStorage.getItem(CHAVE_USO) ?? "{}");
    return uso && typeof uso === "object" ? uso as UsoDosArtifacts : {};
  } catch {
    return {};
  }
}
const gravarUso = (uso: UsoDosArtifacts) => localStorage.setItem(CHAVE_USO, JSON.stringify(uso));

const STARTER_EXAMPLES = [
  "Resumo semanal do projeto",
  "Situação dos PRs",
  "Decisões das conversas",
];

/** Agentes prontos e liberados no projeto, com o padrão do chat sugerido. */
function useAgentesDoProjeto(projectRoot: string) {
  const [agentes, setAgentes] = useState<Agent[]>([]);
  const [padrao, setPadrao] = useState<string | null>(null);
  useEffect(() => {
    let vivo = true;
    const carregar = () => void Promise.all([
      listarAgentes(),
      lerPadroesAgente().catch(() => null),
      invoke<string[] | null>("get_project_agent_selection", { projectRoot }).catch(() => null),
    ]).then(([todos, padroes, liberados]) => {
      if (!vivo) return;
      const prontos = todos.filter((agente) => agente.issues.length === 0 && (!liberados || liberados.includes(agente.id)));
      setAgentes(prontos);
      setPadrao((prontos.find((agente) => agente.id === padroes?.chatAgentId) ?? prontos[0])?.id ?? null);
    }).catch(console.error);
    carregar();
    window.addEventListener("agork:agents-updated", carregar);
    return () => { vivo = false; window.removeEventListener("agork:agents-updated", carregar); };
  }, [projectRoot]);
  return { agentes, padrao };
}

/** Página escrita pelo agente, isolada do app e com o tema atual. */
function PaginaDoArtifact({ titulo, html }: { titulo: string; html: string }) {
  const caixa = useRef<HTMLDivElement>(null);
  const [tema, setTema] = useState<string | null>(null);
  useEffect(() => {
    const ler = () => {
      if (!caixa.current) return;
      const estilo = getComputedStyle(caixa.current);
      const escuro = document.documentElement.getAttribute("data-mantine-color-scheme") === "dark";
      setTema(temaDaPagina((nome) => estilo.getPropertyValue(nome), escuro));
    };
    ler();
    const observador = new MutationObserver(ler);
    observador.observe(document.documentElement, { attributes: true });
    return () => observador.disconnect();
  }, []);
  return (
    <Box ref={caixa} style={{ flex: 1, minHeight: 0, display: "flex" }}>
      {tema !== null && (
        <iframe
          title={titulo}
          sandbox=""
          srcDoc={montarPagina(html, tema)}
          style={{ flex: 1, minWidth: 0, border: 0, display: "block" }}
        />
      )}
    </Box>
  );
}

/** Conteúdo real em miniatura, sem foco nem cliques. `largura` é a da tela simulada. */
function Miniatura({ largura, children }: { largura: number; children: ReactNode }) {
  const { ref, width } = useElementSize();
  const escala = width / largura;
  return (
    <Box ref={ref} aria-hidden="true" style={{ position: "relative", aspectRatio: "4 / 3", overflow: "hidden", background: "var(--mantine-color-body)" }}>
      {width > 0 && (
        <Box inert style={{
          position: "absolute", top: 0, left: 0, width: largura, height: largura * 0.75, display: "flex", flexDirection: "column",
          transform: `scale(${escala})`, transformOrigin: "top left", pointerEvents: "none", overflow: "hidden",
        }}>
          {children}
        </Box>
      )}
    </Box>
  );
}

function PreviaDoArtifact({ artifact }: { artifact: ArtifactRecord }) {
  const [html, setHtml] = useState<string | null>(null);
  const { id, currentVersion, hasContent } = artifact;
  useEffect(() => {
    if (!hasContent) { setHtml(null); return; }
    let vivo = true;
    lerHtmlArtifact(id).then((lido) => { if (vivo) setHtml(lido); }).catch(() => { if (vivo) setHtml(null); });
    return () => { vivo = false; };
  }, [id, currentVersion, hasContent]);
  return (
    <Miniatura largura={640}>
      {html !== null
        ? <PaginaDoArtifact titulo={artifact.title} html={html} />
        : <Stack align="center" justify="center" style={{ flex: 1 }}><IconFileCode size={96} stroke={1} color="var(--mantine-color-dimmed)" /></Stack>}
    </Miniatura>
  );
}

function EstadoDoArtifact({ item }: { item: ArtifactRecord }) {
  const t = useT();
  if (item.kind === "system") return <Badge size="xs" variant="light" color="teal" style={{ flexShrink: 0 }}>{t("Ao vivo")}</Badge>;
  if (item.generationRunId) return <Badge size="xs" variant="light" leftSection={<Loader size={8} />} style={{ flexShrink: 0 }}>{t("Gerando")}</Badge>;
  if (item.generationError) return <Badge size="xs" variant="light" color="red" style={{ flexShrink: 0 }}>{t("Falhou")}</Badge>;
  if (!item.hasContent) return <Badge size="xs" variant="light" color="yellow" style={{ flexShrink: 0 }}>{t("Sem conteúdo")}</Badge>;
  return <Badge size="xs" variant="light" color="gray" style={{ flexShrink: 0 }}>v{item.currentVersion}</Badge>;
}

export function ArtifactsWorkspace({
  project,
  threads,
  messages = [],
  qualityResults = [],
  loaded = true,
  onOpenThread,
  onOpenChat,
  onConnectGitHub,
  keepToolActivityInChat = true,
}: ArtifactsWorkspaceProps) {
  const t = useT();
  const language = useLanguage();
  const textoDoErro = useTextoDoErro();
  const confirmar = useConfirmar();
  const { agentes, padrao } = useAgentesDoProjeto(project.root);
  const [artifacts, setArtifacts] = useState<ArtifactRecord[]>([]);
  const [query, setQuery] = useState("");
  const [uso, setUso] = useState(lerUso);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [pagina, setPagina] = useState<{ chave: string; html: string } | null>(null);
  const [erro, setErro] = useState<unknown>(null);
  const [creating, setCreating] = useState(false);
  const [newTitle, setNewTitle] = useState("");
  const [newInstructions, setNewInstructions] = useState("");
  const [agenteEscolhido, setAgenteEscolhido] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [colunaAberta, setColunaAberta] = useState(() => localStorage.getItem(CHAVE_COLUNA) !== "false");
  const alternarColuna = () => {
    localStorage.setItem(CHAVE_COLUNA, String(!colunaAberta));
    setColunaAberta(!colunaAberta);
  };
  const [conversaPronta, setConversaPronta] = useState<string | null>(null);

  const selected = artifacts.find((item) => item.id === selectedId) ?? null;
  const execucaoLocal = useExecucaoDoArtifact(selected?.id);
  const execucao = execucaoLocal ?? selected?.generationRunId;
  const gerando = Boolean(execucao);
  const idsDosAgentes = new Set(agentes.map((agente) => agente.id));
  const agenteDoArtifact = selected?.agentId && idsDosAgentes.has(selected.agentId) ? selected.agentId : padrao;
  const opcoesDeAgente = agentes.map((agente) => ({ value: agente.id, label: agente.name }));

  const recarregar = useCallback(async () => {
    try {
      setArtifacts(await listarArtifacts(project.root));
    } catch (falha) {
      setErro(falha);
    }
  }, [project.root]);

  useEffect(() => {
    setSelectedId(null);
    setErro(null);
    setArtifacts([]);
    void recarregar();
  }, [recarregar]);

  useEffect(() => {
    let vivo = true;
    let parar: (() => void) | undefined;
    void ouvirArtifacts((evento) => {
      if (evento.kind === "finished") void recarregar();
    }).then((unlisten) => {
      if (!vivo) return unlisten();
      parar = unlisten;
      // A geração pode ter terminado antes de a escuta começar.
      void recarregar();
    }).catch(console.error);
    return () => { vivo = false; parar?.(); };
  }, [recarregar]);

  const chaveDaPagina = selected?.kind === "user" && selected.hasContent ? `${selected.id}:${selected.currentVersion}` : null;
  useEffect(() => {
    if (!chaveDaPagina || !selectedId) return;
    let vivo = true;
    lerHtmlArtifact(selectedId)
      .then((html) => { if (vivo) setPagina({ chave: chaveDaPagina, html }); })
      .catch((falha) => { if (vivo) setErro(falha); });
    return () => { vivo = false; };
  }, [chaveDaPagina, selectedId]);

  const artifactDaConversa = selected?.kind === "user" ? selected : null;
  const carregarConversa = useRef(artifactDaConversa);
  carregarConversa.current = artifactDaConversa;
  const idDaConversa = artifactDaConversa?.id;
  useEffect(() => {
    const artifact = carregarConversa.current;
    if (!artifact || artifact.id !== idDaConversa) return;
    let vivo = true;
    carregarConversaDoArtifact(artifact)
      .then(() => { if (vivo) setConversaPronta(artifact.id); })
      .catch((falha) => { if (vivo) setErro(falha); });
    return () => { vivo = false; };
  }, [idDaConversa]);

  const busca = query.trim().toLowerCase();
  const { destaques, lista } = useMemo(() => {
    if (busca) {
      return {
        destaques: [],
        lista: artifacts.filter((item) => item.title.toLowerCase().includes(busca) || item.description.toLowerCase().includes(busca)),
      };
    }
    const usados = ordenarPorUso(artifacts.filter((item) => item.kind === "user"), uso);
    return {
      destaques: [...artifacts.filter((item) => item.kind === "system"), ...usados.slice(0, CARDS_EM_DESTAQUE)],
      lista: usados.slice(CARDS_EM_DESTAQUE),
    };
  }, [artifacts, busca, uso]);

  const hasUserArtifacts = artifacts.some((item) => item.kind === "user");

  const abrirArtifact = (id: string | null) => {
    setErro(null);
    setAgenteEscolhido(null);
    setSelectedId(id);
    if (id) {
      const atual = registrarAbertura(lerUso(), id);
      gravarUso(atual);
      setUso(atual);
    }
  };

  const abrirModalNovo = (sugestao = "") => {
    setErro(null);
    setNewTitle(sugestao);
    setNewInstructions(sugestao);
    setAgenteEscolhido(null);
    setCreating(true);
  };

  const enviar = async (artifact: ArtifactRecord, params: Parameters<typeof enviarAoArtifact>[1]) => {
    setErro(null);
    // A falha de início fica na conversa e volta pela lista.
    await enviarAoArtifact(artifact, params).catch(setErro);
    await recarregar();
  };
  const criarPagina = (artifact: ArtifactRecord, agentId: string) =>
    enviar(artifact, { text: artifact.instructions || artifact.title, agentId, semMensagem: true });

  const acoesDaConversa: ConversaExterna = {
    placeholder: t("Peça uma alteração ou pergunte sobre a página…"),
    boasVindas: t("Peça alterações ou pergunte sobre a página. Use @ para escolher o agente."),
    onEnviar: ({ text, attachments, agentId }) => {
      if (!selected) return;
      const agente = agentId ?? agenteDoArtifact;
      if (agente) void enviar(selected, { text, attachments, agentId: agente });
      else setErro(new Error(t("Nenhum agente pronto neste projeto.")));
    },
    onParar: () => {
      if (!selected || !execucao) return;
      esvaziarFilaDoArtifact(selected.id);
      void cancelarExecucao(execucao).catch(setErro);
    },
    onRepetir: () => {
      if (selected && agenteDoArtifact) void repetirNoArtifact(selected, agenteDoArtifact).catch(setErro).then(recarregar);
    },
  };

  const agenteNovo = agenteEscolhido ?? padrao;
  const podeCriar = Boolean(newTitle.trim() && newInstructions.trim() && agenteNovo);
  const salvarNovoArtifact = async () => {
    if (!podeCriar || !agenteNovo) return;
    setSaving(true);
    try {
      const criado = await criarArtifact({
        projectRoot: project.root,
        title: newTitle.trim(),
        instructions: newInstructions.trim(),
      });
      setCreating(false);
      setAgenteEscolhido(null);
      setSelectedId(criado.id);
      await criarPagina(criado, agenteNovo);
    } catch (falha) {
      setErro(falha);
    } finally {
      setSaving(false);
    }
  };

  const removerSelecionado = async () => {
    if (!selected || selected.kind === "system") return;
    const ok = await confirmar({
      titulo: t("Excluir artifact?"),
      texto: t("\"{title}\" sai da lista deste projeto.", { title: selected.title }),
      acao: t("Excluir"),
    });
    if (!ok) return;
    try {
      await excluirArtifact(selected.id);
      const { [selected.id]: _, ...restante } = lerUso();
      gravarUso(restante);
      setUso(restante);
      await excluirConversaDoArtifact(selected.id);
      abrirArtifact(null);
    } catch (falha) {
      setErro(falha);
    }
    await recarregar();
  };

  const avisoDeErro = erro ? (
    <Alert color="red" variant="light" m="md" withCloseButton closeButtonLabel={t("Fechar")} onClose={() => setErro(null)}>
      {textoDoErro(erro)}
    </Alert>
  ) : null;

  if (selected) {
    const mostrarPagina = pagina && pagina.chave === chaveDaPagina;
    const temAvisos = gerando || Boolean(selected.generationError) || selected.changedFiles.length > 0;
    const avisosDaGeracao = temAvisos ? (
      <>
        {gerando && (
          <Group gap="sm" wrap="nowrap" role="status">
            <Loader size="xs" />
            <Stack gap={0} style={{ flex: 1, minWidth: 0 }}>
              <Text size="sm">{t(selected.hasContent ? "Atualizando a página" : "O agente está criando a página")}</Text>
              <Text size="xs" c="dimmed" lineClamp={2} style={{ overflowWrap: "anywhere" }}>
                {t("Você pode sair desta tela. O agente continua.")}
              </Text>
            </Stack>
            <Button size="compact-xs" variant="default" onClick={acoesDaConversa.onParar}>
              {t("Cancelar")}
            </Button>
          </Group>
        )}
        {!gerando && Boolean(selected.generationError) && (
          <Alert color="red" variant="light" title={t(selected.hasContent ? "A atualização não terminou" : "A página não foi criada")}>
            {textoDoErro(selected.generationError)}
          </Alert>
        )}
        {!gerando && selected.changedFiles.length > 0 && (
          <Alert color="yellow" variant="light" title={t("Arquivos do projeto mudaram durante a geração")}>
            {selected.changedFiles.slice(0, 5).join(", ")}
            {selected.changedFiles.length > 5 && ` +${selected.changedFiles.length - 5}`}
          </Alert>
        )}
      </>
    ) : null;
    return (
      <Stack gap={0} style={{ height: "100%", minHeight: 0 }}>
        <Group
          justify="space-between"
          px="md"
          py="xs"
          style={{ borderBottom: "1px solid var(--mantine-color-default-border)" }}
        >
          <Group gap="xs" wrap="nowrap" style={{ minWidth: 0 }}>
            <Button
              size="compact-xs"
              variant="subtle"
              leftSection={<IconArrowLeft size={14} />}
              onClick={() => abrirArtifact(null)}
            >
              Artifacts
            </Button>
            <Text size="sm" fw={600} truncate>
              {selected.title}
            </Text>
          </Group>
          {selected.kind === "user" && (
            <Group gap="xs">
              {selected.hasContent && !gerando && (
                <Button
                  size="compact-xs"
                  variant="subtle"
                  leftSection={<IconRefresh size={14} />}
                  disabled={!agenteDoArtifact}
                  onClick={() => {
                    if (agenteDoArtifact) void enviar(selected, {
                      text: t("Atualize os dados da página."), agentId: agenteDoArtifact, semMensagem: true,
                    });
                  }}
                >
                  {t("Atualizar")}
                </Button>
              )}
              <Button
                size="compact-xs"
                variant="subtle"
                color="red"
                leftSection={<IconTrash size={14} />}
                onClick={() => void removerSelecionado()}
              >
                {t("Excluir")}
              </Button>
              <Button
                size="compact-xs"
                variant={colunaAberta ? "light" : "subtle"}
                leftSection={<IconMessageCircle size={14} />}
                aria-expanded={colunaAberta}
                aria-controls="artifact-conversa"
                onClick={alternarColuna}
              >
                {t("Conversa")}
              </Button>
            </Group>
          )}
        </Group>
        {avisoDeErro}
        {selected.kind === "system" ? (
          <Box style={{ flex: 1, minHeight: 0, overflow: "auto" }}>
            <ProjectReportDashboard
              project={project}
              threads={threads}
              messages={messages}
              qualityResults={qualityResults}
              loaded={loaded}
              onOpenThread={onOpenThread}
              onOpenChat={onOpenChat}
              onConnectGitHub={onConnectGitHub}
            />
          </Box>
        ) : (
          <Box style={{ flex: 1, minHeight: 0, display: "flex" }}>
            <Stack gap={0} style={{ flex: 1, minWidth: 0 }}>
              {/* Com a conversa aberta, o andamento e as falhas aparecem nela. */}
              {!colunaAberta && Boolean(avisosDaGeracao) && <Stack gap="sm" p="md">{avisosDaGeracao}</Stack>}
              {selected.hasContent
                ? mostrarPagina && <PaginaDoArtifact titulo={selected.title} html={pagina.html} />
                : gerando
                  ? colunaAberta && (
                    <Stack align="center" justify="center" gap="sm" p="md" style={{ flex: 1 }}>
                      <Loader size="sm" />
                      <Text size="sm" c="dimmed" ta="center">{t("A página aparece aqui quando o agente terminar.")}</Text>
                    </Stack>
                  )
                  : (
                    <Stack align="center" justify="center" gap="sm" p="md" style={{ flex: 1 }}>
                      <Text size="sm">{t("Este artifact ainda não tem conteúdo.")}</Text>
                      <Button size="xs" disabled={!agenteDoArtifact} onClick={() => {
                        if (agenteDoArtifact) void criarPagina(selected, agenteDoArtifact);
                      }}>
                        {t("Gerar página")}
                      </Button>
                    </Stack>
                  )}
            </Stack>
            {colunaAberta && conversaPronta === selected.id && (
              <Box
                component="aside"
                id="artifact-conversa"
                aria-label={t("Conversa")}
                style={{ width: "clamp(320px, 34%, 440px)", flexShrink: 0, display: "flex", flexDirection: "column", minHeight: 0, borderLeft: "1px solid var(--mantine-color-default-border)" }}
              >
                <ChatCentralConectado
                  key={selected.id}
                  compact
                  chatOnly={false}
                  projetoAtual={project}
                  messageKey={chaveArtifact(selected.id)}
                  threadViewId={raizDaConversa(selected.id)}
                  externalRunning={gerando}
                  conversaExterna={acoesDaConversa}
                  keepToolActivityInChat={keepToolActivityInChat}
                />
              </Box>
            )}
          </Box>
        )}
      </Stack>
    );
  }

  return (
    <Stack gap="md" p="md" style={{ height: "100%", overflow: "auto" }}>
      <Group justify="space-between" wrap="wrap" gap="sm">
        <Title order={4}>Artifacts</Title>
        <Group gap="xs">
          <TextInput
            size="xs"
            placeholder={t("Buscar artifacts...")}
            leftSection={<IconSearch size={14} />}
            value={query}
            onChange={(e) => setQuery(e.currentTarget.value)}
            aria-label={t("Buscar artifacts")}
          />
          <Button
            size="xs"
            leftSection={<IconPlus size={14} />}
            onClick={() => abrirModalNovo()}
          >
            {t("Novo artifact")}
          </Button>
        </Group>
      </Group>

      {!creating && avisoDeErro}

      {destaques.length > 0 && (
        <Box style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(176px, 1fr))", gap: "var(--mantine-spacing-sm)", flexShrink: 0 }}>
          {destaques.map((item) => (
            <Paper key={item.id} withBorder radius="md" style={{ position: "relative", overflow: "hidden" }}>
              {item.kind === "system" ? (
                <Miniatura largura={900}>
                  <ProjectReportDashboard
                    project={project}
                    threads={threads}
                    messages={messages}
                    qualityResults={qualityResults}
                    loaded={loaded}
                    onOpenThread={onOpenThread}
                    onOpenChat={onOpenChat}
                    onConnectGitHub={onConnectGitHub}
                  />
                </Miniatura>
              ) : <PreviaDoArtifact artifact={item} />}
              <Stack gap={4} p="xs" style={{ borderTop: "1px solid var(--mantine-color-default-border)" }}>
                <Text size="sm" fw={600} truncate title={item.title}>{item.title}</Text>
                <Group justify="space-between" gap="xs" wrap="nowrap">
                  <Text size="xs" c="dimmed" truncate>
                    {item.kind === "system"
                      ? t("Dashboard do projeto")
                      : new Date(item.updatedAt * 1000).toLocaleDateString(language, { day: "numeric", month: "short" })}
                  </Text>
                  <EstadoDoArtifact item={item} />
                </Group>
              </Stack>
              {/* O botão cobre o card: a prévia tem controles próprios e não pode ficar dentro dele. */}
              <UnstyledButton aria-label={item.title} onClick={() => abrirArtifact(item.id)}
                style={{ position: "absolute", inset: 0, borderRadius: "inherit" }} />
            </Paper>
          ))}
        </Box>
      )}

      {lista.length > 0 && (
        <Stack gap="xs">
          {!busca && <Text size="sm" fw={600} mt="xs">{t("Outros artifacts")}</Text>}
          {lista.map((item) => (
            <Paper
              key={item.id}
              withBorder
              radius="md"
              p="sm"
              component="button"
              type="button"
              style={{ cursor: "pointer", textAlign: "left", font: "inherit", color: "inherit", flexShrink: 0 }}
              onClick={() => abrirArtifact(item.id)}
            >
              <Group justify="space-between" wrap="nowrap" gap="sm">
                <Group gap="xs" wrap="nowrap" style={{ minWidth: 0 }}>
                  {item.kind === "system" ? <IconPin size={16} aria-hidden="true" /> : <IconFileCode size={16} aria-hidden="true" />}
                  <Stack gap={2} style={{ minWidth: 0 }}>
                    <Text size="sm" fw={600} truncate>{item.title}</Text>
                    <Text size="xs" c="dimmed" truncate>
                      {item.kind === "system" ? t("Dashboard do projeto") : item.description || `v${item.currentVersion}`}
                    </Text>
                  </Stack>
                </Group>
                <EstadoDoArtifact item={item} />
              </Group>
            </Paper>
          ))}
        </Stack>
      )}
      {busca && lista.length === 0 && <Text size="sm" c="dimmed">{t("Nenhum artifact encontrado.")}</Text>}

      {!busca && !hasUserArtifacts && (
        <Paper withBorder radius="md" p="md">
          <Stack gap="xs">
            <Text size="sm" c="dimmed">
              {t("Crie páginas HTML sob medida com um agente e mantenha-as atualizadas no projeto.")}
            </Text>
            <Group gap="xs" wrap="wrap">
              {STARTER_EXAMPLES.map((example) => (
                <Button
                  key={example}
                  size="compact-xs"
                  variant="light"
                  onClick={() => abrirModalNovo(t(example))}
                >
                  {t(example)}
                </Button>
              ))}
            </Group>
          </Stack>
        </Paper>
      )}

      <Modal
        opened={creating}
        onClose={() => setCreating(false)}
        title={t("Novo artifact")}
        centered
      >
        <Stack gap="sm">
          <TextInput
            label={t("Título")}
            placeholder={t("Ex.: Resumo semanal de PRs")}
            value={newTitle}
            onChange={(e) => setNewTitle(e.currentTarget.value)}
            required
          />
          <Textarea
            label={t("O que este artifact deve mostrar")}
            placeholder={t("Ex.: PRs abertos e mesclados nos últimos 7 dias, por autor")}
            required
            autosize
            minRows={3}
            maxRows={10}
            value={newInstructions}
            onChange={(e) => setNewInstructions(e.currentTarget.value)}
          />
          <Select
            label={t("Agente")}
            description={t("Ele lê o projeto e escreve a página. Cada geração usa tokens.")}
            data={opcoesDeAgente}
            value={agenteNovo}
            onChange={setAgenteEscolhido}
            allowDeselect={false}
            disabled={agentes.length === 0}
            placeholder={agentes.length === 0 ? t("Nenhum agente pronto neste projeto.") : undefined}
            required
          />
          {Boolean(erro) && <Text size="sm" c="red" role="alert">{textoDoErro(erro)}</Text>}
          <Group justify="flex-end" gap="xs">
            <Button variant="subtle" onClick={() => setCreating(false)}>
              {t("Cancelar")}
            </Button>
            <Button loading={saving} disabled={!podeCriar} onClick={() => void salvarNovoArtifact()}>
              {t("Criar artifact")}
            </Button>
          </Group>
        </Stack>
      </Modal>
    </Stack>
  );
}
