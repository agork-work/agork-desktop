import { Alert, Badge, Button, Code, Group, Stack, Text, TextInput } from "@mantine/core";
import { IconCheck, IconCopy, IconExternalLink } from "@tabler/icons-react";
import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  cloudDisconnect,
  cloudGatewayProvider,
  cloudPollLogin,
  cloudStartLogin,
  cloudStatus,
  cloudSyncSkills,
  type CloudAccountStatus,
  type CloudDeviceCodeStart,
  type GatewayProviderConfig,
} from "../api/cloud";
import { useT } from "./i18n";

function mensagem(e: unknown): string {
  return e instanceof Error ? e.message : typeof e === "string" ? e : JSON.stringify(e);
}

/** Conta do agork-server: opcional. Sem conta conectada, o app funciona normalmente. */
export function CloudAccountSettings() {
  const t = useT();
  const [status, setStatus] = useState<CloudAccountStatus | null>(null);
  const [serverUrl, setServerUrl] = useState("");
  const [login, setLogin] = useState<CloudDeviceCodeStart | null>(null);
  const [gateway, setGateway] = useState<GatewayProviderConfig | null>(null);
  const [busy, setBusy] = useState(false);
  const [copiedCode, setCopiedCode] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const timer = useRef<number | null>(null);
  const expireTimer = useRef<number | null>(null);

  const refresh = useCallback(async () => {
    try {
      const s = await cloudStatus();
      setStatus(s);
      if (s.serverUrl) setServerUrl((cur) => cur || s.serverUrl);
      setGateway(s.connected ? await cloudGatewayProvider() : null);
    } catch (e) {
      setError(mensagem(e));
    }
  }, []);

  const stopPolling = useCallback(() => {
    if (timer.current) window.clearInterval(timer.current);
    timer.current = null;
    if (expireTimer.current) window.clearTimeout(expireTimer.current);
    expireTimer.current = null;
  }, []);

  useEffect(() => {
    void refresh();
    return () => {
      stopPolling();
    };
  }, [refresh, stopPolling]);

  const iniciarLogin = async () => {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const start = await cloudStartLogin(serverUrl);
      setLogin(start);
      stopPolling();
      if (start.verificationUri) {
        void invoke("open_external_url", { url: start.verificationUri }).catch(() => {});
      }
      if (start.expiresIn > 0) {
        expireTimer.current = window.setTimeout(() => {
          stopPolling();
          setLogin(null);
          setError(t("O código de login expirou. Tente novamente."));
        }, start.expiresIn * 1000);
      }
      timer.current = window.setInterval(async () => {
        try {
          const s = await cloudPollLogin(start.deviceCode);
          if (s.connected) {
            stopPolling();
            setLogin(null);
            setStatus(s);
            setGateway(await cloudGatewayProvider());
            setNotice(t("Conta conectada."));
          }
        } catch (e) {
          stopPolling();
          setLogin(null);
          setError(mensagem(e));
        }
      }, Math.max(2, start.interval) * 1000);
    } catch (e) {
      setError(mensagem(e));
    } finally {
      setBusy(false);
    }
  };

  const desconectar = async () => {
    setBusy(true);
    setError(null);
    try {
      setStatus(await cloudDisconnect());
      setGateway(null);
      setNotice(t("Conta desconectada."));
    } catch (e) {
      setError(mensagem(e));
    } finally {
      setBusy(false);
    }
  };

  const sincronizarSkills = async () => {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const r = await cloudSyncSkills();
      setNotice(
        `${r.updated.length} skill(s) sincronizada(s)` +
          (r.backedUpConflicts.length
            ? `; cópia local guardada em conflito: ${r.backedUpConflicts.join(", ")}.`
            : "."),
      );
    } catch (e) {
      setError(mensagem(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Stack gap="sm">
      <Group gap="xs">
        <Text size="sm" fw={600}>{t("Conta Agork")}</Text>
        <Badge size="xs" color={status?.connected ? "green" : "gray"} variant="light">
          {status?.connected ? t("Conectada") : t("Sem conta")}
        </Badge>
      </Group>
      <Text size="xs" c="dimmed">
        {t("Opcional. Sem conta conectada, o Agork funciona normalmente. O token fica no cofre local criptografado e apenas totais de uso (sem prompts nem código) são enviados.")}
      </Text>

      {error && <Alert color="red" variant="light" withCloseButton onClose={() => setError(null)}>{error}</Alert>}
      {notice && <Alert color="green" variant="light" withCloseButton onClose={() => setNotice(null)}>{notice}</Alert>}

      {status?.connected ? (
        <Stack gap="xs">
          <Text size="sm">{t("Conta")}: {status.accountEmail ?? "—"}</Text>
          <Text size="xs" c="dimmed">
            {t("Dispositivo")}: {status.deviceId ? `${t("registrado")} (${status.deviceId})` : t("não registrado")}
          </Text>
          <Text size="xs" c="dimmed">{t("Servidor")}: {status.serverUrl}</Text>
          {gateway && (
            <Text size="xs" c="dimmed">
              {t("Gateway de modelos")}: <Code>{gateway.baseUrl}</Code>
            </Text>
          )}
          <Group gap="xs">
            <Button size="xs" variant="light" loading={busy} onClick={() => void sincronizarSkills()}>
              {t("Sincronizar skills")}
            </Button>
            <Button size="xs" color="red" variant="subtle" loading={busy} onClick={() => void desconectar()}>
              {t("Desconectar")}
            </Button>
          </Group>
        </Stack>
      ) : login ? (
        <Stack gap="xs">
          <Text size="sm">{t("Aprove o login na web com o código:")}</Text>
          <Code block fz="lg">{login.userCode}</Code>
          <Text size="xs" c="dimmed">{login.verificationUri}</Text>
          <Group gap="xs">
            <Button
              size="xs"
              variant="light"
              leftSection={<IconExternalLink size={14} />}
              onClick={() => void invoke("open_external_url", { url: login.verificationUri }).catch(() => {})}
            >
              {t("Abrir no navegador")}
            </Button>
            <Button
              size="xs"
              variant="default"
              leftSection={copiedCode ? <IconCheck size={14} /> : <IconCopy size={14} />}
              onClick={() => {
                void navigator.clipboard.writeText(login.userCode).then(() => {
                  setCopiedCode(true);
                  window.setTimeout(() => setCopiedCode(false), 1500);
                }).catch(() => {});
              }}
            >
              {copiedCode ? t("Copiado") : t("Copiar código")}
            </Button>
            <Button size="xs" variant="subtle" onClick={() => { stopPolling(); setLogin(null); }}>
              {t("Cancelar")}
            </Button>
          </Group>
          <Text size="xs" c="dimmed">{t("Aguardando aprovação…")}</Text>
        </Stack>
      ) : (
        <Group align="flex-end" gap="xs">
          <TextInput
            label={t("URL do agork-server")}
            placeholder="https://agork.exemplo.com"
            value={serverUrl}
            onChange={(e) => setServerUrl(e.currentTarget.value)}
            style={{ flex: 1 }}
          />
          <Button size="xs" loading={busy} disabled={!serverUrl.trim()} onClick={() => void iniciarLogin()}>
            {t("Conectar conta")}
          </Button>
        </Group>
      )}
    </Stack>
  );
}
