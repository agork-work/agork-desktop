import { useEffect, useState } from "react";
import { ActionIcon, Anchor, Badge, Box, Button, Group, Menu, Text, Tooltip } from "@mantine/core";
import { spotlight } from "@mantine/spotlight";
import {
  IconArrowLeft,
  IconArrowRight,
  IconCheck,
  IconChevronDown,
  IconGitBranch,
  IconKey,
  IconLayoutSidebarLeftCollapse,
  IconLayoutSidebarLeftExpand,
  IconLayoutSidebarRightCollapse,
  IconLayoutSidebarRightExpand,
  IconLock,
  IconSearch,
  IconServer,
  IconSettings,
  IconBriefcase,
  IconCode,
  IconCpu,
  IconDatabase,
  IconDeviceDesktop,
  IconFolder,
  IconPalette,
  IconRocket,
  IconWorld,
} from "@tabler/icons-react";
import type { ProjectInfo } from "../api/types";
import {
  awsSsoLogin,
  awsSsoStatus,
  cloudSsoLogin,
  cloudSsoStatus,
  getProjectEnvironments,
  setActiveEnvironment,
  vaultStatus,
  type AwsSsoStatus,
  type CloudAccount,
  type CloudAuthStatus,
  type ProjectEnvironments,
  type VaultStatus,
} from "../api/vault";
import { providerMeta } from "./CloudAccountsEditor";
import { useT } from "./i18n";

const projectIcon = {
  folder: IconFolder,
  code: IconCode,
  device: IconDeviceDesktop,
  globe: IconWorld,
  database: IconDatabase,
  palette: IconPalette,
  rocket: IconRocket,
  briefcase: IconBriefcase,
} as const;

/** Painéis que abrem pela barra superior. Só um fica aberto por vez. */
export type PainelId = "terminal" | "workflow" | "tasks" | "git" | "thread" | "split" | "agents";

interface Props {
  sidebarAberta: boolean;
  ocultarToggleSidebar?: boolean;
  sidebarSide?: "left" | "right";
  onAlternarSidebar: () => void;
  podeVoltar?: boolean;
  podeAvancar?: boolean;
  onVoltar?: () => void;
  onAvancar?: () => void;
  projetoAtual: ProjectInfo | null;
  branchAtual?: string | null;
  projetos: ProjectInfo[];
  modoChatAtivo: boolean;
  onAbrirProjeto: (projeto: ProjectInfo) => void;
  onEditarProjeto: (projeto: ProjectInfo) => void;
  painelAberto: PainelId | null;
  onAlternarPainel: (painel: PainelId) => void;
  onAbrirAtividade: () => void;
  updateVersion: string | null;
  updateUrl: string | null;
  taskCount: number;
  activeAgentCount?: number;
}

