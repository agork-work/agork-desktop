import { useCallback, useRef, useSyncExternalStore } from "react";
import { mensagensStore } from "./mensagens-store";
import { conteudoDaThread, mesmoConteudo, type ConteudoDaThread } from "./revisao";

const VAZIO: ConteudoDaThread = { alteracoes: [], gateIds: [] };

/** Texto em streaming não muda o resultado, então não redesenha quem usa. */
export function useConteudoDaThread(messageKey: string, threadId: string | null): ConteudoDaThread {
  const atual = useRef(VAZIO);
  const assinar = useCallback((listener: () => void) => mensagensStore.subscribe(messageKey, listener), [messageKey]);
  const ler = useCallback(() => {
    const proximo = threadId ? conteudoDaThread(mensagensStore.get(messageKey), threadId) : VAZIO;
    if (!mesmoConteudo(atual.current, proximo)) atual.current = proximo;
    return atual.current;
  }, [messageKey, threadId]);
  return useSyncExternalStore(assinar, ler, ler);
}
