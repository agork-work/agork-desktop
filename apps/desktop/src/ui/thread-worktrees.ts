import type { TaskWorktreeInfo } from "../api/dev_harness";

const selections = new Map<string, TaskWorktreeInfo | null>();
const key = (root: string, threadId: string) => `agork.worktree:${JSON.stringify([root, threadId])}`;

export function obterWorktreeThread(root: string, threadId: string): TaskWorktreeInfo | null {
  const id = key(root, threadId);
  if (selections.has(id)) return selections.get(id) ?? null;
  try {
    const raw = localStorage.getItem(id);
    const value = raw ? JSON.parse(raw) as TaskWorktreeInfo | null : null;
    const selection = value && typeof value.path === "string" ? value : null;
    selections.set(id, selection);
    return selection;
  } catch {
    return null;
  }
}

export function definirWorktreeThread(root: string, threadId: string, worktree: TaskWorktreeInfo | null) {
  const id = key(root, threadId);
  selections.set(id, worktree);
  try { localStorage.setItem(id, JSON.stringify(worktree)); } catch { /* Mantém a seleção em memória. */ }
}
