import { useCallback, useEffect, useState } from "react";
import { Accordion, ActionIcon, Alert, Badge, Box, Button, Group, Loader, Modal, Paper, ScrollArea, SegmentedControl, Stack, Text, TextInput, Textarea, Tooltip } from "@mantine/core";
import { IconGitBranch, IconExternalLink, IconRefresh, IconTerminal2, IconUpload, IconGitCommit } from "@tabler/icons-react";
import {
  carregarHistoricoRepositorio,
  carregarPainelGitHub,
  carregarStatusDoRepositorio,
  commitarAlteracoesGit,
  criarBranchGit,
  enviarPushGit,
  type GitActionResult,
  type GitBranch,
  type GitCommit,
  type GitChange,
  type GitHistory,
  type GitHubDashboard,
  type GitHubIssue,
  type GitHubPullRequest,
  type GitHubRun,
  type GitRepositoryStatus,
} from "../api/git";
import { useT, useTextoDoErro } from "./i18n";

type GitTab = "changes" | "history" | "pullRequests" | "issues" | "pipelines";
type GitDialog = "branch" | "commit" | "push" | null;

export function PainelGit() {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const [dashboard, setDashboard] = useState<GitHubDashboard | null>(null);
  const [repositoryStatus, setRepositoryStatus] = useState<GitRepositoryStatus | null>(null);
  const [history, setHistory] = useState<GitHistory | null>(null);
  const [tab, setTab] = useState<GitTab>("changes");
  const [loading, setLoading] = useState(false);
  const [statusLoading, setStatusLoading] = useState(false);
  const [historyLoading, setHistoryLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [statusError, setStatusError] = useState<string | null>(null);
  const [historyError, setHistoryError] = useState<string | null>(null);
  const [dialog, setDialog] = useState<GitDialog>(null);
  const [branchName, setBranchName] = useState("");
  const [commitMessage, setCommitMessage] = useState("");
  const [actionBusy, setActionBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [actionMessage, setActionMessage] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      setDashboard(await carregarPainelGitHub());
    } catch (cause) {
      setError(textoDoErro(cause));
    } finally {
      setLoading(false);
    }
  }, [textoDoErro]);

  const refreshStatus = useCallback(async () => {
    setStatusLoading(true);
    setStatusError(null);
    try {
      setRepositoryStatus(await carregarStatusDoRepositorio());
    } catch (cause) {
      setStatusError(textoDoErro(cause));
    } finally {
      setStatusLoading(false);
    }
  }, [textoDoErro]);

  const refreshHistory = useCallback(async () => {
    setHistoryLoading(true);
    setHistoryError(null);
    try {
      setHistory(await carregarHistoricoRepositorio());
    } catch (cause) {
      setHistoryError(textoDoErro(cause));
    } finally {
      setHistoryLoading(false);
    }
  }, [textoDoErro]);

  const hasActiveRun = dashboard?.runs.some((run) => run.status !== "completed") ?? false;
  useEffect(() => {
    void refresh();
    void refreshStatus();
    void refreshHistory();
  }, [refresh, refreshStatus, refreshHistory]);
  useEffect(() => {
    const interval = window.setInterval(() => {
      void refresh();
      void refreshStatus();
      void refreshHistory();
    }, hasActiveRun ? 15_000 : 60_000);
    return () => window.clearInterval(interval);
  }, [hasActiveRun, refresh, refreshStatus, refreshHistory]);

  const runAction = async (action: () => Promise<GitActionResult>) => {
    setActionBusy(true);
    setActionError(null);
    setActionMessage(null);
    try {
      const result = await action();
      setRepositoryStatus(result.status);
      void refreshHistory();
      setActionMessage(result.message || t("Git operation completed."));
      setDialog(null);
      setBranchName("");
      setCommitMessage("");
      if (tab !== "changes") await refresh();
    } catch (cause) {
      setActionError(textoDoErro(cause));
    } finally {
      setActionBusy(false);
    }
  };

  return (
    <Stack gap={0} h="100%" style={{ minHeight: 0 }}>
      <Group justify="space-between" wrap="nowrap" p="sm" style={{ borderBottom: "1px solid var(--mantine-color-default-border)" }}>
        <Stack gap={0} style={{ minWidth: 0 }}>
          <Text size="sm" fw={600} truncate>{dashboard?.repository.nameWithOwner ?? repositoryStatus?.branch ?? t("GitHub")}</Text>
          <Text size="xs" c="dimmed">{repositoryStatus ? t("Current branch: {branch}", { branch: repositoryStatus.branch || t("Detached HEAD") }) : t("Local changes, issues and Actions runs")}</Text>
        </Stack>
        <Tooltip label={t("Refresh Git data")}>
          <ActionIcon variant="subtle" aria-label={t("Refresh Git data")} loading={loading || statusLoading || historyLoading} onClick={() => { void refresh(); void refreshStatus(); void refreshHistory(); }}>
            <IconRefresh size={16} />
          </ActionIcon>
        </Tooltip>
      </Group>

      <Stack gap="xs" p="sm" style={{ flex: 1, minHeight: 0 }}>
        <Group justify="space-between" gap="xs" wrap="nowrap">
          <SegmentedControl
            fullWidth
            value={tab}
            onChange={(value) => setTab(value as GitTab)}
            data={[
              { label: `${t("Changes")} (${repositoryStatus?.changes.length ?? 0})`, value: "changes" },
              { label: t("History"), value: "history" },
              { label: t("PRs"), value: "pullRequests" },
              { label: `${t("Issues")} (${dashboard?.issues.length ?? "–"})`, value: "issues" },
              { label: t("Runs"), value: "pipelines" },
            ]}
          />
          {tab !== "changes" && dashboard && <Tooltip label={t("Open repository on GitHub")}><ActionIcon variant="subtle" aria-label={t("Open repository on GitHub")} onClick={() => executarNoTerminal("gh repo view --web")}><IconExternalLink size={16} /></ActionIcon></Tooltip>}
        </Group>

        {actionMessage && <Alert color="green" variant="light" withCloseButton onClose={() => setActionMessage(null)}>{actionMessage}</Alert>}
        {actionError && <Alert color="red" variant="light" withCloseButton onClose={() => setActionError(null)}>{actionError}</Alert>}

        {tab === "changes" && (
          <Stack gap="xs" style={{ flex: 1, minHeight: 0 }}>
            <Group justify="space-between" gap="xs" wrap="nowrap">
              <Group gap="xs" wrap="nowrap">
                <Badge variant="light" color="blue" leftSection={<IconGitBranch size={12} />}>{repositoryStatus?.branch || t("Detached HEAD")}</Badge>
                {repositoryStatus && <Text size="xs" c="dimmed">{repositoryStatus.changes.length ? t("{count} changed files", { count: repositoryStatus.changes.length }) : t("Working tree clean")}</Text>}
              </Group>
              <Group gap={4} wrap="nowrap">
                <Tooltip label={t("Create a branch before making changes") }>
                  <ActionIcon variant="subtle" aria-label={t("Create branch")} onClick={() => { setActionError(null); setDialog("branch"); }}><IconGitBranch size={16} /></ActionIcon>
                </Tooltip>
                <Tooltip label={t("Commit all changed and untracked files")}>
                  <ActionIcon variant="subtle" aria-label={t("Commit changes")} disabled={!repositoryStatus?.changes.length} onClick={() => { setActionError(null); setDialog("commit"); }}><IconGitCommit size={16} /></ActionIcon>
                </Tooltip>
                <Tooltip label={t("Push the current branch to its remote")}>
                  <ActionIcon variant="subtle" aria-label={t("Push branch")} disabled={!repositoryStatus?.branch} onClick={() => { setActionError(null); setDialog("push"); }}><IconUpload size={16} /></ActionIcon>
                </Tooltip>
              </Group>
            </Group>
            {statusError && <Paper withBorder p="sm" radius="md"><Stack gap="xs"><Text size="sm" c="red">{statusError}</Text><Text size="xs" c="dimmed">{t("Open a Git repository to inspect changes and use branch actions.")}</Text><Button size="xs" variant="default" onClick={() => void refreshStatus()} loading={statusLoading}>{t("Try again")}</Button></Stack></Paper>}
            {statusLoading && !repositoryStatus && <Group justify="center" py="xl"><Loader size="sm" /><Text size="sm" c="dimmed">{t("Loading local changes…")}</Text></Group>}
            {repositoryStatus && (repositoryStatus.changes.length ? (
              <ScrollArea type="auto" style={{ flex: 1, minHeight: 0 }}>
                <Accordion variant="separated" radius="md" multiple>
                  {repositoryStatus.changes.map((change) => <ChangeRow key={change.path} change={change} />)}
                </Accordion>
              </ScrollArea>
            ) : <Text size="sm" c="dimmed" ta="center" py="xl">{t("Working tree clean")}</Text>)}
          </Stack>
        )}

        {tab === "issues" && (
          <RemoteList loading={loading} error={error} hasData={dashboard !== null} onRetry={() => void refresh()}>
            {dashboard ? dashboard.issues.length ? dashboard.issues.map((issue) => <IssueRow key={issue.number} issue={issue} />) : <Text size="sm" c="dimmed" ta="center" py="xl">{t("No issues found.")}</Text> : null}
          </RemoteList>
        )}
        {tab === "pullRequests" && (
          <RemoteList loading={loading} error={error} hasData={dashboard !== null} onRetry={() => void refresh()}>
            {dashboard ? dashboard.pullRequests.length ? dashboard.pullRequests.map((pullRequest) => <PullRequestRow key={pullRequest.number} pullRequest={pullRequest} />) : <Text size="sm" c="dimmed" ta="center" py="xl">{t("No pull requests found.")}</Text> : null}
          </RemoteList>
        )}
        {tab === "history" && (
          <RemoteList loading={historyLoading} error={historyError} hasData={history !== null} onRetry={() => void refreshHistory()} helpText={t("Check that Git is installed and the project is a Git repository.")}>
            {history && <HistoryView history={history} />}
          </RemoteList>
        )}
        {tab === "pipelines" && (
          <RemoteList loading={loading} error={error} hasData={dashboard !== null} onRetry={() => void refresh()}>
            {dashboard ? dashboard.runs.length ? dashboard.runs.map((run) => <RunRow key={run.databaseId} run={run} />) : <Text size="sm" c="dimmed" ta="center" py="xl">{t("No workflow runs found.")}</Text> : null}
          </RemoteList>
        )}
      </Stack>

      <Modal opened={dialog === "branch"} onClose={() => !actionBusy && setDialog(null)} title={t("Create branch")} centered>
        <Stack gap="md">
          <TextInput label={t("Branch name")} placeholder="feature/my-change" value={branchName} onChange={(event) => setBranchName(event.currentTarget.value)} data-autofocus />
          {actionError && <Alert color="red" variant="light">{actionError}</Alert>}
          <Group justify="flex-end"><Button variant="default" onClick={() => setDialog(null)} disabled={actionBusy}>{t("Cancel")}</Button><Button leftSection={<IconGitBranch size={14} />} onClick={() => void runAction(() => criarBranchGit(branchName))} loading={actionBusy} disabled={!branchName.trim()}>{t("Create branch")}</Button></Group>
        </Stack>
      </Modal>
      <Modal opened={dialog === "commit"} onClose={() => !actionBusy && setDialog(null)} title={t("Commit changes")} centered>
        <Stack gap="md">
          <Text size="sm" c="dimmed">{t("This stages and commits all modified, deleted, and untracked files in the repository.")}</Text>
          <Textarea label={t("Commit message")} value={commitMessage} onChange={(event) => setCommitMessage(event.currentTarget.value)} minRows={3} autosize data-autofocus />
          {actionError && <Alert color="red" variant="light">{actionError}</Alert>}
          <Group justify="flex-end"><Button variant="default" onClick={() => setDialog(null)} disabled={actionBusy}>{t("Cancel")}</Button><Button leftSection={<IconGitCommit size={14} />} onClick={() => void runAction(() => commitarAlteracoesGit(commitMessage))} loading={actionBusy} disabled={!commitMessage.trim()}>{t("Commit all changes")}</Button></Group>
        </Stack>
      </Modal>
      <Modal opened={dialog === "push"} onClose={() => !actionBusy && setDialog(null)} title={t("Push branch")} centered>
        <Stack gap="md">
          <Text size="sm">{t("Push branch {branch} to its remote?", { branch: repositoryStatus?.branch ?? "" })}</Text>
          {repositoryStatus?.changes.length ? <Text size="xs" c="dimmed">{t("Uncommitted local changes are not included in a push.")}</Text> : null}
          {!repositoryStatus?.hasUpstream && <Text size="xs" c="dimmed">{t("No upstream is configured; Agork will push to origin and set the upstream branch.")}</Text>}
          {actionError && <Alert color="red" variant="light">{actionError}</Alert>}
          <Group justify="flex-end"><Button variant="default" onClick={() => setDialog(null)} disabled={actionBusy}>{t("Cancel")}</Button><Button leftSection={<IconUpload size={14} />} onClick={() => void runAction(enviarPushGit)} loading={actionBusy}>{t("Push")}</Button></Group>
        </Stack>
      </Modal>
    </Stack>
  );
}

