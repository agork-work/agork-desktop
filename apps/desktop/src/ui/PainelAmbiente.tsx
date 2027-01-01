import { useEffect, useMemo, useState, type ReactNode } from "react";
import { Alert, Badge, Box, Button, Group, Menu, ScrollArea, Stack, Text, UnstyledButton } from "@mantine/core";
import { IconBrandGithub, IconCheck, IconCloud, IconLock, IconPlug, IconSelector, IconTicket } from "@tabler/icons-react";
import { statusGitHubApp, type GitHubAppStatus } from "../api/git";
import { listarMcpServers } from "../api/settings";
import type { McpServerConfig } from "../api/types";
import {
  awsSsoLogin, awsSsoStatus, cloudSsoLogin, cloudSsoStatus, getProjectEnvironments, setActiveEnvironment, vaultStatus,
  type CloudAccount, type EnvironmentProfile, type ProjectEnvironments,
} from "../api/vault";
import { BlocoRepositorios } from "./BlocoRepositorios";
import { providerMeta } from "./CloudAccountsEditor";
import { useT, useTextoDoErro } from "./i18n";
import { rotuloPolitica } from "./politica-ambiente";
import type { Repositorio } from "./repositorios";
import { valorVisivel } from "./revisao";

interface Props {
  projectRoot: string;
  repositorios: Repositorio[];
  reposDaConversa: Set<string>;
  onAbrirRepositorio: (path: string) => void;
  jira: { conectado: boolean; tickets: unknown[] };
  onAbrirTickets: () => void;
  onAbrirModulos: () => void;
}

const abrirConfiguracao = (secao: "vault" | "mcp") => window.dispatchEvent(new Event(`agork:settings-${secao}`));

