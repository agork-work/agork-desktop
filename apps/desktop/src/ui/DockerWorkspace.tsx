import { useCallback, useEffect, useState } from "react";
import {
  ActionIcon,
  Alert,
  Badge,
  Box,
  Button,
  Code,
  Divider,
  Group,
  ScrollArea,
  Stack,
  Text,
  TextInput,
  Title,
  Tooltip,
} from "@mantine/core";
import {
  IconDownload,
  IconFolder,
  IconNetwork,
  IconPlayerPlay,
  IconPlayerStop,
  IconRefresh,
  IconTerminal2,
  IconTrash,
} from "@tabler/icons-react";
import {
  execContainerDocker,
  excluirContainerDocker,
  iniciarContainerDocker,
  inspecionarRedeDocker,
  listarImagensDocker,
  logsContainerDocker,
  logsStackDocker,
  pararContainerDocker,
  pruneImagensDocker,
  pullImagemDocker,
  type DockerContainer,
  type DockerExecResult,
  type DockerImage,
  type DockerStack,
} from "../api/docker";
import { TextoDoErro, useT } from "./i18n";

export type DockerStackSection = "containers" | "networking" | "logs" | "mounts" | "images";

export type DockerSelection =
  | { kind: "stack"; stackName: string; section: DockerStackSection }
  | { kind: "container"; stackName: string; containerId: string };

interface DockerWorkspaceProps {
  stacks: DockerStack[];
  selection: DockerSelection | null;
  onSelect: (selection: DockerSelection) => void;
  onRefresh: () => Promise<void>;
}

