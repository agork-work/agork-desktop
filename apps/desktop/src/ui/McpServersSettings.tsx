import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ActionIcon,
  Alert,
  Badge,
  Button,
  Checkbox,
  Divider,
  Group,
  Paper,
  Select,
  Stack,
  Switch,
  Text,
  TextInput,
  Textarea,
  Tooltip,
} from "@mantine/core";
import { IconPlus, IconTrash } from "@tabler/icons-react";
import type { McpServerConfig, ProjectInfo } from "../api/types";
import { listarMcpServers, salvarMcpServers } from "../api/settings";
import { useT, useTextoDoErro } from "./i18n";

const novoServidor = (): McpServerConfig => ({
  id: crypto.randomUUID(),
  name: "",
  transport: "stdio",
  command: "",
  args: [],
  env: {},
  url: "",
  headers: {},
  enabledGlobally: false,
  projectRoots: [],
});

export function McpServersSettings({ projects, projectRoot }: { projects: ProjectInfo[]; projectRoot?: string }) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const [servers, setServers] = useState<McpServerConfig[]>([]);
  const [editing, setEditing] = useState<McpServerConfig | null>(null);
  const [argsText, setArgsText] = useState("");
  const [envText, setEnvText] = useState("{}");
  const [headersText, setHeadersText] = useState("{}");
  const [envSecretsText, setEnvSecretsText] = useState("{}");
  const [headerSecretsText, setHeaderSecretsText] = useState("{}");
  const [testProject, setTestProject] = useState<string | null>(projects[0]?.root ?? null);
  const [busy, setBusy] = useState(false);
  const [confirmRemoveId, setConfirmRemoveId] = useState<string | null>(null);
  const [testingId, setTestingId] = useState<string | null>(null);
  const [testNotice, setTestNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [savedNotice, setSavedNotice] = useState(false);

  useEffect(() => {
    void listarMcpServers()
      .then(setServers)
      .catch((failure) => setError(textoDoErro(failure)));
  }, [textoDoErro]);

  const startAdd = () => {
    const fresh = { ...novoServidor(), projectRoots: projectRoot ? [projectRoot] : [] };
    setEditing(fresh);
    setArgsText("");
    setEnvText("{}");
    setHeadersText("{}");
    setEnvSecretsText("{}");
    setHeaderSecretsText("{}");
    setError(null);
    setSavedNotice(false);
  };

  const startEdit = (server: McpServerConfig) => {
    setEditing({ ...server });
    setArgsText(server.args.join("\n"));
    setEnvText(JSON.stringify(server.env ?? {}, null, 2));
    setHeadersText(JSON.stringify(server.headers ?? {}, null, 2));
    const scoped = projectRoot ? server.projectSecretBindings?.[projectRoot] : undefined;
    setEnvSecretsText(JSON.stringify(projectRoot ? scoped?.env ?? {} : server.envSecretBindings ?? {}, null, 2));
    setHeaderSecretsText(JSON.stringify(projectRoot ? scoped?.headers ?? {} : server.headerSecretBindings ?? {}, null, 2));
    setError(null);
    setSavedNotice(false);
  };

  const parseArgs = (raw: string): string[] => {
    const lines = raw
      .split("\n")
      .map((arg) => arg.trim())
      .filter(Boolean);
    if (lines.length === 1 && /\s/.test(lines[0])) {
      return lines[0].split(/\s+/).filter(Boolean);
    }
    return lines;
  };

  const parseJsonMap = (raw: string): Record<string, string> => {
    const trimmed = raw.trim();
    if (!trimmed) return {};
    return JSON.parse(trimmed) as Record<string, string>;
  };

  const saveEditing = async () => {
    if (!editing) return;
    setBusy(true);
    setError(null);
    setSavedNotice(false);
    try {
      const updated: McpServerConfig = {
        ...editing,
        name: editing.name.trim(),
        command: editing.command?.trim() ?? "",
        url: editing.url?.trim() ?? "",
        args: parseArgs(argsText),
        env: parseJsonMap(envText),
        headers:
          editing.transport === "http"
            ? parseJsonMap(headersText)
            : (editing.headers ?? {}),
        ...(projectRoot ? {
          projectSecretBindings: {
            ...(editing.projectSecretBindings ?? {}),
            [projectRoot]: {
              env: editing.transport === "stdio" ? parseJsonMap(envSecretsText) : {},
              headers: editing.transport === "http" ? parseJsonMap(headerSecretsText) : {},
            },
          },
        } : {
          envSecretBindings: editing.transport === "stdio" ? parseJsonMap(envSecretsText) : {},
          headerSecretBindings: editing.transport === "http" ? parseJsonMap(headerSecretsText) : {},
        }),
      };
      const exists = servers.some((s) => s.id === updated.id);
      const nextList = exists
        ? servers.map((s) => (s.id === updated.id ? updated : s))
        : [...servers, updated];
      const saved = await salvarMcpServers(nextList);
      setServers(saved);
      setEditing(null);
      setSavedNotice(true);
    } catch (failure) {
      setError(
        failure instanceof SyntaxError
          ? t("Environment variables and HTTP headers must be valid JSON.")
          : textoDoErro(failure),
      );
    } finally {
      setBusy(false);
    }
  };

  const removeServer = async (id: string) => {
    setConfirmRemoveId(null);
    setBusy(true);
    setError(null);
    setSavedNotice(false);
    try {
      const remaining = servers.filter((s) => s.id !== id);
      const saved = await salvarMcpServers(remaining);
      setServers(saved);
      if (editing?.id === id) setEditing(null);
    } catch (failure) {
      setError(textoDoErro(failure));
    } finally {
      setBusy(false);
    }
  };

  const testServer = async (server: McpServerConfig) => {
    setTestingId(server.id);
    setError(null);
    setTestNotice(null);
    try {
      const msg = await invoke<string>("test_mcp_server", { server, projectRoot: projectRoot ?? testProject });
      setTestNotice(msg);
    } catch (failure) {
      setError(textoDoErro(failure));
    } finally {
      setTestingId(null);
    }
  };

  return (
    <Stack gap="md">
      <Group justify="space-between" align="center">
        <BoxTitle
          title={t("MCP servers")}
          description={t(
            "Configure external tools that agents can use globally or in selected projects.",
          )}
        />
        <Button size="xs" leftSection={<IconPlus size={14} />} onClick={startAdd}>
          {t("Add server")}
        </Button>
      </Group>

      {error && (
        <Alert color="red" variant="light" withCloseButton onClose={() => setError(null)}>
          {error}
        </Alert>
      )}
      {savedNotice && (
        <Alert color="green" variant="light" withCloseButton onClose={() => setSavedNotice(false)}>
          {t("Servidor MCP salvo com sucesso.")}
        </Alert>
      )}
      {testNotice && (
        <Alert color="green" variant="light" withCloseButton onClose={() => setTestNotice(null)}>
          {testNotice}
        </Alert>
      )}
      {!projectRoot && projects.length > 1 && (
        <Select label={t("Projeto para testar o MCP")} value={testProject}
          onChange={setTestProject} allowDeselect={false}
          data={projects.map((p) => ({ value: p.root, label: p.appearance?.displayName || p.name }))} />
      )}

      {servers.length === 0 && !editing && (
        <Paper withBorder p="md" radius="md">
          <Text size="sm" c="dimmed">
            {t("No MCP servers configured.")}
          </Text>
        </Paper>
      )}

      {servers.length > 0 && (
        <Stack gap="xs">
          {servers.map((server) => (
            <Paper key={server.id} withBorder p="xs" radius="sm">
              <Group justify="space-between" wrap="nowrap">
                <Stack gap={2} style={{ minWidth: 0 }}>
                  <Group gap="xs">
                    <Text size="sm" fw={600} truncate>
                      {server.name}
                    </Text>
                    <Badge size="xs" variant="outline" color="gray">
                      {server.transport.toUpperCase()}
                    </Badge>
                    <Badge size="xs" variant="light" color="blue">
                      {server.enabledGlobally
                        ? t("Global")
                        : server.projectRoots.length
                          ? t(server.projectRoots.length === 1 ? "{count} project" : "{count} projects", { count: server.projectRoots.length })
                          : t("Disabled")}
                    </Badge>
                  </Group>
                  <Text size="xs" c="dimmed" ff="monospace" truncate>
                    {server.transport === "stdio"
                      ? [server.command, ...server.args].filter(Boolean).join(" ")
                      : server.url || "—"}
                  </Text>
                </Stack>
                <Group gap={6} wrap="nowrap">
                  <Button
                    size="compact-xs"
                    variant="light"
                    color="teal"
                    loading={testingId === server.id}
                    onClick={() => void testServer(server)}
                  >
                    {t("Conectar / Testar")}
                  </Button>
                  <Button
                    size="compact-xs"
                    variant="subtle"
                    onClick={() => startEdit(server)}
                  >
                    {t("Editar")}
                  </Button>
                  {confirmRemoveId === server.id ? (
                    <Button
                      size="compact-xs"
                      color="red"
                      disabled={busy}
                      autoFocus
                      onBlur={() => setConfirmRemoveId(null)}
                      onClick={() => void removeServer(server.id)}
                    >
                      {t("Remover servidor?")}
                    </Button>
                  ) : <Tooltip label={t("Remove server")}>
                    <ActionIcon
                      size="sm"
                      color="red"
                      variant="subtle"
                      disabled={busy}
                      onClick={() => setConfirmRemoveId(server.id)}
                      aria-label={t("Remove server")}
                    >
                      <IconTrash size={14} />
                    </ActionIcon>
                  </Tooltip>}
                </Group>
              </Group>
            </Paper>
          ))}
        </Stack>
      )}

      {editing && (
        <>
          <Divider />
          <Paper withBorder p="md" radius="md">
            <Stack gap="sm">
              <Text size="sm" fw={600}>
                {servers.some((s) => s.id === editing.id)
                  ? t("Editar servidor MCP: {valor}", { valor: editing.name || "Sem nome" })
                  : t("Novo servidor MCP")}
              </Text>
              <TextInput
                label={t("Server name")}
                description={t("Use letras, números, hífen ou sublinhado (sem espaços).")}
                placeholder={t("ex.: atlassian-rovo")}
                value={editing.name}
                onChange={(event) =>
                  setEditing({ ...editing, name: event.currentTarget.value })
                }
              />
              <Select
                label={t("Transport")}
                value={editing.transport}
                data={[
                  { value: "stdio", label: "STDIO" },
                  { value: "http", label: "Streamable HTTP" },
                ]}
                onChange={(value) =>
                  setEditing({
                    ...editing,
                    transport: value === "http" ? "http" : "stdio",
                  })
                }
              />
              {editing.transport === "stdio" ? (
                <>
                  <TextInput
                    label={t("Command")}
                    placeholder="npx"
                    value={editing.command ?? ""}
                    onChange={(event) =>
                      setEditing({ ...editing, command: event.currentTarget.value })
                    }
                  />
                  <Textarea
                    label={t("Arguments")}
                    description={t("Um argumento por linha ou todos em uma linha separados por espaço.")}
                    placeholder="-y mcp-remote https://mcp.atlassian.com/v2/mcp"
                    minRows={2}
                    autosize
                    value={argsText}
                    onChange={(event) => setArgsText(event.currentTarget.value)}
                  />
                  <Textarea
                    label={t("Environment variables (JSON)")}
                    minRows={2}
                    autosize
                    value={envText}
                    onChange={(event) => setEnvText(event.currentTarget.value)}
                  />
                  <Textarea label={t("Segredos do Vault para variáveis (JSON)")}
                    description={t('Exemplo: {"API_TOKEN":"project:API_TOKEN"}')}
                    minRows={2} autosize value={envSecretsText}
                    onChange={(event) => setEnvSecretsText(event.currentTarget.value)} />
                </>
              ) : (
                <>
                  <TextInput
                    label={t("Server URL")}
                    placeholder="https://example.com/mcp"
                    value={editing.url ?? ""}
                    onChange={(event) =>
                      setEditing({ ...editing, url: event.currentTarget.value })
                    }
                  />
                  <Textarea
                    label={t("HTTP headers (JSON)")}
                    minRows={2}
                    autosize
                    value={headersText}
                    onChange={(event) => setHeadersText(event.currentTarget.value)}
                  />
                  <Textarea label={t("Segredos do Vault para cabeçalhos (JSON)")}
                    description={t('Exemplo: {"Authorization":"project:AUTH_HEADER"}')}
                    minRows={2} autosize value={headerSecretsText}
                    onChange={(event) => setHeaderSecretsText(event.currentTarget.value)} />
                </>
              )}
              <Switch
                checked={editing.enabledGlobally}
                label={t("Enable globally")}
                description={t("Make this server available in every Agork workspace.")}
                onChange={(event) =>
                  setEditing({ ...editing, enabledGlobally: event.currentTarget.checked })
                }
              />
              <Stack gap="xs">
                <Text size="sm" fw={550}>
                  {t("Enable for selected projects")}
                </Text>
                {projects.length ? (
                  projects.map((project) => (
                    <Checkbox
                      key={project.root}
                      label={project.appearance?.displayName || project.name}
                      checked={editing.projectRoots.includes(project.root)}
                      onChange={(event) =>
                        setEditing({
                          ...editing,
                          projectRoots: event.currentTarget.checked
                            ? [...new Set([...editing.projectRoots, project.root])]
                            : editing.projectRoots.filter((root) => root !== project.root),
                        })
                      }
                    />
                  ))
                ) : (
                  <Text size="xs" c="dimmed">
                    {t("Open a project to add it here.")}
                  </Text>
                )}
              </Stack>
              <Group justify="flex-end">
                <Button variant="subtle" onClick={() => setEditing(null)}>
                  {t("Cancelar")}
                </Button>
                <Button size="sm" onClick={() => void saveEditing()} loading={busy}>
                  {t("Salvar servidor MCP")}
                </Button>
              </Group>
            </Stack>
          </Paper>
        </>
      )}
    </Stack>
  );
}

function BoxTitle({ title, description }: { title: string; description: string }) {
  return (
    <Stack gap={2}>
      <Text fw={600}>{title}</Text>
      <Text size="xs" c="dimmed">
        {description}
      </Text>
    </Stack>
  );
}
