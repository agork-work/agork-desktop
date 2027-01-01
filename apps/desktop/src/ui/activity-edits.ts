import type { FileChange } from "../api/types";
import type { FileEditItem, ToolActivityItem } from "./chat-types";
import { computeDiffLines } from "./diff-lines";

function maskEnv(text: string): string {
  return text.split("\n").map(line => {
    const match = /^(\s*(?:export\s+)?[A-Za-z_][A-Za-z0-9_]*\s*=)/.exec(line);
    return match ? match[1] + "***" : line.trimStart().startsWith("#") ? "" : line;
  }).join("\n");
}

export function editFromChange(change: FileChange): FileEditItem {
  const path = change.path.replace(/\\/g, "/");
  const env = /(?:^|\/)\.env(?:\.|$)/i.test(path);
  const before = change.original === null ? null : env ? maskEnv(change.original) : change.original;
  const after = change.updated === null ? null : env ? maskEnv(change.updated) : change.updated;
  const kind = before === null ? "created" : after === null ? "deleted" : "modified";
  if (change.diffAvailable === false) return { path, kind, additions: null, deletions: null, patch: null, redacted: change.redacted };
  const lines = computeDiffLines(before, after);
  const included = new Set<number>();
  lines.forEach((line, i) => {
    if (line.tipo !== "igual") for (let j = Math.max(0, i - 3); j <= Math.min(lines.length - 1, i + 3); j++) included.add(j);
  });
  let patch = "--- a/" + path + "\n+++ b/" + path + "\n";
  const encoder = new TextEncoder();
  let patchBytes = encoder.encode(patch).length;
  for (let i = 0; i < lines.length;) {
    if (!included.has(i)) { i++; continue; }
    const start = i;
    while (i < lines.length && included.has(i)) i++;
    const group = lines.slice(start, i);
    const oldStart = group.find(line => line.oldNum !== undefined)?.oldNum ?? 0;
    const newStart = group.find(line => line.newNum !== undefined)?.newNum ?? 0;
    const oldCount = group.filter(line => line.tipo !== "adicionada").length;
    const newCount = group.filter(line => line.tipo !== "removida").length;
    const header = "@@ -" + oldStart + "," + oldCount + " +" + newStart + "," + newCount + " @@\n";
    patch += header;
    patchBytes += encoder.encode(header).length;
    for (const line of group) {
      const next = (line.tipo === "igual" ? " " : line.tipo === "adicionada" ? "+" : "-") + line.texto + "\n";
      const bytes = encoder.encode(next).length;
      if (patchBytes + bytes > 200 * 1024) {
        patch += "\\ Patch truncado\n";
        return { path, kind, additions: change.additions, deletions: change.deletions, patch, redacted: change.redacted };
      }
      patch += next;
      patchBytes += bytes;
    }
  }
  return { path, kind, additions: change.additions, deletions: change.deletions, patch: patch.includes("@@") ? patch : null, redacted: change.redacted };
}

/** Completa apenas edições identificadas de forma única e registra alterações de comandos ao final. */
export function completarEdicoes(tools: ToolActivityItem[], changes: FileChange[]): ToolActivityItem[] {
  const norm = (p: string) => p.replace(/\\/g, "/").replace(/^\.\//, "");
  const counts = new Map<string, number>();
  for (const tool of tools) if (tool.status === "completed") for (const edit of tool.edits ?? []) {
    const path = norm(edit.path);
    counts.set(path, (counts.get(path) ?? 0) + 1);
  }
  const byPath = new Map(changes.map(change => [norm(change.path), change]));
  const updated = tools.map(tool => ({ ...tool, edits: tool.edits?.map(edit => {
    const path = norm(edit.path), change = byPath.get(path);
    if (tool.status !== "completed" || !change) return edit;
    if (change.redacted) return { ...editFromChange(change), redacted: true };
    if (counts.get(path) === 1 && !edit.patch) return editFromChange(change);
    if ((counts.get(path) ?? 0) > 1) return { ...edit, fullPatch: editFromChange(change).patch, patch: null };
    return edit;
  }) }));
  for (const change of changes) {
    if (counts.has(norm(change.path))) continue;
    updated.push({
      callId: "command-change:" + change.path, name: "file_change", summary: change.path,
      status: "completed", edits: [editFromChange(change)],
    });
  }
  return updated;
}

export function marcarEdicoesRevertidas(tools: ToolActivityItem[] | undefined, paths: string[]): ToolActivityItem[] | undefined {
  const selected = new Set(paths.map(path => path.replace(/\\/g, "/")));
  return tools?.map(tool => ({ ...tool, edits: tool.edits?.map(edit =>
    selected.has(edit.path.replace(/\\/g, "/")) ? { ...edit, reverted: true } : edit) }));
}
