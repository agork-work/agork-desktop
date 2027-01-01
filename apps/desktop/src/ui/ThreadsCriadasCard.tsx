import { Badge, Button, Group, Loader, Paper, Stack, Text } from "@mantine/core";
import {
  IconAlertCircle,
  IconCheck,
  IconClock,
  IconHandStop,
  IconRobot,
} from "@tabler/icons-react";

export interface ThreadCriadaResumo {
  threadId: string;
  title: string;
  agentName?: string;
  status: "running" | "queued" | "awaiting_approval" | "completed" | "failed" | "cancelled";
  summary?: string;
}

interface ThreadsCriadasCardProps {
  items: ThreadCriadaResumo[];
  onAbrir: (threadId: string) => void;
}

function iconeStatus(status: ThreadCriadaResumo["status"]) {
  switch (status) {
    case "running":
      return <Loader size={14} />;
    case "completed":
      return <IconCheck size={15} color="var(--mantine-color-teal-6)" />;
    case "failed":
      return <IconAlertCircle size={15} color="var(--mantine-color-red-6)" />;
    case "awaiting_approval":
      return <IconHandStop size={15} color="var(--mantine-color-orange-6)" />;
    default:
      return <IconClock size={15} color="var(--mantine-color-gray-6)" />;
  }
}

export function ThreadsCriadasCard({ items, onAbrir }: ThreadsCriadasCardProps) {
  if (items.length === 0) return null;
  const concluidas = items.filter((item) => item.status === "completed").length;

  return (
    <Paper withBorder radius="md" p="xs" mt="xs">
      <Stack gap={6}>
        <Group justify="space-between" wrap="nowrap">
          <Group gap={6} wrap="nowrap">
            <IconRobot size={15} aria-hidden="true" />
            <Text size="xs" fw={600}>
              Threads criadas
            </Text>
          </Group>
          <Badge size="xs" variant="light" color="gray">
            {concluidas} de {items.length}
          </Badge>
        </Group>

        {items.map((item) => (
          <Group
            key={item.threadId}
            justify="space-between"
            wrap="nowrap"
            gap="xs"
            style={{
              padding: "6px 8px",
              borderRadius: "var(--mantine-radius-sm)",
              background: "var(--agork-surface-subtle, rgba(128,128,128,0.06))",
            }}
          >
            <Group gap={8} wrap="nowrap" style={{ minWidth: 0, flex: 1 }}>
              {iconeStatus(item.status)}
              <Stack gap={0} style={{ minWidth: 0, flex: 1 }}>
                <Text size="xs" fw={500} truncate>
                  {item.title}
                </Text>
                <Text size="xs" c="dimmed" truncate>
                  {[item.agentName ? `@${item.agentName}` : null, item.summary]
                    .filter(Boolean)
                    .join(" · ") || item.status}
                </Text>
              </Stack>
            </Group>
            <Button
              size="compact-xs"
              variant="light"
              onClick={() => onAbrir(item.threadId)}
            >
              Abrir
            </Button>
          </Group>
        ))}
      </Stack>
    </Paper>
  );
}
