/** Aberturas de um artifact: cada uma vale 1 e perde metade do peso a cada semana. */
export type UsoDosArtifacts = Record<string, { peso: number; em: number }>;

const MEIA_VIDA = 7 * 24 * 60 * 60 * 1000;
const restante = (desde: number, agora: number) => 0.5 ** (Math.max(0, agora - desde) / MEIA_VIDA);

export function registrarAbertura(uso: UsoDosArtifacts, id: string, agora = Date.now()): UsoDosArtifacts {
  const anterior = uso[id];
  return { ...uso, [id]: { peso: 1 + (anterior ? anterior.peso * restante(anterior.em, agora) : 0), em: agora } };
}

/** Junta visitas e atualização recente. `updatedAt` vem em segundos; empate fica com o mais novo. */
export function ordenarPorUso<T extends { id: string; updatedAt: number }>(
  itens: T[], uso: UsoDosArtifacts, agora = Date.now(),
): T[] {
  const pontos = (item: T) => {
    const visitas = uso[item.id];
    return (visitas ? visitas.peso * restante(visitas.em, agora) : 0) + restante(item.updatedAt * 1000, agora);
  };
  return itens
    .map((item) => ({ item, pontos: pontos(item) }))
    .sort((a, b) => b.pontos - a.pontos || b.item.updatedAt - a.item.updatedAt)
    .map(({ item }) => item);
}
