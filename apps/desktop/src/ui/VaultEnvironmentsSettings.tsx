import { useEffect, useState } from "react";
import { useT } from "./i18n";
import { rotuloPolitica, SAFETY_POLICIES } from "./politica-ambiente";
import { useConfirmar } from "./Confirmacao";
import { invoke } from "@tauri-apps/api/core";
import {
  ActionIcon,
  Alert,
  Autocomplete,
  Badge,
  Button,
  Divider,
  Group,
  Modal,
  MultiSelect,
  Paper,
  PasswordInput,
  Select,
  Stack,
  Text,
  Textarea,
  TextInput,
} from "@mantine/core";
import {
  IconCheck,
  IconKey,
  IconLock,
  IconLockOpen,
  IconPlus,
  IconServer,
  IconTrash,
} from "@tabler/icons-react";
import {
  awsEksDetectAndConfigure,
  awsEksUpdateKubeconfig,
  awsListProfiles,
  awsSsoLogin,
  awsSsoStatus,
  doListContexts,
  getProjectEnvironments,
  kubeListContexts,
  saveProjectEnvironments,
  setActiveEnvironment,
  vaultDeleteSecret,
  vaultInit,
  vaultListKeys,
  vaultLock,
  vaultSetSecret,
  vaultStatus,
  vaultUnlock,
  type AwsProfileInfo,
  type AwsSsoStatus,
  type CloudAccount,
  type EnvironmentProfile,
  type EnvironmentSafetyPolicy,
  type ProjectEnvironments,
  type VaultStatus,
} from "../api/vault";
import { CloudAccountsEditor, providerMeta } from "./CloudAccountsEditor";
import type { ProjectInfo } from "../api/types";

interface Props {
  projects: ProjectInfo[];
  allowLegacy?: boolean;
}

const COLORS = [
  { value: "blue", label: "Azul" },
  { value: "green", label: "Verde" },
  { value: "teal", label: "Teal" },
  { value: "orange", label: "Laranja" },
  { value: "red", label: "Vermelho" },
  { value: "grape", label: "Roxo" },
];

function parseKeyValueLines(raw: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const line of raw.split("\n")) {
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith("#")) continue;
    const eq = trimmed.indexOf("=");
    if (eq <= 0) continue;
    const key = trimmed.slice(0, eq).trim();
    const val = trimmed.slice(eq + 1).trim();
    if (key) out[key] = val;
  }
  return out;
}

function formatKeyValueLines(map: Record<string, string>): string {
  return Object.entries(map)
    .map(([k, v]) => `${k}=${v}`)
    .join("\n");
}

function formatError(err: unknown): string {
  if (typeof err === "string") return err;
  if (err && typeof err === "object") {
    const obj = err as { message?: unknown; code?: unknown };
    if (typeof obj.message === "string" && obj.message.trim()) return obj.message;
  }
  return String(err);
}

function getAwsSsoProfile(env: EnvironmentProfile): string | null {
  if (env.awsProfile?.trim()) return env.awsProfile.trim();
  const awsAcc = (env.cloudAccounts ?? []).find(
    (acc) =>
      acc.provider === "aws" &&
      acc.authMode === "sso" &&
      Boolean(acc.profile?.trim()),
  );
  return awsAcc?.profile?.trim() ?? null;
}

export function VaultEnvironmentsSettings({ projects, allowLegacy = false }: Props) {
  const t = useT();
  const [selection, setSelection] = useState<string | null>(projects[0]?.root ?? (allowLegacy ? "__legacy__" : null));
  useEffect(() => {
    if (selection === "__legacy__" && allowLegacy) return;
    if (projects.some((project) => project.root === selection)) return;
    setSelection(projects[0]?.root ?? (allowLegacy ? "__legacy__" : null));
  }, [projects, selection, allowLegacy]);
  const selectedProject = selection === "__legacy__" ? null : selection;
  const options = projects.map((p) => ({
    value: p.root,
    label: p.appearance?.displayName || p.name,
  }));
  if (allowLegacy) options.push({ value: "__legacy__", label: t("Cofre legado") });
  return (
    <Stack gap="lg">
      {options.length > 1 && (
        <Select label={t("Projeto")} value={selection} onChange={setSelection}
          data={options} allowDeselect={false} />
      )}
      {(selectedProject || (allowLegacy && selection === "__legacy__")) && (
        <VaultSettingsForProject key={selection} selectedProject={selectedProject} />
      )}
    </Stack>
  );
}

