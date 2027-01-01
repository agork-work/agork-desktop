import { invoke } from "@tauri-apps/api/core";
import { ciDoPr, prAberto, type PrCi, type PrDetalhes, type PrRef, type PrSituacao } from "./prs-da-conversa";

const VALIDADE_MS = 300_000;
const SIMULTANEAS = 4;
type Guardado<T> = { at: number; value: T };
const detalhes = new Map<string, Guardado<PrDetalhes>>();
const cis = new Map<string, Guardado<PrCi>>();
const emAndamento = new Map<string, Promise<PrSituacao>>();
const fila: (() => void)[] = [];
let ativas = 0;

const chave = (pr: PrRef, projectRoot: string) =>
  JSON.stringify([projectRoot, pr.owner.toLowerCase(), pr.repo.toLowerCase(), pr.numero]);
const valido = (item?: Guardado<unknown>) => !!item && Date.now() - item.at < VALIDADE_MS;

export async function buscarDetalhes(pr: PrRef, projectRoot: string, force = false): Promise<PrDetalhes> {
  const key = chave(pr, projectRoot);
  const saved = detalhes.get(key);
  // Um PR mesclado não muda mais de situação.
  if (saved && (saved.value.mergedAt || (!force && valido(saved)))) return saved.value;
  const value = await invoke<PrDetalhes>("github_pull_request", { owner: pr.owner, repo: pr.repo, number: pr.numero });
  detalhes.set(key, { at: Date.now(), value });
  return value;
}

async function comVaga<T>(tarefa: () => Promise<T>): Promise<T> {
  if (ativas >= SIMULTANEAS) await new Promise<void>((liberar) => fila.push(liberar));
  else ativas++;
  try { return await tarefa(); }
  finally {
    const proxima = fila.shift();
    if (proxima) proxima(); else ativas--;
  }
}

/** Situação e CI de um PR. Poucas consultas por vez, porque uma conversa pode ter dezenas de PRs. */
export function buscarSituacao(pr: PrRef, projectRoot: string, force = false): Promise<PrSituacao> {
  const key = chave(pr, projectRoot);
  const atual = emAndamento.get(key);
  if (atual) return atual;
  const consulta = comVaga(async (): Promise<PrSituacao> => {
    let info: PrDetalhes;
    try { info = await buscarDetalhes(pr, projectRoot, force); }
    catch { return { detalhes: null, ci: null }; }
    if (!prAberto(info)) return { detalhes: info, ci: null };
    const salvo = cis.get(key);
    if (salvo && !force && valido(salvo)) return { detalhes: info, ci: salvo.value };
    try {
      const ci = ciDoPr(await invoke<Parameters<typeof ciDoPr>[0]>("github_pull_request_checks", { owner: pr.owner, repo: pr.repo, number: pr.numero }));
      cis.set(key, { at: Date.now(), value: ci });
      return { detalhes: info, ci };
    } catch { return { detalhes: info, ci: null }; }
  }).finally(() => emAndamento.delete(key));
  emAndamento.set(key, consulta);
  return consulta;
}
