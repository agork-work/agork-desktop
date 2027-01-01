import { Alert, Button, Group, Modal, Progress, Stack, Text } from "@mantine/core";
import { IconAlertCircle, IconDownload, IconExternalLink, IconRefresh } from "@tabler/icons-react";
import { invoke } from "@tauri-apps/api/core";
import { relaunch } from "@tauri-apps/plugin-process";
import type { Update } from "@tauri-apps/plugin-updater";
import { useState } from "react";
import { useT } from "./i18n";

interface Props {
  opened: boolean;
  onClose: () => void;
  currentVersion: string | null;
  updateVersion: string | null;
  pendingUpdate: Update | null;
  releaseUrl: string;
  checking: boolean;
  checkError?: string | null;
  onCheckAgain: () => Promise<void>;
}

export function UpdateModal({
  opened,
  onClose,
  currentVersion,
  updateVersion,
  pendingUpdate,
  releaseUrl,
  checking,
  checkError,
  onCheckAgain,
}: Props) {
  const t = useT();
  const [installing, setInstalling] = useState(false);
  const [downloadedBytes, setDownloadedBytes] = useState(0);
  const [totalBytes, setTotalBytes] = useState<number | null>(null);
  const [installError, setInstallError] = useState<string | null>(null);

  const progressPercent =
    totalBytes && totalBytes > 0 ? Math.min(100, Math.round((downloadedBytes / totalBytes) * 100)) : null;

  const handleInstall = async () => {
    if (!pendingUpdate || installing) return;
    setInstalling(true);
    setInstallError(null);
    setDownloadedBytes(0);
    setTotalBytes(null);
    try {
      await pendingUpdate.downloadAndInstall((event) => {
        if (event.event === "Started") {
          setTotalBytes(event.data.contentLength ?? null);
        } else if (event.event === "Progress") {
          setDownloadedBytes((prev) => prev + event.data.chunkLength);
        } else if (event.event === "Finished") {
          setTotalBytes((prev) => prev ?? downloadedBytes);
        }
      });
      await relaunch();
    } catch (error) {
      setInstallError(error instanceof Error ? error.message : String(error));
      setInstalling(false);
    }
  };

  const handleOpenRelease = () => {
    void invoke("open_external_url", { url: releaseUrl }).catch(() => {
      window.open(releaseUrl, "_blank", "noreferrer");
    });
  };

  return (
    <Modal
      opened={opened}
      onClose={() => {
        if (!installing) onClose();
      }}
      closeOnClickOutside={!installing}
      closeOnEscape={!installing}
      withCloseButton={!installing}
      title={t("Atualização do Agork")}
      centered
      size="md"
    >
      <Stack gap="md">
        <Group justify="space-between">
          <Text size="sm" c="dimmed">
            {t("Versão instalada")}
          </Text>
          <Text size="sm" fw={600}>
            {currentVersion ? `v${currentVersion}` : "—"}
          </Text>
        </Group>

        {checkError && (
          <Alert color="red" variant="light" title={t("Falha ao verificar atualizações")} icon={<IconAlertCircle size={16} />}>
            {checkError}
          </Alert>
        )}

        {updateVersion ? (
          <>
            <Group justify="space-between">
              <Text size="sm" c="dimmed">
                {t("Nova versão disponível")}
              </Text>
              <Text size="sm" fw={700} c="blue">
                v{updateVersion}
              </Text>
            </Group>

            {pendingUpdate?.body ? (
              <Text
                size="xs"
                c="dimmed"
                style={{
                  whiteSpace: "pre-wrap",
                  maxHeight: 160,
                  overflowY: "auto",
                  padding: "8px 10px",
                  borderRadius: 8,
                  background: "var(--mantine-color-default-hover)",
                }}
              >
                {pendingUpdate.body}
              </Text>
            ) : null}

            {installing ? (
              <Stack gap={6}>
                <Text size="xs" c="dimmed">
                  {progressPercent !== null
                    ? t("Baixando atualização ({percent}%)...", { percent: progressPercent })
                    : t("Baixando e instalando atualização...")}
                </Text>
                <Progress
                  aria-label={t("Baixando e instalando atualização...")}
                  value={progressPercent ?? 100}
                  animated={progressPercent === null}
                  striped={progressPercent === null}
                  size="sm"
                />
              </Stack>
            ) : null}

            {installError ? (
              <Alert color="red" icon={<IconAlertCircle size={16} />} title={t("Não foi possível atualizar automaticamente")}>
                <Text size="xs">{installError}</Text>
              </Alert>
            ) : null}

            {!pendingUpdate ? (
              <Text size="xs" c="dimmed">
                {t("A atualização automática não está disponível para este formato de instalação. Baixe a nova versão na página da release.")}
              </Text>
            ) : (
              <Text size="xs" c="dimmed">
                {t("Ao confirmar, o Agork baixará a atualização e será reiniciado automaticamente.")}
              </Text>
            )}

            <Group justify="flex-end" gap="xs" mt="xs">
              <Button variant="subtle" color="gray" onClick={onClose} disabled={installing}>
                {t("Agora não")}
              </Button>
              <Button
                variant={pendingUpdate ? "light" : "filled"}
                leftSection={<IconExternalLink size={15} />}
                onClick={handleOpenRelease}
                disabled={installing}
              >
                {t("Abrir release")}
              </Button>
              {pendingUpdate ? (
                <Button
                  leftSection={<IconDownload size={15} />}
                  onClick={() => void handleInstall()}
                  loading={installing}
                >
                  {t("Atualizar e reiniciar")}
                </Button>
              ) : null}
            </Group>
          </>
        ) : (
          <>
            <Text size="sm" c="dimmed">
              {t("Você já está usando a versão mais recente do Agork Desktop.")}
            </Text>
            <Group justify="flex-end" gap="xs" mt="xs">
              <Button
                variant="light"
                leftSection={<IconRefresh size={15} />}
                loading={checking}
                onClick={() => void onCheckAgain()}
              >
                {t("Verificar novamente")}
              </Button>
              <Button variant="subtle" color="gray" onClick={onClose}>
                {t("Fechar")}
              </Button>
            </Group>
          </>
        )}
      </Stack>
    </Modal>
  );
}
