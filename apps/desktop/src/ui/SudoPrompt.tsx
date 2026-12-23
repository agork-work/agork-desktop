import { useEffect, useState } from "react";
import { Button, Code, Group, Modal, PasswordInput, Stack, Text } from "@mantine/core";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useT } from "./i18n";

type SudoRequest = { requestId: string; command: string };

/** Pede permissão e senha quando o agente do chat quer rodar um comando com `sudo` (Linux). */
export function SudoPrompt() {
  const t = useT();
  const [pedido, setPedido] = useState<SudoRequest | null>(null);
  const [senha, setSenha] = useState("");

  useEffect(() => {
    let cancelado = false;
    let parar: (() => void) | undefined;
    listen<SudoRequest>("sudo-request", (evento) => {
      setSenha("");
      setPedido(evento.payload);
    }).then((unlisten) => { if (cancelado) unlisten(); else parar = unlisten; }).catch(() => {});
    return () => { cancelado = true; parar?.(); };
  }, []);

  const responder = (password: string | null) => {
    const atual = pedido;
    setPedido(null);
    setSenha("");
    if (atual) invoke("answer_sudo_request", { requestId: atual.requestId, password }).catch(() => {});
  };

  return (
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
  );
}
