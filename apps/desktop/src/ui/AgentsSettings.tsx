import { useEffect, useRef, useState } from "react";
import {
  ActionIcon,
  Alert,
  Autocomplete,
  Avatar,
  Badge,
  Box,
  Button,
  Checkbox,
  Group,
  MultiSelect,
  PasswordInput,
  Paper,
  SegmentedControl,
  Select,
  Stack,
  Text,
  TextInput,
  Tooltip,
} from "@mantine/core";
import { IconPencil, IconPlus, IconTrash, IconUpload } from "@tabler/icons-react";
import type { Agent, Role, Tool, ToolStatus } from "../api/types";
import { FERRAMENTAS } from "../api/types";
import { excluirAgente, lerPermissoesAntigravityAgente, listarModelosDaFerramenta, listarModelosOpenAiCompatible, listarModelosOpenRouter, obterConfigOpenAiCompatible, openRouterConfigurado, salvarAgente, salvarChaveOpenRouter, salvarPermissoesAntigravityAgente, type OpenAiCompatibleProvider } from "../api/agents";
import { getProjectEnvironments, type EnvironmentProfile } from "../api/vault";
import { lerPadroesAgente } from "../api/settings";
import type { SkillInfo } from "../api/skills";
import { listarSkillsPadrao, sugerirSkillsPadrao, type DefaultSkill } from "../api/defaultSkills";
import { AGENT_AVATAR_OPTIONS, AgentAvatarGlyph } from "./agentAvatars";
import { useT, useTextoDoErro } from "./i18n";
import { rotuloPolitica } from "./politica-ambiente";

interface Props {
  agents: Agent[];
  onAgentsChange: (agents: Agent[]) => void;
  skills: SkillInfo[];
  roles: Role[];
  roleNames: string[];
  toolStatuses: ToolStatus[];
  initialEditAgentId?: string | null;
  onInitialEditHandled?: () => void;
  // Avisa quando há um formulário aberto, para o modal não descartá-lo com Esc ou clique fora.
  onEditingChange?: (editing: boolean) => void;
}

const permissionOptions = [
  { value: "plan", label: "Plan" },
  { value: "accept-edits", label: "Accept edits" },
  { value: "auto", label: "Auto" },
];

const effortOptions: { value: Agent["effort"]; label: string }[] = [
  { value: "low", label: "Low" },
  { value: "medium", label: "Medium" },
  { value: "high", label: "High" },
];

const avatarOptions = AGENT_AVATAR_OPTIONS;

const emptyAgent: Agent = { id: "", name: "", avatar: "robot", role: "", tool: null, model: "", effort: "medium", skills: [], allowedEnvironmentIds: [], permission: "plan", issues: [] };

function AvatarAgente({ value, size = "md" }: { value: string; size?: "md" | "lg" }) {
  const t = useT();
  const avatarValue = value || "robot";
  const option = avatarOptions.find((avatar) => avatar.id === avatarValue) ?? avatarOptions[0];
  const importedImage = avatarValue.startsWith("data:image/");
  return (
    <Avatar size={size} radius="xl" color={option.color} role="img" aria-label={importedImage ? t("Imported avatar") : t(option.label)}>
      {importedImage
        ? <img src={avatarValue} alt="" draggable={false} style={{ display: "block", width: "100%", height: "100%", objectFit: "cover" }} />
        : <AgentAvatarGlyph id={option.id} size={size === "lg" ? 22 : 16} />}
    </Avatar>
  );
}