function HistoryView({ history }: { history: GitHistory }) {
  const t = useT();
  return (
    <Stack gap="sm">
      <CommitGraph commits={history.commits} branches={history.branches} />
      <Accordion variant="separated" radius="md">
        <Accordion.Item value="branches">
          <Accordion.Control icon={<IconGitBranch size={16} />}>{t("Branches ({count})", { count: history.branches.length })}</Accordion.Control>
          <Accordion.Panel>
            <Stack gap="xs">
              {history.branches.length ? history.branches.map((branch) => <BranchRow key={`${branch.isRemote}:${branch.name}`} branch={branch} />) : <Text size="sm" c="dimmed">{t("No branches found.")}</Text>}
            </Stack>
          </Accordion.Panel>
        </Accordion.Item>
      </Accordion>
    </Stack>
  );
}

const CORES_DA_ARVORE = ["#1c9bd1", "#7966e8", "#e1509b", "#dc8b32", "#2ca675", "#d65c4a"];
const ALTURA_LINHA_ARVORE = 44;
const LARGURA_LANE_ARVORE = 16;

function CommitGraph({ commits, branches }: { commits: GitCommit[]; branches: GitBranch[] }) {
  const t = useT();
  const lanes: string[] = [];
  const positions = new Map<string, { row: number; lane: number }>();
  const commitHashes = new Set(commits.map((commit) => commit.hash));

  commits.forEach((commit, row) => {
    let lane = lanes.indexOf(commit.hash);
    if (lane < 0) {
      lane = lanes.indexOf("");
      if (lane < 0) lane = lanes.length;
      lanes[lane] = commit.hash;
    }
    positions.set(commit.hash, { row, lane });
    const parents = commit.parents.filter((parent) => commitHashes.has(parent));
    lanes[lane] = parents[0] ?? "";
    for (const parent of parents.slice(1)) {
      if (lanes.includes(parent)) continue;
      let parentLane = lanes.indexOf("");
      if (parentLane < 0) parentLane = lanes.length;
      lanes[parentLane] = parent;
    }
    while (lanes.at(-1) === "") lanes.pop();
  });

  const laneCount = Math.max(1, ...[...positions.values()].map(({ lane }) => lane + 1));
  const graphWidth = laneCount * LARGURA_LANE_ARVORE + 12;
  const graphHeight = commits.length * ALTURA_LINHA_ARVORE;
  const refsPorCommit = new Map<string, GitBranch[]>();
  for (const branch of branches) {
    const refs = refsPorCommit.get(branch.commit) ?? [];
    refs.push(branch);
    refsPorCommit.set(branch.commit, refs);
  }

  if (!commits.length) return <Text size="sm" c="dimmed" ta="center" py="xl">{t("No commits found.")}</Text>;

  return (
    <Paper withBorder radius="md" style={{ overflow: "hidden" }}>
      <Group gap="xs" px="sm" py="xs" style={{ borderBottom: "1px solid var(--mantine-color-default-border)" }}>
        <IconGitCommit size={16} />
        <Text size="sm" fw={600}>{t("Commit tree ({count})", { count: commits.length })}</Text>
        <Text size="xs" c="dimmed">{t("Merge commits appear as nodes with multiple parent lines.")}</Text>
      </Group>
      <Box style={{ position: "relative", minWidth: 0 }}>
        <svg aria-hidden="true" width={graphWidth} height={graphHeight} style={{ position: "absolute", inset: 0, pointerEvents: "none", overflow: "visible" }}>
          {commits.flatMap((commit) => {
            const origin = positions.get(commit.hash);
            if (!origin) return [];
            return commit.parents.flatMap((parent) => {
              const target = positions.get(parent);
              if (!target || target.row <= origin.row) return [];
              const x1 = 6 + origin.lane * LARGURA_LANE_ARVORE;
              const x2 = 6 + target.lane * LARGURA_LANE_ARVORE;
              const y1 = origin.row * ALTURA_LINHA_ARVORE + ALTURA_LINHA_ARVORE / 2;
              const y2 = target.row * ALTURA_LINHA_ARVORE + ALTURA_LINHA_ARVORE / 2;
              const joelho = y1 + Math.min(18, (y2 - y1) / 2);
              const caminho = x1 === x2 ? `M ${x1} ${y1} V ${y2}` : `M ${x1} ${y1} V ${joelho} H ${x2} V ${y2}`;
              return [<path key={`${commit.hash}-${parent}`} d={caminho} fill="none" stroke={CORES_DA_ARVORE[origin.lane % CORES_DA_ARVORE.length]} strokeWidth="2" opacity="0.9" />];
            });
          })}
        </svg>
        {commits.map((commit) => {
          const position = positions.get(commit.hash)!;
          const color = CORES_DA_ARVORE[position.lane % CORES_DA_ARVORE.length];
          const refs = refsPorCommit.get(commit.hash) ?? [];
          return (
            <Box key={commit.hash} style={{ display: "grid", gridTemplateColumns: `minmax(70px, 92px) ${graphWidth}px minmax(0, 1fr)`, minHeight: ALTURA_LINHA_ARVORE, borderBottom: "1px solid var(--mantine-color-default-border)", background: `linear-gradient(90deg, color-mix(in srgb, ${color} 8%, transparent) 0%, transparent 72%)` }}>
              <Group gap={3} wrap="nowrap" px={5} style={{ minWidth: 0, overflow: "hidden" }}>
                {refs.slice(0, 1).map((branch) => <Badge key={`${branch.isRemote}:${branch.name}`} size="xs" variant="light" color={branch.isCurrent ? "blue" : branch.isRemote ? "grape" : "teal"} title={branch.name} style={{ maxWidth: 84, overflow: "hidden", textOverflow: "ellipsis" }}>{branch.name}</Badge>)}
                {refs.length > 1 && <Badge size="xs" variant="light" color="gray">+{refs.length - 1}</Badge>}
              </Group>
              <Box style={{ position: "relative", height: ALTURA_LINHA_ARVORE }}>
                <span style={{ position: "absolute", left: 6 + position.lane * LARGURA_LANE_ARVORE - 6, top: ALTURA_LINHA_ARVORE / 2 - 6, zIndex: 1, width: 12, height: 12, borderRadius: commit.parents.length > 1 ? 3 : "50%", border: `2px solid ${color}`, background: "var(--mantine-color-body)", boxShadow: `0 0 0 2px var(--mantine-color-body)` }} />
              </Box>
              <Stack justify="center" gap={1} pr="xs" style={{ minWidth: 0, overflow: "hidden" }}>
                <Text size="xs" fw={550} lineClamp={1} title={commit.subject}>{commit.subject}</Text>
                <Group gap={5} wrap="nowrap">
                  <Text size="xs" c="dimmed" truncate>{commit.author} · {date(commit.date)}</Text>
                  <Text size="xs" c="dimmed" ff="monospace">{commit.shortHash}</Text>
                </Group>
              </Stack>
            </Box>
          );
        })}
      </Box>
    </Paper>
  );
}

