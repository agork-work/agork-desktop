export interface DiffLine {
  tipo: "igual" | "adicionada" | "removida";
  texto: string;
  oldNum?: number;
  newNum?: number;
}

function split(text: string): string[] {
  if (!text) return [];
  const lines = text.replace(/\r\n/g, "\n").split("\n");
  if (lines.at(-1) === "") lines.pop();
  return lines;
}

/** Compara linhas em toda a janela alterada, preservando os trechos iguais. */
export function computeDiffLines(original?: string | null, updated?: string | null): DiffLine[] {
  const old = split(original ?? ""), next = split(updated ?? "");
  let prefix = 0, suffix = 0;
  while (prefix < old.length && prefix < next.length && old[prefix] === next[prefix]) prefix++;
  while (suffix < old.length - prefix && suffix < next.length - prefix && old[old.length - 1 - suffix] === next[next.length - 1 - suffix]) suffix++;
  const out: DiffLine[] = [];
  let i = 0, j = 0;
  const equal = () => { out.push({ tipo: "igual", texto: old[i], oldNum: ++i, newNum: ++j }); };
  const remove = () => { out.push({ tipo: "removida", texto: old[i], oldNum: ++i }); };
  const add = () => { out.push({ tipo: "adicionada", texto: next[j], newNum: ++j }); };
  while (i < prefix) equal();
  const endOld = old.length - suffix, endNew = next.length - suffix;
  const n = endOld - prefix, m = endNew - prefix;
  if (n && m && n * m <= 4_000_000) {
    const width = m + 1, table = new Uint32Array((n + 1) * width);
    for (let a = n - 1; a >= 0; a--) for (let b = m - 1; b >= 0; b--) {
      table[a * width + b] = old[prefix + a] === next[prefix + b]
        ? 1 + table[(a + 1) * width + b + 1]
        : Math.max(table[(a + 1) * width + b], table[a * width + b + 1]);
    }
    while (i < endOld && j < endNew) {
      if (old[i] === next[j]) equal();
      else if (table[(i - prefix + 1) * width + j - prefix] >= table[(i - prefix) * width + j - prefix + 1]) remove();
      else add();
    }
  }
  while (i < endOld) remove();
  while (j < endNew) add();
  while (i < old.length) equal();
  return out;
}

export function parseUnifiedPatch(patch: string): DiffLine[] {
  const out: DiffLine[] = [];
  let oldNum: number | undefined, newNum: number | undefined, inHunk = false;
  for (const raw of patch.split("\n")) {
    const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(raw);
    if (raw.startsWith("@@")) {
      inHunk = true;
      oldNum = hunk && Number(hunk[1]) > 0 ? Number(hunk[1]) : undefined;
      newNum = hunk && Number(hunk[2]) > 0 ? Number(hunk[2]) : undefined;
      continue;
    }
    if (!inHunk || !raw || raw.startsWith("\\")) continue;
    const texto = raw.slice(1);
    if (raw[0] === " ") {
      out.push({ tipo: "igual", texto, oldNum, newNum });
      if (oldNum !== undefined) oldNum++;
      if (newNum !== undefined) newNum++;
    } else if (raw[0] === "-") {
      out.push({ tipo: "removida", texto, oldNum });
      if (oldNum !== undefined) oldNum++;
    } else if (raw[0] === "+") {
      out.push({ tipo: "adicionada", texto, newNum });
      if (newNum !== undefined) newNum++;
    }
  }
  return out;
}

/** Identifica as palavras alteradas em pares de linhas semelhantes. */
export function changedWordRanges(lines: DiffLine[]): Map<DiffLine, [number, number]> {
  const ranges = new Map<DiffLine, [number, number]>();
  for (let i = 0; i < lines.length;) {
    const removed: DiffLine[] = [], added: DiffLine[] = [];
    while (i < lines.length && lines[i].tipo === "removida") removed.push(lines[i++]);
    while (i < lines.length && lines[i].tipo === "adicionada") added.push(lines[i++]);
    for (let j = 0; j < Math.min(removed.length, added.length); j++) {
      const a = removed[j].texto.match(/\s+|[^\s]+/g) ?? [];
      const b = added[j].texto.match(/\s+|[^\s]+/g) ?? [];
      let prefix = 0, suffix = 0;
      while (prefix < a.length && prefix < b.length && a[prefix] === b[prefix]) prefix++;
      while (suffix < a.length - prefix && suffix < b.length - prefix && a[a.length - 1 - suffix] === b[b.length - 1 - suffix]) suffix++;
      if (prefix + suffix < Math.min(a.length, b.length) * 0.35) continue;
      const start = a.slice(0, prefix).join("").length;
      const aEnd = a.slice(0, a.length - suffix).join("").length;
      const bEnd = b.slice(0, b.length - suffix).join("").length;
      if (aEnd > start) ranges.set(removed[j], [start, aEnd]);
      if (bEnd > start) ranges.set(added[j], [start, bEnd]);
    }
    if (!removed.length && !added.length) i++;
  }
  return ranges;
}