// Lista, cria, edita e exclui agentes. O backend valida e devolve as pendências em `issues`.
export function AgentsSettings({ agents, onAgentsChange, skills, roles, roleNames, toolStatuses, onEditingChange, initialEditAgentId, onInitialEditHandled }: Props) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const [draft, setDraft] = useState<Agent | null>(null);
  const [agyPermissions, setAgyPermissions] = useState<string[]>([]);
  const [modelOptions, setModelOptions] = useState<string[]>([]);
  const [modelsLoading, setModelsLoading] = useState(false);
  const [connector, setConnector] = useState<"opencode" | "openrouter">("opencode");
  const [openRouterReady, setOpenRouterReady] = useState(false);
  const [openRouterKey, setOpenRouterKey] = useState("");
  const [savingOpenRouterKey, setSavingOpenRouterKey] = useState(false);
  const [openAiProvider, setOpenAiProvider] = useState<OpenAiCompatibleProvider>("google-ai-studio");
  const detectOpenAiProvider = (model: string): OpenAiCompatibleProvider => {
    const trimmed = model.trim();
    const known: OpenAiCompatibleProvider[] = [
      "google-ai-studio",
      "nvidia",
      "zai",
      "cloudflare",
      "openrouter",
      "freeai",
      "groq",
      "cerebras",
      "muse-spark",
      "aws-bedrock",
      "agork-cloud",
    ];
    for (const id of known) {
      if (trimmed.startsWith(`${id}/`)) return id;
    }
    return "google-ai-studio";
  };
  const [openAiBaseUrl, setOpenAiBaseUrl] = useState("https://generativelanguage.googleapis.com/v1beta/openai");
  const [openAiHasKey, setOpenAiHasKey] = useState(false);
  const [projectEnvs, setProjectEnvs] = useState<EnvironmentProfile[]>([]);
  const selectedTool = draft?.tool;

  useEffect(() => {
    void getProjectEnvironments()
      .then((cfg) => setProjectEnvs(cfg.environments))
      .catch(() => setProjectEnvs([]));
  }, []);

  useEffect(() => {
    if (selectedTool !== "openai-compatible") return;
    let canceled = false;
    setModelsLoading(true);
    void obterConfigOpenAiCompatible(openAiProvider).then((cfg) => {
      if (canceled) return;
      setOpenAiBaseUrl(cfg.baseUrl);
      setOpenAiHasKey(cfg.hasApiKey);
    }).catch(() => {});
    void listarModelosOpenAiCompatible(openAiProvider).then((models) => {
      if (canceled) return;
      setModelOptions(models);
    }).catch(() => {
      if (!canceled) setModelOptions([]);
    }).finally(() => {
      if (!canceled) setModelsLoading(false);
    });
    return () => { canceled = true; };
  }, [selectedTool, openAiProvider]);

  useEffect(() => {
    let canceled = false;
    setModelOptions([]);
    if (!selectedTool) {
      setModelsLoading(false);
      return () => { canceled = true; };
    }
    setModelsLoading(true);
    const catalog = selectedTool === "opencode" && connector === "openrouter"
      ? listarModelosOpenRouter()
      : listarModelosDaFerramenta(selectedTool);
    void catalog
      .then((models) => { if (!canceled) setModelOptions(models); })
      .catch(() => { if (!canceled) setModelOptions([]); })
      .finally(() => { if (!canceled) setModelsLoading(false); });
    return () => { canceled = true; };
  }, [selectedTool, connector, openRouterReady]);

  useEffect(() => {
    openRouterConfigurado().then(setOpenRouterReady).catch(() => setOpenRouterReady(false));
  }, []);

  const editing = draft !== null;
  useEffect(() => {
    onEditingChange?.(editing);
    return () => onEditingChange?.(false);
  }, [editing, onEditingChange]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState<string | null>(null);
  const avatarInput = useRef<HTMLInputElement>(null);
  const handledEditRequest = useRef<string | null>(null);

  useEffect(() => {
    if (!initialEditAgentId) {
      handledEditRequest.current = null;
      return;
    }
    if (handledEditRequest.current === initialEditAgentId) return;
    const agent = agents.find((item) => item.id === initialEditAgentId);
    if (!agent) return;
    handledEditRequest.current = initialEditAgentId;
    setError(null);
    setConnector(agent.tool === "opencode" && agent.model.startsWith("openrouter/") ? "openrouter" : "opencode");
    if (agent.tool === "openai-compatible") setOpenAiProvider(detectOpenAiProvider(agent.model));
    setDraft({ ...agent });
    onInitialEditHandled?.();
  }, [agents, initialEditAgentId, onInitialEditHandled]);

  const toolLabel = (tool: Tool | null, model = "") =>
    tool === "opencode" && model.startsWith("openrouter/")
      ? t("OpenRouter via OpenCode")
      : FERRAMENTAS.find((item) => item.valor === tool)?.rotulo ?? t("Tool not set");
  const permissionLabel = (permission: Agent["permission"]) => t(permissionOptions.find((option) => option.value === permission)?.label ?? permission);
  const effortLabel = (effort: Agent["effort"]) => t(effortOptions.find((option) => option.value === effort)?.label ?? effort);
  const [defaultSkills, setDefaultSkills] = useState<DefaultSkill[]>([]);
  useEffect(() => {
    void listarSkillsPadrao().then(setDefaultSkills).catch(() => setDefaultSkills([]));
  }, [skills]);
  const inheritedSkills = roles.find((role) => role.name.trim().toLowerCase() === draft?.role.trim().toLowerCase())?.skills ?? [];

  const startNew = async () => {
    setError(null);
    try {
      const defaults = await lerPadroesAgente();
      setConnector("opencode");
      setDraft({ ...emptyAgent, tool: defaults.tool, permission: defaults.permission });
    } catch {
      setConnector("opencode");
      setDraft({ ...emptyAgent });
    }
  };

  useEffect(() => {
    if (!draft?.id || draft.tool !== "antigravity") {
      setAgyPermissions([]);
      return;
    }
    let ativo = true;
    lerPermissoesAntigravityAgente(draft.id)
      .then((perms) => { if (ativo) setAgyPermissions(perms); })
      .catch(() => { if (ativo) setAgyPermissions([]); });
    return () => { ativo = false; };
  }, [draft?.id, draft?.tool]);

  const set = <K extends keyof Agent>(key: K, value: Agent[K]) => setDraft((current) => current && { ...current, [key]: value });

  const save = async () => {
    if (!draft) return;
    setBusy(true);
    setError(null);
    try {
      if (connector === "openrouter" && !openRouterReady) {
        setError(t("Save an OpenRouter API key before adding this connector to an agent."));
        return;
      }
      const model = draft.model.trim();
      if (connector === "openrouter" && (!model || model === "openrouter/")) {
        setError(t("Choose an OpenRouter model before saving this agent."));
        return;
      }
      const normalizedModel =
        draft.tool === "openai-compatible" && model && !model.startsWith(`${openAiProvider}/`)
          ? `${openAiProvider}/${model}`
          : connector === "openrouter" && !model.startsWith("openrouter/")
            ? `openrouter/${model}`
            : model;
      const saved = await salvarAgente({
        ...draft,
        model: normalizedModel,
      });
      if (saved.tool === "antigravity") {
        await salvarPermissoesAntigravityAgente(saved.id, agyPermissions).catch(() => {});
      }
      onAgentsChange(draft.id ? agents.map((agent) => agent.id === saved.id ? saved : agent) : [...agents, saved]);
      setDraft(null);
    } catch (e) {
      setError(textoDoErro(e));
    } finally {
      setBusy(false);
    }
  };

  const remove = async (id: string) => {
    setBusy(true);
    setError(null);
    try {
      await excluirAgente(id);
      onAgentsChange(agents.filter((agent) => agent.id !== id));
      if (draft?.id === id) setDraft(null);
    } catch (e) {
      setError(textoDoErro(e));
    } finally {
      setBusy(false);
      setConfirmDelete(null);
    }
  };

  // DeepSeek não tem executor: só aparece em agente antigo que já o usa.
  const toolOptions = FERRAMENTAS.filter(({ valor }) => valor !== "deepseek" || draft?.tool === "deepseek").map(({ valor, rotulo }) => {
    const installed = toolStatuses.find((status) => status.tool === valor)?.installed;
    return { value: valor, label: installed === false ? t("{tool} (not installed)", { tool: rotulo }) : rotulo };
  });

  const saveOpenRouterKey = async () => {
    if (!openRouterKey.trim()) return;
    setSavingOpenRouterKey(true);
    setError(null);
    try {
      await salvarChaveOpenRouter(openRouterKey);
      setOpenRouterReady(true);
      setOpenRouterKey("");
    } catch (failure) {
      setError(textoDoErro(failure));
    } finally {
      setSavingOpenRouterKey(false);
    }
  };

  return (
    <Stack gap="xs">
      {error && <Alert color="red" variant="light" withCloseButton onClose={() => setError(null)}>{error}</Alert>}

      {agents.length === 0 && !draft && <Text className="settings-empty" size="sm" c="dimmed">{t("No agents configured yet.")}</Text>}

      {agents.map((agent) => draft?.id === agent.id ? null : (
        <Paper key={agent.id} className="settings-item-row" p="sm" radius="md" withBorder>
          <Group justify="space-between" wrap="nowrap" align="flex-start">
            <Group miw={0} flex={1} wrap="nowrap" align="center" gap="sm">
              <AvatarAgente value={agent.avatar} />
              <Box miw={0}>
                <Text size="sm" fw={550} truncate>{agent.name}</Text>
                <Text size="xs" c="dimmed" lineClamp={1}>{`${toolLabel(agent.tool, agent.model)} · ${agent.model || t("Model not set")} · ${t("Effort: {effort}", { effort: effortLabel(agent.effort) })} · ${permissionLabel(agent.permission)}`}</Text>
                {agent.issues.length > 0 && <Text size="xs" c="orange" lineClamp={2}>{t("Incomplete: {issues}", { issues: agent.issues.map((issue) => t(issue)).join(", ") })}</Text>}
              </Box>
            </Group>
            <Group gap={4} wrap="nowrap" flex="0 0 auto">
              <Badge variant="light" color={agent.issues.length ? "orange" : "gray"} flex="0 0 auto">{agent.role || t("No role")}</Badge>
              <Tooltip label={t("Edit agent")}>
                <ActionIcon variant="subtle" color="gray" aria-label={t("Edit {name}", { name: agent.name })} onClick={() => { setError(null); setConnector(agent.tool === "opencode" && agent.model.startsWith("openrouter/") ? "openrouter" : "opencode"); if (agent.tool === "openai-compatible") setOpenAiProvider(detectOpenAiProvider(agent.model)); setDraft({ ...agent }); }} disabled={busy}><IconPencil size={16} /></ActionIcon>
              </Tooltip>
              {confirmDelete === agent.id ? (
                <Group gap={4} wrap="nowrap">
                  <Button size="compact-xs" color="red" onClick={() => void remove(agent.id)} loading={busy}>{t("Delete?")}</Button>
                  <Button size="compact-xs" variant="subtle" color="gray" onClick={() => setConfirmDelete(null)} disabled={busy}>{t("Cancel")}</Button>
                </Group>
              ) : (
                <Tooltip label={t("Delete agent")}>
                  <ActionIcon variant="subtle" color="red" aria-label={t("Delete {name}", { name: agent.name })} onClick={() => setConfirmDelete(agent.id)} disabled={busy}><IconTrash size={16} /></ActionIcon>
                </Tooltip>
              )}
            </Group>
          </Group>
        </Paper>
      ))}

      {draft ? (
        <Paper className="settings-item-row" p="md" radius="md" withBorder>
          <Text size="sm" fw={600} mb="sm">{draft.id ? (draft.name ? t("Edit {name}", { name: draft.name }) : t("Edit agent")) : t("New agent")}</Text>
          <Stack gap="sm">
            <Group align="center" wrap="nowrap">
              <AvatarAgente value={draft.avatar} size="lg" />
              <Stack gap={4}>
                <Text size="sm" fw={600}>{t("Avatar")}</Text>
                <Group gap={4}>
                  {avatarOptions.map((avatar) => (
                    <Tooltip key={avatar.id} label={t(avatar.label)}>
                      <ActionIcon
                        variant={draft.avatar === avatar.id ? "light" : "subtle"}
                        color={avatar.color}
                        size="lg"
                        radius="xl"
                        aria-label={t("{name} avatar", { name: t(avatar.label) })}
                        onClick={() => set("avatar", avatar.id)}
                      >
                        <Avatar size="md" radius="xl" color={avatar.color}><AgentAvatarGlyph id={avatar.id} size={18} /></Avatar>
                      </ActionIcon>
                    </Tooltip>
                  ))}
                </Group>
                <input
                  ref={avatarInput}
                  type="file"
                  accept="image/png,image/jpeg,image/webp,image/gif"
                  hidden
                  onChange={(event) => {
                    const file = event.currentTarget.files?.[0];
                    event.currentTarget.value = "";
                    if (!file) return;
                    if (!["image/png", "image/jpeg", "image/webp", "image/gif"].includes(file.type)) {
                      setError(t("Choose a PNG, JPEG, WebP, or GIF image for the avatar."));
                      return;
                    }
                    if (file.size > 2 * 1024 * 1024) {
                      setError(t("Avatar images must be 2 MB or smaller."));
                      return;
                    }
                    const reader = new FileReader();
                    reader.onload = () => {
                      if (typeof reader.result === "string") set("avatar", reader.result);
                      else setError(t("Could not read the avatar image."));
                    };
                    reader.onerror = () => setError(t("Could not read the avatar image."));
                    reader.readAsDataURL(file);
                  }}
                />
                <Button size="compact-xs" variant="subtle" leftSection={<IconUpload size={14} />} onClick={() => avatarInput.current?.click()}>
                  {t("Import image")}
                </Button>
              </Stack>
            </Group>
            <Group grow align="flex-start">
              <TextInput label={t("Name")} required placeholder={t("e.g. Planner")} value={draft.name} onChange={(event) => set("name", event.currentTarget.value)} />
              <Autocomplete label={t("Role")} placeholder={t("e.g. Developer")} data={roleNames} value={draft.role} onChange={(value) => set("role", value)} />
            </Group>
            <Group grow align="flex-start">
              <Select
                label={t("Tool")}
                placeholder={t("Choose a harness")}
                data={toolOptions}
                value={draft.tool}
                onChange={(value) => {
                  const tool = value as Tool | null;
                  setConnector("opencode");
                  setDraft((current) => current && { ...current, tool, model: tool === current.tool ? current.model : "" });
                }}
              />
              {draft.tool === "opencode" && (
                <Select
                  label={t("Connector")}
                  data={[{ value: "opencode", label: t("OpenCode") }, { value: "openrouter", label: t("OpenRouter") }]}
                  value={connector}
                  allowDeselect={false}
                  onChange={(value) => {
                    if (value !== "opencode" && value !== "openrouter") return;
                    setConnector(value);
                    setDraft((current) => {
                      if (!current) return current;
                      if (value === "openrouter") return { ...current, model: current.model.startsWith("openrouter/") ? current.model : "" };
                      return { ...current, model: current.model.startsWith("openrouter/") ? "" : current.model };
                    });
                  }}
                />
              )}
              <Autocomplete
                label={t("Model")}
                placeholder={connector === "openrouter" ? t("Choose or search an OpenRouter model") : t("e.g. claude-sonnet-5-5")}
                data={modelOptions}
                limit={100}
                value={draft.model}
                onChange={(value) => set("model", value)}
                description={modelsLoading
                  ? t("Loading available models…")
                  : modelOptions.length > 0
                    ? t("Suggested models for {tool}; you can also enter another model.", { tool: connector === "openrouter" ? "OpenRouter" : toolLabel(draft.tool) })
                    : draft.tool
                      ? t("No model catalog is available for this tool; enter a model ID.")
                      : t("Choose a tool to look for available models.")}
              />
            </Group>
            {draft.tool === "opencode" && connector === "openrouter" && (
              <Paper p="sm" radius="md" withBorder>
                <Stack gap="xs">
                  <Group justify="space-between">
                    <Text size="sm" fw={550}>{t("OpenRouter connector")}</Text>
                    <Badge variant="light" color={openRouterReady ? "green" : "orange"}>{openRouterReady ? t("API key saved") : t("API key required")}</Badge>
                  </Group>
                  <Text size="xs" c="dimmed">{t("The API key is stored in your system keychain and used only when this agent runs an OpenRouter model.")}</Text>
                  <Group align="flex-end" wrap="nowrap">
                    <PasswordInput flex={1} label={openRouterReady ? t("Replace API key") : t("OpenRouter API key")} value={openRouterKey} onChange={(event) => setOpenRouterKey(event.currentTarget.value)} placeholder={openRouterReady ? t("Saved in system keychain") : "sk-or-v1-…"} />
                    <Button onClick={() => void saveOpenRouterKey()} loading={savingOpenRouterKey} disabled={!openRouterKey.trim()}>{t("Save key")}</Button>
                  </Group>
                  <Text size="xs" c="dimmed">{t("Create a key at")}{" "}<LinkExterno url="https://openrouter.ai/settings/keys">openrouter.ai</LinkExterno>.</Text>
                </Stack>
              </Paper>
            )}
            {draft.tool === "openai-compatible" && (
              <Paper p="sm" radius="md" withBorder>
                <Stack gap="xs">
                  <Group justify="space-between">
                    <Text size="sm" fw={550}>{t("Provedor")}</Text>
                    <Badge variant="light" color={openAiHasKey ? "green" : "gray"}>
                      {openAiHasKey ? t("API key saved") : t("Configuração global")}
                    </Badge>
                  </Group>
                  <Select
                    value={openAiProvider}
                    onChange={(value) => {
                      if (!value) return;
                      const next = value as OpenAiCompatibleProvider;
                      setOpenAiProvider(next);
                      set("model", "");
                    }}
                    data={[
                      { value: "google-ai-studio", label: "Google AI Studio" },
                      { value: "nvidia", label: "NVIDIA NIM" },
                      { value: "zai", label: "Z.ai (GLM)" },
                      { value: "cloudflare", label: "Cloudflare Workers AI" },
                      { value: "openrouter", label: "OpenRouter" },
                      { value: "freeai", label: "FreeAI (Free Open Models)" },
                      { value: "groq", label: "Groq" },
                      { value: "cerebras", label: "Cerebras" },
                      { value: "muse-spark", label: "Muse Spark (Meta)" },
                      { value: "aws-bedrock", label: "AWS Bedrock (Amazon Nova)" },
                      { value: "agork-cloud", label: "Gateway Agork (conta)" },
                    ]}
                  />
                  <Text size="xs" c="dimmed" ff="monospace">
                    {t("Endpoint compartilhado")}: {openAiBaseUrl} ({t("altere acima em \"Provedores de API (OpenAI)\")")}
                  </Text>
                </Stack>
              </Paper>
            )}
            <Group grow align="flex-start">
              <Box>
                <Text size="sm" fw={600} mb={4}>{t("Reasoning effort")}</Text>
                <SegmentedControl value={draft.effort} onChange={(value) => set("effort", value as Agent["effort"])} data={effortOptions.map((option) => ({ ...option, label: t(option.label) }))} />
              </Box>
              <Box>
                <Text size="sm" fw={600} mb={4}>{t("Permission")}</Text>
                <SegmentedControl value={draft.permission} onChange={(value) => set("permission", value as Agent["permission"])} data={permissionOptions.map((option) => ({ ...option, label: t(option.label) }))} />
              </Box>
            </Group>
            {draft.tool === "antigravity" && (
              <Paper withBorder p="sm" radius="md">
                <Stack gap={6}>
                  <Text size="xs" fw={600}>{t("Permissões de sessão do Antigravity (headless)")}</Text>
                  {draft.permission === "auto" ? (
                    <Text size="xs" c="dimmed">
                      {t("No modo Auto, todas as ferramentas do Antigravity são aprovadas automaticamente na sessão.")}
                    </Text>
                  ) : (
                    <Checkbox.Group value={agyPermissions} onChange={setAgyPermissions}>
                      <Group gap="md" wrap="wrap">
                        <Checkbox value="command(*)" label={t("Comandos (Bash)")} size="xs" />
                        <Checkbox value="subagent(*)" label={t("Subagentes")} size="xs" />
                        <Checkbox value="web(*)" label={t("Web / Busca")} size="xs" />
                        <Checkbox value="mcp(*)" label={t("MCP")} size="xs" />
                      </Group>
                    </Checkbox.Group>
                  )}
                </Stack>
              </Paper>
            )}
            <Stack gap={4}>
              <MultiSelect label={t("Agent-specific skills")} description={t("Optional additions for this agent; role skills are inherited automatically.")} placeholder={t("No agent-specific skills")} searchable data={skills.map((skill) => ({ value: skill.name, label: `/${skill.name}` }))} value={draft.skills} onChange={(value) => set("skills", value)} />
              {draft.role.trim() && (
                <Group gap={4}>
                  <Text size="xs" c="dimmed">{t("Inherited from {role}:", { role: draft.role.trim() })}</Text>
                  {inheritedSkills.length > 0
                    ? inheritedSkills.map((skill) => <Badge key={skill} size="xs" variant="light" color="blue">/{skill}</Badge>)
                    : <Text size="xs" c="dimmed">{t("No skills assigned to this role")}</Text>}
                </Group>
              )}
              {(() => {
                const installed = new Set(skills.map((skill) => skill.name));
                const sugestoes = sugerirSkillsPadrao(defaultSkills, draft.role).filter(
                  (skill) => installed.has(skill.name) && !draft.skills.includes(skill.name) && !inheritedSkills.includes(skill.name),
                );
                return sugestoes.length > 0 ? (
                  <Group gap={4}>
                    <Text size="xs" c="dimmed">{t("Default skills for this role")}:</Text>
                    {sugestoes.map((skill) => (
                      <Badge key={skill.folder} size="xs" variant="outline" style={{ cursor: "pointer" }} title={skill.description} onClick={() => set("skills", [...draft.skills, skill.name])}>
                        + /{skill.name}
                      </Badge>
                    ))}
                  </Group>
                ) : null;
              })()}
            </Stack>
            <MultiSelect
              label={t("Ambientes permitidos (escopo do agente)")}
              description={t("Recomendado: 1 ambiente por agente. O agente ficará bloqueado fora dos ambientes selecionados e será instruído a delegar ações de outros ambientes ao agente responsável.")}
              placeholder={projectEnvs.length > 0 ? t("Sem restrição (herda ambiente ativo)") : t("Nenhum ambiente configurado no projeto atual")}
              searchable
              clearable
              data={projectEnvs.map((env) => ({ value: env.id, label: `${env.name} (${t(rotuloPolitica(env.safetyPolicy))})` }))}
              value={draft.allowedEnvironmentIds ?? []}
              onChange={(value) => set("allowedEnvironmentIds", value)}
            />
            <Text size="xs" c="dimmed">{t("An agent can be saved incomplete, but it only joins a workflow once it has a role, a tool and a model.")}</Text>
            <Group justify="flex-end" gap="xs">
              <Button variant="subtle" onClick={() => setDraft(null)} disabled={busy}>{t("Cancel")}</Button>
              <Button onClick={() => void save()} loading={busy} disabled={!draft.name.trim()}>{t("Save agent")}</Button>
            </Group>
          </Stack>
        </Paper>
      ) : (
        <Group>
          <Button variant="light" leftSection={<IconPlus size={16} />} onClick={() => void startNew()}>{t("Add agent")}</Button>
        </Group>
      )}
    </Stack>
  );
}
import { LinkExterno } from "./LinkExterno";
