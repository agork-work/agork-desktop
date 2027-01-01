import { usePrepararPr } from "./use-preparar-pr";
import { LinkExterno } from "./LinkExterno";
import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ActionIcon, Alert, Badge, Box, Button, Divider, Group, Loader, Paper, ScrollArea, SegmentedControl, Select, Stack, Text, Tooltip } from "@mantine/core";
import { IconBook, IconCircleCheck, IconCircleDot, IconExternalLink, IconGitBranch, IconGitCommit, IconGitPullRequest, IconRefresh, IconTag, IconX } from "@tabler/icons-react";
import {
  carregarHistoricoRepositorio,
  carregarPainelGitHub,
  carregarStatusDoRepositorio,
  commitarAlteracoesGit,
  criarBranchGit,
  enviarPushGit,
  desconectarGitHubApp,
  listarSubRepositoriosGit,
  statusGitHubApp,
  type GitHistory,
  type GitHubAppStatus,
  type GitHubDashboard,
  type GitRepositoryStatus,
  type GitSubRepo,
} from "../api/git";
import { GitHubConnectModal } from "./GitHubConnectModal";
import { useLanguage, useT, useTextoDoErro } from "./i18n";
import { useConfirmar } from "./Confirmacao";

type IssueFilter = "open" | "closed" | "all";
type GitSectionTab = "pipelines" | "issues";

function pipelineStatusMeta(status: string, conclusion: string | null): { label: string; color: string } {
  const st = status.toLowerCase();
  const conc = (conclusion ?? "").toLowerCase();
  if (st === "in_progress") return { label: "Rodando", color: "blue" };
  if (st === "queued" || st === "waiting" || st === "pending" || st === "requested") {
    return { label: "Parado", color: "yellow" };
  }
  if (st === "completed") {
    if (conc === "success") return { label: "Sucesso", color: "green" };
    if (conc === "failure" || conc === "timed_out" || conc === "startup_failure" || conc === "action_required") {
      return { label: "Quebrado", color: "red" };
    }
    if (conc === "cancelled" || conc === "skipped") return { label: "Cancelado", color: "gray" };
    return { label: conc || "Concluído", color: "gray" };
  }
  return { label: status || "Parado", color: "gray" };
}

