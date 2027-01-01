import { invoke } from "@tauri-apps/api/core";

export type GitProtocol = "ssh" | "https";

export interface GitDependencyStatus {
  executable: "git" | "gh";
  installed: boolean;
  version: string | null;
  installCommand: string | null;
  authenticated: boolean | null;
  account: string | null;
}

export interface GitAuthConfig {
  gitProtocol: GitProtocol;
  sshKeyPath: string | null;
  githubProtocol: GitProtocol;
  sshProfiles: SshProfile[];
}

export interface SshProfile {
  host: string;
  hostname: string | null;
  user: string | null;
  identityFile: string | null;
  identitiesOnly: boolean | null;
}

export interface GitHubRepository {
  nameWithOwner: string;
  url: string;
  language?: string | null;
  pushedAt?: string | null;
  latestTag?: string | null;
}

export interface GitHubOwner {
  login: string;
  kind: "user" | "organization";
}

export interface GitHubOwnerRepo {
  fullName: string;
  private: boolean;
  archived: boolean;
  sizeKb: number;
  description: string | null;
}

export interface GitHubAppStatus {
  connected: boolean;
  login: string | null;
  name: string | null;
  avatarUrl: string | null;
  clientId: string | null;
  errorKind?: "offline" | "invalid_token" | "unavailable" | null;
  errorMessage?: string | null;
}

export interface GitHubDeviceFlowStart {
  deviceCode: string;
  userCode: string;
  verificationUri: string;
  expiresIn: number;
  interval: number;
}

export interface GitHubDeviceFlowPoll {
  status: "pending" | "slow_down" | "authorized" | "expired" | "error";
  message: string | null;
  account: GitHubAppStatus | null;
}

export interface GitHubIssue {
  number: number;
  title: string;
  state: string;
  url: string;
  updatedAt: string | null;
  author: { login: string } | null;
  labels: { name: string }[];
}

export interface GitHubRun {
  id?: number;
  databaseId?: number;
  name?: string;
  displayTitle?: string | null;
  event?: string | null;
  status: string;
  conclusion: string | null;
  createdAt?: string | null;
  updatedAt: string | null;
  url: string;
  headBranch: string | null;
  workflowName?: string | null;
  runNumber?: number | null;
}

export interface GitSubRepo {
  path: string;
  name: string;
  branch: string | null;
  remoteRepo: string | null;
}

export interface GitHubDashboard {
  repository: GitHubRepository;
  branch?: string | null;
  commitsCount?: number | null;
  issues: GitHubIssue[];
  runs: GitHubRun[];
  pullRequests: GitHubPullRequest[];
  errors?: string[];
}

export interface GitHubPullRequest {
  number: number;
  title: string;
  state: string;
  url: string;
  updatedAt: string | null;
  author: { login: string } | null;
  headRefName: string;
  baseRefName: string;
  isDraft: boolean;
  mergedAt: string | null;
}

export interface GitBranch {
  name: string;
  isRemote: boolean;
  isCurrent: boolean;
  upstream: string | null;
  commit: string;
  subject: string;
}

export interface GitCommit {
  hash: string;
  shortHash: string;
  parents: string[];
  author: string;
  date: string;
  subject: string;
}

export interface GitHistory {
  branches: GitBranch[];
  commits: GitCommit[];
  merges: GitCommit[];
}

export interface GitChange {
  path: string;
  status: string;
  additions: number;
  deletions: number;
  diff: string;
}

export interface GitRepositoryStatus {
  branch: string;
  hasUpstream: boolean;
  changes: GitChange[];
}

export interface GitActionResult {
  message: string;
  status: GitRepositoryStatus;
}

export const statusDependenciasGit = () => invoke<GitDependencyStatus[]>("git_dependency_statuses");
export const lerConfiguracaoGit = () => invoke<GitAuthConfig>("git_auth_config");
export const salvarConfiguracaoGit = (config: GitAuthConfig) =>
  invoke<GitAuthConfig>("save_git_auth_config", { config });
export const escolherChaveSsh = () => invoke<string[] | null>("pick_ssh_private_key");
export const carregarPainelGitHub = (subrepoPath?: string) =>
  invoke<GitHubDashboard>("github_app_dashboard", { subrepoPath: subrepoPath && subrepoPath !== "." ? subrepoPath : null });
export const listarSubRepositoriosGit = () => invoke<GitSubRepo[]>("github_list_subrepos");
export interface ResolvedIssuesReport {
  connected: boolean;
  repositories: { owner: string; repo: string; count: number | null; error: string | null }[];
}
export const contarIssuesResolvidas = (paths: string[], refresh = false) =>
  invoke<ResolvedIssuesReport>("github_resolved_issues_count", { paths, refresh });
export interface GitRepoStatus {
  path: string;
  pipelineBroken: boolean;
  branchPr: number | null;
  openPrs: number;
}

export const carregarStatusDosRepositorios = (paths: string[]) =>
  invoke<GitRepoStatus[]>("github_repos_status", { paths });
export const statusGitHubApp = (projectPath?: string | null) =>
  invoke<GitHubAppStatus>("github_app_status", { projectPath: projectPath?.trim() || null });
export const listarDonosGitHub = (projectPath: string) =>
  invoke<GitHubOwner[]>("github_list_owners", { projectPath });
export const listarRepositoriosDoDono = (projectPath: string, owner: GitHubOwner) =>
  invoke<GitHubOwnerRepo[]>("github_list_owner_repos", { projectPath, owner: owner.login, kind: owner.kind });
export const salvarTokenGitHubApp = (token: string, projectPath?: string | null) =>
  invoke<GitHubAppStatus>("github_app_save_token", { token, projectPath: projectPath?.trim() || null });
export const iniciarDeviceFlowGitHub = (clientId: string) => invoke<GitHubDeviceFlowStart>("github_app_start_device_flow", { clientId });
export const verificarDeviceFlowGitHub = (clientId: string, deviceCode: string, projectPath?: string | null) =>
  invoke<GitHubDeviceFlowPoll>("github_app_poll_device_flow", { clientId, deviceCode, projectPath: projectPath?.trim() || null });
export const desconectarGitHubApp = (projectPath?: string | null) =>
  invoke<void>("github_app_disconnect", { projectPath: projectPath?.trim() || null });
export const listarContasGh = () => invoke<string[]>("gh_list_accounts");
export const obterContaGhProjeto = (projectPath?: string | null) =>
  invoke<string | null>("gh_get_project_account", { projectPath: projectPath?.trim() || null });
export const salvarContaGhProjeto = (projectPath: string | null, account: string | null) =>
  invoke<string | null>("gh_set_project_account", {
    projectPath: projectPath?.trim() || null,
    account: account?.trim() || null,
  });
// Sem `repo`, os comandos atuam na raiz do projeto.
const repoPath = (repo?: string) => (repo && repo !== "." ? repo : null);
export const carregarStatusDoRepositorio = (repo?: string) =>
  invoke<GitRepositoryStatus>("git_repository_status", { repoPath: repoPath(repo) });
export const carregarHistoricoRepositorio = (repo?: string) =>
  invoke<GitHistory>("git_repository_history", { repoPath: repoPath(repo) });
export const criarBranchGit = (name: string, repo?: string) =>
  invoke<GitActionResult>("git_create_branch", { name, repoPath: repoPath(repo) });
export const commitarAlteracoesGit = (message: string, repo?: string) =>
  invoke<GitActionResult>("git_commit_changes", { message, repoPath: repoPath(repo) });
export const enviarPushGit = (repo?: string) => invoke<GitActionResult>("git_push", { repoPath: repoPath(repo) });