// Barra superior: recolher/expandir a sidebar e o breadcrumb à esquerda; à direita, os ícones
// de terminal, documento, explorador de arquivos e workflow.
export function Cabecalho({
  sidebarAberta,
  ocultarToggleSidebar = false,
  sidebarSide: _sidebarSide = "left",
  onAlternarSidebar,
  podeVoltar = false,
  podeAvancar = false,
  onVoltar,
  onAvancar,
  projetoAtual,
  branchAtual = null,
  projetos,
  modoChatAtivo,
  onAbrirProjeto,
  onEditarProjeto,
  painelAberto,
  onAlternarPainel,
  onAbrirAtividade: _onAbrirAtividade,
  updateVersion,
  updateUrl,
  taskCount: _taskCount,
  activeAgentCount = 0,
}: Props) {
  const t = useT();
  const [envConfig, setEnvConfig] = useState<ProjectEnvironments>({ activeId: null, environments: [] });
  const [vStatus, setVStatus] = useState<VaultStatus>("uninitialized");
  const [ssoStatus, setSsoStatus] = useState<AwsSsoStatus | null>(null);
  const [ssoLoggingIn, setSsoLoggingIn] = useState(false);
  const [ssoError, setSsoError] = useState<string | null>(null);
  const [cloudStatuses, setCloudStatuses] = useState<Record<string, CloudAuthStatus>>({});
  const [cloudLoggingInId, setCloudLoggingInId] = useState<string | null>(null);

  useEffect(() => {
    const carregar = () => {
      void vaultStatus().then(setVStatus).catch(() => {});
      if (!projetoAtual) {
        setEnvConfig({ activeId: null, environments: [] });
        return;
      }
      void getProjectEnvironments(projetoAtual.root)
        .then(setEnvConfig)
        .catch(() => setEnvConfig({ activeId: null, environments: [] }));
    };
    carregar();
    window.addEventListener("agork:environments-changed", carregar);
    return () => window.removeEventListener("agork:environments-changed", carregar);
  }, [projetoAtual?.root]);

  const activeEnv = envConfig.environments.find((e) => e.id === envConfig.activeId) ?? null;

  useEffect(() => {
    const profile = activeEnv?.awsProfile;
    if (!profile) {
      setSsoStatus(null);
      return;
    }
    let cancelled = false;
    void awsSsoStatus(profile)
      .then((st) => {
        if (!cancelled) setSsoStatus(st);
      })
      .catch(() => {
        if (!cancelled) setSsoStatus(null);
      });
    return () => {
      cancelled = true;
    };
  }, [activeEnv?.awsProfile]);

  const activeCloudSsoAccounts = (activeEnv?.cloudAccounts ?? []).filter((a) => a.authMode === "sso");

  useEffect(() => {
    if (activeCloudSsoAccounts.length === 0) {
      setCloudStatuses({});
      return;
    }
    let cancelled = false;
    for (const acc of activeCloudSsoAccounts) {
      void cloudSsoStatus(acc)
        .then((st) => {
          if (!cancelled) setCloudStatuses((prev) => ({ ...prev, [acc.id]: st }));
        })
        .catch(() => {});
    }
    return () => {
      cancelled = true;
    };
  }, [activeEnv?.id, activeCloudSsoAccounts.length]);

  const handleCloudSsoLogin = async (acc: CloudAccount) => {
    setCloudLoggingInId(acc.id);
    setSsoError(null);
    try {
      const st = await cloudSsoLogin(acc);
      setCloudStatuses((prev) => ({ ...prev, [acc.id]: st }));
      if (!st.active && st.error) {
        setSsoError(`${acc.label}: ${st.error}`);
      }
    } catch (err) {
      setSsoError(`${acc.label}: ${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setCloudLoggingInId(null);
    }
  };

  const handleSsoLogin = async () => {
    if (!activeEnv?.awsProfile) return;
    setSsoLoggingIn(true);
    setSsoError(null);
    try {
      const st = await awsSsoLogin(activeEnv.awsProfile);
      setSsoStatus(st);
      if (!st.active && st.error) {
        setSsoError(st.error);
      }
    } catch (err) {
      setSsoError(err instanceof Error ? err.message : String(err));
    } finally {
      setSsoLoggingIn(false);
    }
  };
  const needsVaultUnlock = Boolean(
    activeEnv && Object.keys(activeEnv.secretBindings).length > 0 && vStatus !== "unlocked",
  );

  const trocarAmbiente = async (id: string | null) => {
    if (!projetoAtual) return;
    try {
      const updated = await setActiveEnvironment(id, projetoAtual.root);
      setEnvConfig(updated);
      window.dispatchEvent(new Event("agork:environments-changed"));
    } catch {
      // ignora
    }
  };
  const rotulo = sidebarAberta ? t("Recolher sidebar") : t("Expandir sidebar");

  return (
    <Group
      h="100%"
      px="sm"
      align="center"
      gap="sm"
      wrap="nowrap"
      justify="space-between"
      data-tauri-drag-region
    >
      <Group gap="sm" wrap="nowrap" data-tauri-drag-region>
        {(!sidebarAberta || ocultarToggleSidebar) && (
          <Group gap={4} wrap="nowrap">
            {!ocultarToggleSidebar && (
              <Tooltip label={rotulo} position="bottom">
                <ActionIcon variant="subtle" color="gray" size="sm" onClick={onAlternarSidebar} aria-label={rotulo}>
                  {sidebarAberta ? <IconLayoutSidebarLeftCollapse size={16} /> : <IconLayoutSidebarLeftExpand size={16} />}
                </ActionIcon>
              </Tooltip>
            )}
            <Tooltip label={t("Voltar")} position="bottom">
              <ActionIcon variant="subtle" color="gray" size="sm" disabled={!podeVoltar} onClick={onVoltar} aria-label={t("Voltar")}>
                <IconArrowLeft size={16} />
              </ActionIcon>
            </Tooltip>
            <Tooltip label={t("Avançar")} position="bottom">
              <ActionIcon variant="subtle" color="gray" size="sm" disabled={!podeAvancar} onClick={onAvancar} aria-label={t("Avançar")}>
                <IconArrowRight size={16} />
              </ActionIcon>
            </Tooltip>
            <Tooltip label={t("Buscar")} position="bottom">
              <ActionIcon variant="subtle" color="gray" size="sm" onClick={() => spotlight.open()} aria-label={t("Buscar")}>
                <IconSearch size={16} />
              </ActionIcon>
            </Tooltip>
          </Group>
        )}
        {!modoChatAtivo && (
          <>
            <Menu position="bottom-start" withinPortal>
              <Menu.Target>
                <Button
                  className="project-selector"
                  variant="subtle"
                  color="gray"
                  size="compact-sm"
                  radius="xl"
                  rightSection={<IconChevronDown size={14} stroke={1.8} />}
                  aria-label={t("Selecionar projeto")}
                >
                  <Group gap={8} wrap="nowrap">
                    {projetoAtual && (() => {
                      const ProjectIcon = projectIcon[projetoAtual.appearance?.icon ?? "folder"];
                      return <ProjectIcon size={16} color={`var(--mantine-color-${projetoAtual.appearance?.color ?? "blue"}-6)`} />;
                    })()}
                    <Text size="sm" c="dimmed">{t("Projetos")}</Text>
                    <Text size="sm" fw={500} truncate>{projetoAtual ? (projetoAtual.appearance?.displayName || projetoAtual.name) : t("Nenhum projeto aberto")}</Text>
                  </Group>
                </Button>
              </Menu.Target>
              <Menu.Dropdown>
                {projetos.length === 0 ? (
                  <Menu.Item disabled>{t("Nenhum projeto ainda")}</Menu.Item>
                ) : projetos.map((projeto) => (
                  <Menu.Item key={projeto.root} leftSection={(() => {
                    const ProjectIcon = projectIcon[projeto.appearance?.icon ?? "folder"];
                    return <ProjectIcon size={16} color={`var(--mantine-color-${projeto.appearance?.color ?? "blue"}-6)`} />;
                  })()} onClick={() => onAbrirProjeto(projeto)} data-active={projeto.root === projetoAtual?.root || undefined}>
                    {projeto.appearance?.displayName || projeto.name}
                  </Menu.Item>
                ))}
                {projetoAtual && projetoAtual.kind !== "google-drive" && <Menu.Item leftSection={<IconSettings size={15} />} onClick={() => onEditarProjeto(projetoAtual)}>{t("Edit project settings")}</Menu.Item>}
              </Menu.Dropdown>
            </Menu>
            {projetoAtual && branchAtual && (
              <Tooltip label={painelAberto === "git" ? t("Fechar controle de versão") : t("Abrir controle de versão")} position="bottom">
                <Button
                  variant={painelAberto === "git" ? "light" : "default"}
                  color={painelAberto === "git" ? "blue" : "gray"}
                  size="compact-xs"
                  radius="xl"
                  leftSection={<IconGitBranch size={13} stroke={1.8} />}
                  onClick={() => onAlternarPainel("git")}
                  aria-label={t("Controle de versão")}
                  aria-pressed={painelAberto === "git"}
                  style={{ fontFamily: "var(--mantine-font-family-monospace)", fontWeight: 500 }}
                >
                  {branchAtual}
                </Button>
              </Tooltip>
            )}
            {projetoAtual && (
              <Menu position="bottom-start" withinPortal>
                <Menu.Target>
                  <Tooltip
                    label={
                      needsVaultUnlock
                        ? "Ambiente usa segredos do Vault (cofre trancado)"
                        : activeEnv
                          ? `Ambiente ativo: ${activeEnv.name} (${activeEnv.safetyPolicy})`
                          : "Selecionar ambiente do projeto"
                    }
                    position="bottom"
                  >
                    <Button
                      variant={activeEnv ? "light" : "subtle"}
                      color={needsVaultUnlock ? "orange" : activeEnv ? activeEnv.color : "gray"}
                      size="compact-xs"
                      radius="xl"
                      leftSection={needsVaultUnlock ? <IconLock size={13} /> : <IconServer size={13} />}
                      rightSection={<IconChevronDown size={12} />}
                      aria-label="Ambiente ativo"
                    >
                      {activeEnv ? activeEnv.name : "Ambiente"}
                    </Button>
                  </Tooltip>
                </Menu.Target>
                <Menu.Dropdown>
                  <Menu.Label>Ambientes do projeto</Menu.Label>
                  {envConfig.environments.length === 0 ? (
                    <Menu.Item disabled>Nenhum ambiente configurado</Menu.Item>
                  ) : (
                    <>
                      {envConfig.environments.map((env) => {
                        const isSelected = env.id === envConfig.activeId;
                        return (
                          <Menu.Item
                            key={env.id}
                            leftSection={isSelected ? <IconCheck size={14} /> : <Badge size="xs" circle color={env.color} />}
                            rightSection={<Text size="xs" c="dimmed">{env.safetyPolicy}</Text>}
                            onClick={() => void trocarAmbiente(isSelected ? null : env.id)}
                          >
                            {env.name}
                          </Menu.Item>
                        );
                      })}
                      {activeEnv && (
                        <Menu.Item color="gray" onClick={() => void trocarAmbiente(null)}>
                          Desativar ambiente
                        </Menu.Item>
                      )}
                    </>
                  )}
                  <Menu.Divider />
                  {activeCloudSsoAccounts.length > 0 ? (
                    <>
                      <Menu.Label>Contas SSO</Menu.Label>
                      {activeCloudSsoAccounts.map((acc) => {
                        const meta = providerMeta(acc.provider);
                        const st = cloudStatuses[acc.id];
                        const busy = cloudLoggingInId === acc.id;
                        return (
                          <Menu.Item
                            key={acc.id}
                            color={st?.active ? "green" : "orange"}
                            disabled={busy}
                            closeMenuOnClick={false}
                            onClick={() => void handleCloudSsoLogin(acc)}
                          >
                            {busy
                              ? `Autenticando ${meta.label} (${acc.label})...`
                              : st?.active
                                ? `${meta.label} ativo (${acc.label}) — renovar`
                                : `Login SSO ${meta.label} (${acc.label})`}
                          </Menu.Item>
                        );
                      })}
                      {ssoError && (
                        <Text size="xs" c="red" px="sm" py={4} style={{ whiteSpace: "normal", wordBreak: "break-word" }}>
                          {ssoError}
                        </Text>
                      )}
                    </>
                  ) : activeEnv?.awsProfile ? (
                    <>
                      <Menu.Item
                        color={ssoStatus?.active ? "green" : "orange"}
                        disabled={ssoLoggingIn}
                        closeMenuOnClick={false}
                        onClick={() => void handleSsoLogin()}
                      >
                        {ssoLoggingIn
                          ? `Autenticando AWS SSO (${activeEnv.awsProfile})...`
                          : ssoStatus?.active
                            ? `AWS SSO ativo (${activeEnv.awsProfile}) — renovar`
                            : `Login AWS SSO (${activeEnv.awsProfile})`}
                      </Menu.Item>
                      {ssoError && (
                        <Text size="xs" c="red" px="sm" py={4} style={{ whiteSpace: "normal", wordBreak: "break-word" }}>
                          {ssoError}
                        </Text>
                      )}
                    </>
                  ) : null}
                  <Menu.Item
                    leftSection={<IconKey size={14} />}
                    onClick={() => window.dispatchEvent(new Event("agork:settings-vault"))}
                  >
                    {needsVaultUnlock ? "Destrancar Vault / Gerenciar" : "Gerenciar Vault & Ambientes"}
                  </Menu.Item>
                </Menu.Dropdown>
              </Menu>
            )}
          </>
        )}
      </Group>

      <Box data-tauri-drag-region style={{ flex: 1, minWidth: 0 }} />

      <Group gap={4} wrap="nowrap" data-tauri-drag-region>
        {updateVersion && updateUrl && (
          <Anchor href={updateUrl} target="_blank" rel="noreferrer" size="xs" fw={600} c="blue">
            {t("Update available: {version}", { version: updateVersion })}
          </Anchor>
        )}
        {!modoChatAtivo && (
          <Tooltip label={painelAberto === "agents" ? t("Fechar painel de agentes") : t("Acompanhar agentes e subagentes")}>
            <Button
              size="compact-xs"
              variant={painelAberto === "agents" ? "light" : activeAgentCount > 0 ? "light" : "subtle"}
              color={painelAberto === "agents" || activeAgentCount > 0 ? "blue" : "gray"}
              leftSection={<IconCpu size={15} stroke={1.6} />}
              onClick={() => onAlternarPainel("agents")}
              aria-pressed={painelAberto === "agents"}
            >
              {activeAgentCount > 0 ? `${t("Agentes")} (${activeAgentCount})` : t("Agentes")}
            </Button>
          </Tooltip>
        )}
        {!modoChatAtivo && (
          <Tooltip label={painelAberto === "split" ? t("Fechar painel dividido") : t("Abrir painel dividido")}>
            <ActionIcon
              variant={painelAberto === "split" ? "light" : "subtle"}
              color={painelAberto === "split" ? "blue" : "gray"}
              onClick={() => onAlternarPainel("split")}
              aria-label={painelAberto === "split" ? t("Fechar painel dividido") : t("Abrir painel dividido")}
              aria-pressed={painelAberto === "split"}
            >
              {painelAberto === "split" ? <IconLayoutSidebarRightCollapse size={18} stroke={1.6} /> : <IconLayoutSidebarRightExpand size={18} stroke={1.6} />}
            </ActionIcon>
          </Tooltip>
        )}
      </Group>
    </Group>
  );
}
