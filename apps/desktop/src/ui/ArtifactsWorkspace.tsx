import { useCallback, useEffect, useMemo, useRef, useState, type ComponentProps } from "react";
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
} from "@mantine/core";
import {
  IconArrowLeft,
  IconFileCode,
  IconLayoutSidebarRight,
  IconPin,
  IconPlus,
  IconRefresh,
  IconSearch,
  IconSend,
  IconTrash,
} from "@tabler/icons-react";
import { listarAgentes } from "../api/agents";
import {
  criarArtifact,
  excluirArtifact,
  gerarArtifact,
  lerHtmlArtifact,
  listarArtifacts,
  ouvirArtifacts,
  type ArtifactRecord,
} from "../api/artifacts";
import { cancelarExecucao } from "../api/run";
import { lerPadroesAgente } from "../api/settings";
import type { Agent } from "../api/types";
import { montarPagina, temaDaPagina } from "./artifact-pagina";
import { useConfirmar } from "./Confirmacao";
import { useT, useTextoDoErro } from "./i18n";
import { ProjectReportDashboard } from "./ProjectReportDashboard";

type ArtifactsWorkspaceProps = ComponentProps<typeof ProjectReportDashboard>;

const CHAVE_COLUNA = "agork.artifacts.changesOpen";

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

