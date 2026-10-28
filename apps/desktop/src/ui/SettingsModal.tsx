import { useCallback, useEffect, useRef, useState, type ChangeEvent, type ReactNode } from "react";
import { exit } from "@tauri-apps/api/app";
import {
  ActionIcon,
  Anchor,
  Alert,
  Avatar,
  Badge,
  Box,
  Button,
  Divider,
  Group,
  Modal,
  MultiSelect,
  NavLink,
  NumberInput,
  Paper,
  Radio,
  ScrollArea,
  SegmentedControl,
  Select,
  Stack,
  Tabs,
  Text,
  TextInput,
  Tooltip,
} from "@mantine/core";
import {
  IconAdjustments,
  IconArrowDown,
  IconArrowUp,
  IconBrush,
  IconDatabaseX,
  IconFileImport,
  IconLink,
  IconPlus,
  IconRefresh,
  IconRobot,
  IconRoute,
  IconSparkles,
  IconTrash,
  IconTool,
  IconTerminal2,
  IconUsersGroup,
  IconUpload,
  IconX,
} from "@tabler/icons-react";
import type { Agent, AgentDefaults, Permission, Profile, ProjectInfo, Role, RtkToolStatus, Tool, ToolStatus } from "../api/types";
import { FERRAMENTAS } from "../api/types";
import { limparDadosAgork, lerLimiteAgentes, lerPadroesAgente, lerPerfil, listarFontesDoSistema, salvarLimiteAgentes, salvarPadroesAgente, salvarPerfil } from "../api/settings";
import { configurarIntegracaoRtk, instalarBillionContext, listarAgentes, statusFerramentas, verificarBillionContext, verificarIntegracoesRtk, verificarRtk, type BillionContextStatus, type RtkStatus } from "../api/agents";
import { escolherChaveSsh, lerConfiguracaoGit, salvarConfiguracaoGit, statusDependenciasGit, type GitAuthConfig, type GitDependencyStatus, type GitProtocol } from "../api/git";
import { lerOrdemWorkflow, listarPapeis, salvarOrdemWorkflow, salvarPapeis } from "../api/roles";
import { criarSkillDraft as criarSkillDraftApi, importarSkillConteudo, instalarSkillsDoRepositorio, listarSkills, type SkillInfo } from "../api/skills";
import { AgentsSettings } from "./AgentsSettings";
import { McpServersSettings } from "./McpServersSettings";
import { useDebouncedCallback } from "@mantine/hooks";
import { useT, useTextoDoErro, type Language } from "./i18n";
import "./settings-modal.css";

export type AppTheme = "default" | "dark" | "light" | "claude-light" | "claude-dark" | "codex-light" | "codex-dark" | "sublime-mariana";
export type PanelSide = "left" | "right";
export type PanelSideKey = "terminal" | "documento" | "explorador" | "workflow" | "git";

export interface AppPreferences {
  language: Language;
  sidebarSide: PanelSide;
  sidebarWidth: number;
  panelWidth: number;
  panelSides: Record<PanelSideKey, PanelSide>;
  theme: AppTheme;
  appFont: string;
  appFontSize: number;
  terminalFont: string;
  terminalFontSize: number;
}

export const DEFAULT_PREFERENCES: AppPreferences = {
  language: "pt-BR",
  sidebarSide: "left",
  sidebarWidth: 260,
  panelWidth: 420,
  panelSides: { terminal: "right", documento: "right", explorador: "right", workflow: "right", git: "right" },
  theme: "default",
  appFont: "Fira Sans",
  appFontSize: 14,
  terminalFont: "Fira Mono",
  terminalFontSize: 13,
};

type SectionId = "general" | "appearance" | "skills" | "agents" | "tools" | "roles" | "workflow" | "clearData";

interface Props {
  opened: boolean;
  onClose: () => void;
  onEditSkill: (skill: { path: string; name: string }) => void;
  editAgentId?: string | null;
  onAgentEditHandled?: () => void;
  preferences: AppPreferences;
  onPreferencesChange: (preferences: AppPreferences) => void;
  projects: ProjectInfo[];
}

const sections: { id: SectionId; label: string; icon: typeof IconAdjustments; description: string }[] = [
  { id: "general", label: "General", icon: IconAdjustments, description: "Organize the workspace around the way you work." },
  { id: "appearance", label: "Appearance", icon: IconBrush, description: "Choose the colors and type used throughout Agork." },
  { id: "skills", label: "Skills", icon: IconSparkles, description: "Reusable knowledge that agents can call into a task." },
  { id: "agents", label: "Agents", icon: IconRobot, description: "Configure the tools and models available to your agents." },
  { id: "tools", label: "Tools", icon: IconTool, description: "Configure integrations used by the tools in this project." },
  { id: "roles", label: "Roles", icon: IconUsersGroup, description: "Define responsibilities and the skills attached to each role." },
  { id: "workflow", label: "Workflow", icon: IconRoute, description: "Set the order in which roles handle a request." },
  { id: "clearData", label: "Clear data", icon: IconDatabaseX, description: "Delete all Agork data stored in your home folder." },
];

export const THEME_OPTIONS = [
  { value: "default", label: "Default · follows system" },
  { value: "dark", label: "Dark theme" },
  { value: "light", label: "Light theme" },
  { value: "claude-light", label: "Claude light theme" },
  { value: "claude-dark", label: "Claude dark theme" },
  { value: "codex-light", label: "Codex light theme" },
  { value: "codex-dark", label: "Codex dark theme" },
  { value: "sublime-mariana", label: "Sublime Mariana" },
];

const agentHarnesses = [
  { tool: "codex", label: "Codex", executable: "codex" },
  { tool: "antigravity", label: "Antigravity", executable: "agy" },
  { tool: "claude-code", label: "Claude Code", executable: "claude" },
  { tool: "opencode", label: "OpenCode", executable: "opencode" },
] as const;