export function PainelAmbiente({ projectRoot, repositorios, reposDaConversa, onAbrirRepositorio, jira, onAbrirTickets, onAbrirModulos }: Props) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const [config, setConfig] = useState<ProjectEnvironments | null>(null);
  const [trancado, setTrancado] = useState(false);
  const [github, setGithub] = useState<GitHubAppStatus | null>(null);
  const [mcps, setMcps] = useState<McpServerConfig[]>([]);
  const [erro, setErro] = useState<string | null>(null);

  useEffect(() => {
    let vivo = true;
    const carregar = () => {
      void getProjectEnvironments(projectRoot).then((valor) => { if (vivo) setConfig(valor); })
        .catch((e) => { if (vivo) setErro(textoDoErro(e)); });
      void listarMcpServers().then((lista) => {
        if (vivo) setMcps(lista.filter((item) => item.enabledGlobally || item.projectRoots.includes(projectRoot)));
      }).catch(() => {});
      void statusGitHubApp(projectRoot).then((valor) => { if (vivo) setGithub(valor); }).catch(() => { if (vivo) setGithub(null); });
    };
    carregar();
    window.addEventListener("agork:environments-changed", carregar);
    window.addEventListener("agork:agents-updated", carregar);
    return () => {
      vivo = false;
      window.removeEventListener("agork:environments-changed", carregar);
      window.removeEventListener("agork:agents-updated", carregar);
    };
  }, [projectRoot, textoDoErro]);

  const ativo = config?.environments.find((item) => item.id === config.activeId) ?? null;
  useEffect(() => {
    let vivo = true;
    const referencias = ativo ? [...Object.values(ativo.secretBindings), ...(ativo.cloudAccounts ?? []).flatMap((conta) => Object.values(conta.secretBindings ?? {}))] : [];
    const doProjeto = referencias.some((item) => item.startsWith("project:"));
    const geral = referencias.some((item) => !item.startsWith("project:"));
    void Promise.all([doProjeto ? vaultStatus(projectRoot) : "unlocked", geral ? vaultStatus() : "unlocked"])
      .then((estados) => { if (vivo) setTrancado(estados.some((estado) => estado !== "unlocked")); })
      .catch(() => { if (vivo) setTrancado(true); });
    return () => { vivo = false; };
  }, [ativo, projectRoot]);

  const trocar = (id: string | null) => void setActiveEnvironment(id, projectRoot).then((valor) => {
    setConfig(valor);
    setErro(null);
    window.dispatchEvent(new Event("agork:environments-changed"));
  }).catch((e) => setErro(textoDoErro(e)));

  return (
    <ScrollArea h="100%" type="auto" styles={{ content: { display: "block", minWidth: 0 } }}>
      <Stack gap="lg" p="sm">
        {erro && <Alert color="red" variant="light" p="xs" withCloseButton onClose={() => setErro(null)}>{erro}</Alert>}
        <Stack gap={6}>
          {config && config.environments.length > 0 ? (
            <Menu position="bottom-start" width="target" withinPortal>
              <Menu.Target>
                <UnstyledButton className="ambiente-seletor" aria-label={t("Selecionar ambiente do projeto")}>
                  <Badge size="xs" circle color={ativo?.color ?? "gray"} />
                  <Box style={{ flex: 1, minWidth: 0 }}>
                    <Text size="sm" fw={600} truncate>{ativo?.name ?? t("Nenhum ambiente ativo")}</Text>
                    {ativo && <Text size="xs" c="dimmed" truncate>{t(rotuloPolitica(ativo.safetyPolicy))}</Text>}
                  </Box>
                  <IconSelector size={15} />
                </UnstyledButton>
              </Menu.Target>
              <Menu.Dropdown>
                {config.environments.map((item) => (
                  <Menu.Item key={item.id} leftSection={item.id === config.activeId ? <IconCheck size={14} /> : <Badge size="xs" circle color={item.color} />}
                    onClick={() => { if (item.id !== config.activeId) trocar(item.id); }}>{item.name}</Menu.Item>
                ))}
                {ativo && <><Menu.Divider /><Menu.Item onClick={() => trocar(null)}>{t("Desativar ambiente")}</Menu.Item></>}
              </Menu.Dropdown>
            </Menu>
          ) : config && (
            <Group justify="space-between" wrap="nowrap">
              <Text size="sm" c="dimmed">{t("Nenhum ambiente configurado")}</Text>
              <Button size="compact-xs" variant="light" onClick={() => abrirConfiguracao("vault")}>{t("Configurar")}</Button>
            </Group>
          )}
          {trancado && (
            <Linha icone={<IconLock size={16} color="var(--mantine-color-orange-6)" />} nome={t("Cofre trancado")}>
              <Button size="compact-xs" variant="subtle" onClick={() => abrirConfiguracao("vault")}>{t("Destrancar")}</Button>
            </Linha>
          )}
          {ativo?.cloudAccounts?.map((conta) => <ContaDeNuvem key={`${ativo.id}:${conta.id}`} conta={conta} />)}
          {ativo?.awsProfile && <PerfilAws key={ativo.awsProfile} perfil={ativo.awsProfile} />}
        </Stack>
        {ativo && <Variaveis ambiente={ativo} />}
        {repositorios.length > 0 && <Box mx={-8}><BlocoRepositorios repos={repositorios} daConversa={reposDaConversa} onAbrir={onAbrirRepositorio} /></Box>}
        <Secao titulo={t("Integrações")} acao={<Button size="compact-xs" variant="subtle" onClick={onAbrirModulos}>{t("Gerenciar")}</Button>}>
          <Linha icone={<IconBrandGithub size={16} />} nome="GitHub">
            <Text size="xs" c={github?.errorKind === "invalid_token" ? "red" : "dimmed"} truncate>
              {github?.connected ? github.login ?? t("Conectado") : github?.errorKind === "offline" ? t("Sem internet") : t("Não conectado")}
            </Text>
          </Linha>
          <Linha icone={<IconTicket size={16} />} nome="Jira">
            {jira.conectado
              ? <Button size="compact-xs" variant="subtle" onClick={onAbrirTickets}>{jira.tickets.length === 1 ? t("1 ticket") : t("{n} tickets", { n: jira.tickets.length })}</Button>
              : <Text size="xs" c="dimmed">{t("Não conectado")}</Text>}
          </Linha>
          {mcps.map((item) => (
            <Linha key={item.id} icone={<IconPlug size={16} />} nome={item.name}><Text size="xs" c="dimmed">MCP</Text></Linha>
          ))}
          {mcps.length > 0 && <Group justify="flex-end"><Button size="compact-xs" variant="subtle" onClick={() => abrirConfiguracao("mcp")}>{t("Configurar MCP")}</Button></Group>}
        </Secao>
      </Stack>
    </ScrollArea>
  );
}

function Secao({ titulo, acao, children }: { titulo: string; acao?: ReactNode; children: ReactNode }) {
  return <Stack gap={4}><Group justify="space-between" wrap="nowrap"><Text size="xs" fw={600} c="dimmed">{titulo}</Text>{acao}</Group>{children}</Stack>;
}

