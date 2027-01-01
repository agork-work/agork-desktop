import { useEffect, useRef, useState } from "react";
import { Box, Group, Tooltip } from "@mantine/core";
import { IconArrowsMaximize, IconArrowsMinimize, IconPlus, IconX } from "@tabler/icons-react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { ouvirTerminal, terminalEscrever, terminalIniciar, terminalParar, terminalRedimensionar } from "../api/terminal";
import { useT, useTextoDoErro } from "./i18n";

interface TerminalCommandRequest { id: string; command: string }
interface TerminalTab { id: string; label: string }

export function PainelTerminal({ commandRequest, onCommandSent, maximizado, onAlternarMaximizado, onFechar, onEncerrar, visivel, worktreePath }: {
  commandRequest: TerminalCommandRequest | null;
  onCommandSent: (id: string) => void;
  maximizado: boolean;
  onAlternarMaximizado: () => void;
  /** Esconde o painel; os comandos continuam rodando. */
  onFechar: () => void;
  /** O último terminal foi fechado. */
  onEncerrar: () => void;
  visivel: boolean;
  worktreePath: string | null;
}) {
  const t = useT();
  const [tabs, setTabs] = useState<TerminalTab[]>(() => [{ id: crypto.randomUUID(), label: t("Terminal 1") }]);
  const [activeId, setActiveId] = useState(tabs[0].id);
  const addTab = () => {
    const id = crypto.randomUUID();
    setTabs((current) => [...current, { id, label: t("Terminal {valor}", { valor: current.length + 1 }) }]);
    setActiveId(id);
  };
  const closeTab = (id: string) => {
    if (tabs.length === 1) { onEncerrar(); return; }
    setTabs((current) => {
      const next = current.filter((tab) => tab.id !== id);
      if (activeId === id) setActiveId(next[Math.max(0, current.findIndex((tab) => tab.id === id) - 1)].id);
      return next;
    });
  };
  const activeTab = tabs.find((tab) => tab.id === activeId) ?? tabs[0];

  return <Box style={{ flex: 1, height: "100%", width: "100%", display: "flex", flexDirection: "column", minHeight: 0, background: "#17191d" }}>
    <Group className="terminal-tabs-bar" h={40} px="sm" gap={6} wrap="nowrap" justify="flex-end" style={{ borderBottom: "1px solid #34363b", background: "#17191d", color: "#fff", flex: "0 0 auto" }}>
      <div role="tablist" aria-label={t("Terminais")} style={{ display: "flex", alignItems: "stretch", height: "100%" }}>
        {tabs.map((tab) => <div key={tab.id} style={{ display: "flex", alignItems: "center", borderBottom: tab.id === activeTab.id ? "2px solid var(--mantine-primary-color-filled)" : "2px solid transparent" }}>
          <button type="button" role="tab" aria-selected={tab.id === activeTab.id} onClick={() => setActiveId(tab.id)} style={{ height: "100%", padding: "0 8px 0 10px", border: 0, background: "transparent", color: "#fff", font: "inherit", whiteSpace: "nowrap", cursor: "pointer" }}>{tab.label}</button>
          <button type="button" title={t("Encerrar terminal")} aria-label={t("Encerrar terminal")} onClick={() => closeTab(tab.id)} style={{ display: "grid", placeItems: "center", width: 22, height: 24, marginRight: 5, border: 0, borderRadius: 4, background: "transparent", color: "#fff", cursor: "pointer" }}><IconX size={12} style={{ color: "#fff", stroke: "#fff" }} /></button>
        </div>)}
      </div>
      <Tooltip label={t("Novo terminal")}>
        <button type="button" onClick={addTab} aria-label={t("Novo terminal")} style={{ display: "grid", placeItems: "center", width: 28, height: 28, border: 0, borderRadius: 5, background: "transparent", color: "#fff", cursor: "pointer" }}><IconPlus size={15} style={{ color: "#fff", stroke: "#fff" }} /></button>
      </Tooltip>
      <Tooltip label={maximizado ? t("Restaurar drawer") : t("Maximizar drawer")}>
        <button type="button" onClick={onAlternarMaximizado} aria-label={maximizado ? t("Restaurar drawer") : t("Maximizar drawer")} aria-pressed={maximizado} style={{ display: "grid", placeItems: "center", width: 28, height: 28, border: 0, borderRadius: 5, background: "transparent", color: "#fff", cursor: "pointer" }}>
          {maximizado ? <IconArrowsMinimize size={15} style={{ color: "#fff", stroke: "#fff" }} /> : <IconArrowsMaximize size={15} style={{ color: "#fff", stroke: "#fff" }} />}
        </button>
      </Tooltip>
      <Tooltip label={t("Esconder (os comandos continuam rodando)")}>
        <button type="button" onClick={onFechar} aria-label={t("Esconder terminal")} style={{ display: "grid", placeItems: "center", width: 28, height: 28, border: 0, borderRadius: 5, background: "transparent", color: "#fff", cursor: "pointer" }}><IconX size={15} style={{ color: "#fff", stroke: "#fff" }} /></button>
      </Tooltip>
    </Group>
    <Box style={{ flex: 1, minHeight: 0, position: "relative", overflow: "hidden" }}>
      {tabs.map((tab) => <TerminalSessionView
        key={tab.id}
        id={tab.id}
        active={visivel && tab.id === activeId}
        worktreePath={worktreePath}
        commandRequest={tab.id === activeId ? commandRequest : null}
        onCommandSent={onCommandSent}
      />)}
    </Box>
  </Box>;
}

