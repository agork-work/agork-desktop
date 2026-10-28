import { useEffect, useMemo, useState } from "react";
import { ActionIcon, Alert, Badge, Button, Checkbox, Group, Paper, Select, Stack, Switch, Text, TextInput, Textarea, Tooltip } from "@mantine/core";
import { IconPlus, IconTrash } from "@tabler/icons-react";
import type { McpServerConfig, ProjectInfo } from "../api/types";
import { listarMcpServers, salvarMcpServers } from "../api/settings";
import { useT, useTextoDoErro } from "./i18n";

const novoServidor = (): McpServerConfig => ({
  id: crypto.randomUUID(), name: "", transport: "stdio", command: "", args: [], env: {}, url: "",
  headers: {}, enabledGlobally: false, projectRoots: [],
});

export function McpServersSettings({ projects }: { projects: ProjectInfo[] }) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const [servers, setServers] = useState<McpServerConfig[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [argsText, setArgsText] = useState("");
  const [envText, setEnvText] = useState("{}");
  const [headersText, setHeadersText] = useState("{}");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const selected = useMemo(() => servers.find((server) => server.id === selectedId) ?? null, [servers, selectedId]);

  useEffect(() => {
    void listarMcpServers().then((items) => {
      setServers(items);
      setSelectedId(items[0]?.id ?? null);
    }).catch((failure) => setError(textoDoErro(failure)));
  }, [textoDoErro]);

  useEffect(() => {
    setArgsText(selected?.args.join("\n") ?? "");
    setEnvText(JSON.stringify(selected?.env ?? {}, null, 2));
    setHeadersText(JSON.stringify(selected?.headers ?? {}, null, 2));
  }, [selectedId]);

  const update = (patch: Partial<McpServerConfig>) => {
    if (!selectedId) return;
    setServers((current) => current.map((server) => server.id === selectedId ? { ...server, ...patch } : server));
  };

  const add = () => {
    const server = novoServidor();
    setServers((current) => [...current, server]);
    setSelectedId(server.id);
    setError(null);
  };

  const remove = () => {
    if (!selectedId) return;
    const remaining = servers.filter((server) => server.id !== selectedId);
    setServers(remaining);
    setSelectedId(remaining[0]?.id ?? null);
  };

  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      const normalized = servers.map((server) => server.id === selectedId ? {
        ...server,
        args: argsText.split("\n").map((arg) => arg.trim()).filter(Boolean),
        env: JSON.parse(envText) as Record<string, string>,
        headers: selected?.transport === "http" ? JSON.parse(headersText) as Record<string, string> : (selected?.headers ?? {}),
      } : server);
      setServers(await salvarMcpServers(normalized));
    } catch (failure) {
      setError(failure instanceof SyntaxError ? t("Environment variables and HTTP headers must be valid JSON.") : textoDoErro(failure));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Stack gap="md">
      <Group justify="space-between" align="center">
        <BoxTitle title={t("MCP servers")} description={t("Configure external tools that agents can use globally or in selected projects.")} />
        <Button size="xs" leftSection={<IconPlus size={14} />} onClick={add}>{t("Add server")}</Button>
      </Group>
      {error && <Alert color="red" variant="light" withCloseButton onClose={() => setError(null)}>{error}</Alert>}
      <Alert color="blue" variant="light">{t("MCP servers are passed to Claude Code, Codex, Antigravity, and OpenCode. Credentials are kept in the operating system credential store.")}</Alert>
      {!selected ? <Paper withBorder p="lg" radius="md"><Text size="sm" c="dimmed">{t("No MCP servers configured.")}</Text></Paper> : (
        <Paper withBorder p="md" radius="md">
          <Stack gap="md">
            <Group justify="space-between" align="center" wrap="nowrap">
              <Select flex={1} label={t("Configured servers")} data={servers.map((server) => ({ value: server.id, label: server.name || t("New MCP server") }))} value={selectedId} onChange={setSelectedId} />
              <Tooltip label={t("Remove server")}><ActionIcon mt="xl" color="red" variant="subtle" onClick={remove} aria-label={t("Remove server")}><IconTrash size={16} /></ActionIcon></Tooltip>
            </Group>
            <TextInput label={t("Server name")} value={selected.name} onChange={(event) => update({ name: event.currentTarget.value })} />
            <Select label={t("Transport")} value={selected.transport} data={[{ value: "stdio", label: "STDIO" }, { value: "http", label: "Streamable HTTP" }]} onChange={(value) => update({ transport: value === "http" ? "http" : "stdio" })} />
            {selected.transport === "stdio" ? <>
              <TextInput label={t("Command")} placeholder="npx" value={selected.command ?? ""} onChange={(event) => update({ command: event.currentTarget.value })} />
              <Textarea label={t("Arguments")} description={t("Enter one argument per line.")} minRows={2} autosize value={argsText} onChange={(event) => { const value = event.currentTarget.value; setArgsText(value); update({ args: value.split("\n").map((arg) => arg.trim()).filter(Boolean) }); }} />
              <Textarea label={t("Environment variables (JSON)")} description={t("Values are stored in the operating system credential store.")} minRows={3} autosize value={envText} onChange={(event) => { const value = event.currentTarget.value; setEnvText(value); try { update({ env: JSON.parse(value) as Record<string, string> }); } catch { /* mantém o rascunho até o JSON ficar válido */ } }} />
            </> : <>
              <TextInput label={t("Server URL")} placeholder="https://example.com/mcp" value={selected.url ?? ""} onChange={(event) => update({ url: event.currentTarget.value })} />
              <Textarea label={t("HTTP headers (JSON)")} description={t("Header values are stored in the operating system credential store.")} minRows={2} autosize value={headersText} onChange={(event) => { const value = event.currentTarget.value; setHeadersText(value); try { update({ headers: JSON.parse(value) as Record<string, string> }); } catch { /* mantém o rascunho até o JSON ficar válido */ } }} />
            </>}
            <Switch checked={selected.enabledGlobally} label={t("Enable globally")} description={t("Make this server available in every Agork workspace.")} onChange={(event) => update({ enabledGlobally: event.currentTarget.checked })} />
            <Stack gap="xs">
              <Text size="sm" fw={550}>{t("Enable for selected projects")}</Text>
              {projects.length ? projects.map((project) => <Checkbox key={project.root} label={project.name} checked={selected.projectRoots.includes(project.root)} onChange={(event) => update({ projectRoots: event.currentTarget.checked ? [...new Set([...selected.projectRoots, project.root])] : selected.projectRoots.filter((root) => root !== project.root) })} />) : <Text size="xs" c="dimmed">{t("Open a project to add it here.")}</Text>}
            </Stack>
            <Group justify="space-between">
              <Badge variant="light" color="blue">{selected.enabledGlobally ? t("Global") : selected.projectRoots.length ? t("{count} projects", { count: selected.projectRoots.length }) : t("Disabled")}</Badge>
              <Button size="sm" onClick={() => void save()} loading={busy}>{t("Save MCP servers")}</Button>
            </Group>
          </Stack>
        </Paper>
      )}
    </Stack>
  );
}

function BoxTitle({ title, description }: { title: string; description: string }) {
  return <Stack gap={2}><Text fw={600}>{title}</Text><Text size="xs" c="dimmed">{description}</Text></Stack>;
}