export function DockerWorkspace({ stacks, selection, onSelect, onRefresh }: DockerWorkspaceProps) {
  const t = useT();
  const [logs, setLogs] = useState("");
  const [loadingLogs, setLoadingLogs] = useState(false);
  const [execCmd, setExecCmd] = useState("");
  const [execRunning, setExecRunning] = useState(false);
  const [execResult, setExecResult] = useState<DockerExecResult | null>(null);
  const [images, setImages] = useState<DockerImage[]>([]);
  const [pullImageName, setPullImageName] = useState("");
  const [actionBusy, setActionBusy] = useState(false);
  const [feedback, setFeedback] = useState<string | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [selectedNetwork, setSelectedNetwork] = useState<string | null>(null);
  const [networkDetails, setNetworkDetails] = useState<string>("");

  const selectedStack = selection
    ? stacks.find((s) => s.name === selection.stackName) ?? null
    : stacks[0] ?? null;

  const selectedContainer: DockerContainer | null =
    selection?.kind === "container"
      ? selectedStack?.containers.find((c) => c.id === selection.containerId) ?? null
      : null;

  const loadLogs = useCallback(async () => {
    if (!selection) return;
    setLoadingLogs(true);
    setError(null);
    try {
      if (selection.kind === "container") {
        setLogs(await logsContainerDocker(selection.containerId, 300));
      } else if (selection.section === "logs") {
        setLogs(await logsStackDocker(selection.stackName, 120));
      }
    } catch (err) {
      setError(err);
    } finally {
      setLoadingLogs(false);
    }
  }, [selection]);

  const loadImages = useCallback(async () => {
    try {
      setImages(await listarImagensDocker());
    } catch (err) {
      setError(err);
    }
  }, []);

  useEffect(() => {
    setExecResult(null);
    setFeedback(null);
    setError(null);
    if (selection?.kind === "container" || (selection?.kind === "stack" && selection.section === "logs")) {
      void loadLogs();
    }
    if (selection?.kind === "stack" && selection.section === "images") {
      void loadImages();
    }
  }, [selection, loadLogs, loadImages]);

  const runContainerAction = async (fn: () => Promise<void>) => {
    setActionBusy(true);
    setError(null);
    try {
      await fn();
      await onRefresh();
    } catch (err) {
      setError(err);
    } finally {
      setActionBusy(false);
    }
  };

  const handleExec = async () => {
    if (!selectedContainer || !execCmd.trim()) return;
    setExecRunning(true);
    setError(null);
    try {
      const res = await execContainerDocker(selectedContainer.id, execCmd.trim());
      setExecResult(res);
    } catch (err) {
      setError(err);
    } finally {
      setExecRunning(false);
    }
  };

  const handlePrune = async () => {
    setActionBusy(true);
    setError(null);
    try {
      const out = await pruneImagensDocker();
      setFeedback(out.trim() || t("Prune concluído."));
      await loadImages();
      await onRefresh();
    } catch (err) {
      setError(err);
    } finally {
      setActionBusy(false);
    }
  };

  const handlePull = async () => {
    if (!pullImageName.trim()) return;
    setActionBusy(true);
    setError(null);
    try {
      const out = await pullImagemDocker(pullImageName.trim());
      setFeedback(out.trim() || t("Imagem baixada."));
      setPullImageName("");
      await loadImages();
      await onRefresh();
    } catch (err) {
      setError(err);
    } finally {
      setActionBusy(false);
    }
  };

  if (!selectedStack) {
    return (
      <Stack align="center" justify="center" h="100%" p="xl">
        <Text c="dimmed" size="sm">
          {t("Nenhum container ou stack Docker encontrado.")}
        </Text>
      </Stack>
    );
  }

  if (selection?.kind === "container" && selectedContainer) {
    const running = selectedContainer.state === "running";
    return (
      <Stack h="100%" p="md" gap="md">
        <Group justify="space-between" align="center">
          <Group gap="xs">
            <Title order={4}>{selectedContainer.name}</Title>
            <Badge color={running ? "green" : "gray"} variant="light">
              {selectedContainer.status || selectedContainer.state}
            </Badge>
          </Group>
          <Group gap="xs">
            {running ? (
              <Button
                size="xs"
                variant="light"
                color="orange"
                leftSection={<IconPlayerStop size={14} />}
                loading={actionBusy}
                onClick={() => void runContainerAction(() => pararContainerDocker(selectedContainer.id))}
              >
                {t("Parar")}
              </Button>
            ) : (
              <Button
                size="xs"
                variant="light"
                color="green"
                leftSection={<IconPlayerPlay size={14} />}
                loading={actionBusy}
                onClick={() => void runContainerAction(() => iniciarContainerDocker(selectedContainer.id))}
              >
                {t("Iniciar")}
              </Button>
            )}
            <Button
              size="xs"
              variant="light"
              color="red"
              leftSection={<IconTrash size={14} />}
              loading={actionBusy}
              onClick={() => void runContainerAction(() => excluirContainerDocker(selectedContainer.id))}
            >
              {t("Excluir")}
            </Button>
            <Tooltip label={t("Atualizar logs")}>
              <ActionIcon variant="subtle" onClick={() => void loadLogs()} loading={loadingLogs}>
                <IconRefresh size={16} />
              </ActionIcon>
            </Tooltip>
          </Group>
        </Group>

        {error !== null && (
          <Alert color="red" variant="light">
            <TextoDoErro erro={error} />
          </Alert>
        )}

        <Text size="xs" c="dimmed" fw={600} tt="uppercase">
          {t("Logs do container")}
        </Text>
        <ScrollArea flex={1} mih={180} type="auto">
          <Code block>{logs || t("Sem logs disponíveis.")}</Code>
        </ScrollArea>

        <Divider />

        <Stack gap="xs">
          <Group gap="xs" align="center">
            <IconTerminal2 size={16} />
            <Text size="xs" c="dimmed" fw={600} tt="uppercase">
              Docker Exec
            </Text>
          </Group>
          <Group gap="xs">
            <TextInput
              flex={1}
              size="xs"
              placeholder={t("Comando para executar no container (ex: ls -la)")}
              value={execCmd}
              onChange={(e) => setExecCmd(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void handleExec();
              }}
              disabled={!running || execRunning}
            />
            <Button size="xs" onClick={() => void handleExec()} loading={execRunning} disabled={!running || !execCmd.trim()}>
              {t("Executar")}
            </Button>
          </Group>
          {execResult && (
            <Box>
              <Text size="xs" c={execResult.exitCode === 0 ? "green" : "red"} mb={4}>
                Exit code: {execResult.exitCode}
              </Text>
              <ScrollArea mah={180} type="auto">
                <Code block>
                  {[execResult.stdout, execResult.stderr].filter(Boolean).join("\n") || t("(sem saída)")}
                </Code>
              </ScrollArea>
            </Box>
          )}
        </Stack>
      </Stack>
    );
  }

  const section: DockerStackSection = selection?.kind === "stack" ? selection.section : "containers";

  return (
    <Stack h="100%" p="md" gap="md">
      <Group justify="space-between" align="center">
        <Group gap="xs">
          <Title order={4}>{selectedStack.name}</Title>
          <Badge variant="light">{selectedStack.containers.length} containers</Badge>
        </Group>
        <Tooltip label={t("Atualizar")}>
          <ActionIcon variant="subtle" onClick={() => void onRefresh()}>
            <IconRefresh size={16} />
          </ActionIcon>
        </Tooltip>
      </Group>

      {error !== null && (
        <Alert color="red" variant="light">
          <TextoDoErro erro={error} />
        </Alert>
      )}
      {feedback && (
        <Alert color="blue" variant="light" withCloseButton onClose={() => setFeedback(null)}>
          {feedback}
        </Alert>
      )}

      <ScrollArea flex={1} mih={0} type="auto">
        {section === "containers" && (
          <Stack gap="xs">
            {selectedStack.containers.map((c) => {
              const running = c.state === "running";
              return (
                <Group
                  key={c.id}
                  justify="space-between"
                  p="xs"
                  style={{ borderRadius: "var(--mantine-radius-sm)", border: "1px solid var(--mantine-color-default-border)" }}
                >
                  <Stack gap={2} style={{ minWidth: 0, flex: 1 }}>
                    <Group gap="xs">
                      <Text
                        size="sm"
                        fw={600}
                        style={{ cursor: "pointer" }}
                        onClick={() => onSelect({ kind: "container", stackName: selectedStack.name, containerId: c.id })}
                      >
                        {c.name}
                      </Text>
                      <Badge size="xs" color={running ? "green" : "gray"} variant="light">
                        {c.status || c.state}
                      </Badge>
                    </Group>
                    <Text size="xs" c="dimmed" truncate="end">
                      {c.image} {c.ports ? `• ${c.ports}` : ""}
                    </Text>
                  </Stack>
                  <Group gap={4}>
                    {running ? (
                      <Tooltip label={t("Parar")}>
                        <ActionIcon
                          variant="subtle"
                          color="orange"
                          disabled={actionBusy}
                          onClick={() => void runContainerAction(() => pararContainerDocker(c.id))}
                        >
                          <IconPlayerStop size={16} />
                        </ActionIcon>
                      </Tooltip>
                    ) : (
                      <Tooltip label={t("Iniciar")}>
                        <ActionIcon
                          variant="subtle"
                          color="green"
                          disabled={actionBusy}
                          onClick={() => void runContainerAction(() => iniciarContainerDocker(c.id))}
                        >
                          <IconPlayerPlay size={16} />
                        </ActionIcon>
                      </Tooltip>
                    )}
                    <Tooltip label={t("Excluir")}>
                      <ActionIcon
                        variant="subtle"
                        color="red"
                        disabled={actionBusy}
                        onClick={() => void runContainerAction(() => excluirContainerDocker(c.id))}
                      >
                        <IconTrash size={16} />
                      </ActionIcon>
                    </Tooltip>
                  </Group>
                </Group>
              );
            })}
          </Stack>
        )}

        {section === "networking" && (
          <Stack gap="xs">
            {selectedStack.networks.length === 0 ? (
              <Text size="sm" c="dimmed">{t("Nenhuma rede encontrada.")}</Text>
            ) : (
              selectedStack.networks.map((net) => {
                const isSelected = selectedNetwork === net;
                return (
                  <Stack key={net} gap="xs">
                    <Group
                      gap="xs"
                      p="xs"
                      style={{
                        cursor: "pointer",
                        borderRadius: "var(--mantine-radius-sm)",
                        border: "1px solid var(--mantine-color-default-border)",
                      }}
                      onClick={() => {
                        if (isSelected) {
                          setSelectedNetwork(null);
                          setNetworkDetails("");
                          return;
                        }
                        setSelectedNetwork(net);
                        setError(null);
                        void inspecionarRedeDocker(net)
                          .then((raw) => setNetworkDetails(raw))
                          .catch((err) => setError(err));
                      }}
                    >
                      <IconNetwork size={16} />
                      <Text size="sm" fw={isSelected ? 600 : 400}>{net}</Text>
                    </Group>
                    {isSelected && networkDetails && (
                      <Code block>{networkDetails}</Code>
                    )}
                  </Stack>
                );
              })
            )}
          </Stack>
        )}

        {section === "logs" && (
          <Stack gap="xs">
            <Group justify="flex-end">
              <Button size="xs" variant="light" leftSection={<IconRefresh size={14} />} loading={loadingLogs} onClick={() => void loadLogs()}>
                {t("Atualizar logs")}
              </Button>
            </Group>
            <Code block>{logs || t("Sem logs disponíveis.")}</Code>
          </Stack>
        )}

        {section === "mounts" && (
          <Stack gap="xs">
            {selectedStack.mounts.length === 0 ? (
              <Text size="sm" c="dimmed">{t("Nenhum bind mount encontrado.")}</Text>
            ) : (
              selectedStack.mounts.map((m, idx) => (
                <Group key={`${m.source}:${m.destination}:${idx}`} gap="xs" p="xs" style={{ borderRadius: "var(--mantine-radius-sm)", border: "1px solid var(--mantine-color-default-border)" }}>
                  <IconFolder size={16} />
                  <Stack gap={0} style={{ minWidth: 0, flex: 1 }}>
                    <Text size="sm" truncate="end">{m.source || "(volume)"}</Text>
                    <Text size="xs" c="dimmed" truncate="end">→ {m.destination} {m.mode ? `(${m.mode})` : ""}</Text>
                  </Stack>
                </Group>
              ))
            )}
          </Stack>
        )}

        {section === "images" && (
          <Stack gap="md">
            <Group gap="xs">
              <TextInput
                flex={1}
                size="xs"
                placeholder={t("Nome da imagem para baixar (ex: nginx:latest)")}
                value={pullImageName}
                onChange={(e) => setPullImageName(e.currentTarget.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") void handlePull();
                }}
              />
              <Button size="xs" leftSection={<IconDownload size={14} />} loading={actionBusy} onClick={() => void handlePull()} disabled={!pullImageName.trim()}>
                {t("Baixar imagem")}
              </Button>
              <Button size="xs" variant="light" color="red" leftSection={<IconTrash size={14} />} loading={actionBusy} onClick={() => void handlePrune()}>
                {t("Prune imagens")}
              </Button>
            </Group>

            <Text size="xs" c="dimmed" fw={600} tt="uppercase">
              {t("Imagens utilizadas na stack")}
            </Text>
            <Stack gap="xs">
              {selectedStack.images.map((img) => (
                <Group key={img} p="xs" style={{ borderRadius: "var(--mantine-radius-sm)", border: "1px solid var(--mantine-color-default-border)" }}>
                  <Text size="sm">{img}</Text>
                </Group>
              ))}
            </Stack>

            <Divider />

            <Text size="xs" c="dimmed" fw={600} tt="uppercase">
              {t("Todas as imagens locais")}
            </Text>
            <Stack gap="xs">
              {images.map((img) => (
                <Group key={`${img.id}-${img.repository}-${img.tag}`} justify="space-between" p="xs" style={{ borderRadius: "var(--mantine-radius-sm)", border: "1px solid var(--mantine-color-default-border)" }}>
                  <Text size="sm">{img.repository}:{img.tag}</Text>
                  <Text size="xs" c="dimmed">{img.size}</Text>
                </Group>
              ))}
            </Stack>
          </Stack>
        )}
      </ScrollArea>
    </Stack>
  );
}
