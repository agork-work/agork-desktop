import { invoke } from "@tauri-apps/api/core";

export interface DevCheckCommand {
  id: string;
  label: string;
  kind: "typecheck" | "lint" | "test" | "build" | string;
  stack: string;
  command: string;
  args: string[];
  workingDir?: string | null;
}

export interface DevStackDetection {
  stacks: string[];
  checks: DevCheckCommand[];
}

export interface DevCheckResult {
  status?: string;
  id: string;
  label: string;
  kind: string;
  passed: boolean;
  exitCode: number;
  durationMs: number;
  output: string;
}

export function detectarDevChecks(projectRoot: string): Promise<DevStackDetection> {
  return invoke<DevStackDetection>("detect_project_dev_checks", { projectRoot });
}

export function executarDevChecks(
  projectRoot: string,
  checks: DevCheckCommand[],
): Promise<DevCheckResult[]> {
  return invoke<DevCheckResult[]>("run_project_dev_checks", { projectRoot, checks });
}

export function cancelarDevChecks(projectRoot: string): Promise<void> {
  return invoke<void>("cancel_project_dev_checks", { projectRoot });
}

export interface TaskWorktreeInfo {
  path: string;
  branch: string;
  head: string;
  isMain: boolean;
}

export interface WorktreeDiffSummary {
  branch: string;
  statusLines: string[];
  diffStat: string;
}

export interface WorktreeRemovalPreview {
  statusLines: string[];
  snapshot: string;
}

export function revisarRemocaoWorktree(projectRoot: string, worktreePath: string): Promise<WorktreeRemovalPreview> {
  return invoke<WorktreeRemovalPreview>("task_worktree_removal_preview", { projectRoot, worktreePath });
}

export function listarWorktreesTarefa(projectRoot: string): Promise<TaskWorktreeInfo[]> {
  return invoke<TaskWorktreeInfo[]>("list_task_worktrees", { projectRoot });
}

export function criarWorktreeTarefa(
  projectRoot: string,
  branchName: string,
): Promise<TaskWorktreeInfo> {
  return invoke<TaskWorktreeInfo>("create_task_worktree", { projectRoot, branchName });
}

export function removerWorktreeTarefa(
  projectRoot: string,
  worktreePath: string,
  force = false,
  confirmationSnapshot?: string,
): Promise<void> {
  return invoke<void>("remove_task_worktree", { projectRoot, worktreePath, force, confirmationSnapshot });
}

export function resumoDiffWorktree(worktreePath: string): Promise<WorktreeDiffSummary> {
  return invoke<WorktreeDiffSummary>("task_worktree_diff_summary", { worktreePath });
}

export interface DevServerStatus {
  running: boolean;
  commandLine?: string | null;
  suggestedCommand?: string | null;
  logs: string[];
}

export function statusDevServer(projectRoot: string): Promise<DevServerStatus> {
  return invoke<DevServerStatus>("get_project_dev_server_status", { projectRoot });
}

export function iniciarDevServer(
  projectRoot: string,
  commandLine: string,
): Promise<DevServerStatus> {
  return invoke<DevServerStatus>("start_project_dev_server", { projectRoot, commandLine });
}

export function pararDevServer(projectRoot: string): Promise<void> {
  return invoke<void>("stop_project_dev_server", { projectRoot });
}
