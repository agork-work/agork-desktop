import { LinkExterno } from "./LinkExterno";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ActionIcon,
  Alert,
  Badge,
  Box,
  Button,
  Card,
  Center,
  Code,
  Group,
  Loader,
  Modal,
  ScrollArea,
  SegmentedControl,
  SimpleGrid,
  Stack,
  Text,
  TextInput,
  Tooltip,
} from "@mantine/core";
import {
  IconAlertTriangle,
  IconCheck,
  IconDownload,
  IconEdit,
  IconExternalLink,
  IconPlus,
  IconRefresh,
  IconSearch,
  IconShieldCheck,
  IconShieldExclamation,
  IconPackage,
  IconStar,
  IconTrash,
  IconUser,
  IconX,
} from "@tabler/icons-react";
import {
  escanearSkillsInstaladas,
  excluirSkill,
  instalarSkillMarketplace,
  listarMarketplaceSkills,
  type MarketplaceSkill,
  type SkillInfo,
  type SkillSecurityReport,
} from "../api/skills";
import { SkillEditorWorkspace, type SkillSelection } from "./SkillEditorWorkspace";
import { useT, useTextoDoErro } from "./i18n";
import { DefaultSkillsPanel } from "./DefaultSkillsPanel";

interface Props {
  installedSkills: SkillInfo[];
  editingSkill: SkillSelection | null;
  onEditSkill: (skill: SkillSelection | null) => void;
  onOpenNewSkillModal: () => void;
}

type ActiveTab = "default" | "explore" | "installed" | "system";
type RegistryFilter = "all" | "skills.sh" | "clawhub.ai";

function formatCompactNumber(value: number): string {
  if (value >= 1_000_000) return `${(value / 1_000_000).toFixed(1)}M`;
  if (value >= 1_000) return `${(value / 1_000).toFixed(1)}k`;
  return String(value);
}

