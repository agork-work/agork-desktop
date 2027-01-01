import { useEffect, useState } from "react";
import { carregarStatusDosRepositorios, listarSubRepositoriosGit, type GitRepoStatus, type GitSubRepo } from "../api/git";
import type { ProjectInfo } from "../api/types";
import type { ChatMessage } from "./chat-types";

export type Repositorio = GitSubRepo & Partial<Omit<GitRepoStatus, "path">>;

const INTERVALO_MS = 5 * 60 * 1000;
const EDICAO = /^(?:edit|write|multiedit|file_change|apply_patch|write_file|replace_file_content|patch)$/i;
const normalizar = (caminho: string) => caminho.replace(/\\/g, "/").replace(/^\.\//, "").replace(/\/+$/, "");

/**
 * Repositórios do projeto aberto, com branch e situação no GitHub. Recarrega ao trocar de
 * projeto, quando `versao` muda (um agente começou ou terminou), ao voltar à janela e a
 * cada 5 minutos.
 */
export function useRepositorios(projeto: ProjectInfo | null, versao: string): Repositorio[] {
  const [estado, setEstado] = useState<{ root: string; repos: Repositorio[] }>({ root: "", repos: [] });
  const root = projeto && projeto.kind !== "google-drive" ? projeto.root : "";

  useEffect(() => {
    if (!root) return;
    let cancelado = false;
    const carregar = async () => {
      try {
        const repos = await listarSubRepositoriosGit();
        if (cancelado) return;
        // Mantém a situação anterior enquanto a nova não chega.
        setEstado((atual) => ({
          root,
          repos: repos.map((repo) => ({ ...(atual.root === root ? atual.repos.find((item) => item.path === repo.path) : undefined), ...repo })),
        }));
        const situacoes = await carregarStatusDosRepositorios(repos.map((repo) => repo.path));
        if (cancelado) return;
        setEstado({ root, repos: repos.map((repo) => ({ ...repo, ...situacoes.find((item) => item.path === repo.path) })) });
      } catch {
        // Sem a lista o bloco simplesmente não aparece; o painel Git mostra o erro.
      }
    };
    void carregar();
    const intervalo = window.setInterval(() => void carregar(), INTERVALO_MS);
    const aoFocar = () => void carregar();
    window.addEventListener("focus", aoFocar);
    return () => {
      cancelado = true;
      window.clearInterval(intervalo);
      window.removeEventListener("focus", aoFocar);
    };
  }, [root, versao]);

  return estado.root === root ? estado.repos ?? [] : [];
}

/** Repositórios em que a conversa alterou arquivos, deduzidos das mensagens dela. */
export function reposDaConversa(mensagens: ChatMessage[], repos: Repositorio[], raiz: string): Set<string> {
  const base = normalizar(raiz);
  const caminhos = mensagens.flatMap((mensagem) => [
    ...(mensagem.changes?.map((change) => change.path) ?? []),
    ...(mensagem.tools ?? []).filter((tool) => EDICAO.test(tool.name.trim())).map((tool) => tool.summary.trim()),
  ]);
  // Do repositório mais específico para o mais geral.
  const porTamanho = [...repos].sort((a, b) => b.path.length - a.path.length);
  const usados = new Set<string>();
  for (const bruto of caminhos) {
    let caminho = normalizar(bruto);
    if (!caminho) continue;
    if (caminho.startsWith(`${base}/`)) caminho = caminho.slice(base.length + 1);
    const absoluto = caminho.startsWith("/") || /^[a-z]:\//i.test(caminho);
    const repo = porTamanho.find((item) => {
      if (item.path === ".") return !absoluto;
      return caminho.startsWith(`${normalizar(item.path)}/`);
    });
    if (repo) usados.add(repo.path);
  }
  return usados;
}

/** Os da conversa, depois pipeline quebrado, depois PR aberto, depois os demais. */
export function ordenarRepositorios(repos: Repositorio[], daConversa: Set<string>): Repositorio[] {
  const peso = (repo: Repositorio) =>
    daConversa.has(repo.path) ? 0 : repo.pipelineBroken ? 1 : repo.openPrs ? 2 : 3;
  return [...repos].sort((a, b) => peso(a) - peso(b) || a.name.localeCompare(b.name));
}
