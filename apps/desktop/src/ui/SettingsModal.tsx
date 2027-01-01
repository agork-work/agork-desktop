import { LinkExterno } from "./LinkExterno";
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { exit } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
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
  PasswordInput,
  Radio,
  ScrollArea,
  SegmentedControl,
  Select,
  Stack,
  Switch,
  Text,
  TextInput,
  Tooltip,
} from "@mantine/core";
import {
  IconAdjustments,
  IconBrush,
  IconDatabaseX,
  IconFolder,
  IconPlug,
  IconPlus,
  IconKey,
  IconPuzzle2,
  IconRefresh,
  IconRobot,
  IconTrash,
  IconTool,
  IconTerminal2,
  IconUserCog,
  IconUsersGroup,
  IconUpload,
} from "@tabler/icons-react";
import type { Agent, AgentDefaults, Permission, Profile, ProjectInfo, Role, RtkToolStatus, Tool, ToolStatus } from "../api/types";
import { FERRAMENTAS } from "../api/types";
import { limparDadosAgork, lerLimiteAgentes, lerPadroesAgente, lerPerfil, listarFontesDoSistema, salvarLimiteAgentes, salvarPadroesAgente, salvarPerfil } from "../api/settings";
import { listarAgentes, listarModelosOpenAiCompatible, obterConfigOpenAiCompatible, salvarConfigOpenAiCompatible, statusFerramentas, verificarBillionContext, verificarIntegracoesRtk, verificarRtk, type BillionContextStatus, type OpenAiCompatibleProvider, type RtkStatus } from "../api/agents";
import {
  desconectarGitHubApp,
  escolherChaveSsh,
  iniciarDeviceFlowGitHub,
  lerConfiguracaoGit,
  salvarConfiguracaoGit,
  salvarTokenGitHubApp,
  statusDependenciasGit,
  statusGitHubApp,
  verificarDeviceFlowGitHub,
  type GitAuthConfig,
  type GitDependencyStatus,
  type GitHubAppStatus,
  type GitHubDeviceFlowStart,
  type GitProtocol,
} from "../api/git";
import { lerOrdemWorkflow, listarPapeis, salvarOrdemWorkflow, salvarPapeis } from "../api/roles";
import { listarSkills, type SkillInfo } from "../api/skills";
import { AgentsSettings } from "./AgentsSettings";
import { ClearDataSection } from "./ClearDataSection";
import { McpServersSettings } from "./McpServersSettings";
import { CloudAccountSettings } from "./CloudAccountSettings";
import { ProfilesSettings } from "./ProfilesSettings";
import { ProjectsSettings } from "./ProjectsSettings";
import { VaultEnvironmentsSettings } from "./VaultEnvironmentsSettings";
import { useDebouncedCallback } from "@mantine/hooks";
import { useT, useTextoDoErro, type Language } from "./i18n";
import { useConfirmar } from "./Confirmacao";
import "./settings-modal.css";
export { DEFAULT_PREFERENCES } from "./app-preferences";
import type { AppPreferences, AppTheme, PanelSide, PanelSideKey } from "./app-preferences";
export type { AppPreferences, AppTheme, PanelSide, PanelSideKey } from "./app-preferences";

type SectionId = "tools" | "providers" | "mcp" | "vault" | "roles" | "agents" | "profiles" | "projects" | "general" | "appearance" | "cloud" | "clearData";

interface Props {
  opened: boolean;
  onClose: () => void;
  editAgentId?: string | null;
  onAgentEditHandled?: () => void;
  preferences: AppPreferences;
  onPreferencesChange: (preferences: AppPreferences) => void;
  projects: ProjectInfo[];
  onEditProject?: (project: ProjectInfo) => void;
  onNewProject?: () => void;
  initialSection?: "mcp" | "tools" | "vault" | "projects";
}

const sections: { id: SectionId; label: string; icon: typeof IconAdjustments; description: string; group?: "Geral" | "Projetos" | "IA" | "Integrações" }[] = [
  { id: "general", label: "General", icon: IconAdjustments, description: "Organize the workspace around the way you work.", group: "Geral" },
  { id: "appearance", label: "Appearance", icon: IconBrush, description: "Choose the colors and type used throughout Agork.", group: "Geral" },
  { id: "projects", label: "Projetos", icon: IconFolder, description: "Centralize as configurações, contas GitHub e ambientes de todos os projetos.", group: "Projetos" },
  { id: "profiles", label: "Profiles", icon: IconUserCog, description: "Configure os perfis General, DevOps e Developer com skills, plugins e connectors.", group: "Projetos" },
  { id: "providers", label: "Provedores", icon: IconPlug, description: "Conecte GitHub e provedores de modelos.", group: "IA" },
  { id: "agents", label: "Agentes", icon: IconRobot, description: "Configure os agentes que respondem no chat e nos projetos.", group: "IA" },
  { id: "roles", label: "Papéis", icon: IconUsersGroup, description: "Defina responsabilidades e skills associadas a cada papel.", group: "IA" },
  { id: "tools", label: "Ferramentas", icon: IconTool, description: "Verifique CLIs instaladas (Claude, Codex, AGY, Git, RTK).", group: "Integrações" },
  { id: "mcp", label: "MCP Servers", icon: IconPuzzle2, description: "Conecte servidores MCP (Jira, Postgres, Cloudflare, AWS, etc.).", group: "Integrações" },
  { id: "vault", label: "Vault e Ambientes", icon: IconKey, description: "Cofre local criptografado, AWS SSO e ambientes configuráveis por projeto.", group: "Integrações" },
  { id: "cloud", label: "Conta Agork", icon: IconPlug, description: "Conecte a conta do agork-server, sincronize skills e use o gateway de modelos.", group: "Integrações" },
  { id: "clearData", label: "Clear data", icon: IconDatabaseX, description: "Delete all Agork data stored in your home folder." },
];

export const THEME_OPTIONS: {
  value: AppTheme;
  label: string;
  preview: { bg: string; sidebar: string; border: string; accent: string; splitBg?: string };
}[] = [
  { value: "default", label: "Default · follows system", preview: { bg: "#ffffff", sidebar: "#f1f3f5", border: "#dee2e6", accent: "#228be6", splitBg: "#1a1b1e" } },
  { value: "dark", label: "Dark theme", preview: { bg: "#1a1b1e", sidebar: "#25262b", border: "#373a40", accent: "#339af0" } },
  { value: "light", label: "Light theme", preview: { bg: "#ffffff", sidebar: "#f1f3f5", border: "#dee2e6", accent: "#228be6" } },
  { value: "claude-light", label: "Claude light theme", preview: { bg: "#f7f5f0", sidebar: "#fffefa", border: "#e5e1d8", accent: "#c76b4b" } },
  { value: "claude-dark", label: "Claude dark theme", preview: { bg: "#262624", sidebar: "#302f2c", border: "#45443f", accent: "#d78361" } },
  { value: "codex-light", label: "Codex light theme", preview: { bg: "#ffffff", sidebar: "#f7f7f8", border: "#e3e3e5", accent: "#087f5b" } },
  { value: "codex-dark", label: "Codex dark theme", preview: { bg: "#171717", sidebar: "#212121", border: "#323232", accent: "#10a37f" } },
  { value: "sublime-mariana", label: "Sublime Mariana", preview: { bg: "#303841", sidebar: "#282f37", border: "#46515e", accent: "#6699cc" } },
];