function formatDateTime(raw: string | null | undefined, language: string): string {
  if (!raw) return "—";
  const parsed = new Date(raw);
  if (Number.isNaN(parsed.getTime())) return raw;
  return parsed.toLocaleString(language, {
    day: "2-digit",
    month: "2-digit",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function PainelGit({ repoAlvo, maximizado: _maximizado, onAlternarMaximizado: _onAlternarMaximizado, onFechar, initialRepo, projectRoot }: {
  repoAlvo?: { path: string; seq: number } | null;
  maximizado: boolean;
  onAlternarMaximizado: () => void;
  onFechar: () => void;
  initialRepo?: string | null;
  projectRoot: string | null;
}) {
  const t = useT();
  const prQuality = usePrepararPr();
  const confirmar = useConfirmar();
  const idioma = useLanguage();
  const textoDoErro = useTextoDoErro();
  const [dashboard, setDashboard] = useState<GitHubDashboard | null>(null);
  const [repositoryStatus, setRepositoryStatus] = useState<GitRepositoryStatus | null>(null);
  const [history, setHistory] = useState<GitHistory | null>(null);
  const [subRepos, setSubRepos] = useState<GitSubRepo[]>([]);
  const [selectedSubRepo, setSelectedSubRepo] = useState<string>(repoAlvo?.path ?? initialRepo ?? ".");
  useEffect(() => { if (initialRepo) setSelectedSubRepo(initialRepo); }, [initialRepo]);
  const [sectionTab, setSectionTab] = useState<GitSectionTab>("pipelines");
  const [issueFilter, setIssueFilter] = useState<IssueFilter>("open");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [githubStatus, setGithubStatus] = useState<GitHubAppStatus | null>(null);
  const [githubModalOpened, setGithubModalOpened] = useState(false);
  const [gitActionBusy, setGitActionBusy] = useState(false);
  const [gitActionNotice, setGitActionNotice] = useState<string | null>(null);
  const [gitActionError, setGitActionError] = useState<string | null>(null);

  const handleCreateBranch = async () => {
    const name = window.prompt(t("Nome da nova branch em {repo}:", { repo: selectedSubRepo }));
    if (!name?.trim()) return;
    setGitActionBusy(true);
    setGitActionError(null);
    setGitActionNotice(null);
    try {
      const res = await criarBranchGit(name.trim(), selectedSubRepo);
      setGitActionNotice(res.message || `Branch '${name.trim()}' criada.`);
      await refreshAll(selectedSubRepo);
    } catch (e) {
      setGitActionError(e instanceof Error ? e.message : String(e));
    } finally {
      setGitActionBusy(false);
    }
  };

  const handleCommit = async () => {
    const message = window.prompt(t("Mensagem do commit de todas as alterações em {repo}:", { repo: selectedSubRepo }));
    if (!message?.trim()) return;
    setGitActionBusy(true);
    setGitActionError(null);
    setGitActionNotice(null);
    try {
      const res = await commitarAlteracoesGit(message.trim(), selectedSubRepo);
      setGitActionNotice(res.message || t("Commit criado com sucesso."));
      await refreshAll(selectedSubRepo);
    } catch (e) {
      setGitActionError(e instanceof Error ? e.message : String(e));
    } finally {
      setGitActionBusy(false);
    }
  };

  const handlePush = async () => {
    if (!(await confirmar({
      titulo: t("Enviar branch?"),
      texto: t("Enviar a branch {branch} do repositório {repo} para o remoto?", { branch: branchAtual, repo: selectedSubRepo }),
      acao: t("Push"),
    }))) return;
    setGitActionBusy(true);
    setGitActionError(null);
    setGitActionNotice(null);
    try {
      const res = await enviarPushGit(selectedSubRepo);
      setGitActionNotice(res.message || t("Push enviado para o remoto."));
      await refreshAll(selectedSubRepo);
    } catch (e) {
      setGitActionError(e instanceof Error ? e.message : String(e));
    } finally {
      setGitActionBusy(false);
    }
  };

  const refreshAll = useCallback(async (repoPath?: string) => {
    const targetPath = repoPath ?? selectedSubRepo;
    setLoading(true);
    setError(null);
    try {
      const [ghResult, statusResult, historyResult, subReposResult, ghStatusResult] = await Promise.allSettled([
        carregarPainelGitHub(targetPath),
        carregarStatusDoRepositorio(targetPath),
        carregarHistoricoRepositorio(targetPath),
        listarSubRepositoriosGit(),
        statusGitHubApp(),
      ]);
      if (ghStatusResult.status === "fulfilled") {
        setGithubStatus(ghStatusResult.value);
      }
      if (ghResult.status === "fulfilled") {
        setDashboard(ghResult.value);
      } else {
        setDashboard(null);
        setError(textoDoErro(ghResult.reason));
      }
      setRepositoryStatus(statusResult.status === "fulfilled" ? statusResult.value : null);
      if (statusResult.status === "fulfilled") window.dispatchEvent(new Event("agork:git-refreshed"));
      setHistory(historyResult.status === "fulfilled" ? historyResult.value : null);
      if (subReposResult.status === "fulfilled") {
        setSubRepos(subReposResult.value);
        // Raiz que só agrupa repositórios: mostra o primeiro em vez de um erro sobre a raiz.
        const encontrados = subReposResult.value;
        if (encontrados.length > 0 && !encontrados.some((repo) => repo.path === targetPath)) setSelectedSubRepo(encontrados[0].path);
      }
    } finally {
      setLoading(false);
    }
  }, [selectedSubRepo, textoDoErro]);

  useEffect(() => {
    void refreshAll();
  }, [refreshAll]);
  useEffect(() => {
    const refresh = () => { void refreshAll(); };
    window.addEventListener("agork:pull-request-created", refresh);
    return () => window.removeEventListener("agork:pull-request-created", refresh);
  }, [refreshAll]);

  useEffect(() => {
    if (repoAlvo) setSelectedSubRepo(repoAlvo.path);
  }, [repoAlvo]);

  const branchAtual = dashboard?.branch ?? repositoryStatus?.branch ?? "main";
  const repoName = dashboard?.repository.nameWithOwner ?? "org/repo";
  const repoUrl = dashboard?.repository.url ?? null;

  const openIssuesCount = useMemo(
    () => dashboard?.issues.filter((i) => i.state.toLowerCase() === "open").length ?? 0,
    [dashboard],
  );
  const runs = dashboard?.runs ?? [];
  const successfulPipelinesCount = useMemo(
    () => runs.filter((run) => run.status.toLowerCase() === "completed" && (run.conclusion ?? "").toLowerCase() === "success").length,
    [runs],
  );
  const commitsCount = dashboard?.commitsCount ?? history?.commits.length ?? 0;
  const openPrsCount = useMemo(
    () => dashboard?.pullRequests.filter((pr) => pr.state.toLowerCase() === "open").length ?? 0,
    [dashboard],
  );

  const currentBranchPr = useMemo(
    () => dashboard?.pullRequests.find((pr) => pr.state.toLowerCase() === "open" && pr.headRefName === branchAtual) ?? null,
    [dashboard, branchAtual],
  );

  const filteredIssues = useMemo(() => {
    const list = dashboard?.issues ?? [];
    if (issueFilter === "all") return list;
    return list.filter((issue) => issue.state.toLowerCase() === issueFilter);
  }, [dashboard, issueFilter]);

  const lastPushDate = dashboard?.repository.pushedAt ?? history?.commits[0]?.date ?? null;
  const language = dashboard?.repository.language ?? null;
  const tagLabel = dashboard?.repository.latestTag ?? branchAtual;

  const criarPrComIa = async () => {
    if (!projectRoot) return;
    const result = await prQuality.preparar(projectRoot, selectedSubRepo);
    if (result.action === "cancel") return;
    // Com vários repositórios, o agente precisa saber em qual abrir o PR.
    const alvo = selectedSubRepo === "." ? "" : ` do repositório na pasta \`${selectedSubRepo}\``;
    const prompt = `Crie um Pull Request no GitHub para a branch atual \`${branchAtual}\`${alvo} com título claro e resumo objetivo das alterações.`;
    const pedido = [result.action === "fix" ? "Corrija as verificações que falharam, execute-as novamente e então abra o PR." : "", prompt, result.summary, "Inclua a seção de verificações na descrição do PR, atualizando o resultado se executar novas verificações."].filter(Boolean).join("\n\n");
    window.dispatchEvent(new CustomEvent("agork:chat-prefill", { detail: { prompt: pedido } }));
  };

  return (
    <Stack h="100%" gap={0} style={{ minHeight: 0, background: "var(--mantine-color-body)" }}>
      {/* Topo: ícone + org/repo à esquerda | atualizar + fechar à direita */}
      <Box className="agork-top-header" data-tauri-drag-region p="md" pb="sm">
        <Group justify="space-between" align="center" wrap="nowrap" gap="xs">
          <Group gap={8} align="center" wrap="nowrap" miw={0}>
            <IconBook size={17} stroke={1.8} style={{ flexShrink: 0 }} />
            {repoUrl ? (
              <LinkExterno url={repoUrl}><Text component="span" size="sm" fw={600}>{repoName}</Text></LinkExterno>
            ) : (
              <Text size="sm" fw={600} truncate="end">{repoName}</Text>
            )}
          </Group>
          <Group gap={4} wrap="nowrap" style={{ flexShrink: 0 }}>
            <Tooltip label={t("Atualizar repositório")}>
              <ActionIcon variant="subtle" color="gray" size="sm" loading={loading} onClick={() => void refreshAll()} aria-label={t("Atualizar repositório")}>
                <IconRefresh size={15} />
              </ActionIcon>
            </Tooltip>
            <Tooltip label={t("Fechar")}>
              <ActionIcon variant="subtle" color="gray" size="sm" onClick={onFechar} aria-label={t("Fechar")}>
                <IconX size={15} />
              </ActionIcon>
            </Tooltip>
          </Group>
        </Group>

        {subRepos.length > 1 && (
          <Select
            size="xs"
            mt="xs"
            value={selectedSubRepo}
            onChange={(value) => {
              if (!value) return;
              setSelectedSubRepo(value);
              void refreshAll(value);
            }}
            data={subRepos.map((repo) => ({
              value: repo.path,
              label: `${repo.path === "." ? t("{name} (raiz)", { name: repo.name }) : repo.path}${repo.branch ? ` · ${repo.branch}` : ""}`,
            }))}
            allowDeselect={false}
            aria-label={t("Selecionar repositório do workspace")}
          />
        )}

        {/* Linha 2: linguagem, tag/branch e último push */}
        <Group gap={6} mt={8} wrap="wrap" align="center">
          {language && <Badge size="xs" variant="light" color="blue" radius="xl">{language}</Badge>}
          <Badge size="xs" variant="light" color="gray" radius="xl" leftSection={<IconTag size={10} />}>
            {tagLabel}
          </Badge>
          <Text size="xs" c="dimmed" style={{ fontVariantNumeric: "tabular-nums" }}>
            {t("Último push")}: {formatDateTime(lastPushDate, idioma)}
          </Text>
        </Group>

        {/* Linha 3: 4 cards de métricas */}
        <Box mt="sm" style={{ display: "grid", gridTemplateColumns: "repeat(4, minmax(0, 1fr))", gap: 6 }}>
          <Paper p="xs" radius="md" withBorder>
            <Stack gap={2} align="center">
              <Group gap={4} wrap="nowrap">
                <IconCircleDot size={13} color="var(--mantine-color-green-6)" />
                <Text size="xs" c="dimmed">Issues</Text>
              </Group>
              <Text size="md" fw={600} style={{ fontVariantNumeric: "tabular-nums" }}>{openIssuesCount}</Text>
            </Stack>
          </Paper>
          <Paper p="xs" radius="md" withBorder>
            <Stack gap={2} align="center">
              <Group gap={4} wrap="nowrap">
                <IconGitCommit size={13} color="var(--mantine-color-blue-6)" />
                <Text size="xs" c="dimmed">Commits</Text>
              </Group>
              <Text size="md" fw={600} style={{ fontVariantNumeric: "tabular-nums" }}>{commitsCount}</Text>
            </Stack>
          </Paper>
          <Paper p="xs" radius="md" withBorder>
            <Stack gap={2} align="center">
              <Group gap={4} wrap="nowrap">
                <IconGitPullRequest size={13} color="var(--mantine-color-grape-6)" />
                <Text size="xs" c="dimmed">PRs</Text>
              </Group>
              <Text size="md" fw={600} style={{ fontVariantNumeric: "tabular-nums" }}>{openPrsCount}</Text>
            </Stack>
          </Paper>
          <Tooltip label={t("Pipelines finalizados com sucesso")}>
            <Paper p="xs" radius="md" withBorder style={{ cursor: "pointer" }} onClick={() => setSectionTab("pipelines")}>
              <Stack gap={2} align="center">
                <Group gap={4} wrap="nowrap">
                  <IconCircleCheck size={13} color="var(--mantine-color-teal-6)" />
                  <Text size="xs" c="dimmed">Pipelines</Text>
                </Group>
                <Text size="md" fw={600} style={{ fontVariantNumeric: "tabular-nums" }}>{successfulPipelinesCount}</Text>
              </Stack>
            </Paper>
          </Tooltip>
        </Box>

        {/* Card grande de PR */}
        <Paper p="sm" radius="md" withBorder mt="sm" style={{ background: "var(--mantine-color-default)" }}>
          {currentBranchPr ? (
            <Stack gap={6}>
              <Group justify="space-between" wrap="nowrap">
                <Group gap={6} wrap="nowrap" miw={0}>
                  <IconGitPullRequest size={16} color="var(--mantine-color-green-6)" />
                  <Text size="sm" fw={600} truncate="end">{t("PR #{number} aberto", { number: currentBranchPr.number })}</Text>
                </Group>
                <LinkExterno url={currentBranchPr.url} ariaLabel={t("Abrir PR no GitHub")}>
                  <IconExternalLink size={14} />
                </LinkExterno>
              </Group>
              <Text size="xs" c="dimmed" lineClamp={2}>{currentBranchPr.title}</Text>
            </Stack>
          ) : (
            <Stack gap={8}>
              <Box>
                <Group gap={6} mb={2}>
                  <IconGitBranch size={15} color="var(--mantine-color-blue-6)" />
                  <Text size="sm" fw={600}>{t("Pronto para PR")}</Text>
                </Group>
                <Text size="xs" c="dimmed">
                  {t("Essa branch ainda não tem PR, crie um PR com IA")}
                </Text>
              </Box>
              <Button size="xs" radius="md" leftSection={<IconGitPullRequest size={14} />} loading={!!prQuality.progress} onClick={() => void criarPrComIa()}>
                {prQuality.progress ? t("Verificando · {done} de {total}", prQuality.progress) : t("Criar PR com IA")}
              </Button>
            </Stack>
          )}
          <Divider my="xs" />
          <Group gap={6} wrap="wrap">
            <Button size="compact-xs" variant="light" loading={gitActionBusy} onClick={() => void handleCreateBranch()}>
              {t("Criar branch")}
            </Button>
            <Button size="compact-xs" variant="light" loading={gitActionBusy} onClick={() => void handleCommit()}>
              {t("Commit")}
            </Button>
            <Button size="compact-xs" variant="light" loading={gitActionBusy} onClick={() => void handlePush()}>
              {t("Push")}
            </Button>
          </Group>
          {gitActionNotice && (
            <Alert mt="xs" color="green" variant="light" withCloseButton onClose={() => setGitActionNotice(null)}>
              {gitActionNotice}
            </Alert>
          )}
          {gitActionError && (
            <Alert mt="xs" color="red" variant="light" withCloseButton onClose={() => setGitActionError(null)}>
              {gitActionError}
            </Alert>
          )}
        </Paper>
      </Box>

      <Divider />

      {/* Seção de Pipelines / Issues */}
      <Box px="md" pt="sm" pb="xs">
        <Group justify="space-between" align="center" mb="xs" gap="xs">
          <SegmentedControl
            size="xs"
            radius="xl"
            value={sectionTab}
            onChange={(value) => setSectionTab(value as GitSectionTab)}
            data={[
              { value: "pipelines", label: t("Pipelines ({length})", { length: runs.length }) },
              { value: "issues", label: t("Issues ({length})", { length: (dashboard?.issues ?? []).length }) },
            ]}
          />
          {sectionTab === "issues" && (
            <SegmentedControl
              size="xs"
              radius="xl"
              value={issueFilter}
              onChange={(value) => setIssueFilter(value as IssueFilter)}
              data={[
                { label: t("open"), value: "open" },
                { label: t("closed"), value: "closed" },
                { label: t("all"), value: "all" },
              ]}
            />
          )}
        </Group>
      </Box>

      <ScrollArea flex={1} mih={0} px="md" pb="md" type="auto">
        {githubStatus?.errorKind && (
          <Alert color="orange" variant="light" mb="sm" title={t("GitHub (Cliente Agork)")}>
            <Text size="xs">{t(githubStatus.errorKind === "offline"
              ? "Sem conexão com o GitHub."
              : githubStatus.errorKind === "invalid_token"
                ? "Token do GitHub inválido ou expirado."
                : "GitHub temporariamente indisponível.")}</Text>
          </Alert>
        )}
        {!!dashboard?.errors?.length && (
          <Alert color="orange" variant="light" mb="sm" title={t("Falha ao carregar dados do GitHub.")}>
            <Stack gap={4}>
              {dashboard.errors.map((detail, index) => <Text key={index} size="xs">{detail}</Text>)}
            </Stack>
          </Alert>
        )}
        {error && (
          <Alert color="orange" variant="light" mb="sm" title={t("GitHub (Cliente Agork)")}>
            <Stack gap="xs">
              <Text size="xs">{error}</Text>
              <Group gap="xs">
                {error.includes("HTTP 403") ? (
                  <Button
                    size="compact-xs"
                    variant="light"
                    onClick={() => void invoke("open_external_url", { url: "https://github.com/settings/connections/applications/Ov23liHC7SVqJe2Yj18r" })}
                  >
                    {t("Autorizar organização no GitHub")}
                  </Button>
                ) : (
                  <Button
                    size="compact-xs"
                    variant="light"
                    onClick={() => setGithubModalOpened(true)}
                  >
                    {t("Conectar GitHub")}
                  </Button>
                )}
              </Group>
            </Stack>
          </Alert>
        )}
        {loading && !dashboard ? (
          <Group justify="center" py="xl">
            <Loader size="sm" />
          </Group>
        ) : sectionTab === "pipelines" ? (
          runs.length === 0 ? error || dashboard?.errors?.length ? null : (
            <Text size="xs" c="dimmed" ta="center" py="lg">
              {t("Nenhum pipeline encontrado neste repositório.")}
            </Text>
          ) : (
            <Stack gap="xs">
              {runs.map((run) => {
                const meta = pipelineStatusMeta(run.status, run.conclusion);
                const runKey = run.id ?? run.databaseId ?? run.url;
                const title = run.displayTitle || run.name || run.workflowName || "Workflow";
                const workflowLabel = run.name || run.workflowName;
                return (
                  <Paper key={runKey} p="xs" radius="md" withBorder>
                    <Stack gap={4}>
                      <Group justify="space-between" align="flex-start" wrap="nowrap" gap="xs">
                        <Text size="xs" fw={600} lineClamp={2} style={{ minWidth: 0 }}>
                          {title}
                        </Text>
                        <Group gap={4} wrap="nowrap">
                          <Badge size="xs" variant="light" color={meta.color}>
                            {t(meta.label)}
                          </Badge>
                          <LinkExterno url={run.url} ariaLabel={t("Abrir pipeline no GitHub")}><IconExternalLink size={12} /></LinkExterno>
                        </Group>
                      </Group>
                      <Group gap={6} wrap="wrap">
                        {workflowLabel && workflowLabel !== title && (
                          <Text size="xs" c="dimmed">{workflowLabel}</Text>
                        )}
                        {run.runNumber && (
                          <Text size="xs" c="dimmed" ff="monospace">#{run.runNumber}</Text>
                        )}
                        {run.headBranch && (
                          <Badge size="xs" variant="outline" color="gray" leftSection={<IconGitBranch size={10} />}>
                            {run.headBranch}
                          </Badge>
                        )}
                        {run.updatedAt && (
                          <Text size="xs" c="dimmed">{formatDateTime(run.updatedAt, idioma)}</Text>
                        )}
                      </Group>
                    </Stack>
                  </Paper>
                );
              })}
            </Stack>
          )
        ) : filteredIssues.length === 0 ? error || dashboard?.errors?.length ? null : (
          <Text size="xs" c="dimmed" ta="center" py="lg">
            {t("Nenhuma issue encontrada para o filtro selecionado.")}
          </Text>
        ) : (
          <Stack gap="xs">
            {filteredIssues.map((issue) => {
              const isOpen = issue.state.toLowerCase() === "open";
              return (
                <Paper key={issue.number} p="xs" radius="md" withBorder>
                  <Stack gap={4}>
                    <Group justify="space-between" align="flex-start" wrap="nowrap" gap="xs">
                      <Group gap={6} align="flex-start" wrap="nowrap" miw={0}>
                        <IconCircleDot
                          size={14}
                          color={isOpen ? "var(--mantine-color-green-6)" : "var(--mantine-color-grape-6)"}
                          style={{ marginTop: 2, flexShrink: 0 }}
                        />
                        <Text size="xs" fw={550} lineClamp={2}>
                          #{issue.number} {issue.title}
                        </Text>
                      </Group>
                      <LinkExterno url={issue.url} ariaLabel={t("Abrir issue #{number}", { number: issue.number })}><IconExternalLink size={13} /></LinkExterno>
                    </Group>
                    <Group gap={4} wrap="wrap">
                      {issue.labels.map((label) => (
                        <Badge key={label.name} size="xs" variant="light" color="gray" radius="xl">
                          {label.name}
                        </Badge>
                      ))}
                      {issue.author?.login && (
                        <Text size="xs" c="dimmed">@{issue.author.login}</Text>
                      )}
                    </Group>
                  </Stack>
                </Paper>
              );
            })}
          </Stack>
        )}
      </ScrollArea>
      {githubStatus?.connected && (
        <Group justify="space-between" align="center" px="md" py={6} style={{ borderTop: "1px solid var(--mantine-color-default-border)" }}>
          <Text size="xs" c="dimmed" truncate>
            GitHub: <strong>@{githubStatus.login}</strong>
          </Text>
          <Group gap={6} wrap="nowrap">
            <Button size="compact-xs" variant="subtle" onClick={() => setGithubModalOpened(true)}>
              {t("Trocar conta")}
            </Button>
            <Button
              size="compact-xs"
              variant="subtle"
              color="red"
              onClick={async () => {
                if (!(await confirmar({ titulo: t("Desconectar GitHub?"), texto: t("O Agork deixa de ver pull requests, issues e pipelines até você conectar de novo."), acao: t("Desconectar") }))) return;
                await desconectarGitHubApp();
                setGithubStatus(null);
                void refreshAll();
              }}
            >
              {t("Desconectar")}
            </Button>
          </Group>
        </Group>
      )}
      {prQuality.dialog}
      <GitHubConnectModal
        opened={githubModalOpened}
        onClose={() => setGithubModalOpened(false)}
        onConnected={(status) => {
          setGithubStatus(status);
          void refreshAll();
        }}
      />
    </Stack>
  );
}
