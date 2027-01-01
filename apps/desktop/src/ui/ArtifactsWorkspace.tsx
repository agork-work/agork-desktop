import { useMemo, useState } from "react";
import {
  Badge,
  Button,
  Group,
  Paper,
  Stack,
  Text,
  TextInput,
  Title,
} from "@mantine/core";
import {
  IconFileCode,
  IconPin,
  IconPlus,
  IconSearch,
} from "@tabler/icons-react";

export interface ArtifactSummaryItem {
  id: string;
  kind: "system" | "user";
  title: string;
  description?: string;
  agentName?: string;
  updatedLabel?: string;
  scheduleLabel?: string;
  failed?: boolean;
}

interface ArtifactsWorkspaceProps {
  artifacts: ArtifactSummaryItem[];
  onOpenArtifact: (artifactId: string) => void;
  onCreateArtifact: (promptSuggestion?: string) => void;
}

const STARTER_EXAMPLES = [
  "Resumo semanal do projeto",
  "Situação dos PRs",
  "Decisões das conversas",
];

export function ArtifactsWorkspace({
  artifacts,
  onOpenArtifact,
  onCreateArtifact,
}: ArtifactsWorkspaceProps) {
  const [query, setQuery] = useState("");

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return artifacts;
    return artifacts.filter(
      (item) =>
        item.kind === "system" ||
        item.title.toLowerCase().includes(q) ||
        (item.description ?? "").toLowerCase().includes(q)
    );
  }, [artifacts, query]);

  const hasUserArtifacts = artifacts.some((item) => item.kind === "user");

  return (
    <Stack gap="md" p="md">
      <Group justify="space-between" wrap="wrap" gap="sm">
        <Title order={4}>Artifacts</Title>
        <Group gap="xs">
          <TextInput
            size="xs"
            placeholder="Buscar artifacts..."
            leftSection={<IconSearch size={14} />}
            value={query}
            onChange={(e) => setQuery(e.currentTarget.value)}
            aria-label="Buscar artifacts"
          />
          <Button
            size="xs"
            leftSection={<IconPlus size={14} />}
            onClick={() => onCreateArtifact()}
          >
            Novo artifact
          </Button>
        </Group>
      </Group>

      <Stack gap="xs">
        {filtered.map((item) => (
          <Paper
            key={item.id}
            withBorder
            radius="md"
            p="sm"
            style={{ cursor: "pointer" }}
            onClick={() => onOpenArtifact(item.id)}
          >
            <Group justify="space-between" wrap="nowrap" gap="sm">
              <Group gap="xs" wrap="nowrap" style={{ minWidth: 0 }}>
                {item.kind === "system" ? (
                  <IconPin size={16} aria-hidden="true" />
                ) : (
                  <IconFileCode size={16} aria-hidden="true" />
                )}
                <Stack gap={2} style={{ minWidth: 0 }}>
                  <Text size="sm" fw={600} truncate>
                    {item.title}
                  </Text>
                  <Text size="xs" c="dimmed" truncate>
                    {item.kind === "system"
                      ? item.description || "Dashboard do projeto"
                      : [item.agentName ? `Criado por @${item.agentName}` : null, item.scheduleLabel]
                          .filter(Boolean)
                          .join(" · ") || item.description}
                  </Text>
                </Stack>
              </Group>
              <Group gap="xs" wrap="nowrap">
                {item.kind === "system" ? (
                  <Badge size="xs" variant="light" color="teal">
                    Ao vivo
                  </Badge>
                ) : item.failed ? (
                  <Badge size="xs" variant="light" color="red">
                    A atualização falhou
                  </Badge>
                ) : item.updatedLabel ? (
                  <Text size="xs" c="dimmed">
                    {item.updatedLabel}
                  </Text>
                ) : null}
              </Group>
            </Group>
          </Paper>
        ))}
      </Stack>

      {!hasUserArtifacts && (
        <Paper withBorder radius="md" p="md">
          <Stack gap="xs">
            <Text size="sm" c="dimmed">
              Crie páginas HTML sob medida com um agente e mantenha-as atualizadas no projeto.
            </Text>
            <Group gap="xs" wrap="wrap">
              {STARTER_EXAMPLES.map((example) => (
                <Button
                  key={example}
                  size="compact-xs"
                  variant="light"
                  onClick={() => onCreateArtifact(example)}
                >
                  {example}
                </Button>
              ))}
            </Group>
          </Stack>
        </Paper>
      )}
    </Stack>
  );
}