function BranchRow({ branch }: { branch: GitBranch }) {
  const t = useT();
  return (
    <Paper withBorder radius="md" p="sm">
      <Group justify="space-between" wrap="nowrap" gap="xs">
        <Stack gap={3} style={{ minWidth: 0 }}>
          <Group gap={6} wrap="nowrap">
            <Text size="sm" fw={550} ff="monospace" truncate>{branch.name}</Text>
            {branch.isCurrent && <Badge size="xs" variant="light" color="blue">{t("Current")}</Badge>}
          </Group>
          <Text size="xs" c="dimmed" lineClamp={1}>{branch.subject || branch.commit.slice(0, 7)}{branch.upstream ? ` · ${t("Tracks {branch}", { branch: branch.upstream })}` : ""}</Text>
        </Stack>
        <Badge size="xs" variant="light" color={branch.isRemote ? "gray" : "teal"}>{branch.isRemote ? t("Remote") : t("Local")}</Badge>
      </Group>
    </Paper>
  );
}

function PullRequestRow({ pullRequest }: { pullRequest: GitHubPullRequest }) {
  const t = useT();
  const merged = Boolean(pullRequest.mergedAt) || pullRequest.state.toUpperCase() === "MERGED";
  const state = merged ? "Merged" : pullRequest.isDraft ? "Draft" : pullRequest.state.toLowerCase() === "open" ? "Open" : "Closed";
  const color = merged ? "grape" : state === "Open" ? "green" : state === "Draft" ? "yellow" : "gray";
  return (
    <Paper withBorder radius="md" p="sm">
      <Group justify="space-between" align="flex-start" gap="xs" wrap="nowrap">
        <Stack gap="xs" style={{ minWidth: 0 }}>
          <Text size="sm" fw={550} lineClamp={2}>#{pullRequest.number} {pullRequest.title}</Text>
          <Text size="xs" c="dimmed" lineClamp={1}>{pullRequest.headRefName} → {pullRequest.baseRefName}</Text>
          <Text size="xs" c="dimmed">{pullRequest.author?.login ? `${t("Opened by {name}", { name: pullRequest.author.login })} · ` : ""}{date(pullRequest.updatedAt)}</Text>
        </Stack>
        <Stack align="flex-end" gap="xs">
          <Badge size="sm" variant="light" color={color}>{t(state)}</Badge>
          <Tooltip label={t("Open pull request on GitHub")}>
            <ActionIcon size="sm" variant="subtle" aria-label={t("Open pull request on GitHub")} onClick={() => executarNoTerminal(`gh pr view ${pullRequest.number} --web`)}><IconExternalLink size={14} /></ActionIcon>
          </Tooltip>
        </Stack>
      </Group>
    </Paper>
  );
}

