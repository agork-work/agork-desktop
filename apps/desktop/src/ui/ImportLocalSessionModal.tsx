import { useEffect, useState } from "react";
import { Badge, Button, Group, Loader, Modal, Paper, ScrollArea, Stack, Text } from "@mantine/core";
import { IconDownload, IconRefresh, IconTerminal2 } from "@tabler/icons-react";
import {
  importarSessaoLocal,
  listarSessoesLocais,
  type ImportedCliSession,
  type LocalCliSessionSummary,
} from "../api/sessions";
import { useLanguage, useT } from "./i18n";

interface Props {
  opened: boolean;
  onClose: () => void;
  onImport: (session: ImportedCliSession) => void;
}

export function ImportLocalSessionModal({ opened, onClose, onImport }: Props) {
  const t = useT();
  const idioma = useLanguage();
  const [sessions, setSessions] = useState<LocalCliSessionSummary[]>([]);
  const [loading, setLoading] = useState(false);
  const [importingPath, setImportingPath] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function carregar() {
    setLoading(true);
    setError(null);
    try {
      const lista = await listarSessoesLocais(30);
      setSessions(lista);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    if (opened) {
      void carregar();
    }
  }, [opened]);

  async function handleImport(item: LocalCliSessionSummary) {
    setImportingPath(item.path);
    setError(null);
    try {
      const imported = await importarSessaoLocal(item.path);
      onImport(imported);
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setImportingPath(null);
    }
  }

  return (
    <Modal
      opened={opened}
      onClose={onClose}
      title={
        <Group gap="xs">
          <IconTerminal2 size={16} />
          <Text fw={600} size="sm">
            {t("Importar sessão local (Claude Code / Codex)")}
          </Text>
        </Group>
      }
      size="lg"
      centered
    >
      <Stack gap="sm">
        <Group justify="space-between">
          <Text size="xs" c="dimmed">
            {t("Assuma no Agork uma conversa iniciada no terminal local mantendo o histórico.")}
          </Text>
          <Button
            size="compact-xs"
            variant="subtle"
            leftSection={<IconRefresh size={13} />}
            loading={loading}
            onClick={() => void carregar()}
          >
            {t("Atualizar")}
          </Button>
        </Group>

        {error && (
          <Text size="xs" c="red">
            {error}
          </Text>
        )}

        {loading && sessions.length === 0 ? (
          <Group justify="center" py="xl">
            <Loader size="sm" />
          </Group>
        ) : sessions.length === 0 ? (
          <Text size="sm" c="dimmed" ta="center" py="lg">
            {t("Nenhuma sessão local do Claude Code ou Codex foi encontrada.")}
          </Text>
        ) : (
          <ScrollArea.Autosize mah={380}>
            <Stack gap="xs">
              {sessions.map((item) => (
                <Paper key={item.path} withBorder p="xs" radius="md">
                  <Group justify="space-between" wrap="nowrap" align="center">
                    <Stack gap={2} style={{ minWidth: 0, flex: 1 }}>
                      <Group gap={6} wrap="nowrap">
                        <Badge
                          size="xs"
                          variant="light"
                          color={item.source === "claude" ? "orange" : "blue"}
                        >
                          {item.source === "claude" ? "Claude Code" : "Codex"}
                        </Badge>
                        <Text size="sm" fw={500} truncate="end" title={item.title}>
                          {item.title}
                        </Text>
                      </Group>
                      <Text size="xs" c="dimmed">
                        {item.messageCountComplete ? item.messageCount : `≥${item.messageCount}`} {item.messageCount === 1 ? t("mensagem") : t("mensagens")}
                        {item.updatedAtMs
                          ? ` · ${new Date(item.updatedAtMs).toLocaleString(idioma)}`
                          : ""}
                      </Text>
                    </Stack>
                    <Button
                      size="xs"
                      variant="light"
                      leftSection={<IconDownload size={13} />}
                      loading={importingPath === item.path}
                      disabled={importingPath !== null}
                      onClick={() => void handleImport(item)}
                    >
                      {t("Importar")}
                    </Button>
                  </Group>
                </Paper>
              ))}
            </Stack>
          </ScrollArea.Autosize>
        )}
      </Stack>
    </Modal>
  );
}