function Linha({ icone, nome, children }: { icone: ReactNode; nome: string; children?: ReactNode }) {
  return <Group gap="xs" wrap="nowrap" mih={26}>{icone}<Text size="sm" truncate style={{ flex: 1, minWidth: 0 }}>{nome}</Text>{children}</Group>;
}

function Variaveis({ ambiente }: { ambiente: EnvironmentProfile }) {
  const t = useT();
  const linhas = useMemo(() => [
    ...Object.entries(ambiente.envVars).map(([nome, valor]) => ({ nome, valor: valorVisivel(nome, valor) })),
    ...Object.keys(ambiente.secretBindings).filter((nome) => !(nome in ambiente.envVars)).map((nome) => ({ nome, valor: null })),
  ].sort((a, b) => a.nome.localeCompare(b.nome)), [ambiente]);
  return (
    <Secao titulo={t("Variáveis")} acao={<Button size="compact-xs" variant="subtle" onClick={() => abrirConfiguracao("vault")}>{t("Editar variáveis")}</Button>}>
      {linhas.length === 0 && <Text size="sm" c="dimmed">{t("Nenhuma variável neste ambiente.")}</Text>}
      {linhas.map(({ nome, valor }) => (
        <Group key={nome} gap="sm" wrap="nowrap" justify="space-between" mih={22}>
          <Text size="xs" truncate ff="monospace">{nome}</Text>
          {valor === null
            ? <Text size="xs" c="dimmed" aria-label={t("Valor oculto")}>••••••••</Text>
            : <Text size="xs" c="dimmed" ff="monospace" truncate title={valor}>{valor || t("(vazia)")}</Text>}
        </Group>
      ))}
    </Secao>
  );
}

interface Acesso { ativo: boolean; detalhe: string | null }

function LinhaDeAcesso({ nome, consultar, entrar }: { nome: string; consultar: () => Promise<Acesso>; entrar?: () => Promise<Acesso> }) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const [acesso, setAcesso] = useState<Acesso | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [entrando, setEntrando] = useState(false);
  useEffect(() => {
    let vivo = true;
    void consultar().then((valor) => { if (vivo) setAcesso(valor); }).catch(() => { if (vivo) setAcesso({ ativo: false, detalhe: null }); });
    return () => { vivo = false; };
    // A linha é recriada quando a conta muda.
  }, []);
  const login = async () => {
    if (!entrar) return;
    setEntrando(true);
    setErro(null);
    try {
      const valor = await entrar();
      setAcesso(valor);
      if (!valor.ativo) setErro(valor.detalhe ?? t("Não foi possível entrar."));
    } catch (e) { setErro(textoDoErro(e)); } finally { setEntrando(false); }
  };
  return (
    <Box>
      <Linha icone={<IconCloud size={16} />} nome={nome}>
        {acesso?.ativo ? <Text size="xs" c="green">{t("Conectado")}</Text>
          : acesso && entrar ? <Button size="compact-xs" variant="subtle" loading={entrando} onClick={() => void login()}>{t("Entrar")}</Button>
          : acesso && <Text size="xs" c="dimmed">{t("Não conectado")}</Text>}
      </Linha>
      {erro && <Text size="xs" c="red" role="alert" style={{ overflowWrap: "anywhere" }}>{erro}</Text>}
    </Box>
  );
}

function ContaDeNuvem({ conta }: { conta: CloudAccount }) {
  const t = useT();
  const nome = `${providerMeta(conta.provider).label} · ${conta.label}`;
  if (conta.authMode !== "sso") return <Linha icone={<IconCloud size={16} />} nome={nome}><Text size="xs" c="dimmed">{t("Chave no cofre")}</Text></Linha>;
  return <LinhaDeAcesso nome={nome}
    consultar={() => cloudSsoStatus(conta).then((valor) => ({ ativo: valor.active, detalhe: valor.error }))}
    entrar={() => cloudSsoLogin(conta).then((valor) => ({ ativo: valor.active, detalhe: valor.error }))} />;
}

function PerfilAws({ perfil }: { perfil: string }) {
  return <LinhaDeAcesso nome={`AWS · ${perfil}`}
    consultar={() => awsSsoStatus(perfil).then((valor) => ({ ativo: valor.active, detalhe: valor.error }))}
    entrar={() => awsSsoLogin(perfil).then((valor) => ({ ativo: valor.active, detalhe: valor.error }))} />;
}
