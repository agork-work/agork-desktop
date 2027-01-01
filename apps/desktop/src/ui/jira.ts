import { useCallback, useEffect, useState } from "react";
import { jiraConectado, listarTicketsJira, type JiraTicket } from "../api/jira";

const INTERVALO_MS = 5 * 60 * 1000;
const MUDOU = "agork:jira-changed";

/** Avisa o app de que o Jira foi conectado ou desconectado. */
export const avisarMudancaNoJira = () => window.dispatchEvent(new Event(MUDOU));

export interface EstadoDoJira {
  conectado: boolean;
  tickets: JiraTicket[];
  carregando: boolean;
  erro: unknown;
  recarregar: () => void;
}

/** Tickets abertos atribuídos a quem conectou, atualizados ao voltar à janela e a cada 5 minutos. */
export function useJira(): EstadoDoJira {
  const [conectado, setConectado] = useState(false);
  const [tickets, setTickets] = useState<JiraTicket[]>([]);
  const [carregando, setCarregando] = useState(false);
  const [erro, setErro] = useState<unknown>(null);

  const carregar = useCallback(async () => {
    try {
      const ligado = await jiraConectado();
      setConectado(ligado === true);
      if (ligado !== true) {
        setTickets([]);
        setErro(null);
        return;
      }
      setCarregando(true);
      setTickets(await listarTicketsJira());
      setErro(null);
    } catch (falha) {
      setErro(falha);
    } finally {
      setCarregando(false);
    }
  }, []);

  useEffect(() => {
    void carregar();
    const atualizar = () => void carregar();
    const intervalo = window.setInterval(atualizar, INTERVALO_MS);
    window.addEventListener("focus", atualizar);
    window.addEventListener(MUDOU, atualizar);
    return () => {
      window.clearInterval(intervalo);
      window.removeEventListener("focus", atualizar);
      window.removeEventListener(MUDOU, atualizar);
    };
  }, [carregar]);

  return { conectado, tickets, carregando, erro, recarregar: () => void carregar() };
}
