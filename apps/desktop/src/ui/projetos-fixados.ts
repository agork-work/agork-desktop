import type { ProjectInfo } from "../api/types";

const CHAVE = "agork.pinnedProjects";

export function lerFixados(): string[] {
  try {
    const raw = localStorage.getItem(CHAVE);
    return raw ? (JSON.parse(raw) as string[]) : [];
  } catch {
    return [];
  }
}

export function gravarFixados(roots: string[]) {
  try {
    localStorage.setItem(CHAVE, JSON.stringify(roots));
  } catch {
    // Ignora falha de armazenamento local.
  }
}

/** Fixados primeiro. É a ordem do seletor e a dos atalhos ⌘/Ctrl+1 a 9. */
export function ordenarProjetos(projetos: ProjectInfo[], fixados: string[]): ProjectInfo[] {
  return [...projetos].sort((a, b) => Number(fixados.includes(b.root)) - Number(fixados.includes(a.root)));
}
