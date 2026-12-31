import { useCallback, useEffect, useState } from "react";
import {
  ActionIcon,
  Alert,
  Badge,
  Box,
  Button,
  ColorSwatch,
  Divider,
  Group,
  Paper,
  Radio,
  SegmentedControl,
  Select,
  SimpleGrid,
  Stack,
  Switch,
  Tabs,
  Text,
  TextInput,
  ThemeIcon,
  Tooltip,
} from "@mantine/core";
import {
  IconBrandGithub,
  IconBriefcase,
  IconBrush,
  IconCode,
  IconDatabase,
  IconDeviceDesktop,
  IconFolder,
  IconKey,
  IconPalette,
  IconPlus,
  IconPuzzle2,
  IconRefresh,
  IconRobot,
  IconRocket,
  IconWorld,
} from "@tabler/icons-react";
import type {
  Agent,
  ProjectAppearance,
  ProjectGitConfig,
  ProjectInfo,
} from "../api/types";
import {
  abrirProjetoPorCaminho,
  salvarAparenciaProjeto,
  salvarConfiguracaoGitProjeto,
  salvarConfiguracoesProjeto,
} from "../api/project";
import {
  desconectarGitHubApp,
  lerConfiguracaoGit,
  listarContasGh,
  obterContaGhProjeto,
  salvarContaGhProjeto,
  statusGitHubApp,
  type GitHubAppStatus,
  type SshProfile,
} from "../api/git";
import { lerOrdemWorkflow } from "../api/roles";
import { listarAgentes } from "../api/agents";
import { GitHubConnectModal } from "./GitHubConnectModal";
import { McpServersSettings } from "./McpServersSettings";
import { VaultEnvironmentsSettings } from "./VaultEnvironmentsSettings";
import {
  getProjectLocalSettings,
  saveProjectLocalSettings,
  type ProjectFocus,
  type ProjectLocalSettings,
} from "./project-settings-store";

const ICONES_PROJETO: readonly [ProjectAppearance["icon"], typeof IconFolder][] = [
  ["folder", IconFolder],
  ["code", IconCode],
  ["rocket", IconRocket],
  ["database", IconDatabase],
  ["device", IconDeviceDesktop],
  ["globe", IconWorld],
  ["palette", IconPalette],
  ["briefcase", IconBriefcase],
];

const CORES_PROJETO: readonly [ProjectAppearance["color"], string][] = [
  ["blue", "#228be6"],
  ["teal", "#12b886"],
  ["green", "#40c057"],
  ["yellow", "#fab005"],
  ["orange", "#fd7e14"],
  ["red", "#fa5252"],
  ["pink", "#e64980"],
  ["grape", "#be4bdb"],
  ["violet", "#7950f2"],
  ["cyan", "#15aabf"],
];

interface Props {
  projects: ProjectInfo[];
  agents?: Agent[];
  onNewProject?: () => void;
}

