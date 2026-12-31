import { useCallback, useEffect, useState } from "react";
import {
  Alert,
  Button,
  Group,
  Modal,
  Paper,
  PasswordInput,
  SegmentedControl,
  Stack,
  Text,
} from "@mantine/core";
import { invoke } from "@tauri-apps/api/core";
import {
  iniciarDeviceFlowGitHub,
  salvarTokenGitHubApp,
  verificarDeviceFlowGitHub,
  type GitHubAppStatus,
  type GitHubDeviceFlowStart,
} from "../api/git";
import { useTextoDoErro, useT } from "./i18n";

const DEFAULT_OAUTH_CLIENT_ID = "Ov23liHC7SVqJe2Yj18r";

export interface GitHubConnectModalProps {
  opened: boolean;
  onClose: () => void;
  projectPath?: string | null;
  projectName?: string | null;
  onConnected: (status: GitHubAppStatus) => void;
}

export function GitHubConnectModal({
  opened,
  onClose,
  projectPath = null,
  projectName = null,
  onConnected,
}: GitHubConnectModalProps) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const [authMode, setAuthMode] = useState<"device" | "pat">("device");
  const [pat, setPat] = useState("");
  const [deviceFlow, setDeviceFlow] = useState<GitHubDeviceFlowStart | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!opened) {
      setDeviceFlow(null);
      setError(null);
      setPat("");
      setBusy(false);
    }
  }, [opened]);

  const verificarAutorizacao = useCallback(
    async (deviceCode: string): Promise<"authorized" | "pending" | "slow_down" | "stop"> => {
      try {
        const res = await verificarDeviceFlowGitHub(DEFAULT_OAUTH_CLIENT_ID, deviceCode, projectPath);
        if (res.status === "authorized" && res.account) {
          setDeviceFlow(null);
          setError(null);
          onConnected(res.account);
          onClose();
          return "authorized";
        }
        if (res.status === "pending") return "pending";
        if (res.status === "slow_down") return "slow_down";
        setError(res.message ?? t("Autorização não concluída."));
        return "stop";
      } catch (err) {
        setError(textoDoErro(err));
        return "stop";
      }
    },
    [onClose, onConnected, projectPath, textoDoErro],
  );

  useEffect(() => {
    if (!deviceFlow || !opened) return;
    let cancelled = false;
    let delayMs = Math.max(5, deviceFlow.interval) * 1000;
    let timer: ReturnType<typeof setTimeout> | null = null;
    const poll = async () => {
      if (cancelled) return;
      const outcome = await verificarAutorizacao(deviceFlow.deviceCode);
      if (cancelled || outcome === "authorized" || outcome === "stop") return;
      if (outcome === "slow_down") delayMs += 5000;
      timer = setTimeout(() => void poll(), delayMs);
    };
    timer = setTimeout(() => void poll(), delayMs);
    return () => {
      cancelled = true;
      if (timer) clearTimeout(timer);
    };
  }, [deviceFlow, opened, verificarAutorizacao]);

  const handleClose = () => {
    setDeviceFlow(null);
    setError(null);
    onClose();
  };

  return (
    <Modal
      opened={opened}
      onClose={handleClose}
      title={projectName ? t("Conectar GitHub — {projectName}", { projectName }) : t("Conectar GitHub (Cliente Agork)")}
      centered
      size="md"
    >
      <Stack gap="md">
        <Text size="xs" c="dimmed">
          {projectName
            ? t("Esta conta do GitHub será usada exclusivamente no projeto \"{projectName}\".", { projectName })
            : t("Cada projeto pode usar uma conta do GitHub diferente.")}
        </Text>

        <SegmentedControl
          value={authMode}
          onChange={(val) => {
            setAuthMode(val as "device" | "pat");
            setError(null);
          }}
          data={[
            { value: "device", label: t("Login no GitHub (OAuth)") },
            { value: "pat", label: "Personal Access Token" },
          ]}
        />

        {authMode === "device" ? (
          <Stack gap="sm">
            {!deviceFlow ? (
              <Stack gap="xs">
                <Text size="xs" c="dimmed">
                  {t("Clique abaixo para abrir o GitHub no navegador, digitar o código de 8 caracteres e autorizar o Agork para este projeto.")}
                </Text>
                <Button
                  size="sm"
                  loading={busy}
                  onClick={async () => {
                    setBusy(true);
                    setError(null);
                    try {
                      const flow = await iniciarDeviceFlowGitHub(DEFAULT_OAUTH_CLIENT_ID);
                      setDeviceFlow(flow);
                      void invoke("open_external_url", { url: flow.verificationUri }).catch(() => {});
                    } catch (err) {
                      setError(textoDoErro(err));
                    } finally {
                      setBusy(false);
                    }
                  }}
                >
                  {t("Conectar com GitHub")}
                </Button>
              </Stack>
            ) : (
              <Paper p="md" radius="md" withBorder>
                <Stack gap="xs" align="center">
                  <Text size="xs" c="dimmed">{t("Digite este código no GitHub e clique em Authorize")}:</Text>
                  <Text size="xl" fw={700} ff="monospace" style={{ letterSpacing: "0.14em" }}>
                    {deviceFlow.userCode}
                  </Text>
                  <Group gap="xs">
                    <Button
                      size="xs"
                      variant="light"
                      onClick={() => void navigator.clipboard.writeText(deviceFlow.userCode)}
                    >
                      {t("Copiar código")}
                    </Button>
                    <Button
                      size="xs"
                      variant="default"
                      onClick={() => void invoke("open_external_url", { url: deviceFlow.verificationUri }).catch(() => {})}
                    >
                      {t("Abrir GitHub")}
                    </Button>
                  </Group>
                  <Text size="xs" c="dimmed" ta="center">
                    {t("Aguardando autorização automaticamente…")}
                  </Text>
                </Stack>
              </Paper>
            )}
          </Stack>
        ) : (
          <Stack gap="sm">
            <Text size="xs" c="dimmed">
              {t("Cole um Personal Access Token (classic ou fine-grained) com escopos")} <code>repo</code>, <code>read:user</code>, <code>read:org</code>, <code>project</code> e <code>read:project</code>{t(". O token fica salvo apenas para este projeto no cofre do sistema operacional.")}
            </Text>
            <PasswordInput
              label="GitHub Token"
              placeholder="ghp_... ou github_pat_..."
              value={pat}
              onChange={(e) => {
                const value = e.currentTarget.value;
                setPat(value);
              }}
            />
            <Group justify="flex-end">
              <Button
                size="sm"
                loading={busy}
                disabled={!pat.trim()}
                onClick={async () => {
                  setBusy(true);
                  setError(null);
                  try {
                    const st = await salvarTokenGitHubApp(pat.trim(), projectPath);
                    setPat("");
                    onConnected(st);
                    onClose();
                  } catch (err) {
                    setError(textoDoErro(err));
                  } finally {
                    setBusy(false);
                  }
                }}
              >
                {t("Salvar e conectar")}
              </Button>
            </Group>
          </Stack>
        )}

        {error && (
          <Alert color="red" variant="light">
            {error}
          </Alert>
        )}
      </Stack>
    </Modal>
  );
}
