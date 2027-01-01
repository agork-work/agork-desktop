export function podeConectarWorkflow(
  agents: readonly { id: string; parentId?: string | null }[],
  userId: string,
  source: string | null,
  target: string | null,
): boolean {
  if (!source || !target || target === userId || source === target) return false;
  const byId = new Map(agents.map(agent => [agent.id, agent]));
  if (!byId.has(target) || (source !== userId && !byId.has(source))) return false;
  const visited = new Set<string>();
  let cursor: string | null | undefined = source;
  while (cursor && cursor !== userId) {
    if (cursor === target || visited.has(cursor)) return false;
    visited.add(cursor);
    cursor = byId.get(cursor)?.parentId;
  }
  return true;
}
