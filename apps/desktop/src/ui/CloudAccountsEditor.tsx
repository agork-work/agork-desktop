import { useState } from "react";
import { useT } from "./i18n";
import {
  ActionIcon,
  Autocomplete,
  Badge,
  Button,
  Group,
  Paper,
  SegmentedControl,
  Select,
  SimpleGrid,
  Stack,
  Switch,
  Text,
  TextInput,
} from "@mantine/core";
import {
  IconCheck,
  IconCloud,
  IconEdit,
  IconKey,
  IconLogin,
  IconPlus,
  IconRefresh,
  IconTrash,
} from "@tabler/icons-react";
import {
  awsEksUpdateKubeconfig,
  cloudSsoLogin,
  cloudSsoStatus,
  type AwsProfileInfo,
  type CloudAccount,
  type CloudAuthMode,
  type CloudAuthStatus,
  type CloudProvider,
} from "../api/vault";

export const CLOUD_PROVIDERS: {
  value: CloudProvider;
  label: string;
  color: string;
  defaultSecrets: string[];
  profileLabel: string;
  profilePlaceholder: string;
  accountIdLabel?: string;
  accountIdPlaceholder?: string;
  supportsRegion?: boolean;
  supportsKube?: boolean;
  ssoUrlLabel?: string;
  ssoUrlPlaceholder?: string;
}[] = [
  {
    value: "aws",
    label: "AWS",
    color: "orange",
    defaultSecrets: ["AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY"],
    profileLabel: "Perfil AWS (~/.aws/config)",
    profilePlaceholder: "ex.: empresa-prod",
    accountIdLabel: "Account ID (opcional)",
    accountIdPlaceholder: "123456789012",
    supportsRegion: true,
    supportsKube: true,
  },
  {
    value: "digitalocean",
    label: "DigitalOcean",
    color: "blue",
    defaultSecrets: ["DIGITALOCEAN_ACCESS_TOKEN"],
    profileLabel: "Contexto doctl",
    profilePlaceholder: "ex.: default, empresa-stg",
    supportsRegion: true,
    supportsKube: true,
  },
  {
    value: "linode",
    label: "Linode",
    color: "green",
    defaultSecrets: ["LINODE_CLI_TOKEN"],
    profileLabel: "Usuário linode-cli (opcional)",
    profilePlaceholder: "ex.: default",
    supportsRegion: true,
    supportsKube: true,
    ssoUrlLabel: "URL Console / SSO (opcional)",
    ssoUrlPlaceholder: "https://cloud.linode.com/profile/tokens",
  },
  {
    value: "cloudflare",
    label: "Cloudflare",
    color: "yellow",
    defaultSecrets: ["CLOUDFLARE_API_TOKEN"],
    profileLabel: "Perfil / Alias (opcional)",
    profilePlaceholder: "ex.: principal",
    accountIdLabel: "Cloudflare Account ID",
    accountIdPlaceholder: "32 chars hex",
  },
  {
    value: "gcp",
    label: "Google Cloud",
    color: "cyan",
    defaultSecrets: ["GOOGLE_APPLICATION_CREDENTIALS"],
    profileLabel: "Configuração gcloud",
    profilePlaceholder: "ex.: default, empresa-prod",
    accountIdLabel: "GCP Project ID",
    accountIdPlaceholder: "meu-projeto-gcp",
    supportsRegion: true,
    supportsKube: true,
  },
  {
    value: "azure",
    label: "Azure Cloud",
    color: "indigo",
    defaultSecrets: ["AZURE_CLIENT_ID", "AZURE_CLIENT_SECRET", "AZURE_TENANT_ID"],
    profileLabel: "Tenant / Perfil (opcional)",
    profilePlaceholder: "tenant-id ou domínio",
    accountIdLabel: "Subscription ID",
    accountIdPlaceholder: "00000000-0000-0000-0000-000000000000",
    supportsRegion: true,
    supportsKube: true,
    ssoUrlLabel: "Tenant ID para az login --tenant",
    ssoUrlPlaceholder: "ex.: empresa.onmicrosoft.com",
  },
  {
    value: "cloudamqp",
    label: "CloudAMQP",
    color: "grape",
    defaultSecrets: ["CLOUDAMQP_APIKEY", "CLOUDAMQP_URL"],
    profileLabel: "Instância / Alias",
    profilePlaceholder: "ex.: rabbit-prod",
    accountIdLabel: "Instance ID (opcional)",
    accountIdPlaceholder: "ex.: 123456",
    ssoUrlLabel: "URL Console / SSO",
    ssoUrlPlaceholder: "https://customer.cloudamqp.com/login",
  },
];

