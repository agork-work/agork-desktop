import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ActionIcon, Alert, Button, Group, Loader, Paper, ScrollArea, Stack, Text, Tooltip } from "@mantine/core";
import { IconBrandGoogleDrive, IconExternalLink, IconRefresh } from "@tabler/icons-react";

interface GoogleDocSummary { id: string; name: string; modifiedTime: string | null; webViewLink: string | null }

export function GoogleDocsPanel() {
  const [docs, setDocs] = useState<GoogleDocSummary[]>([]);
  const [selected, setSelected] = useState<GoogleDocSummary | null>(null);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(true);
  const [connected, setConnected] = useState<boolean | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refresh = async () => {
    setBusy(true); setError(null);
    try { setDocs(await invoke<GoogleDocSummary[]>("google_docs_list")); }
    catch (failure) { setError(String(failure)); }
    finally { setBusy(false); }
  };

  useEffect(() => {
    void invoke<{ connected: boolean }>("google_docs_status").then(async (status) => {
      setConnected(status.connected);
      if (status.connected) await refresh();
      else setBusy(false);
    }).catch((failure) => { setError(String(failure)); setBusy(false); });
  }, []);

  const openDoc = async (doc: GoogleDocSummary) => {
    setSelected(doc); setBusy(true); setError(null);
    try { setText(await invoke<string>("google_docs_read", { id: doc.id })); }
    catch (failure) { setText(""); setError(String(failure)); }
    finally { setBusy(false); }
  };

  return (
    <Stack h="100%" gap="sm" p="sm">
      {error && <Alert color="red" variant="light" withCloseButton onClose={() => setError(null)}>{error}</Alert>}
      {connected === false && <Alert color="blue" title="Conta Google desconectada">
        Conecte sua conta em Configurações &gt; Plugins para ler documentos de texto do Drive.
        <Button mt="xs" size="compact-sm" onClick={() => window.dispatchEvent(new Event("agork:settings-plugins"))}>Configurar Google Drive</Button>
      </Alert>}
      <Group justify="space-between" wrap="nowrap">
        <Group gap="xs"><IconBrandGoogleDrive size={18} /><Stack gap={0}><Text size="sm" fw={600}>Google Drive</Text><Text size="xs" c="dimmed">Leitura de documentos de texto</Text></Stack></Group>
        <Tooltip label="Atualizar lista"><ActionIcon variant="subtle" onClick={() => void refresh()} aria-label="Atualizar lista" loading={busy}><IconRefresh size={16} /></ActionIcon></Tooltip>
      </Group>
      <Group align="stretch" gap="sm" wrap="nowrap" flex={1} style={{ minHeight: 0 }}>
        <Paper withBorder radius="sm" w={240} miw={180} style={{ overflow: "hidden" }}>
          <ScrollArea h="100%" type="auto">
            <Stack gap={2} p="xs">
              {!busy && docs.length === 0 && <Text size="xs" c="dimmed" p="xs">Nenhum documento de texto disponível para esta conexão.</Text>}
              {docs.map((doc) => <Button key={doc.id} variant={selected?.id === doc.id ? "light" : "subtle"} color="gray" size="compact-sm" justify="flex-start" onClick={() => void openDoc(doc)} leftSection={<IconBrandGoogleDrive size={15} />} styles={{ label: { overflow: "hidden", textOverflow: "ellipsis" } }}>{doc.name}</Button>)}
            </Stack>
          </ScrollArea>
        </Paper>
        <Stack flex={1} gap="xs" style={{ minWidth: 0, minHeight: 0 }}>
          {selected ? <>
            <Group justify="space-between" wrap="nowrap"><Text size="sm" fw={550} truncate>{selected.name}</Text>
              {selected.webViewLink && <Tooltip label="Abrir no Google Docs"><ActionIcon component="a" href={selected.webViewLink} target="_blank" rel="noreferrer" variant="subtle" aria-label="Abrir no Google Docs"><IconExternalLink size={16} /></ActionIcon></Tooltip>}
            </Group>
            <ScrollArea flex={1} type="auto" p="sm" style={{ border: "1px solid var(--mantine-color-default-border)", borderRadius: "var(--mantine-radius-sm)" }}>
              <Text size="sm" style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere", fontFamily: "var(--agork-font-family)" }}>{text}</Text>
            </ScrollArea>
          </> : <Group flex={1} justify="center"><Text size="sm" c="dimmed">Selecione um documento para ler.</Text></Group>}
          {busy && <Group gap="xs"><Loader size={12} /><Text size="xs" c="dimmed">Carregando…</Text></Group>}
        </Stack>
      </Group>
    </Stack>
  );
}
