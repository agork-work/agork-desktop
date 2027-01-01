import { useEffect, useRef, useState } from "react";
import { Alert, Button, Code, Group, Modal, PasswordInput, Stack, Text } from "@mantine/core";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useT } from "./i18n";

type SudoRequest = { requestId: string; command: string };
type SudoExecuted = { command: string; cached: boolean };

/** Pede permissão e senha quando o agente do chat quer rodar um comando com `sudo` (Linux). */
export function SudoPrompt() {
  const t = useT();
  const [pedidos, setPedidos] = useState<SudoRequest[]>([]);
  const pedido = pedidos[0] ?? null;
  const pedidoAtual = useRef<string | null>(null);
  pedidoAtual.current = pedido?.requestId ?? null;
  const [senha, setSenha] = useState("");
  const [executados, setExecutados] = useState<Array<{ id: number; command: string; cached: boolean }>>([]);
  const [visiveis, setVisiveis] = useState<number[]>([]);
  const [historicoAberto, setHistoricoAberto] = useState(false);

  useEffect(() => {
    let cancelado = false;
    let pararReq: (() => void) | undefined;
    let pararExec: (() => void) | undefined;
    let pararExp: (() => void) | undefined;
    listen<SudoRequest>("sudo-request", (evento) => {
      setPedidos((prev) => [...prev, evento.payload]);
    }).then((unlisten) => { if (cancelado) unlisten(); else pararReq = unlisten; }).catch(() => {});
    listen<SudoExecuted>("sudo-executed", (evento) => {
      const id = Date.now() + Math.random();
      setExecutados((prev) => [...prev, { id, command: evento.payload.command, cached: evento.payload.cached }]);
      setVisiveis((prev) => [...prev.slice(-4), id]);
      window.setTimeout(() => {
        setVisiveis((prev) => prev.filter((item) => item !== id));
      }, 10000);
    }).then((unlisten) => { if (cancelado) unlisten(); else pararExec = unlisten; }).catch(() => {});
    listen<{ requestId: string }>("sudo-request-expired", ({ payload }) => {
      if (pedidoAtual.current === payload.requestId) setSenha("");
      setPedidos((prev) => prev.filter((item) => item.requestId !== payload.requestId));
    }).then((unlisten) => { if (cancelado) unlisten(); else pararExp = unlisten; }).catch(() => {});
    return () => { cancelado = true; pararReq?.(); pararExec?.(); pararExp?.(); };
  }, []);

  const responder = (password: string | null) => {
    const atual = pedido;
    if (atual) setPedidos((prev) => prev.filter((item) => item.requestId !== atual.requestId));
    setSenha("");
    if (atual) invoke("answer_sudo_request", { requestId: atual.requestId, password }).catch(() => {});
  };

  return (
    <>
      {executados.length > 0 && (
        <Button size="xs" variant="light" color="orange" onClick={() => setHistoricoAberto(true)}
          style={{ position: "fixed", right: 16, bottom: 16, zIndex: 9500 }}>
          {t("Atividade sudo")} ({executados.length})
        </Button>
      )}
      {visiveis.length > 0 && (
        <Stack
          gap="xs"
          style={{
            position: "fixed",
            right: 16,
            bottom: 56,
            zIndex: 9500,
            maxWidth: 460,
          }}
        >
          {executados.filter((item) => visiveis.includes(item.id)).map((item) => (
            <Alert
              key={item.id}
              color="orange"
              variant="filled"
              withCloseButton
              onClose={() => setExecutados((prev) => prev.filter((x) => x.id !== item.id))}
              title={
                item.cached
                  ? t("Comando sudo autorizado (senha em memória)")
                  : t("Comando sudo autorizado")
              }
            >
              <Code block style={{ marginTop: 4 }}>{item.command}</Code>
            </Alert>
          ))}
        </Stack>
      )}
      <Modal opened={historicoAberto} onClose={() => setHistoricoAberto(false)} title={t("Atividade sudo")} centered>
        <Stack gap="sm" mah={400} style={{ overflowY: "auto" }}>
          {[...executados].reverse().map((item) => (
            <Stack key={item.id} gap={4}>
              <Text size="xs" c="dimmed">{item.cached ? t("Comando sudo autorizado (senha em memória)") : t("Comando sudo autorizado")}</Text>
              <Code block>{item.command}</Code>
            </Stack>
          ))}
        </Stack>
      </Modal>
      <Modal opened={pedido !== null} onClose={() => responder(null)} title={t("Permitir comando com sudo?")} closeOnClickOutside={false} centered>
        <Stack gap="sm">
          <Text size="sm">{t("O agente quer executar o comando abaixo com privilégios de administrador. A senha fica só na memória por 5 minutos.")}</Text>
          <Code block>{pedido?.command}</Code>
          <PasswordInput
            label={t("Senha de administrador")}
            value={senha}
            onChange={(e) => setSenha(e.currentTarget.value)}
            onKeyDown={(e) => { if (e.key === "Enter" && senha) responder(senha); }}
            autoFocus
            data-autofocus
          />
          <Group justify="flex-end">
            <Button variant="default" onClick={() => responder(null)}>{t("Negar")}</Button>
            <Button disabled={!senha} onClick={() => responder(senha)}>{t("Permitir")}</Button>
          </Group>
        </Stack>
      </Modal>
    </>
  );
}
