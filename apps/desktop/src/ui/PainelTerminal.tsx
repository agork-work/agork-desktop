import { useEffect, useRef } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { ouvirTerminal, terminalEscrever, terminalIniciar, terminalRedimensionar } from "../api/terminal";
import { useT, useTextoDoErro } from "./i18n";

// Terminal ligado ao shell do backend (PTY). Ocultar o painel não encerra o shell.
export function PainelTerminal() {
  const ref = useRef<HTMLDivElement>(null);
  // O terminal é criado uma vez; trocar o idioma não recria o shell, só muda os textos.
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const tradutores = useRef({ t, textoDoErro });
  tradutores.current = { t, textoDoErro };

  useEffect(() => {
    const termo = new Terminal({ fontFamily: "Menlo, monospace", fontSize: 13, cursorBlink: true, theme: { background: "#17191d" } });
    const ajuste = new FitAddon();
    termo.loadAddon(ajuste);
    termo.open(ref.current!);
    ajuste.fit();

    const sub = termo.onData((dados) => void terminalEscrever(dados).catch(() => {}));
    // O listen resolve depois; se a limpeza vier antes (StrictMode), remove assim que resolver.
    let parar: (() => void) | undefined;
    let cancelado = false;
    ouvirTerminal((payload) => termo.write(payload.data)).then((fn) => {
      if (cancelado) fn();
      else parar = fn;
    });
    terminalIniciar(termo.cols, termo.rows).catch((e) => {
      const { t: traduzir, textoDoErro: textoDe } = tradutores.current;
      termo.writeln(`\r\n${traduzir("Erro ao iniciar o terminal: {erro}", { erro: textoDe(e) })}`);
    });

    const observador = new ResizeObserver(() => {
      ajuste.fit();
      void terminalRedimensionar(termo.cols, termo.rows).catch(() => {});
    });
    observador.observe(ref.current!);

    return () => {
      cancelado = true;
      observador.disconnect();
      sub.dispose();
      parar?.();
      termo.dispose();
    };
  }, []);

  return <div ref={ref} style={{ position: "absolute", inset: 8 }} />;
}
