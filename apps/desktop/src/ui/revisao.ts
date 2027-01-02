import type { FileChange } from "../api/types";
import type { QualityDiagnostic } from "./quality-output";

interface MensagemComAlteracoes {
  id?: string;
  threadId?: string;
  changes?: FileChange[];
  qualityGateIds?: string[];
}

export interface ConteudoDaThread { alteracoes: FileChange[]; gateIds: string[] }

/** Alterações e verificações da thread, na ordem em que aconteceram. */
export function conteudoDaThread(messages: MensagemComAlteracoes[], threadId: string): ConteudoDaThread {
  const alteracoes: FileChange[] = [];
  const gateIds = new Set<string>();
  for (const message of messages) {
    if (message.id !== threadId && message.threadId !== threadId) continue;
    if (message.changes) alteracoes.push(...message.changes);
    for (const id of message.qualityGateIds ?? []) gateIds.add(id);
  }
  return { alteracoes, gateIds: [...gateIds] };
}

const iguais = <T,>(a: T[], b: T[]) => a.length === b.length && a.every((item, i) => item === b[i]);
export const mesmoConteudo = (a: ConteudoDaThread, b: ConteudoDaThread) =>
  iguais(a.alteracoes, b.alteracoes) && iguais(a.gateIds, b.gateIds);

export interface ArquivoRevisado { chave: string; path: string; raiz: string; edicoes: FileChange[] }

/** Um item por arquivo, mesmo quando o agente o editou várias vezes. */
export function agruparPorArquivo(alteracoes: FileChange[], projectRoot: string): ArquivoRevisado[] {
  const arquivos = new Map<string, ArquivoRevisado>();
  for (const change of alteracoes) {
    const raiz = change.workspaceRoot || projectRoot;
    const chave = JSON.stringify([raiz, change.path]);
    const arquivo = arquivos.get(chave);
    if (arquivo) arquivo.edicoes.push(change);
    else arquivos.set(chave, { chave, path: change.path, raiz, edicoes: [change] });
  }
  return [...arquivos.values()];
}

export interface Apontamento extends QualityDiagnostic { gateId: string; checkId: string; repoPath: string; verificacao: string; saida: string }

/** Resolve barras, `.` e `..`, para comparar caminhos de fontes diferentes. */
function normalizar(path: string): string {
  const partes: string[] = [];
  for (const parte of path.replace(/\\/g, "/").split("/")) {
    if (!parte || parte === ".") continue;
    if (parte === ".." && partes.length) partes.pop();
    else partes.push(parte);
  }
  return partes.join("/");
}
const absoluto = (path: string) => /^(?:[\\/]|[a-z]:[\\/])/i.test(path);

/**
 * A saída traz o caminho relativo à pasta do comando, que pode ser uma subpasta do repositório.
 * Por isso, sem caminho exato, vale o único arquivo alterado que termina com ele.
 */
export function separarApontamentos(arquivos: ArquivoRevisado[], apontamentos: Apontamento[]) {
  const porArquivo = new Map<string, Apontamento[]>();
  const fora: Apontamento[] = [];
  const completos = arquivos.map((arquivo) => ({
    chave: arquivo.chave,
    caminho: normalizar(absoluto(arquivo.path) ? arquivo.path : `${arquivo.raiz}/${arquivo.path}`),
  }));
  for (const item of apontamentos) {
    const repo = normalizar(item.repoPath);
    const procurado = normalizar(absoluto(item.path) ? item.path : `${item.repoPath}/${item.path}`);
    const exato = completos.find(({ caminho }) => caminho === procurado);
    const relativo = `/${normalizar(item.path)}`;
    const parecidos = exato || absoluto(item.path) ? []
      : completos.filter(({ caminho }) => caminho.startsWith(`${repo}/`) && caminho.endsWith(relativo));
    const alvo = exato ?? (parecidos.length === 1 ? parecidos[0] : undefined);
    if (!alvo) { fora.push(item); continue; }
    porArquivo.set(alvo.chave, [...(porArquivo.get(alvo.chave) ?? []), item]);
  }
  return { porArquivo, fora };
}

const NOME_SENSIVEL = /key|token|secret|pass|pwd|credential|auth|private|dsn|cookie|session|salt|signature|connection|_url$|^url$/i;

/** Na dúvida, esconde: URLs podem trazer usuário e senha, mas as que não trazem são úteis à vista. */
export function valorVisivel(nome: string, valor: string): string | null {
  if (/^https?:\/\/[^\s@?#]+$/i.test(valor) && !/key|token|secret|pass|hook|dsn/i.test(nome)) return valor;
  if (NOME_SENSIVEL.test(nome) || /:\/\/|-----BEGIN/.test(valor)) return null;
  // Textos longos sem espaço costumam ser chaves coladas em variáveis de nome comum.
  return /^[\w+/=.-]{24,}$/.test(valor) ? null : valor;
}
