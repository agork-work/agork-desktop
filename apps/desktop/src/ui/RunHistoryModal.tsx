import { Alert, Badge, Button, Group, Loader, Modal, Paper, ScrollArea, Stack, Switch, Text } from "@mantine/core";
import { IconRefresh } from "@tabler/icons-react";
import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useState } from "react";
import { useT } from "./i18n";

export interface RunRecordDto {
  id: string;
  workflowId: string;
  workflowName: string;
  projectRoot: string;
  requestText: string;
  status: string;
  steps: number;
  warnings: string[];
  error?: string | null;
  startedAt: number;
  finishedAt?: number | null;
}

function statusColor(status: string): string {
  const s = status.toLowerCase();
  if (s === "completed" || s === "done" || s === "success") return "green";
  if (s === "failed" || s === "error") return "red";
  if (s === "cancelled" || s === "canceled") return "gray";
  return "blue";
}

function formatEpoch(ts: number | null | undefined): string {
  if (!ts) return "—";
  const ms = ts > 1_000_000_000_000 ? ts : ts * 1000;
  return new Date(ms).toLocaleString();
}

export function RunHistoryModal({
  opened,
  onClose,
}: {
  opened: boolean;
  onClose: () => void;
}) {
  const t = useT();
  const [runs, setRuns] = useState<RunRecordDto[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [allProjects, setAllProjects] = useState(true);
  const [limit, setLimit] = useState(50);

  const loadRuns = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const list = await invoke<RunRecordDto[]>("list_workflow_runs", { limit, allProjects });
      setRuns(list);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }, [limit, allProjects]);

  useEffect(() => {
    if (opened) {
      void loadRuns();
    }
  }, [opened, loadRuns]);

  return (
    <Modal
      opened={opened}
      onClose={onClose}
      title={t("Histórico de execuções")}
      size="lg"
      centered
    >
      <Stack gap="sm">
        <Group justify="space-between">
          <Text size="xs" c="dimmed">
            {t("Execuções gravadas no banco de dados")} ({runs.length})
          </Text>
          <Button
            size="compact-xs"
            variant="light"
            leftSection={<IconRefresh size={14} />}
            loading={loading}
            onClick={() => void loadRuns()}
          >
            {t("Atualizar")}
          </Button>
        </Group>
        <Switch
          label={t("Todos os projetos")}
          checked={allProjects}
          onChange={(event) => { setLimit(50); setAllProjects(event.currentTarget.checked); }}
        />

        {error && (
          <Alert color="red" variant="light">
            {error}
          </Alert>
        )}

        {loading && runs.length === 0 ? (
          <Group justify="center" py="lg">
            <Loader size="sm" />
          </Group>
        ) : runs.length === 0 ? (
          <Text size="sm" c="dimmed" ta="center" py="lg">
            {t("Nenhuma execução registrada ainda.")}
          </Text>
        ) : (
          <ScrollArea.Autosize mah={460}>
            <Stack gap="xs">
              {runs.map((run) => (
                <Paper key={run.id} withBorder p="sm" radius="md">
                  <Stack gap={4}>
                    <Group justify="space-between" wrap="nowrap">
                      <Group gap="xs" wrap="nowrap" miw={0}>
                        <Badge size="xs" color={statusColor(run.status)} variant="light">
                          {run.status}
                        </Badge>
                        <Text size="sm" fw={600} truncate="end">
                          {run.workflowName || run.workflowId}
                        </Text>
                      </Group>
                      <Text size="xs" c="dimmed">
                        {run.steps} {run.steps === 1 ? "passo" : "passos"} · {formatEpoch(run.startedAt)}
                      </Text>
                    </Group>
                    <Text size="xs" lineClamp={2}>
                      {run.requestText}
                    </Text>
                    {allProjects && run.projectRoot && (
                      <Text size="xs" c="dimmed" style={{ overflowWrap: "anywhere" }}>{run.projectRoot}</Text>
                    )}
                    {run.error && (
                      <Text size="xs" c="red">
                        {run.error}
                      </Text>
                    )}
                    {run.warnings.length > 0 && (
                      <Text size="xs" c="orange">
                        {run.warnings.join(" · ")}
                      </Text>
                    )}
                  </Stack>
                </Paper>
              ))}
            </Stack>
          </ScrollArea.Autosize>
        )}
        {!error && runs.length >= limit && (
          <Button variant="light" loading={loading} onClick={() => setLimit((value) => value + 50)}>
            {t("Carregar mais")}
          </Button>
        )}
      </Stack>
    </Modal>
  );
}