export function ArtifactsWorkspace({
  project,
  threads,
  messages = [],
  qualityResults = [],
  loaded = true,
  onOpenThread,
  onOpenChat,
  onConnectGitHub,
}: ArtifactsWorkspaceProps) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const confirmar = useConfirmar();
  const { agentes, padrao } = useAgentesDoProjeto(project.root);
  const [artifacts, setArtifacts] = useState<ArtifactRecord[]>([]);
  const [query, setQuery] = useState("");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [pagina, setPagina] = useState<{ chave: string; html: string } | null>(null);
  const [andamento, setAndamento] = useState<Record<string, string>>({});
  const [erro, setErro] = useState<unknown>(null);
  const [creating, setCreating] = useState(false);
  const [newTitle, setNewTitle] = useState("");
  const [newInstructions, setNewInstructions] = useState("");
  const [agenteEscolhido, setAgenteEscolhido] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  // Pedido de alteração por artifact. Só some quando a versão nova fica pronta.
  const [alteracoes, setAlteracoes] = useState<Record<string, string>>({});
  const [colunaAberta, setColunaAberta] = useState(() => localStorage.getItem(CHAVE_COLUNA) !== "false");
  const alternarColuna = () => {
    localStorage.setItem(CHAVE_COLUNA, String(!colunaAberta));
    setColunaAberta(!colunaAberta);
  };
  const alteracaoEnviada = useRef<Record<string, number>>({});

  const selected = artifacts.find((item) => item.id === selectedId) ?? null;
  const gerando = Boolean(selected?.generationRunId);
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
      setAndamento((atual) => ({ ...atual, [evento.artifactId]: evento.kind === "progress" ? evento.text : "" }));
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

  useEffect(() => {
    for (const item of artifacts) {
      const enviada = alteracaoEnviada.current[item.id];
      if (enviada === undefined || item.generationRunId) continue;
      if (item.currentVersion > enviada) setAlteracoes((atual) => ({ ...atual, [item.id]: "" }));
      if (item.currentVersion > enviada || item.generationError) delete alteracaoEnviada.current[item.id];
    }
  }, [artifacts]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return artifacts;
    return artifacts.filter(
      (item) =>
        item.kind === "system" ||
        item.title.toLowerCase().includes(q) ||
        item.description.toLowerCase().includes(q)
    );
  }, [artifacts, query]);

  const hasUserArtifacts = artifacts.some((item) => item.kind === "user");

  const abrirArtifact = (id: string | null) => {
    setErro(null);
    setAgenteEscolhido(null);
    setSelectedId(id);
  };

  const abrirModalNovo = (sugestao = "") => {
    setErro(null);
    setNewTitle(sugestao);
    setNewInstructions(sugestao);
    setAgenteEscolhido(null);
    setCreating(true);
  };

  const gerar = async (id: string, agentId: string, alteracao?: string) => {
    setErro(null);
    setAndamento((atual) => ({ ...atual, [id]: "" }));
    // A falha de início fica registrada no artifact e volta pela lista.
    await gerarArtifact(id, agentId, alteracao).catch(console.error);
    await recarregar();
  };

  const alteracao = selected ? alteracoes[selected.id] ?? "" : "";
  const agenteDaAlteracao = agenteEscolhido ?? agenteDoArtifact;
  const podeAlterar = Boolean(alteracao.trim() && agenteDaAlteracao && !gerando);
  const pedirAlteracao = () => {
    if (!selected || !agenteDaAlteracao || !podeAlterar) return;
    alteracaoEnviada.current[selected.id] = selected.currentVersion;
    void gerar(selected.id, agenteDaAlteracao, alteracao.trim());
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
      await gerar(criado.id, agenteNovo);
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
                {andamento[selected.id] || t("Você pode sair desta tela. O agente continua.")}
              </Text>
            </Stack>
            <Button size="compact-xs" variant="default" onClick={() => {
              if (selected.generationRunId) void cancelarExecucao(selected.generationRunId).catch(setErro);
            }}>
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
                  disabled={!agenteDaAlteracao}
                  onClick={() => { if (agenteDaAlteracao) void gerar(selected.id, agenteDaAlteracao); }}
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
              {selected.hasContent && (
                <Button
                  size="compact-xs"
                  variant={colunaAberta ? "light" : "subtle"}
                  leftSection={<IconLayoutSidebarRight size={14} />}
                  aria-expanded={colunaAberta}
                  aria-controls="artifact-alteracoes"
                  onClick={alternarColuna}
                >
                  {t("Alterações")}
                </Button>
              )}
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
          <>
            {!(selected.hasContent && colunaAberta) && Boolean(avisosDaGeracao) && <Stack gap="sm" px="md" pt="md">{avisosDaGeracao}</Stack>}
            {!gerando && !selected.hasContent && (
              <Stack gap="sm" p="md" maw={560}>
                {!selected.generationError && <Text size="sm">{t("Este artifact ainda não tem conteúdo.")}</Text>}
                <Text size="sm" c="dimmed" style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>{selected.instructions || selected.title}</Text>
                <Group gap="xs" align="flex-end">
                  <Select
                    size="xs"
                    label={t("Agente")}
                    data={opcoesDeAgente}
                    value={agenteEscolhido ?? agenteDoArtifact}
                    onChange={setAgenteEscolhido}
                    allowDeselect={false}
                    nothingFoundMessage={t("Nenhum agente pronto neste projeto.")}
                  />
                  <Button
                    size="xs"
                    disabled={!(agenteEscolhido ?? agenteDoArtifact)}
                    onClick={() => {
                      const agente = agenteEscolhido ?? agenteDoArtifact;
                      if (agente) void gerar(selected.id, agente);
                    }}
                  >
                    {t(selected.generationError ? "Tentar novamente" : "Gerar página")}
                  </Button>
                </Group>
              </Stack>
            )}
            {selected.hasContent && (
              <Box style={{ flex: 1, minHeight: 0, display: "flex" }}>
                <Box style={{ flex: 1, minWidth: 0, display: "flex" }}>
                  {mostrarPagina && <PaginaDoArtifact titulo={selected.title} html={pagina.html} />}
                </Box>
                {colunaAberta && (
                  <Stack
                    component="aside"
                    id="artifact-alteracoes"
                    aria-label={t("Alterações")}
                    gap="md"
                    p="md"
                    w={300}
                    style={{ flexShrink: 0, overflow: "auto", borderLeft: "1px solid var(--mantine-color-default-border)" }}
                  >
                    <form onSubmit={(evento) => { evento.preventDefault(); pedirAlteracao(); }}>
                      <Stack gap="sm">
                        <Textarea
                          label={t("Pedir alterações ao agente")}
                          placeholder={t("Ex.: troque a tabela por um gráfico")}
                          autosize
                          minRows={5}
                          maxRows={14}
                          disabled={gerando}
                          value={alteracao}
                          onChange={(evento) => {
                            const texto = evento.currentTarget.value;
                            setAlteracoes((atual) => ({ ...atual, [selected.id]: texto }));
                          }}
                          onKeyDown={(evento) => {
                            if (evento.key !== "Enter" || evento.shiftKey || evento.nativeEvent.isComposing) return;
                            evento.preventDefault();
                            pedirAlteracao();
                          }}
                        />
                        <Select
                          label={t("Agente")}
                          data={opcoesDeAgente}
                          value={agenteDaAlteracao}
                          onChange={setAgenteEscolhido}
                          allowDeselect={false}
                          disabled={gerando || agentes.length === 0}
                          placeholder={agentes.length === 0 ? t("Nenhum agente pronto neste projeto.") : undefined}
                        />
                        <Button type="submit" leftSection={<IconSend size={14} />} disabled={!podeAlterar}>
                          {t("Enviar pedido")}
                        </Button>
                      </Stack>
                    </form>
                    {avisosDaGeracao}
                  </Stack>
                )}
              </Box>
            )}
          </>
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

      <Stack gap="xs">
        {filtered.map((item) => (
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
                {item.kind === "system" ? (
                  <IconPin size={16} aria-hidden="true" />
                ) : (
                  <IconFileCode size={16} aria-hidden="true" />
                )}
                <Stack gap={2} style={{ minWidth: 0 }}>
                  <Text size="sm" fw={600} truncate>
                    {item.title}
                  </Text>
                  <Text size="xs" c="dimmed" truncate>
                    {item.kind === "system"
                      ? t("Dashboard do projeto")
                      : item.description || `v${item.currentVersion}`}
                  </Text>
                </Stack>
              </Group>
              {item.kind === "system" ? (
                <Badge size="xs" variant="light" color="teal">
                  {t("Ao vivo")}
                </Badge>
              ) : item.generationRunId ? (
                <Badge size="xs" variant="light" leftSection={<Loader size={8} />}>
                  {t("Gerando")}
                </Badge>
              ) : item.generationError ? (
                <Badge size="xs" variant="light" color="red">
                  {t("Falhou")}
                </Badge>
              ) : !item.hasContent ? (
                <Badge size="xs" variant="light" color="yellow">
                  {t("Sem conteúdo")}
                </Badge>
              ) : (
                <Badge size="xs" variant="light" color="gray">
                  v{item.currentVersion}
                </Badge>
              )}
            </Group>
          </Paper>
        ))}
      </Stack>

      {!hasUserArtifacts && (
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