function VaultSettingsForProject({ selectedProject }: { selectedProject: string | null }) {
  const t = useT();
  const confirmar = useConfirmar();
  const [status, setStatus] = useState<VaultStatus>("uninitialized");
  const [masterPassword, setMasterPassword] = useState("");
  const [repetirSenha, setRepetirSenha] = useState("");
  const [keys, setKeys] = useState<string[]>([]);
  const [newKey, setNewKey] = useState("");
  const [newValue, setNewValue] = useState("");
  const [vaultError, setVaultError] = useState<string | null>(null);
  const [vaultBusy, setVaultBusy] = useState(false);

  const [envConfig, setEnvConfig] = useState<ProjectEnvironments>({
    activeId: null,
    environments: [],
  });
  const [envError, setEnvError] = useState<string | null>(null);
  const [editing, setEditing] = useState<EnvironmentProfile | null>(null);
  const [cloudModalOpen, setCloudModalOpen] = useState(false);
  const [varsModalOpen, setVarsModalOpen] = useState(false);
  const [newEnvVarKey, setNewEnvVarKey] = useState("");
  const [newEnvVarVal, setNewEnvVarVal] = useState("");
  const [newSecretEnvKey, setNewSecretEnvKey] = useState("");
  const [newSecretVaultKey, setNewSecretVaultKey] = useState("");
  const [envVarsText, setEnvVarsText] = useState("");
  const [secretBindingsText, setSecretBindingsText] = useState("");
  const [verifyCommandsText, setVerifyCommandsText] = useState("");
  const [mcpServers, setMcpServers] = useState<{ id: string; name: string }[]>([]);
  const [awsProfiles, setAwsProfiles] = useState<AwsProfileInfo[]>([]);
  const [doContexts, setDoContexts] = useState<string[]>([]);
  const [kubeContexts, setKubeContexts] = useState<string[]>([]);
  const [awsLoginBusy, setAwsLoginBusy] = useState<string | null>(null);
  const [eksBusyId, setEksBusyId] = useState<string | null>(null);
  const [eksNotice, setEksNotice] = useState<string | null>(null);
  const [awsSsoStatuses, setAwsSsoStatuses] = useState<Record<string, AwsSsoStatus>>({});

  const refreshVault = async () => {
    try {
      const s = await vaultStatus(selectedProject);
      setStatus(s);
      if (s === "unlocked") {
        setKeys(await vaultListKeys(selectedProject));
      } else {
        setKeys([]);
      }
    } catch (err) {
      setVaultError(formatError(err));
    }
  };

  useEffect(() => {
    void refreshVault();
    void invoke<{ id: string; name: string }[]>("list_mcp_servers")
      .then(setMcpServers)
      .catch(() => setMcpServers([]));
    void awsListProfiles()
      .then(setAwsProfiles)
      .catch(() => setAwsProfiles([]));
    void doListContexts()
      .then(setDoContexts)
      .catch(() => setDoContexts([]));
    void kubeListContexts()
      .then(setKubeContexts)
      .catch(() => setKubeContexts([]));
  }, []);

  useEffect(() => {
    if (!selectedProject) {
      setEnvConfig({ activeId: null, environments: [] });
      return;
    }
    void getProjectEnvironments(selectedProject)
      .then((cfg) => {
        setEnvConfig(cfg);
        setEnvError(null);
        const profiles = Array.from(
          new Set(
            cfg.environments
              .map((e) => getAwsSsoProfile(e))
              .filter((p): p is string => Boolean(p)),
          ),
        );
        for (const profile of profiles) {
          void awsSsoStatus(profile)
            .then((st) =>
              setAwsSsoStatuses((prev) => ({ ...prev, [profile]: st })),
            )
            .catch(() => {});
        }
      })
      .catch((err) => setEnvError(formatError(err)));
  }, [selectedProject]);

  const handleInitOrUnlock = async () => {
    if (!masterPassword || (status === "uninitialized" && masterPassword !== repetirSenha)) return;
    setVaultBusy(true);
    setVaultError(null);
    try {
      const next =
        status === "uninitialized"
          ? await vaultInit(masterPassword, selectedProject)
          : await vaultUnlock(masterPassword, selectedProject);
      setStatus(next);
      setMasterPassword("");
      setRepetirSenha("");
      if (next === "unlocked") {
        setKeys(await vaultListKeys(selectedProject));
      }
      window.dispatchEvent(new Event("agork:environments-changed"));
    } catch (err) {
      setVaultError(formatError(err));
    } finally {
      setVaultBusy(false);
    }
  };

  const handleLock = async () => {
    setVaultBusy(true);
    try {
      setStatus(await vaultLock(selectedProject));
      setKeys([]);
      window.dispatchEvent(new Event("agork:environments-changed"));
    } finally {
      setVaultBusy(false);
    }
  };

  const handleSaveSecret = async () => {
    if (!newKey.trim() || !newValue) return;
    setVaultError(null);
    try {
      const nextKeys = await vaultSetSecret(newKey.trim(), newValue, selectedProject);
      setKeys(nextKeys);
      setNewKey("");
      setNewValue("");
    } catch (err) {
      setVaultError(formatError(err));
    }
  };

  const handleDeleteSecret = async (key: string) => {
    if (!(await confirmar({ titulo: t("Remover segredo?"), texto: t("{key} será apagado do cofre. Não dá para desfazer.", { key }), acao: t("Remover") }))) return;
    setVaultError(null);
    try {
      setKeys(await vaultDeleteSecret(key, selectedProject));
    } catch (err) {
      setVaultError(formatError(err));
    }
  };

  const startNewEnvironment = () => {
    const fresh: EnvironmentProfile = {
      id: crypto.randomUUID(),
      name: "",
      description: "",
      color: "blue",
      safetyPolicy: "require-approval",
      cloudAccounts: [],
      awsProfile: null,
      awsRegion: null,
      eksCluster: null,
      digitaloceanContext: null,
      kubeContext: null,
      envVars: {},
      secretBindings: {},
      mcpServerIds: [],
      verificationCommands: [],
    };
    setEditing(fresh);
    setEnvVarsText("");
    setSecretBindingsText("");
    setVerifyCommandsText("");
    setEnvError(null);
  };

  const startEditEnvironment = (env: EnvironmentProfile) => {
    const accounts: CloudAccount[] = [...(env.cloudAccounts ?? [])];
    if (accounts.length === 0) {
      if (env.awsProfile || env.awsRegion || env.eksCluster) {
        accounts.push({
          id: `aws-${Date.now()}`,
          label: env.awsProfile ? t("AWS ({awsProfile})", { awsProfile: env.awsProfile }) : "AWS",
          provider: "aws",
          authMode: "sso",
          isDefault: true,
          profile: env.awsProfile,
          accountId: null,
          region: env.awsRegion,
          cluster: env.eksCluster,
          kubeContext: env.kubeContext,
          ssoUrl: null,
          secretBindings: {},
        });
      }
      if (env.digitaloceanContext) {
        accounts.push({
          id: `do-${Date.now()}`,
          label: t("DigitalOcean ({digitaloceanContext})", { digitaloceanContext: env.digitaloceanContext }),
          provider: "digitalocean",
          authMode: "sso",
          isDefault: true,
          profile: env.digitaloceanContext,
          accountId: null,
          region: null,
          cluster: null,
          kubeContext: env.kubeContext,
          ssoUrl: null,
          secretBindings: {},
        });
      }
    }
    setEditing({ ...env, cloudAccounts: accounts });
    setEnvVarsText(formatKeyValueLines(env.envVars));
    setSecretBindingsText(formatKeyValueLines(env.secretBindings));
    setVerifyCommandsText(env.verificationCommands.join("\n"));
    setEnvError(null);
  };

  const saveEditingEnvironment = async () => {
    if (!editing || !selectedProject) return;
    setEnvError(null);
    const updated: EnvironmentProfile = {
      ...editing,
      envVars: parseKeyValueLines(envVarsText),
      secretBindings: parseKeyValueLines(secretBindingsText),
      verificationCommands: verifyCommandsText
        .split("\n")
        .map((l) => l.trim())
        .filter(Boolean),
    };
    const exists = envConfig.environments.some((e) => e.id === updated.id);
    const nextList = exists
      ? envConfig.environments.map((e) => (e.id === updated.id ? updated : e))
      : [...envConfig.environments, updated];
    try {
      const saved = await saveProjectEnvironments(
        { activeId: envConfig.activeId, environments: nextList },
        selectedProject,
      );
      setEnvConfig(saved);
      setEditing(null);
      window.dispatchEvent(new Event("agork:environments-changed"));

      // Detecta automaticamente cluster EKS e configura contexto kubeconfig isolado
      const awsAcc =
        updated.cloudAccounts.find((a) => a.provider === "aws" && a.isDefault) ??
        updated.cloudAccounts.find((a) => a.provider === "aws") ??
        null;
      const profile = awsAcc?.profile ?? updated.awsProfile;
      const region = awsAcc?.region ?? updated.awsRegion;
      const preferredCluster = awsAcc?.cluster ?? updated.eksCluster;
      if (profile || preferredCluster) {
        setEksBusyId(updated.id);
        setEksNotice(null);
        try {
          const detected = await awsEksDetectAndConfigure(
            updated.id,
            profile,
            region,
            preferredCluster,
          );
          if (detected.configuredCluster || detected.kubeContext) {
            const enriched: EnvironmentProfile = {
              ...updated,
              eksCluster: detected.configuredCluster ?? updated.eksCluster,
              kubeContext: detected.kubeContext ?? updated.kubeContext,
              envVars: detected.kubeconfigPath
                ? { ...updated.envVars, KUBECONFIG: detected.kubeconfigPath }
                : updated.envVars,
              cloudAccounts: updated.cloudAccounts.map((acc) =>
                awsAcc && acc.id === awsAcc.id
                  ? {
                      ...acc,
                      cluster: detected.configuredCluster ?? acc.cluster,
                      kubeContext: detected.kubeContext ?? acc.kubeContext,
                    }
                  : acc,
              ),
            };
            const refreshedList = saved.environments.map((e) =>
              e.id === enriched.id ? enriched : e,
            );
            const savedEnriched = await saveProjectEnvironments(
              { activeId: saved.activeId, environments: refreshedList },
              selectedProject,
            );
            setEnvConfig(savedEnriched);
            setEksNotice(detected.message);
            void kubeListContexts()
              .then(setKubeContexts)
              .catch(() => {});
            window.dispatchEvent(new Event("agork:environments-changed"));
          }
        } catch {
          // Detecção de EKS é best-effort e não deve impedir a criação do ambiente
        } finally {
          setEksBusyId(null);
        }
      }
    } catch (err) {
      setEnvError(formatError(err));
    }
  };

  const deleteEnvironment = async (id: string) => {
    if (!selectedProject) return;
    const nome = envConfig.environments.find((e) => e.id === id)?.name ?? "";
    if (!(await confirmar({ titulo: t("Excluir ambiente?"), texto: t("O ambiente \"{nome}\" e suas variáveis serão apagados. Os segredos continuam no cofre.", { nome }), acao: t("Excluir") }))) return;
    setEnvError(null);
    const nextList = envConfig.environments.filter((e) => e.id !== id);
    const nextActive = envConfig.activeId === id ? null : envConfig.activeId;
    try {
      const saved = await saveProjectEnvironments(
        { activeId: nextActive, environments: nextList },
        selectedProject,
      );
      setEnvConfig(saved);
      window.dispatchEvent(new Event("agork:environments-changed"));
    } catch (err) {
      setEnvError(formatError(err));
    }
  };

  const activateEnvironment = async (id: string | null) => {
    if (!selectedProject) return;
    try {
      const saved = await setActiveEnvironment(id, selectedProject);
      setEnvConfig(saved);
      window.dispatchEvent(new Event("agork:environments-changed"));
    } catch (err) {
      setEnvError(formatError(err));
    }
  };

  const loginAwsSso = async (profile: string) => {
    setAwsLoginBusy(profile);
    setEnvError(null);
    try {
      const st = await awsSsoLogin(profile);
      setAwsSsoStatuses((prev) => ({ ...prev, [profile]: st }));
      if (!st.active && st.error) {
        setEnvError(st.error);
      }
      window.dispatchEvent(new Event("agork:environments-changed"));
    } catch (err) {
      setEnvError(formatError(err));
    } finally {
      setAwsLoginBusy(null);
    }
  };

  const updateEksKubeconfig = async (env: EnvironmentProfile) => {
    if (!env.eksCluster) return;
    setEksBusyId(env.id);
    setEnvError(null);
    setEksNotice(null);
    try {
      const msg = await awsEksUpdateKubeconfig(
        env.id,
        env.awsProfile ?? "",
        env.eksCluster,
        env.awsRegion,
      );
      setEksNotice(msg);
    } catch (err) {
      setEnvError(formatError(err));
    } finally {
      setEksBusyId(null);
    }
  };

  return (
    <Stack gap="lg">
      <Paper withBorder p="md" radius="md">
        <Stack gap="sm">
          <Group justify="space-between">
            <Group gap="xs">
              <IconKey size={18} />
              <Text fw={600} size="sm">
                {t("Cofre Local (Vault)")}
              </Text>
            </Group>
            <Badge
              color={
                status === "unlocked"
                  ? "green"
                  : status === "locked"
                    ? "orange"
                    : "gray"
              }
              variant="light"
            >
              {status === "unlocked"
                ? t("Destrancado")
                : status === "locked"
                  ? t("Trancado")
                  : t("Não inicializado")}
            </Badge>
          </Group>
          <Text size="xs" c="dimmed">
            {selectedProject
              ? t("Cofre criptografado exclusivo deste projeto. Os segredos são mascarados nos logs.")
              : t("Cofre legado compartilhado. Referências existentes continuam usando este cofre.")}
          </Text>
          {vaultError && (
            <Alert color="red" variant="light" withCloseButton onClose={() => setVaultError(null)}>
              {vaultError}
            </Alert>
          )}
          {status === "uninitialized" && (
            <Text size="xs" c={repetirSenha && repetirSenha !== masterPassword ? "red" : "dimmed"} role="status">
              {repetirSenha && repetirSenha !== masterPassword ? t("As senhas não são iguais.") : t("Guarde esta senha. O Agork não consegue recuperá-la.")}
            </Text>
          )}
          {status !== "unlocked" ? (
            <Group align="flex-end">
              <PasswordInput
                flex={1}
                label={status === "uninitialized" ? t("Criar senha mestra") : t("Senha mestra")}
                placeholder={t("Digite a senha do cofre")}
                value={masterPassword}
                onChange={(e) => setMasterPassword(e.currentTarget.value)}
                onKeyDown={(e) => e.key === "Enter" && void handleInitOrUnlock()}
              />
              {status === "uninitialized" && (
                <PasswordInput
                  flex={1}
                  label={t("Repetir senha mestra")}
                  value={repetirSenha}
                  onChange={(e) => setRepetirSenha(e.currentTarget.value)}
                  onKeyDown={(e) => e.key === "Enter" && void handleInitOrUnlock()}
                />
              )}
              <Button
                leftSection={<IconLockOpen size={16} />}
                loading={vaultBusy}
                disabled={!masterPassword || (status === "uninitialized" && masterPassword !== repetirSenha)}
                onClick={() => void handleInitOrUnlock()}
              >
                {status === "uninitialized" ? t("Inicializar Vault") : t("Destrancar")}
              </Button>
            </Group>
          ) : (
            <Stack gap="sm">
              <Group justify="flex-end">
                <Button
                  size="xs"
                  variant="default"
                  leftSection={<IconLock size={14} />}
                  loading={vaultBusy}
                  onClick={() => void handleLock()}
                >
                  {t("Trancar Vault")}
                </Button>
              </Group>
              <Group align="flex-end">
                <TextInput
                  flex={1}
                  label={t("Chave do segredo")}
                  placeholder={t("ex.: CLOUDFLARE_PROD_TOKEN")}
                  value={newKey}
                  onChange={(e) => setNewKey(e.currentTarget.value)}
                />
                <PasswordInput
                  flex={1}
                  label={t("Valor")}
                  placeholder="••••••••"
                  value={newValue}
                  onChange={(e) => setNewValue(e.currentTarget.value)}
                />
                <Button
                  leftSection={<IconPlus size={15} />}
                  disabled={!newKey.trim() || !newValue}
                  onClick={() => void handleSaveSecret()}
                >
                  {t("Salvar")}
                </Button>
              </Group>
              {keys.length > 0 && (
                <Stack gap={4}>
                  {keys.map((key) => (
                    <Group key={key} justify="space-between" px="xs" py={4} style={{ borderRadius: 6, background: "var(--mantine-color-default-hover)" }}>
                      <Text size="xs" ff="monospace">
                        {key}
                      </Text>
                      <ActionIcon
                        size="xs"
                        color="red"
                        variant="subtle"
                        onClick={() => void handleDeleteSecret(key)}
                        aria-label={t("Remover segredo {key}", { key })}
                      >
                        <IconTrash size={13} />
                      </ActionIcon>
                    </Group>
                  ))}
                </Stack>
              )}
            </Stack>
          )}
        </Stack>
      </Paper>

      <Paper withBorder p="md" radius="md">
        <Stack gap="sm">
          <Group justify="space-between">
            <Group gap="xs">
              <IconServer size={18} />
              <Text fw={600} size="sm">
                {t("Ambientes Configuráveis por Projeto")}
              </Text>
            </Group>
            <Button
              size="xs"
              leftSection={<IconPlus size={14} />}
              disabled={!selectedProject}
              onClick={startNewEnvironment}
            >
              {t("Novo ambiente")}
            </Button>
          </Group>
          {!selectedProject && <Text size="sm" c="dimmed">{t("Selecione um projeto para gerenciar ambientes.")}</Text>}
          {envError && (
            <Alert color="red" variant="light" withCloseButton onClose={() => setEnvError(null)}>
              {envError}
            </Alert>
          )}
          {eksNotice && (
            <Alert color="green" variant="light" withCloseButton onClose={() => setEksNotice(null)}>
              {eksNotice}
            </Alert>
          )}

          {envConfig.environments.length === 0 && !editing && (
            <Text size="xs" c="dimmed">
              {t("Nenhum ambiente cadastrado para este projeto. Crie quantos ambientes sua equipe usar (ex.: dev, homolog, qa, prod).")}
            </Text>
          )}

          {envConfig.environments.map((env) => {
            const isActive = envConfig.activeId === env.id;
            return (
              <Paper key={env.id} withBorder p="xs" radius="sm">
                <Group justify="space-between" wrap="nowrap">
                  <Stack gap={2} style={{ minWidth: 0 }}>
                    <Group gap="xs">
                      <Badge color={env.color} variant={isActive ? "filled" : "light"} size="sm">
                        {env.name}
                      </Badge>
                      <Badge variant="outline" color="gray" size="xs">
                        {t(rotuloPolitica(env.safetyPolicy))}
                      </Badge>
                      {(env.cloudAccounts ?? []).map((acc) => {
                        const meta = providerMeta(acc.provider);
                        return (
                          <Badge key={acc.id} variant="light" color={meta.color} size="xs">
                            {meta.label}: {acc.label}
                          </Badge>
                        );
                      })}
                      {(env.cloudAccounts ?? []).length === 0 && env.awsProfile && (
                        <Badge variant="light" color="yellow" size="xs">
                          AWS: {env.awsProfile}
                        </Badge>
                      )}
                      {(env.cloudAccounts ?? []).length === 0 && env.digitaloceanContext && (
                        <Badge variant="light" color="blue" size="xs">
                          DO: {env.digitaloceanContext}
                        </Badge>
                      )}
                      {env.kubeContext && (
                        <Badge variant="light" color="teal" size="xs">
                          K8s: {env.kubeContext}
                        </Badge>
                      )}
                    </Group>
                    {env.description && (
                      <Text size="xs" c="dimmed" truncate>
                        {env.description}
                      </Text>
                    )}
                  </Stack>
                  <Group gap={6} wrap="nowrap">
                    {(() => {
                      const awsProfile = getAwsSsoProfile(env);
                      if (!awsProfile) return null;
                      const st = awsSsoStatuses[awsProfile];
                      const active = st?.active === true;
                      return (
                        <Button
                          size="compact-xs"
                          variant="light"
                          color={active ? "green" : "yellow"}
                          leftSection={active ? <IconCheck size={12} /> : undefined}
                          loading={awsLoginBusy === awsProfile}
                          title={
                            active
                              ? [t("Sessão ativa. Clique para renovar."), st.account && t("Conta {account}", { account: st.account }), st.arn].filter(Boolean).join(" · ")
                              : st?.error || t("Clique para autenticar via AWS SSO")
                          }
                          onClick={() => void loginAwsSso(awsProfile)}
                        >
                          {active ? t("SSO ativo") : t("Login SSO")}
                        </Button>
                      );
                    })()}
                    {env.eksCluster && (
                      <Button
                        size="compact-xs"
                        variant="light"
                        color="cyan"
                        loading={eksBusyId === env.id}
                        onClick={() => void updateEksKubeconfig(env)}
                      >
                        {t("Atualizar EKS")}
                      </Button>
                    )}
                    <Button
                      size="compact-xs"
                      variant={isActive ? "light" : "default"}
                      color={isActive ? "green" : undefined}
                      leftSection={isActive ? <IconCheck size={12} /> : undefined}
                      onClick={() => void activateEnvironment(isActive ? null : env.id)}
                    >
                      {isActive ? t("Ativo") : t("Ativar")}
                    </Button>
                    <Button
                      size="compact-xs"
                      variant="subtle"
                      onClick={() => startEditEnvironment(env)}
                    >
                      {t("Editar")}
                    </Button>
                    <ActionIcon
                      size="sm"
                      color="red"
                      variant="subtle"
                      onClick={() => void deleteEnvironment(env.id)}
                      aria-label={t("Excluir ambiente {name}", { name: env.name })}
                    >
                      <IconTrash size={14} />
                    </ActionIcon>
                  </Group>
                </Group>
              </Paper>
            );
          })}

          <Modal
            opened={editing !== null}
            onClose={() => {
              setCloudModalOpen(false);
              setVarsModalOpen(false);
              setEditing(null);
            }}
            title={
              <Group gap="xs">
                <IconServer size={16} />
                <Text fw={600} size="sm">
                  {editing && envConfig.environments.some((e) => e.id === editing.id)
                    ? t("Editar ambiente · {valor}", { valor: editing.name || "Sem nome" })
                    : t("Novo ambiente")}
                </Text>
              </Group>
            }
            size="lg"
            centered
            withinPortal
          >
            {editing && (
              <Stack gap="sm">
                <Group grow>
                  <TextInput
                    label={t("Nome do ambiente")}
                    placeholder={t("ex.: homolog, prod-us, sandbox")}
                    value={editing.name}
                    onChange={(e) => setEditing({ ...editing, name: e.currentTarget.value })}
                  />
                  <Select
                    label={t("Cor")}
                    value={editing.color}
                    onChange={(v) => setEditing({ ...editing, color: v ?? "blue" })}
                    data={COLORS.map((item) => ({ ...item, label: t(item.label) }))}
                  />
                </Group>
                <Group grow>
                  <TextInput
                    label={t("Descrição")}
                    placeholder={t("ex.: Cluster EKS produção")}
                    value={editing.description}
                    onChange={(e) =>
                      setEditing({ ...editing, description: e.currentTarget.value })
                    }
                  />
                  <Select
                    label={t("Política de segurança")}
                    value={editing.safetyPolicy}
                    onChange={(v) =>
                      setEditing({
                        ...editing,
                        safetyPolicy: (v as EnvironmentSafetyPolicy) ?? "require-approval",
                      })
                    }
                    data={SAFETY_POLICIES.map((item) => ({ ...item, label: t(item.label) }))}
                  />
                </Group>

                <Paper withBorder p="xs" radius="sm">
                  <Group justify="space-between" wrap="nowrap">
                    <Stack gap={2} style={{ minWidth: 0 }}>
                      <Text size="xs" fw={600}>
                        {t("Contas de Cloud")} ({(editing.cloudAccounts ?? []).length})
                      </Text>
                      <Group gap={4}>
                        {(editing.cloudAccounts ?? []).length === 0 ? (
                          <Text size="xs" c="dimmed">
                            {t("Nenhuma conta de cloud vinculada.")}
                          </Text>
                        ) : (
                          (editing.cloudAccounts ?? []).map((acc) => {
                            const meta = providerMeta(acc.provider);
                            return (
                              <Badge key={acc.id} size="xs" variant="light" color={meta.color}>
                                {meta.label}: {acc.label}
                              </Badge>
                            );
                          })
                        )}
                      </Group>
                    </Stack>
                    <Button
                      size="xs"
                      variant="light"
                      leftSection={<IconPlus size={13} />}
                      onClick={() => setCloudModalOpen(true)}
                    >
                      {t("Contas de cloud")}
                    </Button>
                  </Group>
                </Paper>

                <Paper withBorder p="xs" radius="sm">
                  <Group justify="space-between" wrap="nowrap">
                    <Stack gap={2} style={{ minWidth: 0 }}>
                      <Text size="xs" fw={600}>
                        {t("Variáveis e Segredos do Vault")}
                      </Text>
                      <Text size="xs" c="dimmed">
                        {Object.keys(parseKeyValueLines(envVarsText)).length} {t("variável(is)")} ·{" "}
                        {Object.keys(parseKeyValueLines(secretBindingsText)).length} {t("segredo(s) do Vault")}
                      </Text>
                    </Stack>
                    <Button
                      size="xs"
                      variant="light"
                      leftSection={<IconKey size={13} />}
                      onClick={() => setVarsModalOpen(true)}
                    >
                      {t("Gerenciar variáveis")}
                    </Button>
                  </Group>
                </Paper>

                <Autocomplete
                  label={t("Contexto Kubernetes do ambiente (opcional)")}
                  description={t("O contexto é enviado ao agente em KUBE_CONTEXT. Use a opção --context no kubectl.")}
                  placeholder={t("Selecione ou digite o contexto do cluster")}
                  value={editing.kubeContext ?? ""}
                  onChange={(v) => setEditing({ ...editing, kubeContext: v || null })}
                  data={kubeContexts}
                />
                <MultiSelect
                  label={t("Servidores MCP ativos neste ambiente (opcional)")}
                  description={t("Deixe vazio para usar os MCPs padrão do projeto/globais.")}
                  placeholder={t("Selecione os MCPs deste ambiente")}
                  data={mcpServers.map((m) => ({ value: m.id, label: m.name }))}
                  value={editing.mcpServerIds}
                  onChange={(mcpServerIds) => setEditing({ ...editing, mcpServerIds })}
                  searchable
                  clearable
                />
                <Textarea
                  label={t("Comandos de verificação / dry-run (um por linha, opcional)")}
                  placeholder={t("terraform plan\nkubectl diff -f .")}
                  minRows={2}
                  autosize
                  value={verifyCommandsText}
                  onChange={(e) => setVerifyCommandsText(e.currentTarget.value)}
                />
                <Group justify="flex-end" mt="xs">
                  <Button
                    variant="subtle"
                    onClick={() => {
                      setCloudModalOpen(false);
                      setVarsModalOpen(false);
                      setEditing(null);
                    }}
                  >
                    {t("Cancelar")}
                  </Button>
                  <Button disabled={!editing.name.trim()} onClick={() => void saveEditingEnvironment()}>
                    {t("Salvar ambiente")}
                  </Button>
                </Group>
              </Stack>
            )}
          </Modal>

          <Modal
            opened={editing !== null && cloudModalOpen}
            onClose={() => setCloudModalOpen(false)}
            title={<Text fw={600} size="sm">{t("Contas de Cloud")} · {editing?.name || t("Novo ambiente")}</Text>}
            size="lg"
            centered
            withinPortal
          >
            {editing && (
              <Stack gap="sm">
                <CloudAccountsEditor
                  environmentId={editing.id}
                  accounts={editing.cloudAccounts ?? []}
                  onChange={(cloudAccounts) => setEditing({ ...editing, cloudAccounts })}
                  awsProfiles={awsProfiles}
                  doContexts={doContexts}
                  kubeContexts={kubeContexts}
                  vaultKeys={keys.map((key) => selectedProject ? `project:${key}` : key)}
                  onKubeContextsRefresh={() => void kubeListContexts().then(setKubeContexts).catch(() => {})}
                />
                <Group justify="flex-end">
                  <Button size="xs" onClick={() => setCloudModalOpen(false)}>
                    {t("Concluir")}
                  </Button>
                </Group>
              </Stack>
            )}
          </Modal>

          <Modal
            opened={editing !== null && varsModalOpen}
            onClose={() => setVarsModalOpen(false)}
            title={<Text fw={600} size="sm">{t("Variáveis e Segredos")} · {editing?.name || t("Novo ambiente")}</Text>}
            size="lg"
            centered
            withinPortal
          >
            <Stack gap="sm">
              <Text size="xs" fw={600}>
                {t("Adicionar variável de contexto")}
              </Text>
              <Group align="flex-end" grow>
                <TextInput
                  size="xs"
                  label={t("Chave")}
                  placeholder={t("ex.: AWS_PROFILE")}
                  value={newEnvVarKey}
                  onChange={(e) => setNewEnvVarKey(e.currentTarget.value)}
                />
                <TextInput
                  size="xs"
                  label={t("Valor")}
                  placeholder={t("ex.: empresa-homolog")}
                  value={newEnvVarVal}
                  onChange={(e) => setNewEnvVarVal(e.currentTarget.value)}
                />
                <Button
                  size="xs"
                  leftSection={<IconPlus size={13} />}
                  disabled={!newEnvVarKey.trim()}
                  onClick={() => {
                    const map = parseKeyValueLines(envVarsText);
                    map[newEnvVarKey.trim()] = newEnvVarVal.trim();
                    setEnvVarsText(formatKeyValueLines(map));
                    setNewEnvVarKey("");
                    setNewEnvVarVal("");
                  }}
                >
                  {t("Adicionar")}
                </Button>
              </Group>
              <Textarea
                label={t("Variáveis de contexto (CHAVE=VALOR)")}
                placeholder={t("AWS_PROFILE=empresa-homolog\nKUBE_CONTEXT=eks-homolog")}
                minRows={3}
                autosize
                value={envVarsText}
                onChange={(e) => setEnvVarsText(e.currentTarget.value)}
              />

              <Divider my={2} />

              <Text size="xs" fw={600}>
                {t("Vincular segredo do Vault")}
              </Text>
              <Group align="flex-end" grow>
                <TextInput
                  size="xs"
                  label={t("Variável de ambiente")}
                  placeholder={t("ex.: CLOUDFLARE_API_TOKEN")}
                  value={newSecretEnvKey}
                  onChange={(e) => setNewSecretEnvKey(e.currentTarget.value)}
                />
                <Autocomplete
                  size="xs"
                  label={t("Chave no Vault")}
                  placeholder={t("ex.: CLOUDFLARE_PROD_TOKEN")}
                  value={newSecretVaultKey}
                  onChange={setNewSecretVaultKey}
                  data={keys}
                />
                <Button
                  size="xs"
                  leftSection={<IconPlus size={13} />}
                  disabled={!newSecretEnvKey.trim() || !newSecretVaultKey.trim()}
                  onClick={() => {
                    const map = parseKeyValueLines(secretBindingsText);
                    map[newSecretEnvKey.trim()] = `project:${newSecretVaultKey.trim()}`;
                    setSecretBindingsText(formatKeyValueLines(map));
                    setNewSecretEnvKey("");
                    setNewSecretVaultKey("");
                  }}
                >
                  {t("Vincular")}
                </Button>
              </Group>
              <Textarea
                label={t("Segredos do Vault (ENV_VAR=chave_no_vault)")}
                placeholder={t("CLOUDFLARE_API_TOKEN=CLOUDFLARE_PROD_TOKEN\nPGPASSWORD=DB_PROD_PASS")}
                minRows={3}
                autosize
                value={secretBindingsText}
                onChange={(e) => setSecretBindingsText(e.currentTarget.value)}
              />

              <Group justify="flex-end" mt="xs">
                <Button size="xs" onClick={() => setVarsModalOpen(false)}>
                  {t("Concluir")}
                </Button>
              </Group>
            </Stack>
          </Modal>
        </Stack>
      </Paper>
    </Stack>
  );
}
