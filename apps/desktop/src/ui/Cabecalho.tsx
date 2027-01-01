import { LinkExterno } from "./LinkExterno";
import { useEffect, useMemo, useState } from "react";
import { ActionIcon, Badge, Box, Button, Group, Menu, Popover, Text, Tooltip } from "@mantine/core";
import { spotlight } from "@mantine/spotlight";
import { BlocoRepositorios, type VerificacaoDoRepo } from "./BlocoRepositorios";
import type { Repositorio } from "./repositorios";
import { estadoDoGate, type ResumoGate } from "./estado-quality-gate";
import {
  IconArrowLeft,
  IconArrowRight,
  IconCheck,
  IconChevronDown,
  IconGitBranch,
  IconGitPullRequest,
  IconKey,
  IconLayoutSidebarLeftCollapse,
  IconLayoutSidebarLeftExpand,
  IconLayoutSidebarRightCollapse,
  IconLayoutSidebarRightExpand,
  IconLock,
  IconSearch,
  IconServer,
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
import { rotuloPolitica } from "./politica-ambiente";

/** Painéis que abrem pela barra superior. Só um fica aberto por vez. */
export type PainelId = "terminal" | "workflow" | "tasks" | "git" | "thread" | "split" | "agents" | "tickets";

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
  repositorios: Repositorio[];
  reposDaConversa: Set<string>;
  onAbrirRepositorio: (path: string) => void;
  qualityResults: ResumoGate[];
  onOpenQuality: (gateId: string) => void;
  onAbrirProjeto: (projeto: ProjectInfo) => void;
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
  projetos: _projetos,
  modoChatAtivo,
  repositorios,
  reposDaConversa,
  onAbrirRepositorio,
  qualityResults,
  onOpenQuality,
  onAbrirProjeto: _onAbrirProjeto,
  painelAberto,
  onAlternarPainel,
  onAbrirAtividade: _onAbrirAtividade,
  updateVersion,
  updateUrl,
  taskCount: _taskCount,
  activeAgentCount: _activeAgentCount = 0,
}: Props) {
  const t = useT();
  // Um repositório com verificação do Quality Gate no projeto atual; o botão abre o gate dele.
  const verificacoesPorRepo = useMemo(() => {
    const porRepo: Record<string, VerificacaoDoRepo> = {};
    if (!projetoAtual) return porRepo;
    const rotulos = {
      passou: "Verificação passou", falhou: "Falhou na verificação", desatualizado: "Desatualizado",
      verificando: "Verificando o código", nao_verificado: "Não verificado",
    } as const;
    const repos = new Map<string, ResumoGate>();
    for (const g of [...qualityResults].filter((g) => g.trigger !== "fix").sort((a, b) => b.startedAt - a.startedAt)) {
      const raiz = projetoAtual.root.replace(/[\\/]$/, "");
      const dentro = g.repoPath === projetoAtual.root || g.repoPath.startsWith(raiz + "/") || g.repoPath.startsWith(raiz + "\\");
      const existente = repos.get(g.repoPath);
      if (g.projectRoot === projetoAtual.root && dentro && !/[\\/]\.agork[\\/]/.test(g.repoPath)
        && (!existente || (existente.branch !== existente.currentBranch && g.branch === g.currentBranch))) repos.set(g.repoPath, g);
    }
    for (const [caminho, g] of repos) {
      const selo = g.branch === g.currentBranch ? estadoDoGate(g) : "nao_verificado";
      const state: keyof typeof rotulos = selo in rotulos ? (selo as keyof typeof rotulos) : "nao_verificado";
      porRepo[caminho] = { gateId: g.id, state, label: t(rotulos[state]) };
    }
    return porRepo;
  }, [qualityResults, projetoAtual]);
  const [envConfig, setEnvConfig] = useState<ProjectEnvironments>({ activeId: null, environments: [] });
  const [vStatus, setVStatus] = useState<VaultStatus>("uninitialized");
  const [legacyVaultStatus, setLegacyVaultStatus] = useState<VaultStatus>("uninitialized");
  const [ssoStatus, setSsoStatus] = useState<AwsSsoStatus | null>(null);
  const [ssoLoggingIn, setSsoLoggingIn] = useState(false);
  const [ssoError, setSsoError] = useState<string | null>(null);
  const [cloudStatuses, setCloudStatuses] = useState<Record<string, CloudAuthStatus>>({});
  const [cloudLoggingInId, setCloudLoggingInId] = useState<string | null>(null);

  useEffect(() => {
    const carregar = () => {
      void vaultStatus().then(setLegacyVaultStatus).catch(() => setLegacyVaultStatus("locked"));
      if (projetoAtual) {
        void vaultStatus(projetoAtual.root).then(setVStatus).catch(() => setVStatus("locked"));
      } else {
        setVStatus("uninitialized");
      }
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
  const vaultReferences = activeEnv
    ? [
        ...Object.values(activeEnv.secretBindings),
        ...(activeEnv.cloudAccounts ?? []).flatMap((account) => Object.values(account.secretBindings ?? {})),
      ]
    : [];
  const needsVaultUnlock = vaultReferences.some((reference) =>
    reference.startsWith("project:") ? vStatus !== "unlocked" : legacyVaultStatus !== "unlocked",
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
      pl={0}
      pr="md"
      align="center"
      gap="sm"
      wrap="nowrap"
      justify="space-between"
      data-tauri-drag-region
      className="agork-top-header"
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
              <ActionIcon className="nav-history-btn" variant="subtle" color="gray" size="sm" disabled={!podeVoltar} onClick={onVoltar} aria-label={t("Voltar")}>
                <IconArrowLeft size={16} />
              </ActionIcon>
            </Tooltip>
            <Tooltip label={t("Avançar")} position="bottom">
              <ActionIcon className="nav-history-btn" variant="subtle" color="gray" size="sm" disabled={!podeAvancar} onClick={onAvancar} aria-label={t("Avançar")}>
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
            {projetoAtual && repositorios.length > 0 && (
              <Popover position="bottom-end" shadow="md" withinPortal width={340}>
                <Popover.Target>
                  <Button
                    variant="default"
                    color="gray"
                    size="compact-xs"
                    radius="xl"
                    leftSection={<IconGitPullRequest size={13} stroke={1.8} />}
                    aria-label={t("Repositórios e pull requests")}
                  >
                    {repositorios.length}
                  </Button>
                </Popover.Target>
                <Popover.Dropdown p="xs">
                  <BlocoRepositorios
                    key={projetoAtual.root}
                    repos={repositorios}
                    daConversa={reposDaConversa}
                    onAbrir={onAbrirRepositorio}
                    verificacoes={verificacoesPorRepo}
                    onVerificar={onOpenQuality}
                  />
                </Popover.Dropdown>
              </Popover>
            )}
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
                        ? t("Ambiente usa segredos do Vault (cofre trancado)")
                        : activeEnv
                          ? t("Ambiente ativo: {name} ({safetyPolicy})", { name: activeEnv.name, safetyPolicy: t(rotuloPolitica(activeEnv.safetyPolicy)) })
                          : t("Selecionar ambiente do projeto")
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
                      aria-label={t("Ambiente ativo")}
                    >
                      {activeEnv ? activeEnv.name : t("Ambiente")}
                    </Button>
                  </Tooltip>
                </Menu.Target>
                <Menu.Dropdown>
                  <Menu.Label>{t("Ambientes do projeto")}</Menu.Label>
                  {envConfig.environments.length === 0 ? (
                    <Menu.Item disabled>{t("Nenhum ambiente configurado")}</Menu.Item>
                  ) : (
                    <>
                      {envConfig.environments.map((env) => {
                        const isSelected = env.id === envConfig.activeId;
                        return (
                          <Menu.Item
                            key={env.id}
                            leftSection={isSelected ? <IconCheck size={14} /> : <Badge size="xs" circle color={env.color} />}
                            rightSection={<Text size="xs" c="dimmed">{t(rotuloPolitica(env.safetyPolicy))}</Text>}
                            onClick={() => void trocarAmbiente(isSelected ? null : env.id)}
                          >
                            {env.name}
                          </Menu.Item>
                        );
                      })}
                      {activeEnv && (
                        <Menu.Item color="gray" onClick={() => void trocarAmbiente(null)}>
                          {t("Desativar ambiente")}
                        </Menu.Item>
                      )}
                    </>
                  )}
                  <Menu.Divider />
                  {activeCloudSsoAccounts.length > 0 ? (
                    <>
                      <Menu.Label>{t("Contas SSO")}</Menu.Label>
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
                              ? t("Autenticando {label} ({label2})...", { label: meta.label, label2: acc.label })
                              : st?.active
                                ? t("{label} ativo ({label2}) — renovar", { label: meta.label, label2: acc.label })
                                : t("Login SSO {label} ({label2})", { label: meta.label, label2: acc.label })}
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
                          ? t("Autenticando AWS SSO ({awsProfile})...", { awsProfile: activeEnv.awsProfile })
                          : ssoStatus?.active
                            ? t("AWS SSO ativo ({awsProfile}) — renovar", { awsProfile: activeEnv.awsProfile })
                            : t("Login AWS SSO ({awsProfile})", { awsProfile: activeEnv.awsProfile })}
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
                    {needsVaultUnlock ? t("Destrancar Vault / Gerenciar") : t("Gerenciar Vault & Ambientes")}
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
          <LinkExterno url={updateUrl}>
            {t("Update available: {version}", { version: updateVersion })}
          </LinkExterno>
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