function RemoteList({ loading, error, hasData, onRetry, helpText, children }: { loading: boolean; error: string | null; hasData: boolean; onRetry: () => void; helpText?: string; children: React.ReactNode }) {
  const t = useT();
  return (
    <>
      {error && <Paper withBorder p="sm" radius="md"><Stack gap="xs"><Text size="sm" c="red">{error}</Text><Text size="xs" c="dimmed">{helpText ?? t("Check that gh is installed and authenticated in Settings → Tools → Git.")}</Text><Button size="xs" variant="default" onClick={onRetry} loading={loading}>{t("Try again")}</Button></Stack></Paper>}
      {loading && !hasData && <Group justify="center" py="xl"><Loader size="sm" /><Text size="sm" c="dimmed">{t("Loading GitHub data…")}</Text></Group>}
      {hasData && <ScrollArea type="auto" style={{ flex: 1, minHeight: 0 }}><Stack gap="xs" pr="xs" pb="xs">{children}</Stack></ScrollArea>}
    </>
  );
}

function ChangeRow({ change }: { change: GitChange }) {
  const t = useT();
  const statusColor = change.status.includes("?") || change.status.includes("A") ? "green" : change.status.includes("D") ? "red" : "yellow";
  return (
    <Accordion.Item value={change.path}>
      <Accordion.Control>
        <Group justify="space-between" wrap="nowrap" pr="xs">
          <Text size="sm" ff="monospace" truncate>{change.path}</Text>
          <Group gap="xs" wrap="nowrap">
            <Badge size="xs" variant="light" color={statusColor}>{t(changeStatusLabel(change.status))}</Badge>
            <Text size="xs" c="green">+{change.additions}</Text>
            <Text size="xs" c="red">−{change.deletions}</Text>
          </Group>
        </Group>
      </Accordion.Control>
      <Accordion.Panel>
        {change.diff ? <Box component="pre" className="git-diff">{change.diff.split("\n").map((line, index) => <div key={index} className={line.startsWith("+") && !line.startsWith("+++") ? "git-diff__add" : line.startsWith("-") && !line.startsWith("---") ? "git-diff__remove" : line.startsWith("@@") ? "git-diff__hunk" : undefined}>{line || " "}</div>)}</Box> : <Text size="xs" c="dimmed">{t("No text diff available for this file.")}</Text>}
      </Accordion.Panel>
    </Accordion.Item>
  );
}