function TerminalSessionView({ id, active, worktreePath, commandRequest, onCommandSent }: {
  id: string;
  active: boolean;
  worktreePath: string | null;
  commandRequest: TerminalCommandRequest | null;
  onCommandSent: (id: string) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const instance = useRef<Terminal | null>(null);
  const [ready, setReady] = useState(false);
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const translators = useRef({ t, textoDoErro });
  translators.current = { t, textoDoErro };
  const callback = useRef(onCommandSent);
  callback.current = onCommandSent;

  useEffect(() => {
    const root = getComputedStyle(document.documentElement);
    const term = new Terminal({
      fontFamily: root.getPropertyValue("--agork-terminal-font").trim() || "monospace",
      fontSize: Number.parseFloat(root.getPropertyValue("--agork-terminal-font-size")) || 13,
      cursorBlink: true,
      theme: { background: "#17191d" },
    });
    instance.current = term;
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(ref.current!);
    const sendSize = () => {
      if (!ref.current?.clientWidth || !ref.current.clientHeight) return;
      fit.fit();
      void terminalRedimensionar(id, term.cols, term.rows).catch(() => {});
    };
    const input = term.onData((data) => void terminalEscrever(id, data).catch(() => {}));
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    Promise.all([
      ouvirTerminal((payload) => { if (payload.id === id) term.write(payload.data); }),
      terminalIniciar(id, term.cols, term.rows, worktreePath),
    ]).then(([stopListening]) => {
      if (cancelled) stopListening();
      else { unlisten = stopListening; setReady(true); sendSize(); }
    }).catch((error) => {
      const { t: translate, textoDoErro: errorText } = translators.current;
      term.writeln(`\r\n${translate("Erro ao iniciar o terminal: {erro}", { erro: errorText(error) })}`);
    });
    const observer = new ResizeObserver(sendSize);
    observer.observe(ref.current!);
    const updateFont = () => {
      const styles = getComputedStyle(document.documentElement);
      term.options.fontFamily = styles.getPropertyValue("--agork-terminal-font").trim() || "monospace";
      term.options.fontSize = Number.parseFloat(styles.getPropertyValue("--agork-terminal-font-size")) || 13;
      sendSize();
    };
    window.addEventListener("agork:preferences-updated", updateFont);
    return () => {
      cancelled = true;
      window.removeEventListener("agork:preferences-updated", updateFont);
      observer.disconnect();
      input.dispose();
      unlisten?.();
      setReady(false);
      instance.current = null;
      term.dispose();
      void terminalParar(id).catch(() => {});
    };
  }, [id]);

  useEffect(() => {
    if (active) {
      requestAnimationFrame(() => {
        if (ref.current?.clientWidth && ref.current.clientHeight) {
          instance.current?.focus();
          const term = instance.current;
          if (term) void terminalRedimensionar(id, term.cols, term.rows).catch(() => {});
        }
      });
    }
  }, [active, id]);

  useEffect(() => {
    if (!active || !ready || !commandRequest) return;
    void terminalEscrever(id, `${commandRequest.command}\r`)
      .then(() => callback.current(commandRequest.id))
      .catch((error) => {
        const { t: translate, textoDoErro: errorText } = translators.current;
        instance.current?.writeln(`\r\n${translate("Erro ao iniciar o terminal: {erro}", { erro: errorText(error) })}`);
        callback.current(commandRequest.id);
      });
  }, [active, commandRequest, id, ready]);

  return <div ref={ref} style={{ display: active ? "block" : "none", position: "absolute", inset: 0, overflow: "hidden", background: "#17191d" }} />;
}