const builtInHarnesses = [
  { tool: "codex", label: "Codex", executable: "codex" },
  { tool: "antigravity", label: "Antigravity", executable: "agy" },
  { tool: "claude-code", label: "Claude Code", executable: "claude" },
  { tool: "opencode", label: "OpenCode", executable: "opencode" },
] as const;

function BuiltInProviderLogo({ tool }: { tool: string }) {
  switch (tool) {
    case "codex":
      return (
        <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
          <path d="M12 2a4.5 4.5 0 0 1 4.2 2.9 4.5 4.5 0 0 1 3.6 6.8 4.5 4.5 0 0 1-1.9 6.2 4.5 4.5 0 0 1-6.9 2.2 4.5 4.5 0 0 1-6.9-2.2 4.5 4.5 0 0 1-1.9-6.2 4.5 4.5 0 0 1 3.6-6.8A4.5 4.5 0 0 1 12 2Z" />
          <circle cx="12" cy="12" r="3" />
        </svg>
      );
    case "antigravity":
      return (
        <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
          <path d="M12 3 4 20h4l4-8.5L16 20h4L12 3Z" />
          <circle cx="12" cy="14" r="1.5" fill="currentColor" />
        </svg>
      );
    case "claude-code":
      return (
        <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
          <path d="M12 3v18M4.2 7.5l15.6 9M19.8 7.5l-15.6 9" />
        </svg>
      );
    default:
      return (
        <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
          <polyline points="8 7 3 12 8 17" />
          <polyline points="16 7 21 12 16 17" />
          <line x1="14" y1="5" x2="10" y2="19" />
        </svg>
      );
  }
}