export function ProjectsSettings({
  projects,
  agents = [],
  onNewProject,
}: Props) {
  const [selectedRoot, setSelectedRoot] = useState<string | null>(
    () => projects[0]?.root ?? null,
  );
  const [localSettings, setLocalSettings] = useState<ProjectLocalSettings>({
    focus: "general",
  });
  const [loadedAgents, setLoadedAgents] = useState<Agent[]>(agents);
  const [workflowRoles, setWorkflowRoles] = useState<string[]>([]);
  const [githubStatus, setGithubStatus] = useState<GitHubAppStatus | null>(null);
  const [loadingGithub, setLoadingGithub] = useState(false);
  const [connectModalOpen, setConnectModalOpen] = useState(false);
  const [ghAccounts, setGhAccounts] = useState<string[]>([]);
  const [selectedGhAccount, setSelectedGhAccount] = useState<string | null>(null);
  const [savingGhAccount, setSavingGhAccount] = useState(false);
  const [newMcpServer, setNewMcpServer] = useState("");
  const [newMcpSecret, setNewMcpSecret] = useState("");

  // Tema/aparência inline do projeto selecionado
  const [displayName, setDisplayName] = useState("");
  const [appearance, setAppearance] = useState<ProjectAppearance>({
    icon: "folder",
    color: "blue",
    chatTheme: false,
  });
  const [savingAppearance, setSavingAppearance] = useState(false);
  const [appearanceMsg, setAppearanceMsg] = useState<string | null>(null);

  // Restrição de diretório / pesquisa no disco local
  const [allowLocalDiskSearch, setAllowLocalDiskSearch] = useState(false);
  const [savingDiskSearch, setSavingDiskSearch] = useState(false);
  const [diskSearchMsg, setDiskSearchMsg] = useState<string | null>(null);

  // Git / SSH inline na aba GitHub
  const [gitConfig, setGitConfig] = useState<ProjectGitConfig>({
    protocol: null,
    sshKeyPaths: [],
    sshHost: null,
  });
  const [sshProfiles, setSshProfiles] = useState<SshProfile[]>([]);
  const [savingGit, setSavingGit] = useState(false);
  const [gitMsg, setGitMsg] = useState<string | null>(null);

  useEffect(() => {
    if (projects.length === 0) {
      setSelectedRoot(null);
      return;
    }
    if (!selectedRoot || !projects.some((p) => p.root === selectedRoot)) {
      setSelectedRoot(projects[0].root);
    }
  }, [projects, selectedRoot]);

  const selectedProject =
    projects.find((p) => p.root === selectedRoot) ?? projects[0] ?? null;

  useEffect(() => {
    if (agents.length > 0) setLoadedAgents(agents);
  }, [agents]);

  useEffect(() => {
    void listarAgentes()
      .then((list) => setLoadedAgents(Array.isArray(list) ? list : []))
      .catch(() => {});
    void lerOrdemWorkflow()
      .then((order) => setWorkflowRoles(Array.isArray(order) ? order : []))
      .catch(() => setWorkflowRoles([]));
    void lerConfiguracaoGit()
      .then((cfg) => setSshProfiles(cfg.sshProfiles ?? []))
      .catch(() => setSshProfiles([]));
    void listarContasGh()
      .then((accs) => setGhAccounts(Array.isArray(accs) ? accs : []))
      .catch(() => setGhAccounts([]));
  }, []);

  const refreshGithub = useCallback(async (root: string) => {
    setLoadingGithub(true);
    try {
      const st = await statusGitHubApp(root);
      setGithubStatus(st);
    } catch {
      setGithubStatus({
        connected: false,
        login: null,
        name: null,
        avatarUrl: null,
        clientId: null,
      });
    } finally {
      setLoadingGithub(false);
    }
  }, []);

  useEffect(() => {
    if (!selectedProject) return;
    setLocalSettings(getProjectLocalSettings(selectedProject.root));
    setDisplayName(selectedProject.appearance?.displayName || selectedProject.name);
    setAppearance({
      icon: selectedProject.appearance?.icon ?? "folder",
      color: selectedProject.appearance?.color ?? "blue",
      chatTheme: selectedProject.appearance?.chatTheme ?? false,
      displayName: selectedProject.appearance?.displayName ?? null,
    });
    setGitConfig({
      protocol: selectedProject.gitConfig?.protocol ?? null,
      sshKeyPaths: selectedProject.gitConfig?.sshKeyPaths ?? [],
      sshHost: selectedProject.gitConfig?.sshHost ?? null,
    });
    setAppearanceMsg(null);
    setGitMsg(null);
    setAllowLocalDiskSearch(Boolean(selectedProject.allowLocalDiskSearch));
    setDiskSearchMsg(null);
    void refreshGithub(selectedProject.root);
    void obterContaGhProjeto(selectedProject.root)
      .then((acc) => setSelectedGhAccount(acc))
      .catch(() => setSelectedGhAccount(null));
  }, [selectedProject, refreshGithub]);

  const patchLocal = (patch: Partial<ProjectLocalSettings>) => {
    if (!selectedProject) return;
    const next = saveProjectLocalSettings(selectedProject.root, patch);
    setLocalSettings(next);
  };

  const handleToggleLocalDiskSearch = async (checked: boolean) => {
    if (!selectedProject) return;
    setAllowLocalDiskSearch(checked);
    setSavingDiskSearch(true);
    setDiskSearchMsg(null);
    try {
      await abrirProjetoPorCaminho(selectedProject.root);
      await salvarConfiguracoesProjeto(checked);
      setDiskSearchMsg(
        checked
          ? "Pesquisa no disco local habilitada para este projeto."
          : "Projeto restrito apenas ao seu diretório.",
      );
    } catch {
      setAllowLocalDiskSearch(!checked);
      setDiskSearchMsg("Não foi possível salvar a configuração de acesso ao disco local.");
    } finally {
      setSavingDiskSearch(false);
    }
  };

  const handleSaveAppearance = async () => {
    if (!selectedProject) return;
    setSavingAppearance(true);
    setAppearanceMsg(null);
    try {
      await abrirProjetoPorCaminho(selectedProject.root);
      const nextAppearance: ProjectAppearance = {
        ...appearance,
        displayName:
          displayName.trim() && displayName.trim() !== selectedProject.name
            ? displayName.trim()
            : null,
      };
      await salvarAparenciaProjeto(nextAppearance);
      setAppearanceMsg("Tema salvo com sucesso.");
    } catch {
      setAppearanceMsg("Não foi possível salvar o tema do projeto.");
    } finally {
      setSavingAppearance(false);
    }
  };

  const handleSaveGitConfig = async () => {
    if (!selectedProject) return;
    setSavingGit(true);
    setGitMsg(null);
    try {
      await abrirProjetoPorCaminho(selectedProject.root);
      const empty =
        gitConfig.protocol === null &&
        gitConfig.sshKeyPaths.length === 0 &&
        !gitConfig.sshHost;
      await salvarConfiguracaoGitProjeto(empty ? null : gitConfig);
      setGitMsg("Configuração Git/SSH salva com sucesso.");
    } catch {
      setGitMsg("Não foi possível salvar a configuração Git/SSH.");
    } finally {
      setSavingGit(false);
    }
  };

  const enabledAgentSet = new Set(
    localSettings.enabledAgentIds ?? loadedAgents.map((a) => a.id),
  );

  const toggleAgent = (agentId: string, enabled: boolean) => {
    const next = new Set(enabledAgentSet);
    if (enabled) next.add(agentId);
    else next.delete(agentId);
    patchLocal({ enabledAgentIds: Array.from(next) });
  };

  const sortedAgents = [...loadedAgents].sort((a, b) => {
    const idxA = workflowRoles.indexOf(a.role);
    const idxB = workflowRoles.indexOf(b.role);
    const rankA = idxA === -1 ? 999 : idxA;
    const rankB = idxB === -1 ? 999 : idxB;
    return rankA - rankB || a.name.localeCompare(b.name);
  });

  const mcpSecretRefs = localSettings.mcpSecretRefs ?? {};
  const IconeSelecionado =
    ICONES_PROJETO.find(([id]) => id === appearance.icon)?.[1] ?? IconFolder;

  return (
    <Stack gap="lg" className="settings-section">
      <Group justify="space-between" align="center" wrap="wrap" gap="sm">
        <Box>
          <Text size="sm" fw={600}>
            Projetos ({projects.length})
          </Text>
          <Text size="xs" c="dimmed">
            Selecione um projeto para configurar foco, tema, agentes, GitHub/SSH, Vault/Ambientes e MCP.
          </Text>
        </Box>
        {onNewProject && (
          <Button
            size="xs"
            variant="light"
            leftSection={<IconPlus size={14} />}
            onClick={onNewProject}
          >
            Novo projeto
          </Button>
        )}
      </Group>

      {projects.length === 0 ? (
        <Paper p="lg" radius="md" withBorder>
          <Stack align="center" gap="xs">
            <IconFolder size={24} opacity={0.5} />
            <Text size="sm" c="dimmed">
              Nenhum projeto cadastrado ainda.
            </Text>
          </Stack>
        </Paper>
      ) : (
        <>
          <Select
            label="Projeto selecionado"
            value={selectedProject?.root ?? null}
            onChange={(val) => val && setSelectedRoot(val)}
            data={projects.map((p) => ({
              value: p.root,
              label: `${p.name} — ${p.root}`,
            }))}
            searchable
          />

          {selectedProject && (
            <Tabs defaultValue="general" keepMounted={false}>
              <Tabs.List>
                <Tabs.Tab value="general" leftSection={<IconBrush size={14} />}>
                  Foco &amp; Tema
                </Tabs.Tab>
                <Tabs.Tab value="agents" leftSection={<IconRobot size={14} />}>
                  Agentes
                </Tabs.Tab>
                <Tabs.Tab value="github" leftSection={<IconBrandGithub size={14} />}>
                  GitHub
                </Tabs.Tab>
                <Tabs.Tab value="vault" leftSection={<IconKey size={14} />}>
                  Vault &amp; Environments
                </Tabs.Tab>
                <Tabs.Tab value="mcp" leftSection={<IconPuzzle2 size={14} />}>
                  MCP
                </Tabs.Tab>
              </Tabs.List>

              <Tabs.Panel value="general" pt="md">
                <Stack gap="md">
                  <Paper p="md" radius="md" withBorder>
                    <Stack gap="xs">
                      <Text size="sm" fw={600}>
                        Foco do projeto
                      </Text>
                      <Text size="xs" c="dimmed">
                        Define o perfil padrão de trabalho (skills, plugins e connectors herdados de Profiles).
                      </Text>
                      <SegmentedControl
                        value={localSettings.focus}
                        onChange={(val) => patchLocal({ focus: val as ProjectFocus })}
                        data={[
                          { label: "General", value: "general" },
                          { label: "DevOps", value: "devops" },
                          { label: "Developer", value: "developer" },
                        ]}
                      />
                    </Stack>
                  </Paper>

                  <Paper p="md" radius="md" withBorder>
                    <Stack gap="xs">
                      <Text size="sm" fw={600}>
                        Escopo de diretório e disco local
                      </Text>
                      <Text size="xs" c="dimmed">
                        Por padrão, cada projeto fica restrito à sua pasta raiz e os agentes não pesquisam no disco local fora dela.
                      </Text>
                      <Switch
                        label="Permitir pesquisa no disco local"
                        description="Habilite apenas quando quiser autorizar agentes deste projeto a pesquisarem fora do diretório do projeto mediante pedido explícito."
                        checked={allowLocalDiskSearch}
                        disabled={savingDiskSearch}
                        onChange={(e) => void handleToggleLocalDiskSearch(e.currentTarget.checked)}
                      />
                      {diskSearchMsg && (
                        <Text size="xs" c="dimmed">
                          {diskSearchMsg}
                        </Text>
                      )}
                    </Stack>
                  </Paper>

                  <Paper p="md" radius="md" withBorder>
                    <Stack gap="sm">
                      <Group gap="sm" wrap="nowrap">
                        <ThemeIcon size={36} radius="md" variant="light" color={appearance.color}>
                          <IconeSelecionado size={18} />
                        </ThemeIcon>
                        <Box miw={0}>
                          <Text size="sm" fw={600} truncate="end">
                            {displayName.trim() || selectedProject.name}
                          </Text>
                          <Text size="xs" c="dimmed">
                            Escolha o ícone, a cor e se o chat deve assumir o tema deste projeto.
                          </Text>
                        </Box>
                      </Group>

                      <TextInput
                        size="xs"
                        label="Apelido do projeto"
                        value={displayName}
                        onChange={(e) => setDisplayName(e.currentTarget.value)}
                      />

                      <SimpleGrid cols={3} spacing="xs">
                        {ICONES_PROJETO.map(([iconId, Icon]) => (
                          <Button
                            key={iconId}
                            size="xs"
                            variant={appearance.icon === iconId ? "light" : "default"}
                            color={appearance.color}
                            leftSection={<Icon size={15} />}
                            onClick={() =>
                              setAppearance((cur) => ({ ...cur, icon: iconId }))
                            }
                          >
                            {iconId}
                          </Button>
                        ))}
                      </SimpleGrid>

                      <Group gap="xs">
                        {CORES_PROJETO.map(([color, hex]) => (
                          <Tooltip key={color} label={color}>
                            <ActionIcon
                              variant={appearance.color === color ? "light" : "subtle"}
                              color={color}
                              aria-label={color}
                              onClick={() =>
                                setAppearance((cur) => ({ ...cur, color }))
                              }
                            >
                              <ColorSwatch color={hex} size={18} />
                            </ActionIcon>
                          </Tooltip>
                        ))}
                      </Group>

                      <Switch
                        checked={appearance.chatTheme}
                        label="Assumir tema do chat"
                        description="Usa a cor deste projeto nos botões e marcadores das mensagens."
                        onChange={(event) => {
                          const checked = event.currentTarget.checked;
                          setAppearance((cur) => ({ ...cur, chatTheme: checked }));
                        }}
                      />

                      {appearanceMsg && (
                        <Alert variant="light" color="blue" py="xs">
                          <Text size="xs">{appearanceMsg}</Text>
                        </Alert>
                      )}

                      <Group justify="flex-end">
                        <Button
                          size="xs"
                          loading={savingAppearance}
                          onClick={() => void handleSaveAppearance()}
                        >
                          Salvar tema
                        </Button>
                      </Group>
                    </Stack>
                  </Paper>
                </Stack>
              </Tabs.Panel>

              <Tabs.Panel value="agents" pt="md">
                <Stack gap="sm">
                  <Text size="xs" c="dimmed">
                    Agentes habilitados para atuar em <strong>{selectedProject.name}</strong>, ordenados conforme o workflow global
                    {workflowRoles.length > 0 ? ` (${workflowRoles.join(" → ")})` : ""}.
                  </Text>
                  {sortedAgents.length === 0 ? (
                    <Text size="xs" c="dimmed">
                      Nenhum agente cadastrado.
                    </Text>
                  ) : (
                    sortedAgents.map((agent) => {
                      const inWorkflow = workflowRoles.includes(agent.role);
                      return (
                        <Paper key={agent.id} p="sm" radius="md" withBorder>
                          <Group justify="space-between" align="center" wrap="nowrap">
                            <Box miw={0}>
                              <Group gap="xs">
                                <Text size="sm" fw={550} truncate="end">
                                  {agent.name}
                                </Text>
                                <Badge size="xs" variant="light" color={inWorkflow ? "blue" : "gray"}>
                                  {agent.role}
                                </Badge>
                                {inWorkflow && (
                                  <Badge size="xs" variant="outline" color="teal">
                                    Workflow
                                  </Badge>
                                )}
                              </Group>
                              <Text size="xs" c="dimmed" truncate="end">
                                {agent.tool}
                                {agent.model ? ` · ${agent.model}` : ""}
                              </Text>
                            </Box>
                            <Switch
                              checked={enabledAgentSet.has(agent.id)}
                              onChange={(e) => {
                                const checked = e.currentTarget.checked;
                                toggleAgent(agent.id, checked);
                              }}
                            />
                          </Group>
                        </Paper>
                      );
                    })
                  )}
                </Stack>
              </Tabs.Panel>

              <Tabs.Panel value="github" pt="md">
                <Stack gap="md">
                  <Paper p="md" radius="md" withBorder>
                    <Stack gap="xs">
                      <Group justify="space-between" align="center">
                        <Group gap="xs">
                          <Text size="sm" fw={600}>
                            Conta GitHub CLI (gh) do projeto
                          </Text>
                          <Badge
                            size="xs"
                            variant="light"
                            color={selectedGhAccount ? "green" : "gray"}
                          >
                            {selectedGhAccount ? `@${selectedGhAccount}` : "Automático"}
                          </Badge>
                        </Group>
                      </Group>
                      <Text size="xs" c="dimmed">
                        Recomendado: seleciona qual conta já autenticada no <code>gh</code> será injetada isoladamente via <code>GH_TOKEN</code> nos agentes deste projeto, sem alterar a conta ativa do terminal.
                      </Text>
                      <Select
                        size="xs"
                        placeholder={
                          ghAccounts.length > 0
                            ? "Selecione uma conta do gh (ou deixe vazio para fallback)"
                            : "Nenhuma conta autenticada encontrada em gh auth status"
                        }
                        clearable
                        disabled={savingGhAccount}
                        data={ghAccounts.map((acc) => ({ value: acc, label: `@${acc}` }))}
                        value={selectedGhAccount}
                        onChange={async (val) => {
                          setSavingGhAccount(true);
                          try {
                            const saved = await salvarContaGhProjeto(selectedProject.root, val);
                            setSelectedGhAccount(saved);
                          } finally {
                            setSavingGhAccount(false);
                          }
                        }}
                      />
                    </Stack>
                  </Paper>

                  <Paper p="md" radius="md" withBorder>
                    <Stack gap="sm">
                      <Group justify="space-between" align="center" wrap="nowrap">
                        <Box miw={0}>
                          <Group gap="xs">
                            <Text size="sm" fw={600}>
                              Conexão GitHub do projeto
                            </Text>
                            <Badge
                              size="xs"
                              variant="light"
                              color={githubStatus?.connected ? "green" : "gray"}
                            >
                              {githubStatus?.connected ? "Conectado" : "Desconectado"}
                            </Badge>
                          </Group>
                          <Text size="xs" c="dimmed" mt={2}>
                            {githubStatus?.connected && githubStatus.login
                              ? `@${githubStatus.login}${githubStatus.name ? ` · ${githubStatus.name}` : ""} (conexão independente do gh CLI)`
                              : "Conecte uma conta GitHub dedicada a este projeto, independente do gh CLI."}
                          </Text>
                        </Box>
                        <Group gap="xs" wrap="nowrap">
                          <Button
                            size="xs"
                            variant="default"
                            leftSection={<IconRefresh size={14} />}
                            loading={loadingGithub}
                            onClick={() => void refreshGithub(selectedProject.root)}
                          >
                            Verificar
                          </Button>
                          {githubStatus?.connected && (
                            <Button
                              size="xs"
                              variant="subtle"
                              color="red"
                              onClick={async () => {
                                await desconectarGitHubApp(selectedProject.root);
                                await refreshGithub(selectedProject.root);
                              }}
                            >
                              Desconectar
                            </Button>
                          )}
                          <Button
                            size="xs"
                            variant="light"
                            onClick={() => setConnectModalOpen(true)}
                          >
                            {githubStatus?.connected ? "Trocar conta" : "Conectar"}
                          </Button>
                        </Group>
                      </Group>
                    </Stack>
                  </Paper>

                  <Paper p="md" radius="md" withBorder>
                    <Stack gap="sm">
                      <Text size="sm" fw={600}>
                        Autenticação Git / SSH do projeto
                      </Text>
                      <Radio.Group
                        value={gitConfig.protocol ?? "inherit"}
                        onChange={(value) => {
                          const protocol =
                            value === "inherit" ? null : (value as "ssh" | "https");
                          setGitConfig((cur) => ({
                            ...cur,
                            protocol,
                            sshHost: protocol === "ssh" ? cur.sshHost : null,
                            sshKeyPaths: protocol === "ssh" ? cur.sshKeyPaths : [],
                          }));
                        }}
                        label="Protocolo Git"
                      >
                        <Group mt="xs">
                          <Radio value="inherit" label="Usar configuração global" />
                          <Radio value="ssh" label="SSH" />
                          <Radio value="https" label="HTTPS" />
                        </Group>
                      </Radio.Group>

                      {gitConfig.protocol === "ssh" && (
                        <Select
                          size="xs"
                          label="Profile do ~/.ssh/config"
                          placeholder="Selecione um profile do ~/.ssh/config"
                          clearable
                          data={sshProfiles.map((profile) => ({
                            value: profile.host,
                            label: `${profile.host}${profile.hostname ? ` → ${profile.hostname}` : ""}`,
                          }))}
                          value={gitConfig.sshHost}
                          onChange={(sshHost) =>
                            setGitConfig((cur) => ({ ...cur, sshHost }))
                          }
                        />
                      )}

                      {gitMsg && (
                        <Alert variant="light" color="blue" py="xs">
                          <Text size="xs">{gitMsg}</Text>
                        </Alert>
                      )}

                      <Group justify="flex-end">
                        <Button
                          size="xs"
                          loading={savingGit}
                          onClick={() => void handleSaveGitConfig()}
                        >
                          Salvar Git / SSH
                        </Button>
                      </Group>
                    </Stack>
                  </Paper>
                </Stack>
              </Tabs.Panel>

              <Tabs.Panel value="vault" pt="md">
                <VaultEnvironmentsSettings projects={[selectedProject]} />
              </Tabs.Panel>

              <Tabs.Panel value="mcp" pt="md">
                <Stack gap="md">
                  <Paper p="md" radius="md" withBorder>
                    <Stack gap="xs">
                      <Text size="sm" fw={600}>
                        Secrets do Vault para autenticação MCP
                      </Text>
                      <Text size="xs" c="dimmed">
                        Vincule um servidor MCP a um segredo do Vault deste projeto para injetar credenciais sem expor tokens em texto plano.
                      </Text>
                      <Group align="flex-end" gap="xs">
                        <TextInput
                          size="xs"
                          label="Servidor MCP"
                          placeholder="ex.: github, postgres, jira"
                          value={newMcpServer}
                          onChange={(e) => setNewMcpServer(e.currentTarget.value)}
                          style={{ flex: 1 }}
                        />
                        <TextInput
                          size="xs"
                          label="Chave do Vault"
                          placeholder="ex.: JIRA_API_TOKEN"
                          value={newMcpSecret}
                          onChange={(e) => setNewMcpSecret(e.currentTarget.value)}
                          style={{ flex: 1 }}
                        />
                        <Button
                          size="xs"
                          variant="light"
                          disabled={!newMcpServer.trim() || !newMcpSecret.trim()}
                          onClick={() => {
                            patchLocal({
                              mcpSecretRefs: {
                                ...mcpSecretRefs,
                                [newMcpServer.trim()]: newMcpSecret.trim(),
                              },
                            });
                            setNewMcpServer("");
                            setNewMcpSecret("");
                          }}
                        >
                          Vincular
                        </Button>
                      </Group>
                      {Object.entries(mcpSecretRefs).length > 0 && (
                        <Stack gap={4} mt="xs">
                          {Object.entries(mcpSecretRefs).map(([server, secretKey]) => (
                            <Group key={server} justify="space-between">
                              <Text size="xs">
                                <strong>{server}</strong> → <code>{`{{vault:${secretKey}}}`}</code>
                              </Text>
                              <Button
                                size="compact-xs"
                                variant="subtle"
                                color="red"
                                onClick={() => {
                                  const next = { ...mcpSecretRefs };
                                  delete next[server];
                                  patchLocal({ mcpSecretRefs: next });
                                }}
                              >
                                Remover
                              </Button>
                            </Group>
                          ))}
                        </Stack>
                      )}
                    </Stack>
                  </Paper>
                  <Divider />
                  <McpServersSettings projects={[selectedProject]} />
                </Stack>
              </Tabs.Panel>
            </Tabs>
          )}
        </>
      )}

      {selectedProject && (
        <GitHubConnectModal
          opened={connectModalOpen}
          onClose={() => setConnectModalOpen(false)}
          projectPath={selectedProject.root}
          projectName={selectedProject.name}
          onConnected={(status) => setGithubStatus(status)}
        />
      )}
    </Stack>
  );
}