function IssueRow({ issue }: { issue: GitHubIssue }) {
  const t = useT();
  const isOpen = issue.state.toLowerCase() === "open";
  return (
    <Paper withBorder radius="md" p="sm">
      <Group justify="space-between" align="flex-start" gap="xs" wrap="nowrap">
        <Stack gap="xs" style={{ minWidth: 0 }}>
          <Text size="sm" fw={550} lineClamp={2}>#{issue.number} {issue.title}</Text>
          <Text size="xs" c="dimmed">{issue.author?.login ? `${t("Opened by {name}", { name: issue.author.login })} · ` : ""}{date(issue.updatedAt)}</Text>
          {issue.labels.length > 0 && <Group gap={4}>{issue.labels.slice(0, 4).map((label) => <Badge key={label.name} size="xs" variant="light" color="gray">{label.name}</Badge>)}</Group>}
        </Stack>
        <Stack align="flex-end" gap="xs">
          <Badge size="sm" variant="light" color={isOpen ? "green" : "gray"}>{isOpen ? t("Open") : t("Closed")}</Badge>
          <Tooltip label={t("Open issue on GitHub")}><ActionIcon size="sm" variant="subtle" aria-label={t("Open issue on GitHub")} onClick={() => executarNoTerminal(`gh issue view ${issue.number} --web`)}><IconExternalLink size={14} /></ActionIcon></Tooltip>
        </Stack>
      </Group>
    </Paper>
  );
}

