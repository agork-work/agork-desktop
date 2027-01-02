import { useCallback, useEffect, useMemo, useState, type ComponentProps } from "react";
import {
  Badge,
  Box,
  Button,
  Group,
  Modal,
  Paper,
  Stack,
  Text,
  Textarea,
  TextInput,
  Title,
} from "@mantine/core";
import {
  IconArrowLeft,
  IconFileCode,
  IconPin,
  IconPlus,
  IconSearch,
  IconTrash,
} from "@tabler/icons-react";
import {
  criarArtifact,
  excluirArtifact,
  lerHtmlArtifact,
  listarArtifacts,
  type ArtifactRecord,
} from "../api/artifacts";
import { ProjectReportDashboard } from "./ProjectReportDashboard";

type ArtifactsWorkspaceProps = ComponentProps<typeof ProjectReportDashboard>;

const STARTER_EXAMPLES = [
  "Resumo semanal do projeto",
  "Situação dos PRs",
  "Decisões das conversas",
];

export function ArtifactsWorkspace({
  project,
  threads,
  messages = [],
  qualityResults = [],
  loaded = true,
  onOpenThread,
  onOpenChat,
  onConnectGitHub,
}: ArtifactsWorkspaceProps) {
  const [artifacts, setArtifacts] = useState<ArtifactRecord[]>([]);
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<ArtifactRecord | null>(null);
  const [selectedHtml, setSelectedHtml] = useState<string>("");
  const [creating, setCreating] = useState(false);
  const [newTitle, setNewTitle] = useState("");
  const [newInstructions, setNewInstructions] = useState("");
  const [saving, setSaving] = useState(false);

  const recarregar = useCallback(async () => {
    try {
      const lista = await listarArtifacts(project.root);
      setArtifacts(lista);
    } catch {
      setArtifacts([
        {
          id: "system-project-report",
          projectRoot: project.root,
          kind: "system",
          title: "Project report",
          description: "Dashboard do projeto",
          currentVersion: 1,
          themeMode: "app",
          instructions: "",
          createdAt: 0,
          updatedAt: 0,
        },
      ]);
    }
  }, [project.root]);

  useEffect(() => {
    setSelected(null);
    setSelectedHtml("");
    void recarregar();
  }, [recarregar]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return artifacts;
    return artifacts.filter(
      (item) =>
        item.kind === "system" ||
        item.title.toLowerCase().includes(q) ||
        item.description.toLowerCase().includes(q)
    );
  }, [artifacts, query]);

  const hasUserArtifacts = artifacts.some((item) => item.kind === "user");

  const abrirArtifact = async (item: ArtifactRecord) => {
    setSelected(item);
    if (item.kind === "user") {
      try {
        const html = await lerHtmlArtifact(item.id);
        setSelectedHtml(html);
      } catch {
        setSelectedHtml("<p>Não foi possível carregar o conteúdo HTML deste artifact.</p>");
      }
    }
  };

  const abrirModalNovo = (sugestao?: string) => {
    setNewTitle(sugestao ?? "");
    setNewInstructions(sugestao ? `Gerar página HTML: ${sugestao}` : "");
    setCreating(true);
  };

  const salvarNovoArtifact = async () => {
    const titulo = newTitle.trim();
    if (!titulo) return;
    setSaving(true);
    try {
      const htmlInicial = `<!doctype html>
<html lang="pt-BR">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>${titulo.replace(/</g, "&lt;")}</title>
  <style>
    body { font-family: system-ui, -apple-system, sans-serif; margin: 24px; color: #e5e7eb; background: #111827; }
    h1 { font-size: 1.4rem; margin-bottom: 8px; }
    p { color: #9ca3af; line-height: 1.5; }
  </style>
</head>
<body>
  <h1>${titulo.replace(/</g, "&lt;")}</h1>
  <p>${(newInstructions.trim() || "Artifact HTML do projeto.").replace(/</g, "&lt;")}</p>
</body>
</html>`;
      const criado = await criarArtifact({
        projectRoot: project.root,
        title: titulo,
        description: newInstructions.trim(),
        instructions: newInstructions.trim(),
        html: htmlInicial,
      });
      setCreating(false);
      await recarregar();
      await abrirArtifact(criado);
    } finally {
      setSaving(false);
    }
  };

  const removerSelecionado = async () => {
    if (!selected || selected.kind === "system") return;
    await excluirArtifact(selected.id);
    setSelected(null);
    setSelectedHtml("");
    await recarregar();
  };

  if (selected) {
    return (
      <Stack gap={0} style={{ height: "100%", minHeight: 0 }}>
        <Group
          justify="space-between"
          px="md"
          py="xs"
          style={{ borderBottom: "1px solid var(--mantine-color-default-border)" }}
        >
          <Group gap="xs">
            <Button
              size="compact-xs"
              variant="subtle"
              leftSection={<IconArrowLeft size={14} />}
              onClick={() => setSelected(null)}
            >
              Artifacts
            </Button>
            <Text size="sm" fw={600}>
              {selected.title}
            </Text>
          </Group>
          {selected.kind === "user" && (
            <Button
              size="compact-xs"
              variant="subtle"
              color="red"
              leftSection={<IconTrash size={14} />}
              onClick={() => void removerSelecionado()}
            >
              Excluir
            </Button>
          )}
        </Group>
        <Box style={{ flex: 1, minHeight: 0, overflow: "auto" }}>
          {selected.kind === "system" ? (
            <ProjectReportDashboard
              project={project}
              threads={threads}
              messages={messages}
              qualityResults={qualityResults}
              loaded={loaded}
              onOpenThread={onOpenThread}
              onOpenChat={onOpenChat}
              onConnectGitHub={onConnectGitHub}
            />
          ) : (
            <iframe
              title={selected.title}
              sandbox=""
              srcDoc={selectedHtml}
              style={{ width: "100%", height: "100%", border: 0, display: "block" }}
            />
          )}
        </Box>
      </Stack>
    );
  }

  return (
    <Stack gap="md" p="md" style={{ height: "100%", overflow: "auto" }}>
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
            onClick={() => abrirModalNovo()}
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
            onClick={() => void abrirArtifact(item)}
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
                      : item.description || `v${item.currentVersion}`}
                  </Text>
                </Stack>
              </Group>
              {item.kind === "system" ? (
                <Badge size="xs" variant="light" color="teal">
                  Ao vivo
                </Badge>
              ) : (
                <Badge size="xs" variant="light" color="gray">
                  v{item.currentVersion}
                </Badge>
              )}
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
                  onClick={() => abrirModalNovo(example)}
                >
                  {example}
                </Button>
              ))}
            </Group>
          </Stack>
        </Paper>
      )}

      <Modal
        opened={creating}
        onClose={() => setCreating(false)}
        title="Novo artifact"
        centered
      >
        <Stack gap="sm">
          <TextInput
            label="Título"
            placeholder="Ex.: Resumo semanal de PRs"
            value={newTitle}
            onChange={(e) => setNewTitle(e.currentTarget.value)}
            required
          />
          <Textarea
            label="O que este artifact deve mostrar"
            placeholder="Descreva o conteúdo ou dados desejados..."
            minRows={3}
            value={newInstructions}
            onChange={(e) => setNewInstructions(e.currentTarget.value)}
          />
          <Group justify="flex-end" gap="xs">
            <Button variant="subtle" onClick={() => setCreating(false)}>
              Cancelar
            </Button>
            <Button loading={saving} onClick={() => void salvarNovoArtifact()}>
              Criar artifact
            </Button>
          </Group>
        </Stack>
      </Modal>
    </Stack>
  );
}