export function SettingsModal({ opened, onClose, editAgentId, onAgentEditHandled, preferences, onPreferencesChange, projects, onEditProject, onNewProject, initialSection }: Props) {
  const t = useT();
  const confirmar = useConfirmar();
  const textoDoErro = useTextoDoErro();
  const [activeSection, setActiveSection] = useState<SectionId>("general");
  useEffect(() => { if (opened && initialSection) setActiveSection(initialSection); }, [opened, initialSection]);
  const [nativeOutputOptimization, setNativeOutputOptimization] = useState<boolean>(() => readStorage<boolean>("agork.nativeOutputOptimization", true));
  const [skills, setSkills] = useState<SkillInfo[]>([]);
  const [fontFamilies, setFontFamilies] = useState<string[]>([]);
  const [fontFamiliesLoaded, setFontFamiliesLoaded] = useState(false);
  const [agents, setAgents] = useState<Agent[]>([]);
  const [toolStatuses, setToolStatuses] = useState<ToolStatus[]>([]);
  const [toolStatusesLoaded, setToolStatusesLoaded] = useState(false);
  const [checkingTools, setCheckingTools] = useState(false);
  const [toolStatusError, setToolStatusError] = useState(false);
  const apiProviders: { id: OpenAiCompatibleProvider; label: string; short: string; color: string; host: string }[] = [
    { id: "google-ai-studio", label: "Google AI Studio", short: "G", color: "blue", host: "generativelanguage.googleapis.com" },
    { id: "nvidia", label: "NVIDIA NIM", short: "NV", color: "green", host: "integrate.api.nvidia.com" },
    { id: "zai", label: "Z.ai (GLM)", short: "Z", color: "violet", host: "api.z.ai" },
    { id: "cloudflare", label: "Cloudflare Workers AI", short: "CF", color: "orange", host: "api.cloudflare.com" },
    { id: "openrouter", label: "OpenRouter", short: "OR", color: "grape", host: "openrouter.ai" },
    { id: "freeai", label: "FreeAI (Free Open Models)", short: "FA", color: "teal", host: "www.freeai.com" },
    { id: "groq", label: "Groq", short: "GQ", color: "red", host: "api.groq.com" },
    { id: "cerebras", label: "Cerebras", short: "CB", color: "cyan", host: "api.cerebras.ai" },
    { id: "muse-spark", label: "Muse Spark (Meta)", short: "MS", color: "indigo", host: "api.llama.com" },
    { id: "aws-bedrock", label: "AWS Bedrock (Nova)", short: "BR", color: "orange", host: "bedrock-runtime.us-east-1.amazonaws.com" },
    { id: "agork-cloud", label: "Gateway Agork (conta)", short: "AG", color: "dark", host: "gateway da conta agork-server" },
  ];
  const [providerConfigs, setProviderConfigs] = useState<Record<string, { baseUrl: string; hasApiKey: boolean }>>({});
  const [providerKeys, setProviderKeys] = useState<Record<string, string>>({});
  const [savingProviderId, setSavingProviderId] = useState<string | null>(null);
  const [addingApiProvider, setAddingApiProvider] = useState(false);
  const [selectedApiProvider, setSelectedApiProvider] = useState<OpenAiCompatibleProvider>("google-ai-studio");
  const [disabledProviders, setDisabledProviders] = useState<string[]>(() => readStorage<string[]>("agork.disabledProviders", []));
  const [providerHealth, setProviderHealth] = useState<Record<string, { status: "checking" | "ok" | "error"; detail?: string }>>({});
  const [verifyingProviders, setVerifyingProviders] = useState(false);

  async function verifyAllProviders() {
    setVerifyingProviders(true);
    const configured = apiProviders.filter((p) => providerConfigs[p.id]?.hasApiKey);
    setProviderHealth((prev) => {
      const next = { ...prev };
      for (const p of configured) next[p.id] = { status: "checking" };
      return next;
    });
    try {
      await Promise.all([
        refreshToolStatuses(),
        ...configured.map(async ({ id }) => {
          try {
            const models = await listarModelosOpenAiCompatible(id);
            setProviderHealth((prev) => ({
              ...prev,
              [id]: { status: "ok", detail: t("{count} modelo(s) disponível(is)", { count: models.length }) },
            }));
          } catch (err) {
            setProviderHealth((prev) => ({
              ...prev,
              [id]: { status: "error", detail: textoDoErro(err) },
            }));
          }
        }),
      ]);
    } finally {
      setVerifyingProviders(false);
    }
  }

  function toggleProviderDisabled(id: string) {
    setDisabledProviders((current) => {
      const next = current.includes(id) ? current.filter((item) => item !== id) : [...current, id];
      try { localStorage.setItem("agork.disabledProviders", JSON.stringify(next)); } catch {}
      return next;
    });
  }

  async function removeApiProvider(id: OpenAiCompatibleProvider) {
    setSavingProviderId(id);
    setBackendError(null);
    try {
      const cfg = await salvarConfigOpenAiCompatible(id, "", "");
      setProviderConfigs((prev) => ({ ...prev, [id]: { baseUrl: cfg.baseUrl, hasApiKey: false } }));
      setProviderKeys((prev) => ({ ...prev, [id]: "" }));
      setDisabledProviders((current) => {
        const next = current.filter((item) => item !== id);
        try { localStorage.setItem("agork.disabledProviders", JSON.stringify(next)); } catch {}
        return next;
      });
    } catch (err) {
      setBackendError(textoDoErro(err));
    } finally {
      setSavingProviderId(null);
    }
  }
  const [_savedProviderId, setSavedProviderId] = useState<string | null>(null);

  useEffect(() => {
    if (!opened) return;
    let canceled = false;
    void Promise.all(
      (["google-ai-studio", "nvidia", "zai", "cloudflare", "openrouter", "freeai", "groq", "cerebras", "muse-spark", "aws-bedrock", "agork-cloud"] as OpenAiCompatibleProvider[]).map(
        async (id) => [id, await obterConfigOpenAiCompatible(id)] as const,
      ),
    ).then((entries) => {
      if (canceled) return;
      const next: Record<string, { baseUrl: string; hasApiKey: boolean }> = {};
      for (const [id, cfg] of entries) {
        next[id] = { baseUrl: cfg.baseUrl, hasApiKey: cfg.hasApiKey };
      }
      setProviderConfigs(next);
    }).catch(() => {});
    return () => { canceled = true; };
  }, [opened]);

  async function saveProvider(id: OpenAiCompatibleProvider) {
    setSavingProviderId(id);
    setBackendError(null);
    setSavedProviderId(null);
    try {
      const currentBaseUrl = providerConfigs[id]?.baseUrl ?? "";
      const rawKey = providerKeys[id]?.trim();
      const cfg = await salvarConfigOpenAiCompatible(id, currentBaseUrl, rawKey ? rawKey : undefined);
      setProviderConfigs((prev) => ({ ...prev, [id]: { baseUrl: cfg.baseUrl, hasApiKey: cfg.hasApiKey } }));
      setProviderKeys((prev) => ({ ...prev, [id]: "" }));
      setSavedProviderId(id);
    } catch (err) {
      setBackendError(textoDoErro(err));
    } finally {
      setSavingProviderId(null);
    }
  }
  const [gitDependencyStatuses, setGitDependencyStatuses] = useState<GitDependencyStatus[] | null>(null);
  const [checkingGitDependencies, setCheckingGitDependencies] = useState(false);
  const [gitAuthConfig, setGitAuthConfig] = useState<GitAuthConfig>({ gitProtocol: "https", sshKeyPath: null, githubProtocol: "https", sshProfiles: [] });
  const [gitConfigOpened, setGitConfigOpened] = useState(false);
  const [githubConfigOpened, setGithubConfigOpened] = useState(false);
  const [githubAppStatus, setGithubAppStatus] = useState<GitHubAppStatus | null>(null);
  const [githubStatusError, setGithubStatusError] = useState<string | null>(null);
  const [githubAuthMode, setGithubAuthMode] = useState<"device" | "pat">("device");
  const [githubClientId, setGithubClientId] = useState("Ov23liHC7SVqJe2Yj18r");
  const [githubPat, setGithubPat] = useState("");
  const [githubDeviceFlow, setGithubDeviceFlow] = useState<GitHubDeviceFlowStart | null>(null);
  const [githubAuthBusy, setGithubAuthBusy] = useState(false);
  const [githubAuthError, setGithubAuthError] = useState<string | null>(null);
  const [savingGitConfig, setSavingGitConfig] = useState(false);

  const refreshGitHubAppStatus = useCallback(async () => {
    try {
      const status = await statusGitHubApp();
      setGithubStatusError(null);
      setGithubAppStatus(status);
      if (status.clientId) setGithubClientId(status.clientId);
    } catch (error) {
      setGithubStatusError(textoDoErro(error));
    }
  }, [textoDoErro]);

  useEffect(() => {
    if (!opened || activeSection !== "tools") return;
    void refreshGitHubAppStatus();
  }, [opened, activeSection, refreshGitHubAppStatus]);

  const verificarAutorizacaoGitHub = useCallback(async (deviceCode: string): Promise<"done" | "slow_down" | "pending"> => {
    try {
      const res = await verificarDeviceFlowGitHub(githubClientId.trim(), deviceCode);
      if (res.status === "authorized" && res.account) {
        setGithubAppStatus(res.account);
        setGithubDeviceFlow(null);
        setGithubConfigOpened(false);
        return "done";
      }
      if (res.status === "expired" || res.status === "error") {
        setGithubAuthError(res.message ?? t("Autorização não concluída."));
        setGithubDeviceFlow(null);
        return "done";
      }
      return res.status === "slow_down" ? "slow_down" : "pending";
    } catch (err) {
      setGithubAuthError(textoDoErro(err));
      return "pending";
    }
  }, [githubClientId, textoDoErro]);

  useEffect(() => {
    if (!githubDeviceFlow || !githubConfigOpened) return;
    let canceled = false;
    let delayMs = Math.max(5, githubDeviceFlow.interval) * 1000;
    let timer: number | undefined;
    const tick = async () => {
      if (canceled) return;
      const outcome = await verificarAutorizacaoGitHub(githubDeviceFlow.deviceCode);
      if (canceled || outcome === "done") return;
      if (outcome === "slow_down") delayMs += 5000;
      timer = window.setTimeout(() => void tick(), delayMs);
    };
    timer = window.setTimeout(() => void tick(), delayMs);
    return () => {
      canceled = true;
      if (timer !== undefined) window.clearTimeout(timer);
    };
  }, [githubDeviceFlow, githubConfigOpened, verificarAutorizacaoGitHub]);
  const [rtkStatus, setRtkStatus] = useState<RtkStatus | null>(null);
  const [_rtkToolStatuses, setRtkToolStatuses] = useState<RtkToolStatus[]>([]);
  const [_checkingRtk, setCheckingRtk] = useState(false);
  const [billionContext, setBillionContext] = useState<BillionContextStatus | null>(null);
  const [roles, setRoles] = useState<Role[]>([]);
  const [roleName, setRoleName] = useState("");
  const [roleError, setRoleError] = useState<string | null>(null);
  const [_workflow, setWorkflow] = useState<string[]>([]);
  const [editingAgent, setEditingAgent] = useState(false);
  const [profileName, setProfileName] = useState("");
  const [profileAvatar, setProfileAvatar] = useState("");
  const profileAvatarInput = useRef<HTMLInputElement>(null);
  const [agentDefaults, setAgentDefaults] = useState<AgentDefaults>({ tool: null, permission: "plan", chatAgentId: null });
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
    if (!opened || activeSection !== "tools") return;
    void refreshGitDependencies();
  }, [opened, activeSection, refreshGitDependencies]);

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

  const selecionarChaveSsh = async () => {
    try {
      const path = await escolherChaveSsh();
      if (path?.[0]) setGitAuthConfig((current) => ({ ...current, sshKeyPath: path[0] }));
    } catch (error) {
      setBackendError(textoDoErro(error));
    }
  };

  const refreshBillionContext = useCallback(() => {
    void verificarBillionContext()
      .then(setBillionContext)
      .catch(() => setBillionContext({ installed: false, enabled: false, version: null }));
  }, []);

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
    if (!opened) return;
    listarSkills().then(setSkills).catch(() => setSkills([]));
  }, [opened]);

  useEffect(() => {
    if (!opened || activeSection !== "appearance" || fontFamiliesLoaded) return;
    listarFontesDoSistema()
      .then(setFontFamilies)
      .catch(() => setFontFamilies([]))
      .finally(() => setFontFamiliesLoaded(true));
  }, [opened, activeSection, fontFamiliesLoaded]);

  useEffect(() => {
    if (!opened || (activeSection !== "agents" && activeSection !== "providers")) return;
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
    if (!opened || (activeSection !== "agents" && activeSection !== "roles")) return;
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

  const deleteRole = async (name: string) => {
    if (!(await confirmar({ titulo: t("Excluir função {name}?", { name }), texto: t("Os agentes com esta função ficam sem função e perdem as skills herdadas dela."), acao: t("Excluir") }))) return;
    await gravarPapeis(roles.filter((role) => role.name !== name));
  };

  const selected = sections.find((section) => section.id === activeSection)!;
  const SelectedIcon = selected.icon;

  useEffect(() => {
    if (!opened) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !editingAgent && !confirmClearData && !gitConfigOpened && !githubConfigOpened) {
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [opened, editingAgent, confirmClearData, gitConfigOpened, githubConfigOpened, onClose]);

  if (!opened) return null;

  return (
    <>
    <Box className="settings-page" role="region" aria-label={t("Settings")}>
      <Box className="settings-shell">
        <Box className="settings-sidebar">
          <Group justify="space-between" mb="lg" px="xs" data-tauri-drag-region>
            <Box data-tauri-drag-region>
              <Text fw={650} size="md">{t("Settings")}</Text>
              <Text size="xs" c="dimmed">{t("Agork preferences")}</Text>
            </Box>
          </Group>
          <Select
            className="settings-mobile-nav"
            label={t("Settings section")}
            value={activeSection}
            allowDeselect={false}
            data={sections.map(({ id, label }) => ({ value: id, label: t(label) }))}
            onChange={(value) => {
              if (value && sections.some((section) => section.id === value)) {
                setActiveSection(value as SectionId);
              }
            }}
          />
          <Stack gap={1} className="settings-desktop-nav">
            {sections.map(({ id, label, icon: Icon, group }, index) => {
              const prevGroup = index > 0 ? sections[index - 1].group : undefined;
              const showGroupHeader = Boolean(group && group !== prevGroup);
              return (
                <Box key={id}>
                  {showGroupHeader && (
                    <Text size="xs" fw={600} c="dimmed" px="xs" pt="sm" pb={4}>
                      {group}
                    </Text>
                  )}
                  {id === "clearData" && <Divider my="xs" />}
                  <NavLink
                    label={t(label)}
                    leftSection={<Icon size={17} stroke={1.7} />}
                    active={activeSection === id}
                    onClick={() => setActiveSection(id)}
                    className="settings-nav-item"
                    color={id === "clearData" ? "red" : undefined}
                    pl={group ? "md" : undefined}
                  />
                </Box>
              );
            })}
          </Stack>
        </Box>

        <Box className="settings-content">
          <Group className="settings-content__heading" gap="sm" align="flex-start" data-tauri-drag-region>
            <Avatar radius="md" color={activeSection === "clearData" ? "red" : "blue"} variant="light"><SelectedIcon size={20} /></Avatar>
            <Box>
              <Text fw={650} size="lg">{t(selected.label)}</Text>
              <Text size="sm" c="dimmed">{t(selected.description)}</Text>
            </Box>
          </Group>

          <ScrollArea className="settings-scroll" type="auto" offsetScrollbars>
            {activeSection === "projects" && (
              <ProjectsSettings
                projects={projects}
                agents={agents}
                onNewProject={onNewProject}
                onEditProject={onEditProject}
              />
            )}
            {activeSection === "profiles" && (
              <ProfilesSettings availableSkills={skills.map((s) => s.name)} />
            )}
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
                <PreferenceGroup title={t("Language")}>
                  <Select
                    aria-label={t("Language")}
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
                  <SettingRow
                    label={t("Mostrar conversas concluídas no menu lateral")}
                    hint={t("Por padrão, apenas conversas em progresso aparecem como subitens do projeto.")}
                  >
                    <Switch
                      aria-label={t("Mostrar conversas concluídas no menu lateral")}
                      checked={Boolean(preferences.showCompletedThreadsInSidebar)}
                      onChange={(event) => setPreference("showCompletedThreadsInSidebar", event.currentTarget.checked)}
                    />
                  </SettingRow>
                  <SettingRow
                    label={t("Manter atividade de ferramentas no chat")}
                    hint={t("Quando desativado, as atividades aparecem durante a execução e são ocultadas ao concluir.")}
                  >
                    <Switch
                      aria-label={t("Manter atividade de ferramentas no chat")}
                      checked={preferences.keepToolActivityInChat !== false}
                      onChange={(event) => setPreference("keepToolActivityInChat", event.currentTarget.checked)}
                    />
                  </SettingRow>
                </PreferenceGroup>
                <PreferenceGroup title={t("Tool panels")} description={t("Choose the opening side for each workspace panel.")}>
                  {([ ["terminal", "Terminal"], ["workflow", "Workflow canvas"], ["git", "Git"] ] as const).map(([key, label]) => (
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
                  <Box className="settings-theme-grid" role="radiogroup" aria-label={t("Color theme")}>
                    {THEME_OPTIONS.map((option) => {
                      const active = preferences.theme === option.value;
                      return (
                        <button
                          key={option.value}
                          type="button"
                          role="radio"
                          aria-checked={active}
                          className={`settings-theme-card${active ? " settings-theme-card--active" : ""}`}
                          onClick={() => setPreference("theme", option.value)}
                        >
                          <Box
                            className="settings-theme-card__preview"
                            style={{
                              background: option.preview.splitBg
                                ? `linear-gradient(135deg, ${option.preview.bg} 50%, ${option.preview.splitBg} 50%)`
                                : option.preview.bg,
                              borderColor: option.preview.border,
                            }}
                          >
                            <Box
                              className="settings-theme-card__rail"
                              style={{ background: option.preview.sidebar, borderRightColor: option.preview.border }}
                            >
                              <span style={{ background: option.preview.accent }} />
                              <span style={{ background: option.preview.border }} />
                              <span style={{ background: option.preview.border }} />
                            </Box>
                            <Box className="settings-theme-card__canvas">
                              <span style={{ background: option.preview.accent, width: "42%" }} />
                              <span style={{ background: option.preview.border, width: "78%" }} />
                              <span style={{ background: option.preview.border, width: "56%" }} />
                            </Box>
                          </Box>
                          <Group justify="space-between" align="center" gap={6} wrap="nowrap" mt={8}>
                            <Text size="xs" fw={active ? 600 : 500} truncate="end">
                              {t(option.label)}
                            </Text>
                            {active && <Badge size="xs" variant="light" color="blue" style={{ flexShrink: 0 }}>{t("Active")}</Badge>}
                          </Group>
                        </button>
                      );
                    })}
                  </Box>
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

            {activeSection === "providers" && (
              <Stack gap="lg" className="settings-section">
                <Group justify="space-between" align="center" wrap="nowrap">
                  <Text size="xs" c={toolStatusError ? "red" : "dimmed"}>
                    {toolStatusError
                      ? t("Could not check installed harnesses. Try again.")
                      : t("Verifica ferramentas instaladas e a conectividade de todos os provedores configurados.")}
                  </Text>
                  <Button
                    size="xs"
                    variant="default"
                    leftSection={<IconRefresh size={14} />}
                    loading={checkingTools || verifyingProviders}
                    onClick={() => void verifyAllProviders()}
                  >
                    {t("Verificar")}
                  </Button>
                </Group>

                <PreferenceGroup title="Detectados por instalação" description="Ferramentas instaladas localmente disponíveis para execução no Agork.">
                  <Box style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(240px, 1fr))", gap: 10 }}>
                    {builtInHarnesses.map(({ tool, label, executable }) => {
                      const status = toolStatuses.find((item) => item.tool === tool);
                      const isDisabled = disabledProviders.includes(tool);
                      return (
                        <Paper key={tool} p="sm" radius="md" withBorder style={{ opacity: isDisabled ? 0.6 : 1 }}>
                          <Stack gap="xs">
                            <Group justify="space-between" wrap="nowrap" align="center" gap={6}>
                              <Group gap={8} wrap="nowrap" miw={0}>
                                <Avatar size={30} radius="md" variant="light" color={status?.installed && !isDisabled ? "blue" : "gray"}>
                                  <BuiltInProviderLogo tool={tool} />
                                </Avatar>
                                <Text size="sm" fw={600} truncate="end">{label}</Text>
                              </Group>
                              <Badge
                                size="xs"
                                variant="light"
                                color={!status?.installed ? (checkingTools ? "gray" : "red") : isDisabled ? "gray" : "green"}
                                flex="0 0 auto"
                              >
                                {checkingTools ? t("Checking") : !status?.installed ? t("Unavailable") : isDisabled ? t("Desativado") : t("Enabled")}
                              </Badge>
                            </Group>
                            <Group justify="space-between" align="center" wrap="nowrap" gap={6}>
                              <Text size="xs" c="dimmed" truncate="end">
                                {checkingTools ? t("Checking for {executable}…", { executable }) : status?.installed ? executable : t("{executable} não encontrado", { executable })}
                              </Text>
                              {status?.installed && (
                                <Button size="compact-xs" variant="subtle" color={isDisabled ? "blue" : "gray"} onClick={() => toggleProviderDisabled(tool)}>
                                  {isDisabled ? t("Ativar") : t("Desativar")}
                                </Button>
                              )}
                            </Group>
                          </Stack>
                        </Paper>
                      );
                    })}
                  </Box>
                </PreferenceGroup>

                <PreferenceGroup title="Provedores configurados (API)" description={t("Conecte serviços compatíveis com OpenAI usando sua própria chave de API.")}>
                  <Stack gap="sm">
                    <Group justify="space-between" align="center">
                      <Text size="xs" c="dimmed">
                        {apiProviders.filter((p) => providerConfigs[p.id]?.hasApiKey).length} {t("provedor(es) adicionado(s)")}
                      </Text>
                      <Button
                        size="xs"
                        leftSection={<IconPlus size={14} />}
                        onClick={() => {
                          const firstUnconfigured = apiProviders.find((p) => !providerConfigs[p.id]?.hasApiKey);
                          if (firstUnconfigured) setSelectedApiProvider(firstUnconfigured.id);
                          setAddingApiProvider((open) => !open);
                        }}
                      >
                        {addingApiProvider ? t("Cancelar") : t("Adicionar")}
                      </Button>
                    </Group>

                    {addingApiProvider && (() => {
                      const id = selectedApiProvider;
                      const cfg = providerConfigs[id];
                      const keyValue = providerKeys[id] ?? "";
                      const isSaving = savingProviderId === id;
                      const cfAccountId = id === "cloudflare"
                        ? (cfg?.baseUrl?.match(/\/accounts\/([^/]+)\/ai/)?.[1]?.replace("{account_id}", "") ?? "")
                        : "";
                      return (
                        <Paper p="sm" radius="md" withBorder>
                          <Stack gap="xs">
                            <Select
                              size="xs"
                              label={t("Provedor disponível")}
                              value={id}
                              onChange={(value) => value && setSelectedApiProvider(value as OpenAiCompatibleProvider)}
                              data={apiProviders.map((p) => ({
                                value: p.id,
                                label: providerConfigs[p.id]?.hasApiKey ? t("{label} (já adicionado)", { label: p.label }) : p.label,
                              }))}
                              allowDeselect={false}
                            />
                            {id === "cloudflare" && (
                              <TextInput
                                size="xs"
                                label="Cloudflare Account ID"
                                value={cfAccountId}
                                onChange={(event) => {
                                  const acc = event.currentTarget.value.trim();
                                  setProviderConfigs((prev) => ({
                                    ...prev,
                                    cloudflare: {
                                      hasApiKey: prev.cloudflare?.hasApiKey ?? false,
                                      baseUrl: `https://api.cloudflare.com/client/v4/accounts/${acc || "{account_id}"}/ai/v1`,
                                    },
                                  }));
                                }}
                                placeholder={t("Seu Account ID da Cloudflare")}
                              />
                            )}
                            <PasswordInput
                              size="xs"
                              label="API Key"
                              value={keyValue}
                              onChange={(event) => {
                                const value = event.currentTarget.value;
                                setProviderKeys((prev) => ({ ...prev, [id]: value }));
                              }}
                              placeholder={cfg?.hasApiKey ? t("Digite uma nova API Key para atualizar") : t("Cole sua API Key")}
                            />
                            <Group justify="flex-end" gap="xs" mt={4}>
                              <Button size="xs" variant="default" onClick={() => setAddingApiProvider(false)}>{t("Cancelar")}</Button>
                              <Button
                                size="xs"
                                loading={isSaving}
                                disabled={!keyValue.trim() || (id === "cloudflare" && !cfAccountId.trim())}
                                onClick={async () => {
                                  await saveProvider(id);
                                  setAddingApiProvider(false);
                                }}
                              >
                                {t("Salvar provedor")}
                              </Button>
                            </Group>
                          </Stack>
                        </Paper>
                      );
                    })()}

                    {(() => {
                      const configuredProviders = apiProviders.filter((p) => providerConfigs[p.id]?.hasApiKey);
                      if (configuredProviders.length === 0) {
                        return <EmptyState text="Nenhum provedor de API adicionado ainda. Clique em Adicionar para escolher um serviço disponível." />;
                      }
                      return (
                        <Box style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(240px, 1fr))", gap: 10 }}>
                          {configuredProviders.map(({ id, label, short, color, host }) => {
                            const isDisabled = disabledProviders.includes(id);
                            const isSaving = savingProviderId === id;
                            const health = providerHealth[id];
                            const badgeColor = isDisabled
                              ? "gray"
                              : health?.status === "checking"
                                ? "gray"
                                : health?.status === "error"
                                  ? "red"
                                  : "green";
                            const badgeLabel = isDisabled
                              ? "Desativado"
                              : health?.status === "checking"
                                ? "Verificando…"
                                : health?.status === "ok"
                                  ? "Conectado"
                                  : health?.status === "error"
                                    ? "Falha"
                                    : "Ativo";
                            return (
                              <Paper key={id} p="sm" radius="md" withBorder style={{ opacity: isDisabled ? 0.6 : 1 }}>
                                <Stack gap="xs">
                                  <Group justify="space-between" wrap="nowrap" align="center" gap={6}>
                                    <Group gap={8} wrap="nowrap" miw={0}>
                                      <Avatar size={30} radius="md" variant="light" color={isDisabled ? "gray" : color}>
                                        <Text size="xs" fw={700}>{short}</Text>
                                      </Avatar>
                                      <Text size="sm" fw={600} truncate="end">{label}</Text>
                                    </Group>
                                    <Tooltip label={health?.detail ?? badgeLabel} disabled={!health?.detail}>
                                      <Badge size="xs" variant="light" color={badgeColor} flex="0 0 auto">
                                        {badgeLabel}
                                      </Badge>
                                    </Tooltip>
                                  </Group>
                                  <Group justify="space-between" align="center" wrap="nowrap" gap={4}>
                                    <Text size="xs" c={health?.status === "error" ? "red" : "dimmed"} truncate="end">
                                      {health?.detail ?? host}
                                    </Text>
                                    <Group gap={2} wrap="nowrap">
                                      <Button
                                        size="compact-xs"
                                        variant="subtle"
                                        color={isDisabled ? "blue" : "gray"}
                                        onClick={() => toggleProviderDisabled(id)}
                                      >
                                        {isDisabled ? t("Ativar") : t("Desativar")}
                                      </Button>
                                      <Tooltip label={t("Alterar chave")}>
                                        <ActionIcon
                                          variant="subtle"
                                          color="gray"
                                          size="xs"
                                          aria-label={t("Alterar chave de {label}", { label })}
                                          onClick={() => {
                                            setSelectedApiProvider(id);
                                            setAddingApiProvider(true);
                                          }}
                                        >
                                          <IconKey size={13} />
                                        </ActionIcon>
                                      </Tooltip>
                                      <Tooltip label={t("Excluir provedor")}>
                                        <ActionIcon
                                          variant="subtle"
                                          color="red"
                                          size="xs"
                                          loading={isSaving}
                                          aria-label={t("Excluir {label}", { label })}
                                          onClick={() => void (async () => {
                                            if (await confirmar({ titulo: t("Excluir {label}?", { label }), texto: t("A chave de API será apagada. Os agentes que usam este provedor param de responder."), acao: t("Excluir") })) await removeApiProvider(id);
                                          })()}
                                        >
                                          <IconTrash size={13} />
                                        </ActionIcon>
                                      </Tooltip>
                                    </Group>
                                  </Group>
                                </Stack>
                              </Paper>
                            );
                          })}
                        </Box>
                      );
                    })()}
                  </Stack>
                </PreferenceGroup>
                {backendError && <Alert color="red" variant="light" withCloseButton onClose={() => setBackendError(null)}>{backendError}</Alert>}
              </Stack>
            )}

            {activeSection === "agents" && (
              <Stack gap="lg" className="settings-section">
                {backendError && <Alert color="red" variant="light" withCloseButton onClose={() => setBackendError(null)}>{backendError}</Alert>}
                <PreferenceGroup title="Configured agents" description="Agents pair an enabled harness and model with a required role.">
                  <AgentsSettings agents={agents} onAgentsChange={setAgents} skills={skills} roles={roles} roleNames={roles.map((role) => role.name)} toolStatuses={toolStatuses} onEditingChange={setEditingAgent} initialEditAgentId={editAgentId} onInitialEditHandled={onAgentEditHandled} />
                </PreferenceGroup>
                <PreferenceGroup title="Chat" description="Choose the default agent used when chatting without @mentioning another agent.">
                  <SettingRow label="Default chat agent" hint={t("You can still talk to any agent in chat using @name.")}>
                    <Select
                      w={260}
                      aria-label={t("Default chat agent")}
                      placeholder={t("Select an agent")}
                      clearable
                      data={agents.map((agent) => ({
                        value: agent.id,
                        label: agent.role ? `${agent.name} (${agent.role})` : agent.name,
                      }))}
                      value={agents.some((agent) => agent.id === agentDefaults.chatAgentId) ? agentDefaults.chatAgentId : null}
                      onChange={(value) => {
                        const next: AgentDefaults = { ...agentDefaults, chatAgentId: value || null };
                        setAgentDefaults(next);
                        void salvarNoBackend(async () => {
                          await salvarPadroesAgente(next);
                          window.dispatchEvent(new Event("agork:agent-defaults-updated"));
                        });
                      }}
                    />
                  </SettingRow>
                </PreferenceGroup>
                <PreferenceGroup title="Defaults for new agents" description="New agents start with these values. Each agent can change them.">
                  <SettingRow label="Tool">
                    <Select w={220} aria-label={t("Default tool")} placeholder={t("None")} clearable data={FERRAMENTAS.filter(({ valor }) => valor !== "deepseek").map(({ valor, rotulo }) => ({ value: valor, label: rotulo }))} value={agentDefaults.tool} onChange={(value) => {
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
                  <SettingRow label="Agent limit" hint={t("Maximum number of agents, from 1 to 500. Lowering it never deletes agents; it only blocks new ones.")}>
                    <NumberInput w={140} aria-label={t("Agent limit")} min={1} max={500} clampBehavior="strict" allowDecimal={false} value={agentLimit} onChange={(value) => { const limit = Number(value) || 1; setAgentLimit(limit); salvarLimite(limit); }} onBlur={() => salvarLimite.flush()} />
                  </SettingRow>
                </PreferenceGroup>
                <Paper className="settings-note" p="md" radius="md">
                  <Text size="sm" fw={600}>{t("How agents are picked")}</Text>
                  <Text size="sm" c="dimmed">{t("With roles defined, each role in the workflow order runs the first complete agent with that role. Without roles, every agent runs in the order it was created and all of them must be complete.")}</Text>
                </Paper>
              </Stack>
            )}

            {activeSection === "tools" && (
              <Stack gap="lg" className="settings-section">
                {backendError && <Alert color="red" variant="light" withCloseButton onClose={() => setBackendError(null)}>{backendError}</Alert>}

                <Paper p="md" radius="md" withBorder>
                  <Group justify="space-between" align="flex-start" wrap="nowrap" gap="md">
                    <Box miw={0}>
                      <Group gap="xs" mb={4}>
                        <Text size="sm" fw={600}>{t("Otimização nativa de saída")}</Text>
                        <Badge size="xs" variant="light" color={nativeOutputOptimization ? "green" : "gray"}>
                          {nativeOutputOptimization ? t("Ativa") : t("Desativada")}
                        </Badge>
                      </Group>
                      <Text size="xs" c="dimmed">
                        {t("Compacta e limita automaticamente a saída de comandos e ferramentas diretamente no Agork, funcionando para qualquer modelo ou provedor de API sem depender de hooks ou binários externos.")}
                      </Text>
                    </Box>
                    <Switch
                      checked={nativeOutputOptimization}
                      onChange={(event) => {
                        const next = event.currentTarget.checked;
                        setNativeOutputOptimization(next);
                        try { localStorage.setItem("agork.nativeOutputOptimization", JSON.stringify(next)); } catch {}
                      }}
                      aria-label={t("Ativar otimização nativa de saída")}
                    />
                  </Group>
                </Paper>

                <Paper p="md" radius="md" withBorder>
                  <Stack gap="sm">
                    <Group justify="space-between" align="center" wrap="nowrap" gap="md">
                      <Box miw={0} style={{ flex: 1 }}>
                        <Text size="sm" fw={600}>Git &amp; GitHub</Text>
                        <Text size="xs" c="dimmed">{t("Choose how Git and GitHub connect. SSH settings apply to your user-level Git config; GitHub account login is handled by gh in the terminal.")}</Text>
                      </Box>
                      <Button size="xs" variant="default" leftSection={<IconRefresh size={14} />} loading={checkingGitDependencies} onClick={() => void refreshGitDependencies()} style={{ flexShrink: 0 }}>
                        {t("Check again")}
                      </Button>
                    </Group>

                    <Paper className="settings-item-row" p="sm" radius="md" withBorder>
                      <Group justify="space-between" align="center" wrap="nowrap" gap="sm">
                        <Box miw={0}>
                          <Group gap="xs">
                            <Text size="sm" fw={550}>{t("GitHub (Cliente Agork)")}</Text>
                            <Badge size="xs" variant="light" color={githubAppStatus?.connected ? "green" : "gray"}>
                              {githubAppStatus?.connected ? t("Conectado") : t("Não conectado")}
                            </Badge>
                          </Group>
                          {(githubStatusError || githubAppStatus?.errorKind) && (
                            <Text size="xs" c="orange" role="status">{githubStatusError ?? t(githubAppStatus?.errorKind === "offline"
                              ? "Sem conexão com o GitHub."
                              : githubAppStatus?.errorKind === "invalid_token"
                                ? "Token do GitHub inválido ou expirado."
                                : "GitHub temporariamente indisponível.")}</Text>
                          )}
                          <Text size="xs" c="dimmed" truncate="end">
                            {githubAppStatus?.connected
                              ? [`@${githubAppStatus.login}`, githubAppStatus.name, t("Conta do projeto atual")].filter(Boolean).join(" · ")
                              : t("Configurado por projeto. Conecte uma conta GitHub para o projeto aberto ou nas propriedades do projeto.")}
                          </Text>
                        </Box>
                        <Group gap="xs" wrap="nowrap">
                          {githubAppStatus?.connected && (
                            <Button
                              size="xs"
                              variant="subtle"
                              color="red"
                              onClick={async () => {
                                if (!(await confirmar({ titulo: t("Desconectar GitHub?"), texto: t("O Agork deixa de ver pull requests, issues e pipelines até você conectar de novo."), acao: t("Desconectar") }))) return;
                                await desconectarGitHubApp();
                                await refreshGitHubAppStatus();
                              }}
                            >
                              {t("Desconectar")}
                            </Button>
                          )}
                          <Button
                            size="xs"
                            variant="light"
                            onClick={() => {
                              setGithubAuthError(null);
                              setGithubDeviceFlow(null);
                              setGithubConfigOpened(true);
                            }}
                          >
                            {githubAppStatus?.connected ? t("Trocar conta") : t("Conectar")}
                          </Button>
                        </Group>
                      </Group>
                    </Paper>

                    {gitDependencyStatuses === null || checkingGitDependencies ? (
                      <Alert title={t("Checking")}>{t("Checking whether Git and GitHub CLI are installed…")}</Alert>
                    ) : gitDependencyStatuses.length === 0 ? (
                      <Alert color="red" title={t("Could not check Git tools")}>{t("Try checking again.")}</Alert>
                    ) : (
                      <Stack gap="xs">
                        {gitDependencyStatuses.filter((d) => d.executable === "git").map((dependency) => {
                          return (
                            <Paper key={dependency.executable} className="settings-item-row" p="sm" radius="md" withBorder>
                              <Group justify="space-between" align="center" wrap="nowrap" gap="sm">
                                <Box miw={0}>
                                  <Group gap="xs">
                                    <Text size="sm" fw={550}>Git</Text>
                                    <Badge size="xs" variant="light" color={dependency.installed ? "green" : "gray"}>
                                      {dependency.installed ? t("Installed") : t("Not installed")}
                                    </Badge>
                                  </Group>
                                  <Text size="xs" c="dimmed" truncate="end">
                                    {dependency.installed
                                      ? `${t("Protocol: {protocol}", { protocol: gitAuthConfig.gitProtocol.toUpperCase() })}${gitAuthConfig.gitProtocol === "ssh" && gitAuthConfig.sshKeyPath ? ` · ${gitAuthConfig.sshKeyPath}` : ""}`
                                      : t("Not installed")}
                                  </Text>
                                </Box>
                                {dependency.installed ? (
                                  <Button size="xs" variant="light" onClick={() => setGitConfigOpened(true)}>
                                    {t("Configure Git")}
                                  </Button>
                                ) : (
                                  <Group gap="xs" wrap="nowrap">
                                    {dependency.installCommand && (
                                      <Button size="xs" variant="light" leftSection={<IconTerminal2 size={14} />} onClick={() => instalarDependenciaGitNoTerminal(dependency.installCommand!)}>
                                        {t("Install in terminal")}
                                      </Button>
                                    )}
                                    <LinkExterno url="https://git-scm.com/downloads">
                                      {t("Installation instructions")}
                                    </LinkExterno>
                                  </Group>
                                )}
                              </Group>
                            </Paper>
                          );
                        })}
                      </Stack>
                    )}
                  </Stack>
                </Paper>
              </Stack>
            )}

            {activeSection === "mcp" && (
              <Stack gap="lg" className="settings-section">
                <McpServersSettings projects={projects} />
              </Stack>
            )}

            {activeSection === "cloud" && (
              <Stack gap="lg" className="settings-section">
                <Paper p="md" radius="md" withBorder>
                  <CloudAccountSettings />
                </Paper>
              </Stack>
            )}

            {activeSection === "vault" && (
              <Stack gap="lg" className="settings-section">
                <VaultEnvironmentsSettings projects={projects} allowLegacy />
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
                              <ActionIcon variant="subtle" color="red" aria-label={t("Delete role {name}", { name: role.name })} onClick={() => void deleteRole(role.name)}><IconTrash size={16} /></ActionIcon>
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

            {activeSection === "clearData" && (
              <ClearDataSection
                onAllCleared={() => {
                  salvarNome.cancel();
                  salvarLimite.cancel();
                  void exit(0);
                }}
              />
            )}
          </ScrollArea>

          <Divider />
          <Group className="settings-content__footer" justify="space-between">
            <Text size="xs" c="dimmed">{t("Changes save automatically")}</Text>
            <Button variant="subtle" onClick={onClose}>{t("Done")}</Button>
          </Group>
        </Box>
      </Box>
    </Box>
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
            <TextInput label={t("SSH private key path")} placeholder="~/.ssh/id_ed25519" value={gitAuthConfig.sshKeyPath ?? ""} onChange={(event) => { const value = event.currentTarget.value; setGitAuthConfig((current) => ({ ...current, sshKeyPath: value || null })); }} />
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
    <Modal opened={githubConfigOpened} onClose={() => { setGithubConfigOpened(false); setGithubDeviceFlow(null); }} title={t("Conectar GitHub (Cliente Agork)")} centered>
      <Stack gap="md">
        <SegmentedControl
          fullWidth
          value={githubAuthMode}
          onChange={(value) => { setGithubAuthMode(value as "device" | "pat"); setGithubAuthError(null); }}
          data={[
            { label: t("Login com GitHub"), value: "device" },
            { label: "Personal Access Token", value: "pat" },
          ]}
        />
        {githubAuthMode === "device" ? (
          <Stack gap="sm">
            <Text size="xs" c="dimmed">
              {t("Conecte sua conta GitHub diretamente no navegador com acesso aos seus repositórios e organizações. O token fica isolado no Agork, sem interferir no gh CLI nem precisar de chave SSH. Se usar repositórios de uma organização com restrição de apps, clique em")} <strong>Grant</strong> {t("ao lado dela durante a autorização.")}
            </Text>
            {githubDeviceFlow && (
              <Paper p="sm" radius="md" withBorder>
                <Stack gap={6} align="center">
                  <Text size="xs" c="dimmed">{t("Digite este código no GitHub")}:</Text>
                  <Text size="xl" fw={600} ff="monospace" style={{ letterSpacing: 2, fontVariantNumeric: "tabular-nums" }}>{githubDeviceFlow.userCode}</Text>
                  <Anchor
                    size="xs"
                    onClick={() => void invoke("open_external_url", { url: githubDeviceFlow.verificationUri })}
                    style={{ cursor: "pointer" }}
                  >
                    {githubDeviceFlow.verificationUri}
                  </Anchor>
                  <Text size="xs" c="dimmed">{t("Aguardando autorização no navegador…")}</Text>
                  <Button
                    size="compact-xs"
                    variant="light"
                    onClick={() => void verificarAutorizacaoGitHub(githubDeviceFlow.deviceCode)}
                  >
                    {t("Já autorizei — concluir agora")}
                  </Button>
                </Stack>
              </Paper>
            )}
            {githubAuthError && <Alert color="red" variant="light">{githubAuthError}</Alert>}
            <Group justify="flex-end">
              <Button variant="default" onClick={() => { setGithubConfigOpened(false); setGithubDeviceFlow(null); }}>{t("Cancelar")}</Button>
              <Button
                loading={githubAuthBusy}
                onClick={async () => {
                  setGithubAuthBusy(true);
                  setGithubAuthError(null);
                  try {
                    const started = await iniciarDeviceFlowGitHub(githubClientId.trim());
                    setGithubDeviceFlow(started);
                    await invoke("open_external_url", { url: started.verificationUri });
                  } catch (err) {
                    setGithubAuthError(textoDoErro(err));
                  } finally {
                    setGithubAuthBusy(false);
                  }
                }}
              >
                {t("Conectar com GitHub")}
              </Button>
            </Group>
          </Stack>
        ) : (
          <Stack gap="sm">
            <Text size="xs" c="dimmed">
              {t("Cole um Personal Access Token com permissão em repositórios e projetos (`repo`, `read:user`, `read:org`, `project`, `read:project`). Fica salvo em `~/.agork/secrets.json`.")}
            </Text>
            <PasswordInput
              label="GitHub Personal Access Token"
              placeholder="ghp_... ou github_pat_..."
              value={githubPat}
              onChange={(event) => setGithubPat(event.currentTarget.value)}
            />
            {githubAuthError && <Alert color="red" variant="light">{githubAuthError}</Alert>}
            <Group justify="flex-end">
              <Button variant="default" onClick={() => setGithubConfigOpened(false)}>{t("Cancelar")}</Button>
              <Button
                loading={githubAuthBusy}
                disabled={!githubPat.trim()}
                onClick={async () => {
                  setGithubAuthBusy(true);
                  setGithubAuthError(null);
                  try {
                    const status = await salvarTokenGitHubApp(githubPat.trim());
                    setGithubAppStatus(status);
                    setGithubPat("");
                    setGithubConfigOpened(false);
                  } catch (err) {
                    setGithubAuthError(textoDoErro(err));
                  } finally {
                    setGithubAuthBusy(false);
                  }
                }}
              >
                {t("Salvar e conectar")}
              </Button>
            </Group>
          </Stack>
        )}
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

function PreferenceGroup({ title, description, children }: { title: string; description?: string; children: ReactNode }) {
  const t = useT();
  return <Box className="settings-group"><Box mb="sm"><Text size="sm" fw={600}>{t(title)}</Text>{description && <Text size="xs" c="dimmed">{t(description)}</Text>}</Box>{children}</Box>;
}

function SettingRow({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  const t = useT();
  return <Group className="settings-row" justify="space-between" wrap="wrap"><Box><Text size="sm" fw={500}>{t(label)}</Text>{hint && <Text size="xs" c="dimmed">{t(hint)}</Text>}</Box>{children}</Group>;
}

function EmptyState({ text }: { text: string }) {
  const t = useT();
  return <Text className="settings-empty" size="sm" c="dimmed">{t(text)}</Text>;
}

