import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Alert, Badge, Button, Group, Paper, Stack, Switch, Text, TextInput } from "@mantine/core";

interface PluginStatus {
  enabled: boolean;
  clientIdConfigured: boolean;
  clientId: string | null;
  connected: boolean;
  account: string | null;
}

export function GoogleDrivePluginSettings() {
  const [status, setStatus] = useState<PluginStatus | null>(null);
  const [clientId, setClientId] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = async () => {
    const current = await invoke<PluginStatus>("google_docs_status");
    setStatus(current);
    setClientId(current.clientId ?? "");
  };

  useEffect(() => { void load().catch((failure) => setError(String(failure))); }, []);

  const toggle = async (enabled: boolean) => {
    setBusy(true); setError(null);
    try {
      const current = await invoke<PluginStatus>("google_docs_set_enabled", { enabled });
      setStatus(current);
      window.dispatchEvent(new CustomEvent("agork:google-drive-plugin-changed", { detail: enabled }));
    } catch (failure) { setError(String(failure)); }
    finally { setBusy(false); }
  };

  const saveClientId = async () => {
    setBusy(true); setError(null);
    try { setStatus(await invoke<PluginStatus>("google_docs_set_client_id", { clientId: clientId.trim() })); }
    catch (failure) { setError(String(failure)); }
    finally { setBusy(false); }
  };

  const connect = async () => {
    setBusy(true); setError(null);
    try {
      if (!status?.enabled) throw new Error("Ative o plugin antes de conectar uma conta Google.");
      if (!status.clientIdConfigured) throw new Error("Configure o OAuth Client ID antes de conectar.");
      setStatus(await invoke<PluginStatus>("google_docs_connect"));
      window.dispatchEvent(new CustomEvent("agork:google-drive-plugin-changed", { detail: true }));
    } catch (failure) { setError(String(failure)); }
    finally { setBusy(false); }
  };

  const disconnect = async () => {
    setBusy(true); setError(null);
    try {
      setStatus(await invoke<PluginStatus>("google_docs_disconnect"));
      window.dispatchEvent(new Event("agork:google-drive-account-disconnected"));
    }
    catch (failure) { setError(String(failure)); }
    finally { setBusy(false); }
  };

  if (!status) return <Text size="sm" c="dimmed">Carregando configurações do plugin…</Text>;

  return (
    <Stack gap="md">
      {error && <Alert color="red" variant="light" withCloseButton onClose={() => setError(null)}>{error}</Alert>}
      <Paper withBorder p="md" radius="md">
        <Stack gap="md">
          <Group justify="space-between" align="center" wrap="nowrap">
            <BoxTitle />
            <Switch checked={status.enabled} disabled={busy} label={status.enabled ? "Ativado" : "Desativado"} onChange={(event) => void toggle(event.currentTarget.checked)} />
          </Group>
          <Text size="sm" c="dimmed">Quando ativado, permite adicionar conexões do Google Drive como projetos e ler documentos Google em modo somente leitura. Desativar oculta esses projetos e interrompe as chamadas; a conta permanece salva até você desconectá-la.</Text>
          {status.enabled && <>
            <TextInput label="OAuth Client ID para computador" placeholder="123...apps.googleusercontent.com" value={clientId} onChange={(event) => setClientId(event.currentTarget.value)} />
            <Group justify="space-between" wrap="wrap">
              <Badge variant="light" color={status.connected ? "green" : "gray"}>
                {status.connected ? `Conectado${status.account ? ` · ${status.account}` : ""}` : "Conta não conectada"}
              </Badge>
              <Group gap="xs">
                <Button size="xs" variant="default" onClick={() => void saveClientId()} loading={busy} disabled={!clientId.trim() || clientId.trim() === status.clientId}>Salvar Client ID</Button>
                {status.connected ? <Button size="xs" variant="subtle" color="red" onClick={() => void disconnect()} loading={busy}>Desconectar conta</Button> : <Button size="xs" onClick={() => void connect()} loading={busy} disabled={!status.clientIdConfigured}>Conectar conta</Button>}
              </Group>
            </Group>
            {!status.clientIdConfigured && <Text size="xs" c="dimmed">Informe o Client ID do app OAuth configurado no Google Cloud e habilite as APIs Google Drive e Google Docs.</Text>}
          </>}
        </Stack>
      </Paper>
    </Stack>
  );
}

function BoxTitle() {
  return <Stack gap={2}><Text fw={600}>Google Drive</Text><Text size="xs" c="dimmed">Conexão com Google Docs e Drive</Text></Stack>;
}
