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
  databaseId: number;
  displayTitle: string;
  event: string;
  status: string;
  conclusion: string | null;
  createdAt: string | null;
  updatedAt: string | null;
  url: string;
  headBranch: string | null;
  workflowName: string | null;
}

export interface GitHubDashboard {
  repository: GitHubRepository;
  issues: GitHubIssue[];
  runs: GitHubRun[];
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
export const carregarPainelGitHub = () => invoke<GitHubDashboard>("github_dashboard");
export const carregarStatusDoRepositorio = () => invoke<GitRepositoryStatus>("git_repository_status");
export const criarBranchGit = (name: string) => invoke<GitActionResult>("git_create_branch", { name });
export const commitarAlteracoesGit = (message: string) => invoke<GitActionResult>("git_commit_changes", { message });
export const enviarPushGit = () => invoke<GitActionResult>("git_push");