function RunRow({ run }: { run: GitHubRun }) {
  const t = useT();
  const status = run.conclusion ?? run.status;
  const normalized = status.toLowerCase();
  const color = normalized === "success" ? "green" : ["failure", "timed_out", "cancelled", "startup_failure"].includes(normalized) ? "red" : run.status === "completed" ? "gray" : "blue";
  const acompanhar = () => executarNoTerminal(`gh run watch ${run.databaseId}`);
  return (
    <Paper withBorder radius="md" p="sm">
      <Group justify="space-between" align="flex-start" gap="xs" wrap="nowrap">
        <Stack gap="xs" style={{ minWidth: 0 }}>
          <Text size="sm" fw={550} lineClamp={2}>{run.workflowName || run.displayTitle}</Text>
          <Text size="xs" c="dimmed" lineClamp={1}>{run.displayTitle} · {run.headBranch ?? t("Unknown branch")}</Text>
          <Text size="xs" c="dimmed">{run.event} · {date(run.updatedAt ?? run.createdAt)}</Text>
        </Stack>
        <Stack align="flex-end" gap="xs">
          <Badge size="sm" variant="light" color={color}>{t(statusLabel(status))}</Badge>
          <Group gap={4} wrap="nowrap">
            <Tooltip label={t("Open run on GitHub")}><ActionIcon size="sm" variant="subtle" aria-label={t("Open run on GitHub")} onClick={() => executarNoTerminal(`gh run view ${run.databaseId} --web`)}><IconExternalLink size={14} /></ActionIcon></Tooltip>
            {run.status !== "completed" && <Button size="compact-xs" variant="light" leftSection={<IconTerminal2 size={13} />} onClick={acompanhar}>{t("Watch in terminal")}</Button>}
          </Group>
        </Stack>
      </Group>
    </Paper>
  );
}

function statusLabel(status: string) {
  const normalized = status.toLowerCase();
  if (normalized === "in_progress") return "In progress";
  if (normalized === "queued") return "Queued";
  if (normalized === "action_required") return "Action required";
  if (normalized === "timed_out") return "Timed out";
  if (normalized === "startup_failure") return "Startup failure";
  return normalized.charAt(0).toUpperCase() + normalized.slice(1).replaceAll("_", " ");
}

function changeStatusLabel(status: string) {
  if (status === "??") return "Untracked";
  if (status.includes("R")) return "Renamed";
  if (status.includes("D")) return "Deleted";
  if (status.includes("A")) return "Added";
  if (status[0] !== " " && status[1] === " ") return "Staged";
  return status.includes("M") ? "Modified" : "Changed";
}

function executarNoTerminal(command: string) {
  window.dispatchEvent(new CustomEvent("agork:terminal-command", { detail: command }));
}

function date(value: string | null) {
  if (!value) return "";
  const parsed = new Date(value);
  return Number.isNaN(parsed.getTime()) ? value : parsed.toLocaleString();
}