export function providerMeta(provider: CloudProvider) {
  return CLOUD_PROVIDERS.find((p) => p.value === provider) ?? CLOUD_PROVIDERS[0];
}

function emptyAccount(provider: CloudProvider = "aws", isFirst = true): CloudAccount {
  const meta = providerMeta(provider);
  return {
    id: `cloud-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
    label: `${meta.label} principal`,
    provider,
    authMode: "sso",
    isDefault: isFirst,
    profile: null,
    accountId: null,
    region: null,
    cluster: null,
    kubeContext: null,
    ssoUrl: null,
    secretBindings: {},
  };
}

interface Props {
  environmentId: string;
  accounts: CloudAccount[];
  onChange: (accounts: CloudAccount[]) => void;
  awsProfiles: AwsProfileInfo[];
  doContexts: string[];
  kubeContexts: string[];
  vaultKeys: string[];
  onKubeContextsRefresh?: () => void;
}

export function CloudAccountsEditor({
  environmentId,
  accounts,
  onChange,
  awsProfiles,
  doContexts,
  kubeContexts,
  vaultKeys,
  onKubeContextsRefresh,
}: Props) {
  const t = useT();
  const [editing, setEditing] = useState<CloudAccount | null>(null);
  const [statusById, setStatusById] = useState<Record<string, CloudAuthStatus>>({});
  const [busyId, setBusyId] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  const handleSaveAccount = () => {
    if (!editing || !editing.label.trim()) return;
    const cleaned: CloudAccount = {
      ...editing,
      label: editing.label.trim(),
      profile: editing.profile?.trim() || null,
      accountId: editing.accountId?.trim() || null,
      region: editing.region?.trim() || null,
      cluster: editing.cluster?.trim() || null,
      kubeContext: editing.kubeContext?.trim() || null,
      ssoUrl: editing.ssoUrl?.trim() || null,
    };
    let next = accounts.some((a) => a.id === cleaned.id)
      ? accounts.map((a) => (a.id === cleaned.id ? cleaned : a))
      : [...accounts, cleaned];
    if (cleaned.isDefault) {
      next = next.map((a) =>
        a.provider === cleaned.provider && a.id !== cleaned.id ? { ...a, isDefault: false } : a,
      );
    }
    onChange(next);
    setEditing(null);
  };

  const handleRemove = (id: string) => {
    onChange(accounts.filter((a) => a.id !== id));
    if (editing?.id === id) setEditing(null);
  };

  const handleSsoAction = async (acc: CloudAccount, mode: "login" | "status") => {
    setBusyId(acc.id);
    setFeedback(null);
    try {
      const st = mode === "login" ? await cloudSsoLogin(acc) : await cloudSsoStatus(acc);
      setStatusById((prev) => ({ ...prev, [acc.id]: st }));
      if (!st.active && st.error) {
        setFeedback({ kind: "err", text: `${acc.label}: ${st.error}` });
      } else if (st.active) {
        setFeedback({ kind: "ok", text: t("{label}: SSO ativo ({valor})", { label: acc.label, valor: st.identity ?? "ok" }) });
      }
    } catch (err) {
      setFeedback({ kind: "err", text: `${acc.label}: ${err instanceof Error ? err.message : String(err)}` });
    } finally {
      setBusyId(null);
    }
  };

  const handleEksUpdate = async (acc: CloudAccount) => {
    if (!acc.profile || !acc.cluster) return;
    setBusyId(acc.id);
    setFeedback(null);
    try {
      const msg = await awsEksUpdateKubeconfig(environmentId, acc.profile, acc.cluster, acc.region);
      setFeedback({ kind: "ok", text: msg || t("Kubeconfig atualizado para {cluster}", { cluster: acc.cluster }) });
      onKubeContextsRefresh?.();
    } catch (err) {
      setFeedback({ kind: "err", text: err instanceof Error ? err.message : String(err) });
    } finally {
      setBusyId(null);
    }
  };

  const meta = editing ? providerMeta(editing.provider) : null;

  return (
    <Stack gap="xs">
      <Group justify="space-between" align="center">
        <Group gap={6}>
          <IconCloud size={15} />
          <Text size="sm" fw={600}>
            {t("Contas Cloud")} ({accounts.length})
          </Text>
        </Group>
        {!editing && (
          <Button
            size="compact-xs"
            variant="light"
            leftSection={<IconPlus size={13} />}
            onClick={() => setEditing(emptyAccount("aws", accounts.length === 0))}
          >
            {t("Adicionar conta")}
          </Button>
        )}
      </Group>

      {feedback && (
        <Text size="xs" c={feedback.kind === "ok" ? "green" : "red"}>
          {feedback.text}
        </Text>
      )}

      {accounts.length === 0 && !editing && (
        <Text size="xs" c="dimmed">
          {t("Nenhuma conta vinculada. Você pode adicionar múltiplas contas (ex.: 2 contas AWS + DigitalOcean + Cloudflare).")}
        </Text>
      )}

      {accounts.map((acc) => {
        const m = providerMeta(acc.provider);
        const st = statusById[acc.id];
        const isBusy = busyId === acc.id;
        return (
          <Paper key={acc.id} withBorder radius="sm" p="xs">
            <Group justify="space-between" wrap="nowrap" gap="xs">
              <Stack gap={2} style={{ minWidth: 0 }}>
                <Group gap={6} wrap="wrap">
                  <Badge size="xs" color={m.color} variant="light">
                    {m.label}
                  </Badge>
                  <Text size="xs" fw={600} truncate>
                    {acc.label}
                  </Text>
                  {acc.isDefault && (
                    <Badge size="xs" color="gray" variant="outline">
                      {t("Padrão")}
                    </Badge>
                  )}
                  <Badge
                    size="xs"
                    color={acc.authMode === "sso" ? (st?.active ? "green" : "blue") : "grape"}
                    variant="dot"
                  >
                    {acc.authMode === "sso" ? (st?.active ? t("SSO ativo") : "SSO") : "Vault"}
                  </Badge>
                </Group>
                <Text size="xs" c="dimmed" truncate>
                  {[
                    acc.profile && `profile: ${acc.profile}`,
                    acc.accountId && `id: ${acc.accountId}`,
                    acc.region && t("região: {region}", { region: acc.region }),
                    acc.cluster && `cluster: ${acc.cluster}`,
                    acc.kubeContext && `kube: ${acc.kubeContext}`,
                    Object.keys(acc.secretBindings).length > 0 &&
                      `${Object.keys(acc.secretBindings).length} segredo(s)`,
                  ]
                    .filter(Boolean)
                    .join(" · ") || t("Sem detalhes extras")}
                </Text>
              </Stack>
              <Group gap={4} wrap="nowrap">
                {acc.authMode === "sso" && (
                  <>
                    <Button
                      size="compact-xs"
                      variant="light"
                      color={st?.active ? "green" : "orange"}
                      leftSection={st?.active ? <IconCheck size={12} /> : <IconLogin size={12} />}
                      loading={isBusy}
                      onClick={() => void handleSsoAction(acc, "login")}
                    >
                      {st?.active ? t("Renovar SSO") : t("Login SSO")}
                    </Button>
                    <ActionIcon
                      size="sm"
                      variant="subtle"
                      title={t("Verificar status SSO")}
                      aria-label={t("Verificar status SSO")}
                      disabled={isBusy}
                      onClick={() => void handleSsoAction(acc, "status")}
                    >
                      <IconRefresh size={13} />
                    </ActionIcon>
                  </>
                )}
                {acc.provider === "aws" && acc.profile && acc.cluster && (
                  <Button
                    size="compact-xs"
                    variant="subtle"
                    loading={isBusy}
                    onClick={() => void handleEksUpdate(acc)}
                  >
                    EKS
                  </Button>
                )}
                <ActionIcon size="sm" variant="subtle" aria-label={t("Editar conta")} onClick={() => setEditing({ ...acc })}>
                  <IconEdit size={13} />
                </ActionIcon>
                <ActionIcon size="sm" variant="subtle" color="red" aria-label={t("Remover conta")} onClick={() => handleRemove(acc.id)}>
                  <IconTrash size={13} />
                </ActionIcon>
              </Group>
            </Group>
          </Paper>
        );
      })}

      {editing && meta && (
        <Paper withBorder radius="md" p="sm">
          <Stack gap="xs">
            <SimpleGrid cols={2} spacing="xs">
              <Select
                size="xs"
                label={t("Cloud Provider")}
                data={CLOUD_PROVIDERS.map((p) => ({ value: p.value, label: p.label }))}
                value={editing.provider}
                onChange={(val) => {
                  const nextProv = (val as CloudProvider) ?? "aws";
                  const nextMeta = providerMeta(nextProv);
                  setEditing((cur) =>
                    cur
                      ? {
                          ...cur,
                          provider: nextProv,
                          label: cur.label.startsWith(providerMeta(cur.provider).label)
                            ? `${nextMeta.label} ${accounts.filter((a) => a.provider === nextProv).length + 1}`
                            : cur.label,
                        }
                      : cur,
                  );
                }}
              />
              <TextInput
                size="xs"
                label={t("Apelido da conta")}
                placeholder={t("ex.: AWS Core, AWS Data")}
                value={editing.label}
                onChange={(e) => setEditing({ ...editing, label: e.currentTarget.value })}
              />
            </SimpleGrid>

            <Group justify="space-between" align="center" wrap="wrap">
              <SegmentedControl
                size="xs"
                value={editing.authMode}
                onChange={(v) => setEditing({ ...editing, authMode: v as CloudAuthMode })}
                data={[
                  { value: "sso", label: t("Com SSO") },
                  { value: "credentials", label: t("Sem SSO (Vault)") },
                ]}
              />
              <Switch
                size="xs"
                label={t("Conta padrão deste provider")}
                checked={editing.isDefault}
                onChange={(e) => setEditing({ ...editing, isDefault: e.currentTarget.checked })}
              />
            </Group>

            <SimpleGrid cols={2} spacing="xs">
              {editing.provider === "aws" ? (
                <Autocomplete
                  size="xs"
                  label={t(meta.profileLabel ?? "")}
                  placeholder={t(meta.profilePlaceholder ?? "")}
                  data={awsProfiles.map((p) => p.name)}
                  value={editing.profile ?? ""}
                  onChange={(val) => {
                    const found = awsProfiles.find((p) => p.name === val);
                    setEditing({
                      ...editing,
                      profile: val || null,
                      region: editing.region ?? found?.region ?? null,
                    });
                  }}
                />
              ) : editing.provider === "digitalocean" ? (
                <Autocomplete
                  size="xs"
                  label={t(meta.profileLabel ?? "")}
                  placeholder={t(meta.profilePlaceholder ?? "")}
                  data={doContexts}
                  value={editing.profile ?? ""}
                  onChange={(val) => setEditing({ ...editing, profile: val || null })}
                />
              ) : (
                <TextInput
                  size="xs"
                  label={t(meta.profileLabel ?? "")}
                  placeholder={t(meta.profilePlaceholder ?? "")}
                  value={editing.profile ?? ""}
                  onChange={(e) => setEditing({ ...editing, profile: e.currentTarget.value || null })}
                />
              )}

              {meta.accountIdLabel && (
                <TextInput
                  size="xs"
                  label={t(meta.accountIdLabel ?? "")}
                  placeholder={t(meta.accountIdPlaceholder ?? "")}
                  value={editing.accountId ?? ""}
                  onChange={(e) => setEditing({ ...editing, accountId: e.currentTarget.value || null })}
                />
              )}

              {meta.supportsRegion && (
                <TextInput
                  size="xs"
                  label={t("Região (opcional)")}
                  placeholder={t("ex.: us-east-1, sa-east-1")}
                  value={editing.region ?? ""}
                  onChange={(e) => setEditing({ ...editing, region: e.currentTarget.value || null })}
                />
              )}

              {meta.ssoUrlLabel && editing.authMode === "sso" && (
                <TextInput
                  size="xs"
                  label={t(meta.ssoUrlLabel ?? "")}
                  placeholder={t(meta.ssoUrlPlaceholder ?? "")}
                  value={editing.ssoUrl ?? ""}
                  onChange={(e) => setEditing({ ...editing, ssoUrl: e.currentTarget.value || null })}
                />
              )}
            </SimpleGrid>

            {meta.supportsKube && (
              <SimpleGrid cols={2} spacing="xs">
                <TextInput
                  size="xs"
                  label={t("Cluster Kubernetes (opcional)")}
                  placeholder="EKS / DOKS / GKE / AKS / LKE"
                  value={editing.cluster ?? ""}
                  onChange={(e) => setEditing({ ...editing, cluster: e.currentTarget.value || null })}
                />
                <Autocomplete
                  size="xs"
                  label={t("Contexto kubectl (opcional)")}
                  placeholder={t("ex.: arn:aws:eks:...")}
                  data={kubeContexts}
                  value={editing.kubeContext ?? ""}
                  onChange={(val) => setEditing({ ...editing, kubeContext: val || null })}
                />
              </SimpleGrid>
            )}

            {editing.authMode === "credentials" && (
              <Stack gap={6}>
                <Group gap={6}>
                  <IconKey size={13} />
                  <Text size="xs" fw={600}>
                    {t("Credenciais no Vault (Sem SSO)")}
                  </Text>
                </Group>
                <SimpleGrid cols={2} spacing="xs">
                  {meta.defaultSecrets.map((envKey) => (
                    <Select
                      key={envKey}
                      size="xs"
                      clearable
                      searchable
                      label={envKey}
                      placeholder={vaultKeys.length > 0 ? t("Escolha a chave no Vault") : t("Destranque o Vault")}
                      data={vaultKeys}
                      value={editing.secretBindings[envKey] ?? null}
                      onChange={(vaultKey) => {
                        const nextBindings = { ...editing.secretBindings };
                        if (vaultKey) nextBindings[envKey] = vaultKey;
                        else delete nextBindings[envKey];
                        setEditing({ ...editing, secretBindings: nextBindings });
                      }}
                    />
                  ))}
                </SimpleGrid>
              </Stack>
            )}

            <Group justify="flex-end" gap="xs">
              <Button size="compact-xs" variant="subtle" color="gray" onClick={() => setEditing(null)}>
                {t("Cancelar")}
              </Button>
              <Button size="compact-xs" onClick={handleSaveAccount} disabled={!editing.label.trim()}>
                {t("Salvar conta")}
              </Button>
            </Group>
          </Stack>
        </Paper>
      )}
    </Stack>
  );
}
