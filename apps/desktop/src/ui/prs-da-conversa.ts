export type PrRef = { url: string; owner: string; repo: string; numero: number };
export type PrDetalhes = { title: string; state: string; isDraft: boolean; mergedAt: string | null; createdAt: string | null; headRefName: string };
export type PrCi = "falhou" | "rodando" | "passou" | null;
/** `detalhes` nulo: a consulta falhou. Sem entrada no mapa: ainda não foi consultado. */
export type PrSituacao = { detalhes: PrDetalhes | null; ci: PrCi };
export type PrComSituacao = PrRef & { situacao?: PrSituacao };

export const prAberto = (detalhes: PrDetalhes) => !detalhes.mergedAt && detalhes.state.toLowerCase() === "open";

export function ciDoPr(checks: { open: boolean; access: boolean; total: number; passed: number; failed: number; pending: number }): PrCi {
  if (!checks.open || !checks.access) return null;
  if (checks.failed > 0) return "falhou";
  if (checks.pending > 0) return "rodando";
  return checks.passed > 0 ? "passou" : null;
}

const PESO_CI = { falhou: 0, rodando: 1, passou: 2 } as const;

/** Separa os PRs de uma conversa: abertos (falha de CI primeiro), sem informação e encerrados. */
export function agruparPrs(prs: PrRef[], situacoes: ReadonlyMap<string, PrSituacao>) {
  const abertos: PrComSituacao[] = [], semInformacao: PrComSituacao[] = [], encerrados: PrComSituacao[] = [];
  for (const pr of prs) {
    const situacao = situacoes.get(pr.url);
    const item = { ...pr, situacao };
    if (!situacao?.detalhes) semInformacao.push(item);
    else if (prAberto(situacao.detalhes)) abertos.push(item);
    else encerrados.push(item);
  }
  const peso = (pr: PrComSituacao) => pr.situacao?.ci ? PESO_CI[pr.situacao.ci] : 3;
  const porNome = (a: PrRef, b: PrRef) => a.repo.localeCompare(b.repo) || b.numero - a.numero;
  return {
    abertos: abertos.sort((a, b) => peso(a) - peso(b) || porNome(a, b)),
    semInformacao: semInformacao.sort(porNome),
    encerrados: encerrados.sort(porNome),
    mesclados: encerrados.filter((pr) => pr.situacao?.detalhes?.mergedAt).length,
    falhas: abertos.filter((pr) => pr.situacao?.ci === "falhou").length,
    /** Falso enquanto falta consultar algum: a contagem de abertos ainda não é final. */
    completo: prs.every((pr) => situacoes.has(pr.url)),
  };
}