export function SettingsModal({ opened, onClose, onEditSkill, editAgentId, onAgentEditHandled, preferences, onPreferencesChange, projects }: Props) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const [activeSection, setActiveSection] = useState<SectionId>("general");
  const [activeToolTab, setActiveToolTab] = useState<string | null>("rtk");
  const [skills, setSkills] = useState<SkillInfo[]>([]);
  const [fontFamilies, setFontFamilies] = useState<string[]>([]);
  const [fontFamiliesLoaded, setFontFamiliesLoaded] = useState(false);
  const [agents, setAgents] = useState<Agent[]>([]);
  const [toolStatuses, setToolStatuses] = useState<ToolStatus[]>([]);
  const [toolStatusesLoaded, setToolStatusesLoaded] = useState(false);
  const [checkingTools, setCheckingTools] = useState(false);
  const [toolStatusError, setToolStatusError] = useState(false);
  const [gitDependencyStatuses, setGitDependencyStatuses] = useState<GitDependencyStatus[] | null>(null);
  const [checkingGitDependencies, setCheckingGitDependencies] = useState(false);
  const [gitAuthConfig, setGitAuthConfig] = useState<GitAuthConfig>({ gitProtocol: "https", sshKeyPath: null, githubProtocol: "https", sshProfiles: [] });
  const [gitConfigOpened, setGitConfigOpened] = useState(false);
  const [githubConfigOpened, setGithubConfigOpened] = useState(false);
  const [savingGitConfig, setSavingGitConfig] = useState(false);
  const [rtkStatus, setRtkStatus] = useState<RtkStatus | null>(null);
  const [rtkToolStatuses, setRtkToolStatuses] = useState<RtkToolStatus[]>([]);
  const [checkingRtk, setCheckingRtk] = useState(false);
  const [configuringRtk, setConfiguringRtk] = useState<Tool | "all" | null>(null);
  const [billionContext, setBillionContext] = useState<BillionContextStatus | null>(null);
  const [installingBillionContext, setInstallingBillionContext] = useState(false);
  const [roles, setRoles] = useState<Role[]>([]);
  const [roleName, setRoleName] = useState("");
  const [roleError, setRoleError] = useState<string | null>(null);
  const [skillName, setSkillName] = useState("");
  const [skillUrl, setSkillUrl] = useState("");
  const [skillError, setSkillError] = useState<string | null>(null);
  const [skillBusy, setSkillBusy] = useState(false);
  const [workflow, setWorkflow] = useState<string[]>([]);
  const [editingAgent, setEditingAgent] = useState(false);
  const [profileName, setProfileName] = useState("");
  const [profileAvatar, setProfileAvatar] = useState("");
  const profileAvatarInput = useRef<HTMLInputElement>(null);
  const [agentDefaults, setAgentDefaults] = useState<AgentDefaults>({ tool: null, permission: "plan" });
  const [agentLimit, setAgentLimit] = useState<number>(10);
  const [backendError, setBackendError] = useState<string | null>(null);
  const [confirmClearData, setConfirmClearData] = useState(false);
  const [clearingData, setClearingData] = useState(false);
  const [clearDataError, setClearDataError] = useState<string | null>(null);

  const clearData = async () => {
    setClearingData(true);
    setClearDataError(null);
    salvarNome.cancel();
    salvarLimite.cancel();
    try {
      await limparDadosAgork();
      await exit(0);
    } catch (error) {
      setClearDataError(textoDoErro(error));
      setClearingData(false);
    }
  };

  const salvarNoBackend = async (acao: () => Promise<void>) => {
    setBackendError(null);
    try {
      await acao();
    } catch (error) {
      setBackendError(textoDoErro(error));
    }
  };
  const gravarPerfil = async (profile: Profile) => {
    await salvarPerfil(profile);
    window.dispatchEvent(new Event("agork:profile-updated"));
  };

  // Campos de texto gravam logo depois de parar de digitar; fechar o modal grava o que faltar.
  const salvarNome = useDebouncedCallback((name: string, avatar: string) => {
    if (name.trim()) void salvarNoBackend(() => gravarPerfil({ name: name.trim(), avatar }));
  }, { delay: 500, flushOnUnmount: true });
  const salvarLimite = useDebouncedCallback((limit: number) => {
    void salvarNoBackend(() => salvarLimiteAgentes(limit));
  }, { delay: 500, flushOnUnmount: true });

  useEffect(() => {
    if (opened) return;
    salvarNome.flush();
    salvarLimite.flush();
  }, [opened, salvarNome, salvarLimite]);

  const refreshToolStatuses = useCallback(() => {
    setCheckingTools(true);
    setToolStatusError(false);
    statusFerramentas()
      .then(setToolStatuses)
      .catch(() => setToolStatusError(true))
      .finally(() => {
        setCheckingTools(false);
        setToolStatusesLoaded(true);
      });
  }, []);

  const refreshRtkStatuses = useCallback(async () => {
    setCheckingRtk(true);
    try {
      const status = await verificarRtk();
      setRtkStatus(status);
      setRtkToolStatuses(status.installed ? await verificarIntegracoesRtk() : []);
      return status;
    } catch (error) {
      setBackendError(textoDoErro(error));
      throw error;
    } finally {
      setCheckingRtk(false);
    }
  }, [textoDoErro]);

  const refreshGitDependencies = useCallback(async () => {
    setCheckingGitDependencies(true);
    try {
      const [statuses, config] = await Promise.all([statusDependenciasGit(), lerConfiguracaoGit()]);
      setGitDependencyStatuses(statuses);
      setGitAuthConfig(config);
    } catch (error) {
      setBackendError(textoDoErro(error));
      setGitDependencyStatuses([]);
    } finally {
      setCheckingGitDependencies(false);
    }
  }, [textoDoErro]);

  useEffect(() => {
    if (!opened || activeSection !== "tools" || activeToolTab !== "git") return;
    void refreshGitDependencies();
  }, [opened, activeSection, activeToolTab, refreshGitDependencies]);

  const instalarDependenciaGitNoTerminal = (command: string) => {
    window.dispatchEvent(new CustomEvent("agork:terminal-command", { detail: command }));
  };

  const comandoGitParaUsarChave = (path: string) => {
    const quote = (value: string) => `'${value.replaceAll("'", "'\"'\"'")}'`;
    const sshCommand = `ssh -i ${quote(path)} -o IdentitiesOnly=yes`;
    return `git config --global core.sshCommand ${quote(sshCommand)}`;
  };

  const salvarGitConfig = async () => {
    setSavingGitConfig(true);
    setBackendError(null);
    try {
      setGitAuthConfig(await salvarConfiguracaoGit(gitAuthConfig));
      setGitConfigOpened(false);
      if (gitAuthConfig.gitProtocol === "ssh" && gitAuthConfig.sshKeyPath) {
        instalarDependenciaGitNoTerminal(comandoGitParaUsarChave(gitAuthConfig.sshKeyPath));
      }
    } catch (error) {
      setBackendError(textoDoErro(error));
    } finally {
      setSavingGitConfig(false);
    }
  };

  const autenticarGitHubNoTerminal = async () => {
    setSavingGitConfig(true);
    setBackendError(null);
    try {
      const config = await salvarConfiguracaoGit(gitAuthConfig);
      setGitAuthConfig(config);
      setGithubConfigOpened(false);
      const comandos = [
        ...(config.githubProtocol === "ssh" && config.sshKeyPath ? [comandoGitParaUsarChave(config.sshKeyPath)] : []),
        `gh auth login --hostname github.com --git-protocol ${config.githubProtocol} --web && gh auth setup-git --hostname github.com`,
      ];
      instalarDependenciaGitNoTerminal(comandos.join(" && "));
    } catch (error) {
      setBackendError(textoDoErro(error));
    } finally {
      setSavingGitConfig(false);
    }
  };

  const selecionarChaveSsh = async () => {
    try {
      const path = await escolherChaveSsh();
      if (path?.[0]) setGitAuthConfig((current) => ({ ...current, sshKeyPath: path[0] }));
    } catch (error) {
      setBackendError(textoDoErro(error));
    }
  };

  const configureRtk = async (tool: Tool) => {
    setConfiguringRtk(tool);
    setBackendError(null);
    let failure: string | null = null;
    try {
      await configurarIntegracaoRtk(tool);
    } catch (error) {
      failure = textoDoErro(error);
    }
    try {
      await refreshRtkStatuses();
    } catch {
      // Keep the configuration error visible; the status panel reports if refreshing failed.
    } finally {
      setConfiguringRtk(null);
    }
    if (failure) setBackendError(failure);
  };

  const configureAllRtk = async () => {
    const installedTools = agentHarnesses
      .filter(({ tool }) => toolStatuses.find((status) => status.tool === tool)?.installed)
      .map(({ tool }) => tool);
    setConfiguringRtk("all");
    setBackendError(null);
    const failures: string[] = [];
    for (const tool of installedTools) {
      try {
        await configurarIntegracaoRtk(tool);
      } catch (error) {
        failures.push(`${tool}: ${textoDoErro(error)}`);
      }
    }
    try {
      await refreshRtkStatuses();
      if (failures.length) setBackendError(failures.join("\n"));
    } catch {
      // A verificação já apresenta o erro no estado geral do painel.
    } finally {
      setConfiguringRtk(null);
    }
  };

  const refreshBillionContext = useCallback(() => {
    void verificarBillionContext()
      .then(setBillionContext)
      .catch(() => setBillionContext({ installed: false, enabled: false, version: null }));
  }, []);

  const enableBillionContext = async () => {
    setInstallingBillionContext(true);
    setBackendError(null);
    try {
      setBillionContext(await instalarBillionContext());
    } catch (error) {
      setBackendError(textoDoErro(error));
    } finally {
      setInstallingBillionContext(false);
    }
  };

  useEffect(() => {
    if (!opened) return;
    setBackendError(null);
    lerPerfil()
      .then((profile) => {
        setProfileName(profile.name);
        setProfileAvatar(profile.avatar ?? "");
      })
      .catch((error) => setBackendError(textoDoErro(error)));
  }, [opened, textoDoErro]);

  useEffect(() => {
    if (opened && editAgentId) setActiveSection("agents");
  }, [opened, editAgentId]);

  // Papéis e ordem ficam no backend. Versões antigas guardavam no localStorage: migra uma vez.
  const carregarPapeis = async () => {
    let stored = await listarPapeis();
    const legacyRoles = readStorage<{ name: string; skills: string[] }[]>("agork.roles", []);
    if (stored.length === 0 && legacyRoles.length > 0) {
      stored = await salvarPapeis(legacyRoles.map(({ name, skills }) => ({ name, skills })));
      await salvarOrdemWorkflow(readStorage<string[]>("agork.workflow.roles", []));
    }
    localStorage.removeItem("agork.roles");
    localStorage.removeItem("agork.workflow.roles");
    setRoles(stored);
    setWorkflow(await lerOrdemWorkflow());
  };

  useEffect(() => {
    if (!opened || activeSection !== "skills") return;
    listarSkills().then(setSkills).catch(() => setSkills([]));
  }, [opened, activeSection]);

  useEffect(() => {
    if (!opened || activeSection !== "appearance" || fontFamiliesLoaded) return;
    listarFontesDoSistema()
      .then(setFontFamilies)
      .catch(() => setFontFamilies([]))
      .finally(() => setFontFamiliesLoaded(true));
  }, [opened, activeSection, fontFamiliesLoaded]);

  useEffect(() => {
    if (!opened || activeSection !== "agents") return;
    listarAgentes().then(setAgents).catch(() => setAgents([]));
    if (!toolStatusesLoaded) refreshToolStatuses();
    lerPadroesAgente().then(setAgentDefaults).catch((error) => setBackendError(textoDoErro(error)));
    lerLimiteAgentes().then(setAgentLimit).catch((error) => setBackendError(textoDoErro(error)));
    if (billionContext === null) refreshBillionContext();
  }, [opened, activeSection, toolStatusesLoaded, refreshToolStatuses, textoDoErro, billionContext, refreshBillionContext]);

  useEffect(() => {
    if (!opened || activeSection !== "tools") return;
    if (!toolStatusesLoaded) refreshToolStatuses();
    listarAgentes().then(setAgents).catch(() => setAgents([]));
    if (rtkStatus === null) void refreshRtkStatuses().catch(() => {});
  }, [opened, activeSection, toolStatusesLoaded, refreshToolStatuses, rtkStatus, refreshRtkStatuses]);

  useEffect(() => {
    if (!opened || (activeSection !== "agents" && activeSection !== "roles" && activeSection !== "workflow")) return;
    carregarPapeis().catch((error) => setRoleError(textoDoErro(error)));
  }, [opened, activeSection, textoDoErro]);

  const gravarPapeis = async (next: Role[]) => {
    setRoleError(null);
    try {
      setRoles(await salvarPapeis(next));
      setWorkflow(await lerOrdemWorkflow());
      return true;
    } catch (error) {
      setRoleError(textoDoErro(error));
      return false;
    }
  };

  const setPreference = <K extends keyof AppPreferences>(key: K, value: AppPreferences[K]) =>
    onPreferencesChange({ ...preferences, [key]: value });

  const setPanelSide = (panel: PanelSideKey, side: PanelSide) =>
    onPreferencesChange({ ...preferences, panelSides: { ...preferences.panelSides, [panel]: side } });

  const createRole = async () => {
    const name = roleName.trim();
    if (!name) return;
    if (await gravarPapeis([...roles, { name, skills: [] }])) setRoleName("");
  };

  const setRoleSkills = (name: string, selectedSkills: string[]) =>
    void gravarPapeis(roles.map((role) => role.name === name ? { ...role, skills: selectedSkills } : role));

  const deleteRole = (name: string) => void gravarPapeis(roles.filter((role) => role.name !== name));

  const createSkillDraft = async () => {
    const name = skillName.trim().replace(/^\//, "");
    if (!name) return;
    setSkillBusy(true);
    setSkillError(null);
    try {
      const path = await criarSkillDraftApi(name);
      setSkillName("");
      window.dispatchEvent(new Event("agork:skills-updated"));
      void listarSkills().then(setSkills).catch(() => setSkills([]));
      onEditSkill({ path, name });
    } catch (error) {
      setSkillError(textoDoErro(error));
    } finally {
      setSkillBusy(false);
    }
  };

  const selecionarArquivoSkill = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.currentTarget.files?.[0];
    event.currentTarget.value = "";
    if (!file) return;
    setSkillBusy(true);
    setSkillError(null);
    try {
      const imported = await importarSkillConteudo(await file.text());
      setSkills((current) => [...current.filter((skill) => skill.name !== imported.name), { ...imported, source: "global" }]);
      window.dispatchEvent(new Event("agork:skills-updated"));
    } catch (error) {
      setSkillError(textoDoErro(error));
    } finally {
      setSkillBusy(false);
    }
  };

  const importarLinkSkill = async () => {
    if (!skillUrl.trim()) return;
    setSkillBusy(true);
    setSkillError(null);
    try {
      const imported = await instalarSkillsDoRepositorio(skillUrl.trim());
      if (imported.length === 0) throw new Error(t("Nenhuma skill foi encontrada nesse repositório."));
      setSkills((current) => [
        ...current.filter((skill) => !imported.some((item) => item.name === skill.name)),
        ...imported.map((skill) => ({ ...skill, source: "global" as const })),
      ]);
      setSkillUrl("");
      window.dispatchEvent(new Event("agork:skills-updated"));
    } catch (error) {
      setSkillError(textoDoErro(error));
    } finally {
      setSkillBusy(false);
    }
  };

  const workflowEntries = workflow.map((key) => {
    const agent = agents.find((item) => item.id === key);
    if (agent) return { key, agent };
    const roleAgents = agents.filter((item) => item.issues.length === 0 && item.role.trim().toLowerCase() === key.trim().toLowerCase());
    return { key, agent: roleAgents.length === 1 ? roleAgents[0] : undefined };
  });

  const moveWorkflow = async (index: number, offset: number) => {
    const next = [...workflow];
    const target = index + offset;
    if (target < 0 || target >= next.length) return;
    [next[index], next[target]] = [next[target], next[index]];
    setWorkflow(next);
    setRoleError(null);
    try {
      setWorkflow(await salvarOrdemWorkflow(next));
    } catch (error) {
      setRoleError(textoDoErro(error));
    }
  };

  const selected = sections.find((section) => section.id === activeSection)!;
  const SelectedIcon = selected.icon;

  return (
    <>
    <Modal
      opened={opened}
      onClose={onClose}
      title={null}
      size="min(940px, calc(100vw - 32px))"
      centered
      padding={0}
      radius="lg"
      withCloseButton={false}
      closeOnEscape={!editingAgent}
      closeOnClickOutside={!editingAgent}
      classNames={{ content: "settings-modal", body: "settings-modal__body" }}
    >
      <Box className="settings-shell">
        <Box className="settings-sidebar">
          <Group justify="space-between" mb="lg" px="xs">
            <Box>
              <Text fw={650} size="md">{t("Settings")}</Text>
              <Text size="xs" c="dimmed">{t("Agork preferences")}</Text>
            </Box>
            <Tooltip label={t("Close settings")}>
              <ActionIcon variant="subtle" color="gray" onClick={onClose} aria-label={t("Close settings")}><IconX size={18} /></ActionIcon>
            </Tooltip>
          </Group>
          <Stack gap={3}>
            {sections.map(({ id, label, icon: Icon }) => (
              <Box key={id}>
                {id === "clearData" && <Divider my="xs" />}
                <NavLink
                  label={t(label)}
                  leftSection={<Icon size={17} stroke={1.7} />}
                  active={activeSection === id}
                  onClick={() => setActiveSection(id)}
                  className="settings-nav-item"
                  color={id === "clearData" ? "red" : undefined}
                />
              </Box>
            ))}
          </Stack>
          <Text className="settings-sidebar__footer" size="xs" c="dimmed">{t("Settings are saved on this device")}</Text>
        </Box>

        <Box className="settings-content">
          <Group className="settings-content__heading" gap="sm" align="flex-start">
            <Avatar radius="md" color={activeSection === "clearData" ? "red" : "blue"} variant="light"><SelectedIcon size={20} /></Avatar>
            <Box>
              <Text fw={650} size="lg">{t(selected.label)}</Text>
              <Text size="sm" c="dimmed">{t(selected.description)}</Text>
            </Box>
          </Group>

          <ScrollArea className="settings-scroll" type="auto" offsetScrollbars>
            {activeSection === "general" && (
              <Stack gap="xl" className="settings-section">
                {backendError && <Alert color="red" variant="light" withCloseButton onClose={() => setBackendError(null)}>{backendError}</Alert>}
                <PreferenceGroup title={t("Profile")} description={t("Your name and avatar identify you in Agork.")}>
                  <Group align="center" wrap="nowrap">
                    <Avatar size={64} radius="xl" color="blue" src={profileAvatar.startsWith("data:image/") ? profileAvatar : undefined}>
                      {profileName.trim().slice(0, 1).toUpperCase() || <IconRobot size={24} />}
                    </Avatar>
                    <Stack gap="xs" flex={1}>
                      <TextInput label={t("Name")} placeholder={t("e.g. Gilson")} value={profileName} onChange={(event) => { setProfileName(event.currentTarget.value); salvarNome(event.currentTarget.value, profileAvatar); }} onBlur={() => salvarNome.flush()} />
                      <Group gap="xs">
                        <input
                          ref={profileAvatarInput}
                          type="file"
                          accept="image/png,image/jpeg,image/webp,image/gif"
                          hidden
                          onChange={(event) => {
                            const file = event.currentTarget.files?.[0];
                            event.currentTarget.value = "";
                            if (!file) return;
                            if (!["image/png", "image/jpeg", "image/webp", "image/gif"].includes(file.type)) {
                              setBackendError(t("Choose a PNG, JPEG, WebP, or GIF image for your avatar."));
                              return;
                            }
                            if (file.size > 2 * 1024 * 1024) {
                              setBackendError(t("Avatar images must be 2 MB or smaller."));
                              return;
                            }
                            const reader = new FileReader();
                            reader.onload = () => {
                              if (typeof reader.result !== "string") {
                                setBackendError(t("Could not read the avatar image."));
                                return;
                              }
                              const avatar = reader.result;
                              setProfileAvatar(avatar);
                              salvarNome.flush();
                              if (profileName.trim()) void salvarNoBackend(() => gravarPerfil({ name: profileName.trim(), avatar }));
                            };
                            reader.onerror = () => setBackendError(t("Could not read the avatar image."));
                            reader.readAsDataURL(file);
                          }}
                        />
                        <Button size="compact-sm" variant="light" leftSection={<IconUpload size={14} />} onClick={() => profileAvatarInput.current?.click()}>{t("Import avatar")}</Button>
                        {profileAvatar && <Button size="compact-sm" variant="subtle" onClick={() => {
                          setProfileAvatar("");
                          salvarNome.flush();
                          if (profileName.trim()) void salvarNoBackend(() => gravarPerfil({ name: profileName.trim(), avatar: "" }));
                        }}>{t("Remove avatar")}</Button>}
                      </Group>
                    </Stack>
                  </Group>
                </PreferenceGroup>
                <PreferenceGroup title={t("Language")} description={t("Choose the language used throughout Agork.")}>
                  <Select
                    label={t("Language")}
                    value={preferences.language}
                    onChange={(value) => value && onPreferencesChange({ ...preferences, language: value as Language })}
                    data={[
                      { value: "pt-BR", label: t("Português (Brasil)") },
                      { value: "es-US", label: t("Español (Estados Unidos)") },
                      { value: "en-US", label: t("English (United States)") },
                    ]}
                    allowDeselect={false}
                  />
                </PreferenceGroup>
                <PreferenceGroup title={t("Workspace navigation")} description={t("Choose where the project and chat sidebar sits.")}>
                  <SettingRow label={t("Sidebar position")} hint={t("This applies to the project navigation sidebar.")}>
                    <SegmentedControl value={preferences.sidebarSide} onChange={(value) => setPreference("sidebarSide", value as PanelSide)} data={[{ label: t("Left"), value: "left" }, { label: t("Right"), value: "right" }]} />
                  </SettingRow>
                </PreferenceGroup>
                <PreferenceGroup title={t("Tool panels")} description={t("Choose the opening side for each workspace panel.")}>
                  {([ ["terminal", "Terminal"], ["documento", "Documents"], ["explorador", "File explorer"], ["workflow", "Workflow canvas"], ["git", "Git"] ] as const).map(([key, label]) => (
                    <SettingRow key={key} label={t(label)}>
                      <SegmentedControl value={preferences.panelSides[key]} onChange={(value) => setPanelSide(key, value as PanelSide)} data={[{ label: t("Left"), value: "left" }, { label: t("Right"), value: "right" }]} />
                    </SettingRow>
                  ))}
                </PreferenceGroup>
              </Stack>
            )}

            {activeSection === "appearance" && (
              <Stack gap="xl" className="settings-section">
                <PreferenceGroup title="Theme" description="Use a built-in palette inspired by your preferred coding environment.">
                  <Select label={t("Color theme")} value={preferences.theme} onChange={(value) => value && setPreference("theme", value as AppTheme)} data={THEME_OPTIONS.map((option) => ({ ...option, label: t(option.label) }))} allowDeselect={false} leftSection={<IconBrush size={16} />} />
                </PreferenceGroup>
                <PreferenceGroup title="Application font" description="Choose a font installed on your operating system.">
                  <Group grow align="flex-end">
                    <Select label={t("Font family")} value={preferences.appFont} onChange={(value) => value && setPreference("appFont", value)} data={[...new Set([preferences.appFont, ...fontFamilies])].map((font) => ({ value: font, label: font }))} searchable nothingFoundMessage={t("No system fonts found.")} />
                    <NumberInput label={t("Font size")} value={preferences.appFontSize} min={10} max={24} suffix=" px" onChange={(value) => setPreference("appFontSize", Number(value) || 14)} />
                  </Group>
                </PreferenceGroup>
                <PreferenceGroup title="Terminal font" description="Choose a font installed on your operating system.">
                  <Group grow align="flex-end">
                    <Select label={t("Font family")} value={preferences.terminalFont} onChange={(value) => value && setPreference("terminalFont", value)} data={[...new Set([preferences.terminalFont, ...fontFamilies])].map((font) => ({ value: font, label: font }))} searchable nothingFoundMessage={t("No system fonts found.")} />
                    <NumberInput label={t("Font size")} value={preferences.terminalFontSize} min={10} max={24} suffix=" px" onChange={(value) => setPreference("terminalFontSize", Number(value) || 13)} />
                  </Group>
                </PreferenceGroup>
              </Stack>
            )}

            {activeSection === "skills" && (
              <Stack gap="lg" className="settings-section">
                {skillError && <Alert color="red" variant="light" withCloseButton onClose={() => setSkillError(null)}>{skillError}</Alert>}
                <PreferenceGroup title="Create a skill" description="Create reusable instructions for agents across all projects.">
                  <Group align="flex-end">
                    <TextInput flex={1} label={t("Skill name")} placeholder={t("e.g. rust-review")} value={skillName} onChange={(event) => setSkillName(event.currentTarget.value)} onKeyDown={(event) => event.key === "Enter" && createSkillDraft()} />
                    <Button leftSection={<IconPlus size={16} />} onClick={() => void createSkillDraft()} loading={skillBusy} disabled={!skillName.trim()}>{t("Create and edit")}</Button>
                  </Group>
                </PreferenceGroup>
                <PreferenceGroup title="Import skills" description="Import a SKILL.md from disk or a public repository link.">
                  <Group>
                    <Button variant="default" leftSection={<IconFileImport size={16} />} onClick={() => document.getElementById("skill-file-input")?.click()} disabled={skillBusy}>{t("From file")}</Button>
                    <input id="skill-file-input" type="file" accept=".md,text/markdown" hidden onChange={(event) => void selecionarArquivoSkill(event)} />
                  </Group>
                  <Group align="flex-end" mt="sm" wrap="nowrap">
                    <TextInput flex={1} label={t("Public repository URL")} placeholder="https://github.com/owner/skills" value={skillUrl} onChange={(event) => setSkillUrl(event.currentTarget.value)} onKeyDown={(event) => event.key === "Enter" && void importarLinkSkill()} disabled={skillBusy} />
                    <Button variant="default" leftSection={<IconLink size={16} />} onClick={() => void importarLinkSkill()} loading={skillBusy} disabled={skillBusy || !skillUrl.trim()}>{t("Import link")}</Button>
                  </Group>
                </PreferenceGroup>
                <PreferenceGroup title="Available skills" description="Global skills available to agents in every project.">
                  <Stack gap="xs">{skills.length === 0 ? <EmptyState text="No skills found yet." /> : skills.map((skill) => (
                    <Paper key={`${skill.source}:${skill.name}`} className="settings-item-row" p="sm" radius="md" withBorder>
                      <Group justify="space-between" wrap="nowrap" align="flex-start">
                        <Box miw={0} flex="1 1 0">
                          <Text size="sm" fw={550} truncate>/{skill.name}</Text>
                          <Text size="xs" c="dimmed" lineClamp={2}>{skill.description}</Text>
                        </Box>
                        <Group gap="xs" wrap="nowrap">
                          <Badge variant="light" color="gray" flex="0 0 auto">{t(skill.source)}</Badge>
                          {skill.path && <Button size="xs" variant="light" flex="0 0 auto" onClick={() => onEditSkill({ path: skill.path!, name: skill.name })} disabled={skillBusy}>{t("Edit")}</Button>}
                        </Group>
                      </Group>
                    </Paper>
                  ))}</Stack>
                </PreferenceGroup>
              </Stack>
            )}

            {activeSection === "agents" && (
              <Stack gap="lg" className="settings-section">
                <PreferenceGroup title={t(billionContext?.enabled ? "Billion Context is enabled" : "Optional context compression")} description={t("Billion Context compresses long conversations. If installed, Agork launches every supported agent through it.")}>
                  <Group justify="space-between" align="center">
                    <Text size="sm" c="dimmed">
                      {billionContext?.enabled
                        ? `${billionContext.version ? `${billionContext.version}. ` : ""}${t("Billion Context is enabled for all supported agents.")}`
                        : t("Optional context compression")}
                    </Text>
                    {!billionContext?.enabled && (
                      <Group gap="xs">
                        <Anchor href="https://github.com/ranxianglei/billion-context" target="_blank" rel="noreferrer" size="sm">{t("Billion Context project")}</Anchor>
                        <Button size="xs" variant="light" onClick={() => void enableBillionContext()} loading={installingBillionContext} disabled={billionContext === null}>{t(billionContext?.installed ? "Enable Billion Context" : "Install and enable Billion Context")}</Button>
                      </Group>
                    )}
                  </Group>
                </PreferenceGroup>

                <PreferenceGroup title="Agent configurations" description="Installed harnesses are enabled and available for agent execution in Agork.">
                  <Stack gap="xs">
                    {agentHarnesses.map(({ tool, label, executable }) => {
                      const status = toolStatuses.find((item) => item.tool === tool);
                      return (
                        <Paper key={tool} className="settings-item-row" p="sm" radius="md" withBorder>
                          <Group justify="space-between" wrap="nowrap" align="center">
                            <Box miw={0}>
                              <Text size="sm" fw={550}>{label}</Text>
                              <Text size="xs" c="dimmed">{checkingTools ? t("Checking for {executable}…", { executable }) : status?.installed ? t("Ready for agent execution") : t("Unavailable · CLI not found ({executable})", { executable })}</Text>
                            </Box>
                            <Badge variant="light" color={status?.installed ? "green" : checkingTools ? "gray" : "red"} flex="0 0 auto">
                              {checkingTools ? t("Checking") : status?.installed ? t("Enabled") : t("Unavailable")}
                            </Badge>
                          </Group>
                        </Paper>
                      );
                    })}
                  </Stack>
                  <Group justify="space-between" mt="sm">
                    <Text size="xs" c={toolStatusError ? "red" : "dimmed"}>{toolStatusError ? t("Could not check installed harnesses. Try again.") : t("Detection runs when Settings opens.")}</Text>
                    <Button size="xs" variant="default" leftSection={<IconRefresh size={14} />} loading={checkingTools} onClick={refreshToolStatuses}>{t("Check again")}</Button>
                  </Group>
                </PreferenceGroup>
                {backendError && <Alert color="red" variant="light" withCloseButton onClose={() => setBackendError(null)}>{backendError}</Alert>}
                <PreferenceGroup title="Defaults for new agents" description="New agents start with these values. Each agent can change them.">
                  <SettingRow label="Tool">
                    <Select w={220} aria-label={t("Default tool")} placeholder={t("None")} clearable data={FERRAMENTAS.map(({ valor, rotulo }) => ({ value: valor, label: rotulo }))} value={agentDefaults.tool} onChange={(value) => {
                      const next = { ...agentDefaults, tool: value as Tool | null };
                      setAgentDefaults(next);
                      void salvarNoBackend(() => salvarPadroesAgente(next));
                    }} />
                  </SettingRow>
                  <SettingRow label="Permission">
                    <SegmentedControl value={agentDefaults.permission} data={[{ label: t("Plan"), value: "plan" }, { label: t("Accept edits"), value: "accept-edits" }, { label: t("Auto"), value: "auto" }]} onChange={(value) => {
                      const next = { ...agentDefaults, permission: value as Permission };
                      setAgentDefaults(next);
                      void salvarNoBackend(() => salvarPadroesAgente(next));
                    }} />
                  </SettingRow>
                </PreferenceGroup>
                <PreferenceGroup title="Agent limit" description="Maximum number of agents, from 1 to 500. Lowering it never deletes agents; it only blocks new ones.">
                  <NumberInput w={140} aria-label={t("Agent limit")} min={1} max={500} clampBehavior="strict" allowDecimal={false} value={agentLimit} onChange={(value) => { const limit = Number(value) || 1; setAgentLimit(limit); salvarLimite(limit); }} onBlur={() => salvarLimite.flush()} />
                </PreferenceGroup>
                <PreferenceGroup title="Configured agents" description="Agents pair an enabled harness and model with a required role.">
                  <AgentsSettings agents={agents} onAgentsChange={setAgents} skills={skills} roles={roles} roleNames={roles.map((role) => role.name)} toolStatuses={toolStatuses} onEditingChange={setEditingAgent} initialEditAgentId={editAgentId} onInitialEditHandled={onAgentEditHandled} />
                </PreferenceGroup>
                <Paper className="settings-note" p="md" radius="md">
                  <Text size="sm" fw={600}>{t("How agents are picked")}</Text>
                  <Text size="sm" c="dimmed">{t("With roles defined, each role in the workflow order runs the first complete agent with that role. Without roles, every agent runs in the order it was created and all of them must be complete.")}</Text>
                </Paper>
              </Stack>
            )}

            {activeSection === "tools" && (
              <Stack gap="lg" className="settings-section">
                <Tabs value={activeToolTab} onChange={setActiveToolTab} variant="pills" radius="xl" className="settings-tool-tabs">
                  <Tabs.List mb="md">
                    <Tabs.Tab value="rtk">{t("RTK")}</Tabs.Tab>
                    <Tabs.Tab value="git">{t("Git")}</Tabs.Tab>
                    <Tabs.Tab value="mcp">MCP</Tabs.Tab>
                  </Tabs.List>

                  <Tabs.Panel value="rtk">
                    <Stack gap="lg">
                      <PreferenceGroup title="RTK integration" description="Configure and verify command rewriting for each installed agent tool.">
                        {rtkStatus === null ? (
                          <Alert title={t("Checking RTK")}>{t("Checking whether RTK is installed…")}</Alert>
                        ) : !rtkStatus.installed ? (
                          <Alert color="yellow" title={t("RTK is not installed")}>
                            <Group justify="space-between" align="center">
                              <Text size="sm">{t("Install RTK, then check again to configure it for your tools.")}</Text>
                              <Anchor href="https://github.com/rtk-ai/rtk" target="_blank" rel="noreferrer" size="sm">{t("RTK installation instructions")}</Anchor>
                            </Group>
                          </Alert>
                        ) : (
                          <Stack gap="xs">
                            <Group justify="space-between" align="center">
                              <Text size="sm" c="dimmed">{rtkStatus.version ?? t("RTK is installed")}</Text>
                              <Group gap="xs">
                                <Button size="xs" variant="default" leftSection={<IconRefresh size={14} />} loading={checkingRtk} onClick={() => void refreshRtkStatuses()}>{t("Verify integrations")}</Button>
                                <Button size="xs" variant="light" onClick={() => void configureAllRtk()} loading={configuringRtk === "all"} disabled={checkingRtk || configuringRtk !== null || !agentHarnesses.some(({ tool }) => toolStatuses.find((status) => status.tool === tool)?.installed)}>{t("Configure all installed tools")}</Button>
                              </Group>
                            </Group>
                            {FERRAMENTAS.map(({ valor, rotulo }) => {
                              const status = rtkToolStatuses.find((item) => item.tool === valor);
                              const toolInstalled = toolStatuses.find((item) => item.tool === valor)?.installed === true;
                              const configuredAgents = agents.filter((agent) => agent.tool === valor && agent.issues.length === 0).length;
                              const stateLabel = !status
                                ? t("Checking")
                                : !status.supported
                                  ? t("Not supported yet")
                                  : status.working
                                    ? t("RTK verified")
                                    : status.configured
                                      ? t("Configured, verification failed")
                                      : t("Not configured");
                              const stateColor = status?.working ? "green" : status?.configured ? "orange" : "gray";
                              return (
                                <Paper key={valor} className="settings-item-row" p="sm" radius="md" withBorder>
                                  <Group justify="space-between" wrap="nowrap" align="center">
                                    <Box miw={0}>
                                      <Group gap="xs">
                                        <Text size="sm" fw={550}>{rotulo}</Text>
                                        {configuredAgents > 0 && <Badge size="xs" variant="light" color="blue">{t("{count} configured agents", { count: configuredAgents })}</Badge>}
                                      </Group>
                                      <Text size="xs" c="dimmed">
                                        {status?.working
                                          ? t("RTK successfully rewrote a sample command for this tool.")
                                          : status?.configured
                                            ? t("The integration file exists, but the rewrite check did not pass.")
                                            : !status?.supported
                                              ? t("This tool has no RTK integration in Agork yet.")
                                              : !toolInstalled
                                                ? t("Install this tool's CLI before configuring RTK.")
                                                : t("RTK will rewrite supported shell commands before the tool runs them.")}
                                      </Text>
                                    </Box>
                                    <Group gap="xs" wrap="nowrap">
                                      <Badge variant="light" color={stateColor}>{stateLabel}</Badge>
                                      {status?.supported && (
                                        <Button size="xs" variant="light" onClick={() => void configureRtk(valor)} loading={configuringRtk === valor} disabled={!rtkStatus.installed || !toolInstalled || checkingRtk || configuringRtk !== null}>
                                          {status.configured ? t("Configure again") : t("Configure RTK")}
                                        </Button>
                                      )}
                                    </Group>
                                  </Group>
                                </Paper>
                              );
                            })}
                          </Stack>
                        )}
                      </PreferenceGroup>
                      {backendError && <Alert color="red" variant="light" withCloseButton onClose={() => setBackendError(null)}>{backendError}</Alert>}
                    </Stack>
                  </Tabs.Panel>

                  <Tabs.Panel value="git">
                    <Stack gap="lg">
                      <PreferenceGroup title={t("Git tools")} description={t("Git and GitHub CLI are checked whenever this tab opens.")}>
                        <Stack gap="sm">
                          <Group justify="space-between" align="center">
                            <Text size="sm" c="dimmed">{t("Install missing tools in the integrated terminal.")}</Text>
                            <Button size="xs" variant="default" leftSection={<IconRefresh size={14} />} loading={checkingGitDependencies} onClick={() => void refreshGitDependencies()}>{t("Check again")}</Button>
                          </Group>
                          {gitDependencyStatuses === null || checkingGitDependencies ? (
                            <Alert title={t("Checking")}>{t("Checking whether Git and GitHub CLI are installed…")}</Alert>
                          ) : gitDependencyStatuses.length === 0 ? (
                            <Alert color="red" title={t("Could not check Git tools")}>{t("Try checking again.")}</Alert>
                          ) : gitDependencyStatuses.map((dependency) => (
                            <Paper key={dependency.executable} className="settings-item-row" p="sm" radius="md" withBorder>
                              <Group justify="space-between" align="center" wrap="nowrap">
                                <Box miw={0}>
                                  <Text size="sm" fw={550}>{dependency.executable === "gh" ? "GitHub CLI (gh)" : "Git"}</Text>
                                  <Text size="xs" c="dimmed">{dependency.installed ? dependency.version ?? t("Installed") : t("Not installed")}</Text>
                                </Box>
                                {dependency.installed ? (
                                  <Badge variant="light" color="green">{t("Installed")}</Badge>
                                ) : (
                                  <Group gap="xs" wrap="nowrap">
                                    {dependency.installCommand && <Button size="xs" variant="light" leftSection={<IconTerminal2 size={14} />} onClick={() => instalarDependenciaGitNoTerminal(dependency.installCommand!)}>{t("Install in terminal")}</Button>}
                                    <Anchor href={dependency.executable === "gh" ? "https://cli.github.com/manual/installation" : "https://git-scm.com/downloads"} target="_blank" rel="noreferrer" size="xs">{t("Installation instructions")}</Anchor>
                                  </Group>
                                )}
                              </Group>
                            </Paper>
                          ))}
                        </Stack>
                      </PreferenceGroup>
                      <PreferenceGroup title={t("Authentication")} description={t("Choose how Git and GitHub connect. SSH settings apply to your user-level Git config; GitHub account login is handled by gh in the terminal.")}>
                        <Stack gap="sm">
                          <Paper className="settings-item-row" p="sm" radius="md" withBorder>
                            <Group justify="space-between" align="center">
                              <Box>
                                <Text size="sm" fw={550}>Git</Text>
                                <Text size="xs" c="dimmed">{t("Protocol: {protocol}", { protocol: gitAuthConfig.gitProtocol.toUpperCase() })}{gitAuthConfig.gitProtocol === "ssh" && gitAuthConfig.sshKeyPath ? ` · ${gitAuthConfig.sshKeyPath}` : ""}</Text>
                              </Box>
                              <Button size="xs" variant="light" onClick={() => setGitConfigOpened(true)} disabled={!gitDependencyStatuses?.find(({ executable }) => executable === "git")?.installed}>{t("Configure Git")}</Button>
                            </Group>
                          </Paper>
                          <Paper className="settings-item-row" p="sm" radius="md" withBorder>
                            <Group justify="space-between" align="center">
                              <Box miw={0}>
                                <Text size="sm" fw={550}>{t("GitHub CLI authentication")}</Text>
                                <Text size="xs" c="dimmed">{gitDependencyStatuses?.find(({ executable }) => executable === "gh")?.authenticated
                                  ? gitDependencyStatuses.find(({ executable }) => executable === "gh")?.account ?? t("Authenticated")
                                  : t("Protocol: {protocol} · {status}", { protocol: gitAuthConfig.githubProtocol.toUpperCase(), status: t("Not authenticated") })}</Text>
                              </Box>
                              <Button size="xs" variant="light" onClick={() => setGithubConfigOpened(true)} disabled={!gitDependencyStatuses?.find(({ executable }) => executable === "gh")?.installed}>{t("Configure GitHub")}</Button>
                            </Group>
                          </Paper>
                          <Text size="xs" c="dimmed">{t("The SSH key file stays on disk; Agork saves only its path. GitHub CLI stores its own login credentials.")}</Text>
                        </Stack>
                      </PreferenceGroup>
                      {backendError && <Alert color="red" variant="light" withCloseButton onClose={() => setBackendError(null)}>{backendError}</Alert>}
                    </Stack>
                  </Tabs.Panel>

                  <Tabs.Panel value="mcp">
                    <McpServersSettings projects={projects} />
                  </Tabs.Panel>
                </Tabs>
              </Stack>
            )}

            {activeSection === "roles" && (
              <Stack gap="lg" className="settings-section">
                {roleError && <Alert color="red" variant="light" withCloseButton onClose={() => setRoleError(null)}>{roleError}</Alert>}
                <PreferenceGroup title="Create a role" description="Each role can carry a focused set of skills into its tasks.">
                  <Group align="flex-end">
                    <TextInput flex={1} label={t("Role name")} placeholder={t("e.g. Reviewer")} value={roleName} onChange={(event) => setRoleName(event.currentTarget.value)} onKeyDown={(event) => event.key === "Enter" && void createRole()} />
                    <Button leftSection={<IconPlus size={16} />} onClick={() => void createRole()} disabled={!roleName.trim()}>{t("Add role")}</Button>
                  </Group>
                </PreferenceGroup>
                <PreferenceGroup title="Roles" description="Each role in the workflow runs the first complete agent with that role, adding the role's skills.">
                  <Stack gap="sm">{roles.length === 0 ? <EmptyState text="No roles created yet. Without roles, every agent runs in the order it was created." /> : roles.map((role) => {
                    const covered = agents.some((agent) => agent.issues.length === 0 && agent.role.trim().toLowerCase() === role.name.toLowerCase());
                    return (
                      <Paper key={role.name} className="settings-item-row" p="sm" radius="md" withBorder>
                        <Group justify="space-between" mb="sm" wrap="nowrap">
                          <Text size="sm" fw={550} truncate>{role.name}</Text>
                          <Group gap={4} wrap="nowrap" flex="0 0 auto">
                            <Badge variant="light" color={covered ? "gray" : "orange"}>{covered ? t("Role") : t("No complete agent")}</Badge>
                            <Tooltip label={t("Delete role")}>
                              <ActionIcon variant="subtle" color="red" aria-label={t("Delete role {name}", { name: role.name })} onClick={() => deleteRole(role.name)}><IconTrash size={16} /></ActionIcon>
                            </Tooltip>
                          </Group>
                        </Group>
                        <MultiSelect label={t("Skills for this role")} placeholder={t("Select skills")} searchable data={skills.map((skill) => ({ value: skill.name, label: `/${skill.name}` }))} value={role.skills} onChange={(value) => setRoleSkills(role.name, value)} />
                      </Paper>
                    );
                  })}</Stack>
                </PreferenceGroup>
              </Stack>
            )}

            {activeSection === "workflow" && (
              <Stack gap="lg" className="settings-section">
                {roleError && <Alert color="red" variant="light" withCloseButton onClose={() => setRoleError(null)}>{roleError}</Alert>}
                <PreferenceGroup title="Execution order" description="Arrange the roles that should handle a request, from first to last. The first role writes the plan you approve.">
                  {workflowEntries.length === 0 ? <EmptyState text="Create roles first to define an execution order." /> : (
                    <Stack gap="xs">{workflowEntries.map(({ key, agent }, index) => (
                      <Paper key={key} className="settings-order-row" p="sm" radius="md" withBorder>
                        <Group justify="space-between" wrap="nowrap">
                          <Group gap="sm"><Avatar size={28} radius="sm" color="blue" variant="light">{index + 1}</Avatar><Stack gap={0}><Text size="sm" fw={550}>{agent?.name ?? key}</Text><Text size="xs" c="dimmed">{agent ? `${t("Role: {role}", { role: agent.role })} · ${t("Model: {model}", { model: agent.model })}` : t("No complete agent")}</Text></Stack></Group>
                          <Group gap={4}>
                            <ActionIcon variant="subtle" aria-label={t("Move {role} up", { role: agent?.name ?? key })} disabled={index === 0} onClick={() => void moveWorkflow(index, -1)}><IconArrowUp size={16} /></ActionIcon>
                            <ActionIcon variant="subtle" aria-label={t("Move {role} down", { role: agent?.name ?? key })} disabled={index === workflowEntries.length - 1} onClick={() => void moveWorkflow(index, 1)}><IconArrowDown size={16} /></ActionIcon>
                          </Group>
                        </Group>
                      </Paper>
                    ))}</Stack>
                  )}
                </PreferenceGroup>
              </Stack>
            )}

            {activeSection === "clearData" && (
              <Stack gap="lg" className="settings-section">
                <PreferenceGroup title="Clear all Agork data" description="Permanently remove the Agork data folder from this device.">
                  <Text size="sm" c="dimmed">{t("This deletes all configuration, agents, roles, workflows, and global skills stored in ~/.agork. The app closes after deletion; reopen it to start again.")}</Text>
                  {clearDataError && <Alert color="red" variant="light">{clearDataError}</Alert>}
                  <Button color="red" leftSection={<IconDatabaseX size={16} />} onClick={() => setConfirmClearData(true)}>
                    {t("Clear all data")}
                  </Button>
                </PreferenceGroup>
              </Stack>
            )}
          </ScrollArea>

          <Divider />
          <Group className="settings-content__footer" justify="space-between">
            <Text size="xs" c="dimmed">{t("Changes save automatically")}</Text>
            <Button variant="subtle" onClick={onClose}>{t("Done")}</Button>
          </Group>
        </Box>
      </Box>
    </Modal>
    <Modal opened={confirmClearData} onClose={() => !clearingData && setConfirmClearData(false)} title={t("Confirm data deletion")} centered>
      <Stack gap="md">
        <Text size="sm">{t("This permanently deletes everything in ~/.agork. The app will close afterward, and you will need to reopen it to use Agork again.")}</Text>
        {clearDataError && <Alert color="red" variant="light">{clearDataError}</Alert>}
        <Group justify="flex-end">
          <Button variant="default" onClick={() => setConfirmClearData(false)} disabled={clearingData}>{t("Cancel")}</Button>
          <Button color="red" onClick={() => void clearData()} loading={clearingData}>{t("Delete data and close")}</Button>
        </Group>
      </Stack>
    </Modal>
    <Modal opened={gitConfigOpened} onClose={() => !savingGitConfig && setGitConfigOpened(false)} title={t("Configure Git")} centered>
      <Stack gap="md">
        <Radio.Group value={gitAuthConfig.gitProtocol} onChange={(value) => setGitAuthConfig((current) => ({ ...current, gitProtocol: value as GitProtocol }))} label={t("Git transport protocol")}>
          <Group mt="xs"><Radio value="ssh" label="SSH" /><Radio value="https" label="HTTPS" /></Group>
        </Radio.Group>
        {gitAuthConfig.gitProtocol === "ssh" && (
          <Stack gap="xs">
            {gitAuthConfig.sshProfiles.length > 0 && (
              <Stack gap={4}>
                <Text size="sm" fw={500}>{t("SSH profiles from ~/.ssh/config")}</Text>
                {gitAuthConfig.sshProfiles.map((profile) => (
                  <Paper key={profile.host} withBorder p="xs" radius="sm">
                    <Group justify="space-between" wrap="nowrap" gap="xs">
                      <Stack gap={2} style={{ minWidth: 0 }}>
                        <Text size="sm" fw={500}>{profile.host}</Text>
                        <Text size="xs" c="dimmed" lineClamp={2}>
                          {[profile.user, profile.hostname, profile.identityFile].filter(Boolean).join(" · ")}
                        </Text>
                      </Stack>
                      {profile.identityFile && <Button size="compact-xs" variant="subtle" onClick={() => setGitAuthConfig((current) => ({ ...current, sshKeyPath: profile.identityFile }))}>{t("Use profile")}</Button>}
                    </Group>
                  </Paper>
                ))}
              </Stack>
            )}
            <TextInput label={t("SSH private key path")} placeholder="~/.ssh/id_ed25519" value={gitAuthConfig.sshKeyPath ?? ""} onChange={(event) => setGitAuthConfig((current) => ({ ...current, sshKeyPath: event.currentTarget.value || null }))} />
            <Button size="xs" variant="default" onClick={() => void selecionarChaveSsh()}>{t("Choose SSH key")}</Button>
            <Text size="xs" c="dimmed">{t("Choose a private key file. Agork stores only the path and configures Git to use it; the key contents are never read or copied.")}</Text>
          </Stack>
        )}
        {backendError && <Alert color="red" variant="light">{backendError}</Alert>}
        <Group justify="flex-end">
          <Button variant="default" onClick={() => setGitConfigOpened(false)} disabled={savingGitConfig}>{t("Cancel")}</Button>
          <Button onClick={() => void salvarGitConfig()} loading={savingGitConfig}>{t("Save Git settings")}</Button>
        </Group>
      </Stack>
    </Modal>
    <Modal opened={githubConfigOpened} onClose={() => !savingGitConfig && setGithubConfigOpened(false)} title={t("Configure GitHub CLI")} centered>
      <Stack gap="md">
        <Radio.Group value={gitAuthConfig.githubProtocol} onChange={(value) => setGitAuthConfig((current) => ({ ...current, githubProtocol: value as GitProtocol }))} label={t("Protocol for GitHub repository operations")}>
          <Group mt="xs"><Radio value="ssh" label="SSH" /><Radio value="https" label="HTTPS" /></Group>
        </Radio.Group>
        <Text size="sm" c="dimmed">{t("The terminal opens GitHub's browser login. This protocol selects SSH or HTTPS for GitHub clone and push operations; gh manages the account login separately.")}</Text>
        {backendError && <Alert color="red" variant="light">{backendError}</Alert>}
        <Group justify="flex-end">
          <Button variant="default" onClick={() => setGithubConfigOpened(false)} disabled={savingGitConfig}>{t("Cancel")}</Button>
          <Button leftSection={<IconTerminal2 size={14} />} onClick={() => void autenticarGitHubNoTerminal()} loading={savingGitConfig}>{t("Continue in terminal")}</Button>
        </Group>
      </Stack>
    </Modal>
    </>
  );
}

function readStorage<T>(key: string, fallback: T): T {
  try {
    const value = localStorage.getItem(key);
    return value ? JSON.parse(value) as T : fallback;
  } catch {
    return fallback;
  }
}

function PreferenceGroup({ title, description, children }: { title: string; description: string; children: ReactNode }) {
  const t = useT();
  return <Box className="settings-group"><Box mb="sm"><Text size="sm" fw={600}>{t(title)}</Text><Text size="xs" c="dimmed">{t(description)}</Text></Box>{children}</Box>;
}

function SettingRow({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  const t = useT();
  return <Group className="settings-row" justify="space-between" wrap="wrap"><Box><Text size="sm" fw={500}>{t(label)}</Text>{hint && <Text size="xs" c="dimmed">{t(hint)}</Text>}</Box>{children}</Group>;
}

function EmptyState({ text }: { text: string }) {
  const t = useT();
  return <Text className="settings-empty" size="sm" c="dimmed">{t(text)}</Text>;
}

