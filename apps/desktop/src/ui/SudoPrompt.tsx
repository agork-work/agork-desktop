import { useEffect, useState } from "react";
import { Alert, Button, Code, Group, Modal, PasswordInput, Stack, Text } from "@mantine/core";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useT } from "./i18n";

type SudoRequest = { requestId: string; command: string };
type SudoExecuted = { command: string; cached: boolean };

/** Pede permissão e senha quando o agente do chat quer rodar um comando com `sudo` (Linux). */
export function SudoPrompt() {
  const t = useT();
  const [pedido, setPedido] = useState<SudoRequest | null>(null);
  const [senha, setSenha] = useState("");
  const [executados, setExecutados] = useState<Array<{ id: number; command: string; cached: boolean }>>([]);

  useEffect(() => {
    let cancelado = false;
    let pararReq: (() => void) | undefined;
    let pararExec: (() => void) | undefined;
    listen<SudoRequest>("sudo-request", (evento) => {
      setSenha("");
      setPedido(evento.payload);
    }).then((unlisten) => { if (cancelado) unlisten(); else pararReq = unlisten; }).catch(() => {});
    listen<SudoExecuted>("sudo-executed", (evento) => {
      const id = Date.now() + Math.random();
      setExecutados((prev) => [...prev.slice(-4), { id, command: evento.payload.command, cached: evento.payload.cached }]);
      window.setTimeout(() => {
        setExecutados((prev) => prev.filter((item) => item.id !== id));
      }, 10000);
    }).then((unlisten) => { if (cancelado) unlisten(); else pararExec = unlisten; }).catch(() => {});
    return () => { cancelado = true; pararReq?.(); pararExec?.(); };
  }, []);

  const responder = (password: string | null) => {
    const atual = pedido;
    setPedido(null);
    setSenha("");
    if (atual) invoke("answer_sudo_request", { requestId: atual.requestId, password }).catch(() => {});
  };

  return (
    <>
      {executados.length > 0 && (
        <Stack
          gap="xs"
          style={{
            position: "fixed",
            right: 16,
            bottom: 16,
            zIndex: 9500,
            maxWidth: 460,
          }}
        >
          {executados.map((item) => (
            <Alert
              key={item.id}
              color="orange"
              variant="filled"
              withCloseButton
              onClose={() => setExecutados((prev) => prev.filter((x) => x.id !== item.id))}
              title={
                item.cached
                  ? t("Comando sudo executado (senha em memória)")
                  : t("Comando sudo executado")
              }
            >
              <Code block style={{ marginTop: 4 }}>{item.command}</Code>
            </Alert>
          ))}
        </Stack>
      )}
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
