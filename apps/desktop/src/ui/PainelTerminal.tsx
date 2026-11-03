import { useEffect, useRef, useState } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { ouvirTerminal, terminalEscrever, terminalIniciar, terminalRedimensionar } from "../api/terminal";
import { useT, useTextoDoErro } from "./i18n";

interface TerminalCommandRequest {
  id: string;
  command: string;
}

// Terminal ligado ao shell do backend (PTY). Ocultar o painel não encerra o shell.
export function PainelTerminal({ commandRequest, onCommandSent }: {
  commandRequest: TerminalCommandRequest | null;
  onCommandSent: (id: string) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const terminalInstancia = useRef<Terminal | null>(null);
  // O terminal é criado uma vez; trocar o idioma não recria o shell, só muda os textos.
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const tradutores = useRef({ t, textoDoErro });
  tradutores.current = { t, textoDoErro };
  const callbackComando = useRef(onCommandSent);
  callbackComando.current = onCommandSent;
  const requestAtual = useRef(commandRequest);
  requestAtual.current = commandRequest;
  const [terminalReady, setTerminalReady] = useState(false);

  useEffect(() => {
    const estilosRaiz = getComputedStyle(document.documentElement);
    const termo = new Terminal({
      fontFamily: estilosRaiz.getPropertyValue("--agork-terminal-font").trim() || "monospace",
      fontSize: Number.parseFloat(estilosRaiz.getPropertyValue("--agork-terminal-font-size")) || 13,
      cursorBlink: true,
      theme: { background: "#17191d" },
    });
    terminalInstancia.current = termo;
    const ajuste = new FitAddon();
    termo.loadAddon(ajuste);
    termo.open(ref.current!);
    ajuste.fit();

    const sub = termo.onData((dados) => void terminalEscrever(dados).catch(() => {}));
    // O listen resolve depois; se a limpeza vier antes (StrictMode), remove assim que resolver.
    let parar: (() => void) | undefined;
    let cancelado = false;
    const listenerPronto = ouvirTerminal((payload) => termo.write(payload.data));
    const terminalPronto = terminalIniciar(termo.cols, termo.rows);
    Promise.all([listenerPronto, terminalPronto]).then(([fn]) => {
      if (cancelado) fn();
      else {
        parar = fn;
        setTerminalReady(true);
      }
    }).catch((e) => {
      const { t: traduzir, textoDoErro: textoDe } = tradutores.current;
      termo.writeln(`\r\n${traduzir("Erro ao iniciar o terminal: {erro}", { erro: textoDe(e) })}`);
      const id = requestAtual.current?.id;
      if (id) callbackComando.current(id);
    });

    const observador = new ResizeObserver(() => {
      ajuste.fit();
      void terminalRedimensionar(termo.cols, termo.rows).catch(() => {});
    });
    observador.observe(ref.current!);
    const atualizarFonte = () => {
      const estilos = getComputedStyle(document.documentElement);
      termo.options.fontFamily = estilos.getPropertyValue("--agork-terminal-font").trim() || "monospace";
      termo.options.fontSize = Number.parseFloat(estilos.getPropertyValue("--agork-terminal-font-size")) || 13;
      ajuste.fit();
      void terminalRedimensionar(termo.cols, termo.rows).catch(() => {});
    };
    window.addEventListener("agork:preferences-updated", atualizarFonte);

    return () => {
      cancelado = true;
      window.removeEventListener("agork:preferences-updated", atualizarFonte);
      observador.disconnect();
      sub.dispose();
      parar?.();
      terminalInstancia.current = null;
      termo.dispose();
    };
  }, []);

  useEffect(() => {
    if (!terminalReady || !commandRequest) return;
    void terminalEscrever(`${commandRequest.command}\r`)
      .then(() => callbackComando.current(commandRequest.id))
      .catch((error) => {
        const { t: traduzir, textoDoErro: textoDe } = tradutores.current;
        terminalInstancia.current?.writeln(`\r\n${traduzir("Erro ao iniciar o terminal: {erro}", { erro: textoDe(error) })}`);
        callbackComando.current(commandRequest.id);
      });
  }, [commandRequest, terminalReady]);

  return <div ref={ref} style={{ position: "absolute", inset: 0, overflow: "hidden", background: "#17191d" }} />;
}