function normalizeSkillKey(value: string): string {
  return value
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

function extractFolderFromSkillPath(path?: string | null): string | null {
  if (!path) return null;
  const parts = path.replace(/\\/g, "/").split("/").filter(Boolean);
  if (parts.length >= 2 && parts[parts.length - 1].toLowerCase() === "skill.md") {
    return parts[parts.length - 2];
  }
  return parts[parts.length - 1] ?? null;
}

/** Gravidade e tipo do achado, como o verificador em Rust os devolve. */
const rotuloAchado: Record<string, string> = {
  critical: "Crítico", high: "Alto", medium: "Médio", low: "Baixo",
  download: "Download", credential: "Credencial", execution: "Execução",
  "prompt-injection": "Injeção de instruções", destructive: "Ação destrutiva",
};

export function SkillsMarketplaceWorkspace({
  installedSkills,
  editingSkill,
  onEditSkill,
  onOpenNewSkillModal,
}: Props) {
  const t = useT();
  const textoDoErro = useTextoDoErro();

  const [activeTab, setActiveTab] = useState<ActiveTab>("default");
  const [registry, setRegistry] = useState<RegistryFilter>("all");
  const [searchInput, setSearchInput] = useState("");
  const [submittedQuery, setSubmittedQuery] = useState("");
  const [installedFilter, setInstalledFilter] = useState("");

  const [marketplaceItems, setMarketplaceItems] = useState<MarketplaceSkill[]>([]);
  const [failedSources, setFailedSources] = useState<string[]>([]);
  const marketplaceRequest = useRef(0);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [installSuccess, setInstallSuccess] = useState<{ name: string; path: string } | null>(null);
  const [installingIds, setInstallingIds] = useState<Set<string>>(() => new Set());
  const [recentlyInstalledById, setRecentlyInstalledById] = useState<Record<string, SkillInfo>>({});
  const [deleteTarget, setDeleteTarget] = useState<{ name: string; path: string } | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [securityByPath, setSecurityByPath] = useState<Record<string, SkillSecurityReport>>({});
  const [scanningSecurity, setScanningSecurity] = useState(false);
  const [selectedReport, setSelectedReport] = useState<SkillSecurityReport | null>(null);

  const runSecurityScan = useCallback(async () => {
    setScanningSecurity(true);
    try {
      const reports = await escanearSkillsInstaladas();
      const map: Record<string, SkillSecurityReport> = {};
      for (const report of reports) {
        map[report.path] = report;
      }
      setSecurityByPath(map);
    } catch {
      // mantém estado anterior caso ocorra erro transitório
    } finally {
      setScanningSecurity(false);
    }
  }, []);

  useEffect(() => {
    void runSecurityScan();
  }, [installedSkills, runSecurityScan]);

  const riskyCount = useMemo(
    () => Object.values(securityByPath).filter((r) => r.status === "danger" || r.status === "warning").length,
    [securityByPath],
  );

  const installedByName = useMemo(() => {
    const map = new Map<string, SkillInfo>();
    const register = (key: string | null | undefined, skill: SkillInfo) => {
      if (!key) return;
      const lower = key.trim().toLowerCase();
      if (lower && !map.has(lower)) map.set(lower, skill);
      const normalized = normalizeSkillKey(key);
      if (normalized && !map.has(normalized)) map.set(normalized, skill);
    };
    for (const skill of installedSkills) {
      register(skill.name, skill);
      register(extractFolderFromSkillPath(skill.path), skill);
    }
    return map;
  }, [installedSkills]);

  const loadMarketplace = useCallback(async (src: RegistryFilter, q: string) => {
    const request = ++marketplaceRequest.current;
    setLoading(true);
    setError(null);
    setFailedSources([]);
    try {
      const report = await listarMarketplaceSkills(src, q);
      if (request !== marketplaceRequest.current) return;
      const items = report.items;
      setFailedSources(report.failedSources);
      const sorted = [...items].sort((a, b) => {
        const starsDiff = (b.githubStars ?? -1) - (a.githubStars ?? -1);
        if (starsDiff !== 0) return starsDiff;
        return (b.installs ?? 0) - (a.installs ?? 0);
      });
      setMarketplaceItems(sorted);
    } catch (failure) {
      if (request === marketplaceRequest.current) setError(textoDoErro(failure));
    } finally {
      if (request === marketplaceRequest.current) setLoading(false);
    }
  }, [textoDoErro]);

  useEffect(() => {
    void loadMarketplace(registry, submittedQuery);
  }, [registry, submittedQuery, loadMarketplace]);

  const handleSearchSubmit = (event: React.FormEvent) => {
    event.preventDefault();
    setSubmittedQuery(searchInput.trim());
  };

  const handleClearSearch = () => {
    setSearchInput("");
    setSubmittedQuery("");
  };

  const handleInstall = async (item: MarketplaceSkill) => {
    setInstallingIds((prev) => {
      const next = new Set(prev);
      next.add(item.id);
      return next;
    });
    setError(null);
    setInstallSuccess(null);
    try {
      const installedFile = await instalarSkillMarketplace(item);
      setRecentlyInstalledById((prev) => ({
        ...prev,
        [item.id]: {
          name: installedFile.name,
          description: installedFile.description,
          source: "global",
          path: installedFile.path,
        },
      }));
      setInstallSuccess({ name: installedFile.name, path: installedFile.path });
      window.dispatchEvent(new Event("agork:skills-updated"));
    } catch (failure) {
      setError(textoDoErro(failure));
    } finally {
      setInstallingIds((prev) => {
        const next = new Set(prev);
        next.delete(item.id);
        return next;
      });
    }
  };

  const confirmDelete = async () => {
    if (!deleteTarget) return;
    setDeleting(true);
    setError(null);
    try {
      await excluirSkill(deleteTarget.path);
      if (editingSkill?.path === deleteTarget.path) {
        onEditSkill(null);
      }
      setRecentlyInstalledById((prev) => {
        const next: Record<string, SkillInfo> = {};
        for (const [key, val] of Object.entries(prev)) {
          if (val.path !== deleteTarget.path) next[key] = val;
        }
        return next;
      });
      if (installSuccess?.path === deleteTarget.path) {
        setInstallSuccess(null);
      }
      window.dispatchEvent(new Event("agork:skills-updated"));
      setDeleteTarget(null);
    } catch (failure) {
      setError(textoDoErro(failure));
    } finally {
      setDeleting(false);
    }
  };

  const filteredInstalled = useMemo(() => {
    const q = installedFilter.trim().toLowerCase();
    if (!q) return installedSkills;
    return installedSkills.filter(
      (s) => s.name.toLowerCase().includes(q) || s.description.toLowerCase().includes(q),
    );
  }, [installedSkills, installedFilter]);

  if (editingSkill) {
    return (
      <SkillEditorWorkspace
        key={editingSkill.path}
        initialSkill={editingSkill}
        onClose={() => onEditSkill(null)}
      />
    );
  }

  return (
    <Box className="chat-central" style={{ flex: 1, minHeight: 0, display: "flex", flexDirection: "column" }}>
      <Box
        className="agork-top-header" data-tauri-drag-region
        px="lg"
        py="md"
        style={{
          borderBottom: "1px solid var(--mantine-color-default-border)",
          flexShrink: 0,
        }}
      >
        <Group justify="space-between" align="center" wrap="wrap" gap="sm">
          <Group gap="sm" align="center">
            <IconPackage size={20} stroke={1.5} />
            <Box>
              <Text fw={600} size="md" lh={1.2}>
                {t("Modules")}
              </Text>
              <Text size="xs" c="dimmed">
                {t("Default skills, other portals and system modules")}
              </Text>
            </Box>
          </Group>

          <Group gap="sm">
            <SegmentedControl
              size="xs"
              value={activeTab}
              onChange={(val) => setActiveTab(val as ActiveTab)}
              data={[
                { label: t("Default skills"), value: "default" },
                { label: t("Other portals"), value: "explore" },
                { label: `${t("Instaladas")} (${installedSkills.length})`, value: "installed" },
                { label: t("System modules"), value: "system" },
              ]}
            />
            <Button
              size="xs"
              variant="light"
              leftSection={<IconPlus size={14} />}
              onClick={onOpenNewSkillModal}
            >
              {t("Nova skill")}
            </Button>
          </Group>
        </Group>
      </Box>

      {error && (
        <Alert
          color="red"
          variant="light"
          withCloseButton
          onClose={() => setError(null)}
          mx="lg"
          mt="sm"
        >
          {error}
        </Alert>
      )}
      {activeTab === "explore" && failedSources.length > 0 && (
        <Alert color="yellow" variant="light" mx="lg" mt="sm">
          {t("Não foi possível consultar as fontes: {sources}. Os resultados disponíveis podem estar incompletos.", { sources: failedSources.join(", ") })}
        </Alert>
      )}

      {installSuccess && (
        <Alert
          color="green"
          variant="light"
          icon={<IconCheck size={16} />}
          withCloseButton
          onClose={() => setInstallSuccess(null)}
          mx="lg"
          mt="sm"
        >
          <Group justify="space-between" align="center" gap="sm" wrap="wrap">
            <Text size="sm">
              {t("Skill instalada:")} <strong>{installSuccess.name}</strong>
            </Text>
            <Button
              size="xs"
              variant="light"
              color="green"
              leftSection={<IconEdit size={13} />}
              onClick={() => onEditSkill(installSuccess)}
            >
              {t("Abrir skill")}
            </Button>
          </Group>
        </Alert>
      )}

      {activeTab === "default" ? (
        <DefaultSkillsPanel />
      ) : activeTab === "system" ? (
        <Center style={{ flex: 1 }}>
          <Text size="sm" c="dimmed">{t("System modules will be installed and configured here in a future release.")}</Text>
        </Center>
      ) : activeTab === "explore" ? (
        <Box style={{ flex: 1, minHeight: 0, display: "flex", flexDirection: "column" }}>
          <Box px="lg" py="sm" style={{ flexShrink: 0 }}>
            <form onSubmit={handleSearchSubmit}>
              <Group gap="sm" wrap="wrap">
                <TextInput
                  style={{ flex: 1, minWidth: 240 }}
                  size="sm"
                  placeholder={t("Pesquisar skills em skills.sh e clawhub.ai...")}
                  leftSection={<IconSearch size={15} />}
                  rightSection={
                    searchInput ? (
                      <ActionIcon
                        size="xs"
                        variant="subtle"
                        color="gray"
                        onClick={handleClearSearch}
                        aria-label={t("Limpar busca")}
                      >
                        <IconX size={13} />
                      </ActionIcon>
                    ) : null
                  }
                  value={searchInput}
                  onChange={(e) => setSearchInput(e.currentTarget.value)}
                />
                <Button type="submit" size="sm" loading={loading}>
                  {t("Pesquisar")}
                </Button>
                <SegmentedControl
                  size="xs"
                  value={registry}
                  onChange={(val) => setRegistry(val as RegistryFilter)}
                  data={[
                    { label: t("Todos"), value: "all" },
                    { label: "skills.sh", value: "skills.sh" },
                    { label: "clawhub.ai", value: "clawhub.ai" },
                  ]}
                />
                <Tooltip label={t("Atualizar")}>
                  <ActionIcon
                    size="md"
                    variant="subtle"
                    onClick={() => void loadMarketplace(registry, submittedQuery)}
                    disabled={loading}
                    aria-label={t("Atualizar")}
                  >
                    <IconRefresh size={16} />
                  </ActionIcon>
                </Tooltip>
              </Group>
            </form>

            <Group justify="space-between" mt="xs">
              <Text size="xs" c="dimmed" fw={500}>
                {submittedQuery
                  ? `${t("Resultados para")} "${submittedQuery}" (${marketplaceItems.length})`
                  : t("Top 10 skills mais populares")}
              </Text>
            </Group>
          </Box>

          <ScrollArea style={{ flex: 1 }} px="lg" pb="lg">
            {loading && marketplaceItems.length === 0 ? (
              <Center py="xl">
                <Stack align="center" gap="xs">
                  <Loader size="sm" />
                  <Text size="xs" c="dimmed">
                    {t("Carregando skills do marketplace...")}
                  </Text>
                </Stack>
              </Center>
            ) : marketplaceItems.length === 0 ? (
              <Center py="xl">
                <Text size="sm" c="dimmed">
                  {t("Nenhuma skill encontrada.")}
                </Text>
              </Center>
            ) : (
              <SimpleGrid cols={{ base: 1, md: 2 }} spacing="sm">
                {marketplaceItems.map((item, index) => {
                  const installed =
                    recentlyInstalledById[item.id] ??
                    installedByName.get(item.slug.toLowerCase()) ??
                    installedByName.get(normalizeSkillKey(item.slug)) ??
                    installedByName.get(item.name.toLowerCase()) ??
                    installedByName.get(normalizeSkillKey(item.name));
                  const isInstalling = installingIds.has(item.id);

                  return (
                    <Card key={item.id} withBorder radius="md" p="md">
                      <Stack gap="xs" h="100%" justify="space-between">
                        <Box>
                          <Group justify="space-between" align="flex-start" gap="xs" wrap="nowrap">
                            <Group gap="xs" wrap="nowrap" style={{ minWidth: 0 }}>
                              {!submittedQuery && (
                                <Badge size="xs" variant="light" color="gray">
                                  #{index + 1}
                                </Badge>
                              )}
                              <Text fw={600} size="sm" truncate>
                                {item.name}
                              </Text>
                            </Group>
                            <Group gap={4} wrap="nowrap" style={{ flexShrink: 0 }}>
                              {item.official && (
                                <Badge size="xs" variant="light" color="teal">
                                  {t("Official")}
                                </Badge>
                              )}
                              <Badge
                                size="xs"
                                variant="light"
                                color={item.registry === "skills.sh" ? "blue" : "violet"}
                              >
                                {item.registry}
                              </Badge>
                            </Group>
                          </Group>

                          <Text size="xs" c="dimmed" mt={6} lineClamp={2}>
                            {item.description || item.repo || item.slug}
                          </Text>
                        </Box>

                        <Stack gap="xs">
                          <Group gap="md" wrap="wrap">
                            <Group gap={4}>
                              <IconUser size={13} color="var(--mantine-color-dimmed)" />
                              <Text size="xs" c="dimmed">
                                {item.developer}
                              </Text>
                            </Group>
                            <Group gap={4}>
                              <IconDownload size={13} color="var(--mantine-color-dimmed)" />
                              <Text size="xs" c="dimmed">
                                {formatCompactNumber(item.installs)}
                              </Text>
                            </Group>
                            {typeof item.githubStars === "number" && (
                              <Group gap={4}>
                                <IconStar size={13} color="var(--mantine-color-yellow-6)" />
                                <Text size="xs" c="dimmed">
                                  {formatCompactNumber(item.githubStars)}
                                </Text>
                              </Group>
                            )}
                            <LinkExterno url={item.url} ariaLabel={t("Abrir página de {name}", { name: item.name })}>
                              <IconExternalLink size={12} />
                            </LinkExterno>
                          </Group>

                          <Group justify="flex-end" gap="xs">
                            {installed ? (
                              <>
                                <Badge
                                  size="sm"
                                  variant="light"
                                  color="green"
                                  leftSection={<IconCheck size={12} />}
                                >
                                  {t("Instalada")}
                                </Badge>
                                {installed.path && (
                                  <>
                                    <Button
                                      size="xs"
                                      variant="light"
                                      leftSection={<IconEdit size={13} />}
                                      onClick={() =>
                                        onEditSkill({ path: installed.path!, name: installed.name })
                                      }
                                    >
                                      {t("Editar")}
                                    </Button>
                                    <Tooltip label={t("Excluir")}>
                                      <ActionIcon
                                        size="sm"
                                        variant="subtle"
                                        color="red"
                                        onClick={() =>
                                          setDeleteTarget({
                                            name: installed.name,
                                            path: installed.path!,
                                          })
                                        }
                                        aria-label={t("Excluir")}
                                      >
                                        <IconTrash size={14} />
                                      </ActionIcon>
                                    </Tooltip>
                                  </>
                                )}
                              </>
                            ) : (
                              <Button
                                size="xs"
                                variant="filled"
                                leftSection={<IconDownload size={13} />}
                                loading={isInstalling}
                                onClick={() => void handleInstall(item)}
                              >
                                {isInstalling ? t("Instalando…") : t("Instalar")}
                              </Button>
                            )}
                          </Group>
                        </Stack>
                      </Stack>
                    </Card>
                  );
                })}
              </SimpleGrid>
            )}
          </ScrollArea>
        </Box>
      ) : (
        <Box style={{ flex: 1, minHeight: 0, display: "flex", flexDirection: "column" }}>
          <Box px="lg" py="sm" style={{ flexShrink: 0 }}>
            <Group gap="sm">
              <TextInput
                style={{ flex: 1 }}
                size="sm"
                placeholder={t("Filtrar skills instaladas...")}
                leftSection={<IconSearch size={15} />}
                value={installedFilter}
                onChange={(e) => setInstalledFilter(e.currentTarget.value)}
              />
              <Button
                size="sm"
                variant="light"
                leftSection={<IconShieldCheck size={15} />}
                loading={scanningSecurity}
                onClick={() => void runSecurityScan()}
              >
                {t("Reverificar segurança")}
              </Button>
            </Group>
            {riskyCount > 0 && (
              <Alert
                color="orange"
                variant="light"
                icon={<IconAlertTriangle size={16} />}
                mt="sm"
                py="xs"
              >
                <Text size="xs">
                  {riskyCount === 1
                    ? t("1 skill instalada apresentou alertas de segurança (comandos de download, execução ou acesso a credenciais). Clique no selo para inspecionar.")
                    : `${riskyCount} ${t("skills instaladas apresentaram alertas de segurança. Clique no selo de cada skill para inspecionar.")}`}
                </Text>
              </Alert>
            )}
          </Box>

          <ScrollArea style={{ flex: 1 }} px="lg" pb="lg">
            {filteredInstalled.length === 0 ? (
              <Center py="xl">
                <Stack align="center" gap="xs">
                  <Text size="sm" c="dimmed">
                    {installedSkills.length === 0
                      ? t("Nenhuma skill instalada ainda.")
                      : t("Nenhuma skill corresponde ao filtro.")}
                  </Text>
                  {installedSkills.length === 0 && (
                    <Button size="xs" variant="light" onClick={() => setActiveTab("explore")}>
                      {t("Explorar marketplace")}
                    </Button>
                  )}
                </Stack>
              </Center>
            ) : (
              <SimpleGrid cols={{ base: 1, md: 2 }} spacing="sm">
                {filteredInstalled.map((skill) => {
                  const report = skill.path ? securityByPath[skill.path] : undefined;
                  return (
                    <Card key={skill.path ?? skill.name} withBorder radius="md" p="md">
                      <Stack gap="xs" h="100%" justify="space-between">
                        <Box>
                          <Group justify="space-between" align="center" gap="xs" wrap="nowrap">
                            <Text fw={600} size="sm" truncate>
                              {skill.name}
                            </Text>
                            <Group gap={4} wrap="nowrap" style={{ flexShrink: 0 }}>
                              {report && (
                                <Tooltip label={t("Ver relatório de segurança")}>
                                  <Badge
                                    size="xs"
                                    variant="light"
                                    color={
                                      report.status === "danger"
                                        ? "red"
                                        : report.status === "warning"
                                          ? "yellow"
                                          : "green"
                                    }
                                    leftSection={
                                      report.status === "danger" ? (
                                        <IconAlertTriangle size={11} />
                                      ) : report.status === "warning" ? (
                                        <IconShieldExclamation size={11} />
                                      ) : (
                                        <IconShieldCheck size={11} />
                                      )
                                    }
                                    style={{ cursor: "pointer" }}
                                    onClick={() => setSelectedReport(report)}
                                  >
                                    {report.status === "danger"
                                      ? `${t("Risco")} (${report.findings.length})`
                                      : report.status === "warning"
                                        ? `${t("Atenção")} (${report.findings.length})`
                                        : t("Segura")}
                                  </Badge>
                                </Tooltip>
                              )}
                              <Badge size="xs" variant="light" color="gray">
                                {skill.source}
                              </Badge>
                            </Group>
                          </Group>
                          <Text size="xs" c="dimmed" mt={4} lineClamp={2}>
                            {skill.description}
                          </Text>
                        </Box>

                        <Group justify="flex-end" gap="xs">
                          {skill.path && (
                            <>
                              {report && report.findings.length > 0 && (
                                <Button
                                  size="xs"
                                  variant="light"
                                  color={report.status === "danger" ? "red" : "yellow"}
                                  leftSection={<IconShieldExclamation size={13} />}
                                  onClick={() => setSelectedReport(report)}
                                >
                                  {t("Alertas")}
                                </Button>
                              )}
                              <Button
                                size="xs"
                                variant="light"
                                leftSection={<IconEdit size={13} />}
                                onClick={() =>
                                  onEditSkill({ path: skill.path!, name: skill.name })
                                }
                              >
                                {t("Editar")}
                              </Button>
                              <Button
                                size="xs"
                                variant="subtle"
                                color="red"
                                leftSection={<IconTrash size={13} />}
                                onClick={() =>
                                  setDeleteTarget({ name: skill.name, path: skill.path! })
                                }
                              >
                                {t("Excluir")}
                              </Button>
                            </>
                          )}
                        </Group>
                      </Stack>
                    </Card>
                  );
                })}
              </SimpleGrid>
            )}
          </ScrollArea>
        </Box>
      )}

      <Modal
        opened={selectedReport !== null}
        onClose={() => setSelectedReport(null)}
        title={
          selectedReport
            ? `${t("Relatório de segurança")} — ${selectedReport.name}`
            : t("Relatório de segurança")
        }
        centered
        size="lg"
      >
        {selectedReport && (
          <Stack gap="sm">
            <Group justify="space-between" align="center">
              <Badge
                color={
                  selectedReport.status === "danger"
                    ? "red"
                    : selectedReport.status === "warning"
                      ? "yellow"
                      : "green"
                }
                variant="light"
              >
                {selectedReport.status === "danger"
                  ? t("Risco detectado")
                  : selectedReport.status === "warning"
                    ? t("Atenção recomendada")
                    : t("Nenhuma vulnerabilidade encontrada")}
              </Badge>
              <Text size="xs" c="dimmed">
                {selectedReport.filesScanned} {t("arquivo(s) analisado(s)")}
              </Text>
            </Group>

            {selectedReport.findings.length === 0 ? (
              <Alert color="green" variant="light" icon={<IconShieldCheck size={16} />}>
                <Text size="xs">
                  {t("Nenhum comando suspeito de download remoto, execução ofuscada ou captura de credenciais foi encontrado nesta skill.")}
                </Text>
              </Alert>
            ) : (
              <ScrollArea.Autosize mah={360}>
                <Stack gap="xs">
                  {selectedReport.findings.map((finding, idx) => (
                    <Card key={`${finding.file}:${finding.line}:${idx}`} withBorder p="xs" radius="sm">
                      <Stack gap={4}>
                        <Group justify="space-between" gap="xs">
                          <Group gap="xs">
                            <Badge
                              size="xs"
                              variant="light"
                              color={
                                finding.severity === "critical"
                                  ? "red"
                                  : finding.severity === "high"
                                    ? "orange"
                                    : "yellow"
                              }
                            >
                              {t(rotuloAchado[finding.severity] ?? finding.severity)}
                            </Badge>
                            <Badge size="xs" variant="outline" color="gray">
                              {t(rotuloAchado[finding.category] ?? finding.category)}
                            </Badge>
                          </Group>
                          <Text size="xs" c="dimmed">
                            {finding.file}:{finding.line}
                          </Text>
                        </Group>
                        <Text size="xs" fw={500}>
                          {finding.title}
                        </Text>
                        <Code block style={{ fontSize: 11, whiteSpace: "pre-wrap" }}>
                          {finding.snippet}
                        </Code>
                      </Stack>
                    </Card>
                  ))}
                </Stack>
              </ScrollArea.Autosize>
            )}

            <Group justify="flex-end" gap="xs" mt="xs">
              <Button
                size="xs"
                variant="light"
                leftSection={<IconEdit size={13} />}
                onClick={() => {
                  const target = selectedReport;
                  setSelectedReport(null);
                  onEditSkill({ path: target.path, name: target.name });
                }}
              >
                {t("Editar skill")}
              </Button>
              <Button
                size="xs"
                variant="light"
                color="red"
                leftSection={<IconTrash size={13} />}
                onClick={() => {
                  const target = selectedReport;
                  setSelectedReport(null);
                  setDeleteTarget({ name: target.name, path: target.path });
                }}
              >
                {t("Excluir skill")}
              </Button>
              <Button size="xs" variant="subtle" onClick={() => setSelectedReport(null)}>
                {t("Fechar")}
              </Button>
            </Group>
          </Stack>
        )}
      </Modal>

      <Modal
        opened={deleteTarget !== null}
        onClose={() => !deleting && setDeleteTarget(null)}
        title={t("Excluir skill")}
        centered
        size="sm"
      >
        <Stack gap="md">
          <Text size="sm">
            {t("Tem certeza que deseja excluir a skill")} <b>{deleteTarget?.name}</b>?
          </Text>
          <Group justify="flex-end" gap="xs">
            <Button variant="subtle" onClick={() => setDeleteTarget(null)} disabled={deleting}>
              {t("Cancelar")}
            </Button>
            <Button color="red" loading={deleting} onClick={() => void confirmDelete()}>
              {t("Excluir")}
            </Button>
          </Group>
        </Stack>
      </Modal>
    </Box>
  );
}
