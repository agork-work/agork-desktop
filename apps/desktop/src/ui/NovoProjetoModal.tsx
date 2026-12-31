import { useEffect, useState } from "react";
import {
  ActionIcon,
  Alert,
  Badge,
  Button,
  Checkbox,
  ColorSwatch,
  Group,
  Modal,
  Paper,
  Radio,
  SegmentedControl,
  Select,
  SimpleGrid,
  Stack,
  Stepper,
  Switch,
  Text,
  TextInput,
  ThemeIcon,
  Tooltip,
} from "@mantine/core";
import {
  IconBriefcase,
  IconCode,
  IconDatabase,
  IconDeviceDesktop,
  IconFolder,
  IconFolderOpen,
  IconPalette,
  IconRocket,
  IconWorld,
} from "@tabler/icons-react";
import {
  abrirProjetoPorCaminho,
  criarProjetoEm,
  escolherPasta,
  salvarAparenciaProjeto,
  salvarConfiguracaoGitProjeto,
} from "../api/project";
import {
  desconectarGitHubApp,
  escolherChaveSsh,
  lerConfiguracaoGit,
  statusGitHubApp,
  type GitHubAppStatus,
  type SshProfile,
} from "../api/git";
import { GitHubConnectModal } from "./GitHubConnectModal";
import type { ProjectAppearance, ProjectGitConfig, ProjectInfo } from "../api/types";
import { useT, useTextoDoErro } from "./i18n";
import { useConfirmar } from "./Confirmacao";

interface Props {
  aberto: boolean;
  onFechar: () => void;
  onCriado: (projeto: ProjectInfo) => void;
  projetoParaEditar?: ProjectInfo | null;
}

const ICONES_PROJETO = [
  ["folder", IconFolder],
  ["code", IconCode],
  ["device", IconDeviceDesktop],
  ["globe", IconWorld],
  ["database", IconDatabase],
  ["palette", IconPalette],
  ["rocket", IconRocket],
  ["briefcase", IconBriefcase],
] as const;

const CORES_PROJETO = [
  ["blue", "#228be6"],
  ["cyan", "#15aabf"],
  ["grape", "#be4bdb"],
  ["green", "#40c057"],
  ["orange", "#fd7e14"],
  ["pink", "#e64980"],
  ["red", "#fa5252"],
  ["teal", "#12b886"],
  ["violet", "#7950f2"],
  ["yellow", "#fab005"],
] as const;

// Wizard de 3 passos para criar/importar um projeto ou editar aparência e autenticação.
export function NovoProjetoModal({
  aberto,
  onFechar,
  onCriado,
  projetoParaEditar = null,
}: Props) {
  const t = useT();
  const confirmar = useConfirmar();
  const textoDoErro = useTextoDoErro();
  const [passo, setPasso] = useState(0);
  const [modo, setModo] = useState<"criar" | "importar">("criar");
  const [nome, setNome] = useState("");
  const [pastaPai, setPastaPai] = useState<string | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [ocupado, setOcupado] = useState(false);
  const [githubStatus, setGithubStatus] = useState<GitHubAppStatus | null>(null);
  const [githubModalAberto, setGithubModalAberto] = useState(false);

  useEffect(() => {
    if (!aberto || !projetoParaEditar?.root) {
      setGithubStatus(null);
      return;
    }
    let ativo = true;
    void statusGitHubApp(projetoParaEditar.root)
      .then((status) => {
        if (ativo) setGithubStatus(status);
      })
      .catch(() => {
        if (ativo) setGithubStatus(null);
      });
    return () => {
      ativo = false;
    };
  }, [aberto, projetoParaEditar?.root]);
  const [gitConfig, setGitConfig] = useState<ProjectGitConfig>({
    protocol: null,
    sshKeyPaths: [],
    sshHost: null,
  });
  const [gitConfigAlterada, setGitConfigAlterada] = useState(false);
  const [appearance, setAppearance] = useState<ProjectAppearance>({
    icon: "folder",
    color: "blue",
    chatTheme: false,
  });
  const [appearanceAlterada, setAppearanceAlterada] = useState(false);
  const [chavesDisponiveis, setChavesDisponiveis] = useState<string[]>([]);
  const [perfisSsh, setPerfisSsh] = useState<SshProfile[]>([]);
  const editando = projetoParaEditar !== null;

  useEffect(() => {
    if (!aberto) return;
    setPasso(0);
    setErro(null);
    setNome(projetoParaEditar?.appearance?.displayName || projetoParaEditar?.name || "");
    setGitConfig(
      projetoParaEditar?.gitConfig ?? { protocol: null, sshKeyPaths: [], sshHost: null },
    );
    setGitConfigAlterada(false);
    setAppearance(
      projetoParaEditar?.appearance ?? { icon: "folder", color: "blue", chatTheme: false },
    );
    setAppearanceAlterada(false);
    void lerConfiguracaoGit()
      .then((config) => {
        setPerfisSsh(config.sshProfiles);
        setChavesDisponiveis([
          ...new Set([
            ...config.sshProfiles
              .map((profile) => profile.identityFile)
              .filter((path): path is string => Boolean(path)),
            ...(config.sshKeyPath ? [config.sshKeyPath] : []),
          ]),
        ]);
      })
      .catch(() => {
        setChavesDisponiveis([]);
        setPerfisSsh([]);
      });
  }, [aberto, projetoParaEditar]);

  const escolher = async () => {
    try {
      const pasta = await escolherPasta();
      if (pasta) {
        setPastaPai(pasta);
        setErro(null);
      }
    } catch (e) {
      setErro(textoDoErro(e));
    }
  };

  const selecionarChavesSsh = async () => {
    try {
      const paths = await escolherChaveSsh();
      if (paths?.length) {
        setGitConfigAlterada(true);
        setChavesDisponiveis((current) => [...new Set([...current, ...paths])]);
        setGitConfig((current) => ({
          ...current,
          sshKeyPaths: [...new Set([...current.sshKeyPaths, ...paths])],
        }));
      }
    } catch (e) {
      setErro(textoDoErro(e));
    }
  };

  const validarPassoOrigem = () => {
    if (editando) return true;
    if (!nome.trim()) {
      setErro(t("Digite o apelido do projeto"));
      return false;
    }
    if (!pastaPai) {
      setErro(
        t(
          modo === "criar"
            ? "Escolha a pasta onde o projeto será criado"
            : "Escolha a pasta do projeto para importar",
        ),
      );
      return false;
    }
    setErro(null);
    return true;
  };

  const avancar = () => {
    if (!editando && passo === 0 && !validarPassoOrigem()) return;
    setErro(null);
    const ultimoPasso = editando ? 1 : 2;
    setPasso((atual) => Math.min(atual + 1, ultimoPasso));
  };

  const voltar = () => {
    setErro(null);
    setPasso((atual) => Math.max(atual - 1, 0));
  };

  const concluir = async () => {
    if (!validarPassoOrigem()) return;
    setOcupado(true);
    setErro(null);
    try {
      const projeto = editando
        ? await abrirProjetoPorCaminho(projetoParaEditar.root)
        : modo === "criar"
          ? await criarProjetoEm(pastaPai!, nome.trim())
          : await abrirProjetoPorCaminho(pastaPai!);
      const config =
        gitConfig.protocol === "ssh" ||
        gitConfig.protocol === "https" ||
        gitConfig.sshKeyPaths.length ||
        gitConfig.sshHost
          ? { ...gitConfig, protocol: gitConfig.protocol ?? ("ssh" as const) }
          : null;
      const podePularConfig = modo === "importar" && !editando && !gitConfigAlterada;
      const comGit = podePularConfig ? projeto : await salvarConfiguracaoGitProjeto(config);
      const nomeExibicao = nome.trim();
      const displayName = nomeExibicao && nomeExibicao !== comGit.name ? nomeExibicao : null;
      const appearanceComNome = { ...appearance, displayName };
      const podePularAparencia = modo === "importar" && !editando && !appearanceAlterada && !displayName;
      const atualizado = podePularAparencia
        ? comGit
        : await salvarAparenciaProjeto(
            appearanceComNome.icon === "folder" &&
              appearanceComNome.color === "blue" &&
              !appearanceComNome.chatTheme &&
              !appearanceComNome.displayName
              ? null
              : appearanceComNome,
          );
      onCriado(atualizado);
      setNome("");
      setPastaPai(null);
      setModo("criar");
      setPasso(0);
      onFechar();
    } catch (e) {
      setErro(textoDoErro(e));
    } finally {
      setOcupado(false);
    }
  };

  const IconeSelecionado =
    ICONES_PROJETO.find(([id]) => id === appearance.icon)?.[1] ?? IconFolder;
  const nomePrevia = editando
    ? projetoParaEditar.name
    : modo === "criar"
      ? nome.trim() || t("meu-projeto")
      : pastaPai?.split(/[/\\]/).filter(Boolean).pop() || t("Importar projeto existente");

  const conteudoOrigem = (
    <Stack gap="md">
      <SegmentedControl
        value={modo}
        onChange={(value) => {
          setModo(value as "criar" | "importar");
          setPastaPai(null);
          setErro(null);
        }}
        data={[
          { label: t("Criar pasta nova"), value: "criar" },
          { label: t("Importar projeto existente"), value: "importar" },
        ]}
      />
      <Stack gap="xs">
        <TextInput
          label={t("Apelido do projeto")}
          placeholder={t("meu-projeto")}
          value={nome}
          onChange={(e) => setNome(e.currentTarget.value)}
          required
          data-autofocus
        />
        {!editando && modo === "importar" && (
          <Text size="sm" c="dimmed">
            {t("A pasta será aberta como projeto sem copiar ou alterar os arquivos.")}
          </Text>
        )}
      </Stack>
      <Paper withBorder p="xs" radius="md">
        <Group justify="space-between" wrap="nowrap">
          <Text size="sm" c={pastaPai ? undefined : "dimmed"} truncate>
            {pastaPai ?? t("Nenhuma pasta escolhida")}
          </Text>
          <Tooltip
            label={t(modo === "criar" ? "Escolher pasta" : "Escolher pasta do projeto")}
          >
            <ActionIcon
              variant="default"
              size="lg"
              onClick={escolher}
              aria-label={t(modo === "criar" ? "Escolher pasta" : "Escolher pasta do projeto")}
            >
              <IconFolderOpen size={18} stroke={1.6} />
            </ActionIcon>
          </Tooltip>
        </Group>
      </Paper>
    </Stack>
  );

  const conteudoAparencia = (
    <Stack gap="sm">
      <TextInput
        label={t("Apelido do projeto")}
        description={t("Nome exibido na barra lateral, no cabeçalho e na seleção de ambientes.")}
        placeholder={projetoParaEditar?.name || t("meu-projeto")}
        value={nome}
        onChange={(e) => {
          setAppearanceAlterada(true);
          setNome(e.currentTarget.value);
        }}
        required
      />
      <Paper withBorder p="sm" radius="md">
        <Group gap="sm" wrap="nowrap">
          <ThemeIcon size={38} radius="md" variant="light" color={appearance.color}>
            <IconeSelecionado size={20} />
          </ThemeIcon>
          <Stack gap={2} style={{ minWidth: 0 }}>
            <Text size="sm" fw={600} truncate>
              {nomePrevia}
            </Text>
            <Text size="xs" c="dimmed">
              {t("Choose a preset icon and color for this project.")}
            </Text>
          </Stack>
        </Group>
      </Paper>
      <SimpleGrid cols={4} spacing="xs">
        {ICONES_PROJETO.map(([icon, Icon]) => (
          <Button
            key={icon}
            variant={appearance.icon === icon ? "light" : "default"}
            color={appearance.color}
            leftSection={<Icon size={16} />}
            onClick={() => {
              setAppearanceAlterada(true);
              setAppearance((current) => ({ ...current, icon }));
            }}
          >
            {t(icon)}
          </Button>
        ))}
      </SimpleGrid>
      <Group gap="xs">
        {CORES_PROJETO.map(([color, hex]) => (
          <Tooltip key={color} label={t(color)}>
            <ActionIcon
              variant={appearance.color === color ? "light" : "subtle"}
              color={color}
              aria-label={t(color)}
              onClick={() => {
                setAppearanceAlterada(true);
                setAppearance((current) => ({ ...current, color }));
              }}
            >
              <ColorSwatch color={hex} size={18} />
            </ActionIcon>
          </Tooltip>
        ))}
      </Group>
      <Switch
        checked={appearance.chatTheme}
        label={t("Assumir tema do chat")}
        description={t("Use this project color for chat buttons and message markers.")}
        onChange={(event) => {
          setAppearanceAlterada(true);
          setAppearance((current) => ({ ...current, chatTheme: event.currentTarget.checked }));
        }}
      />
    </Stack>
  );

  const conteudoAutenticacao = (
    <Stack gap="sm">
      <Text size="xs" c="dimmed">
        {t(
          "These settings belong only to this project and do not change the repository files or global Git configuration.",
        )}
      </Text>
      <Radio.Group
        value={gitConfig.protocol ?? "inherit"}
        onChange={(value) => {
          setGitConfigAlterada(true);
          setGitConfig((current) => {
            const protocol = value === "inherit" ? null : (value as "ssh" | "https");
            return {
              ...current,
              protocol,
              sshKeyPaths: protocol === "ssh" ? current.sshKeyPaths : [],
              sshHost: protocol === "ssh" ? current.sshHost : null,
            };
          });
        }}
        label={t("Git transport protocol")}
      >
        <Group mt="xs">
          <Radio value="inherit" label={t("Use global Git settings")} />
          <Radio value="ssh" label="SSH" />
          <Radio value="https" label="HTTPS" />
        </Group>
      </Radio.Group>
      {gitConfig.protocol === "ssh" && (
        <>
          {perfisSsh.length > 0 && (
            <Select
              label={t("SSH host profile")}
              placeholder={t("Select a profile from ~/.ssh/config")}
              clearable
              data={perfisSsh.map((profile) => ({
                value: profile.host,
                label: `${profile.host}${profile.hostname ? ` → ${profile.hostname}` : ""}`,
              }))}
              value={gitConfig.sshHost}
              onChange={(sshHost) => {
                setGitConfigAlterada(true);
                setGitConfig((current) => ({ ...current, sshHost }));
              }}
            />
          )}
          <Text size="sm" fw={500}>
            {t("SSH keys for this project")}
          </Text>
          {chavesDisponiveis.length > 0 && (
            <Checkbox.Group
              value={gitConfig.sshKeyPaths}
              onChange={(paths) => {
                setGitConfigAlterada(true);
                setGitConfig((current) => ({ ...current, sshKeyPaths: paths }));
              }}
            >
              <Stack gap="xs">
                {chavesDisponiveis.map((path) => (
                  <Checkbox key={path} value={path} label={path} />
                ))}
              </Stack>
            </Checkbox.Group>
          )}
          <Button size="xs" variant="default" onClick={() => void selecionarChavesSsh()}>
            {t("Choose SSH keys")}
          </Button>
          {gitConfig.sshKeyPaths.map(
            (path) =>
              !chavesDisponiveis.includes(path) && (
                <Group key={path} justify="space-between">
                  <Text size="xs" truncate>
                    {path}
                  </Text>
                  <ActionIcon
                    size="sm"
                    variant="subtle"
                    color="red"
                    aria-label={t("Remove SSH key")}
                    onClick={() => {
                      setGitConfigAlterada(true);
                      setGitConfig((current) => ({
                        ...current,
                        sshKeyPaths: current.sshKeyPaths.filter((item) => item !== path),
                      }));
                    }}
                  >
                    ×
                  </ActionIcon>
                </Group>
              ),
          )}
          {chavesDisponiveis.length === 0 && gitConfig.sshKeyPaths.length === 0 && (
            <Text size="xs" c="dimmed">
              {t("No SSH keys selected.")}
            </Text>
          )}
        </>
      )}
      {(gitConfig.protocol !== null ||
        gitConfig.sshKeyPaths.length > 0 ||
        gitConfig.sshHost !== null) && (
        <Button
          size="compact-xs"
          variant="subtle"
          color="red"
          onClick={() => {
            setGitConfigAlterada(true);
            setGitConfig({ protocol: null, sshKeyPaths: [], sshHost: null });
          }}
        >
          {t("Remove project Git settings")}
        </Button>
      )}
      {editando && projetoParaEditar && (
        <Paper p="sm" radius="md" withBorder mt="xs">
          <Group justify="space-between" align="center" wrap="nowrap" gap="sm">
            <Stack gap={2} style={{ minWidth: 0 }}>
              <Group gap="xs">
                <Text size="sm" fw={550}>{t("GitHub (Conta do projeto)")}</Text>
                <Badge size="xs" variant="light" color={githubStatus?.connected ? "green" : "gray"}>
                  {githubStatus?.connected ? t("Conectado") : t("Não conectado")}
                </Badge>
              </Group>
              <Text size="xs" c="dimmed" truncate="end">
                {githubStatus?.connected
                  ? `@${githubStatus.login}${githubStatus.name ? ` · ${githubStatus.name}` : ""}`
                  : t("Conecte uma conta GitHub específica para este projeto.")}
              </Text>
            </Stack>
            <Group gap="xs" wrap="nowrap">
              {githubStatus?.connected && (
                <Button
                  size="xs"
                  variant="subtle"
                  color="red"
                  onClick={async () => {
                    if (!(await confirmar({ titulo: t("Desconectar GitHub?"), texto: t("O Agork deixa de ver pull requests, issues e pipelines até você conectar de novo."), acao: t("Desconectar") }))) return;
                    await desconectarGitHubApp(projetoParaEditar.root);
                    setGithubStatus(await statusGitHubApp(projetoParaEditar.root).catch(() => null));
                  }}
                >
                  {t("Desconectar")}
                </Button>
              )}
              <Button size="xs" variant="light" onClick={() => setGithubModalAberto(true)}>
                {githubStatus?.connected ? t("Trocar conta") : t("Conectar")}
              </Button>
            </Group>
          </Group>
        </Paper>
      )}
    </Stack>
  );

  const ultimoPasso = editando ? 1 : 2;

  return (
    <Modal
      opened={aberto}
      onClose={onFechar}
      title={t(editando ? "Edit project settings" : "Novo projeto")}
      size="lg"
      centered
    >
      <Stack gap="md">
        {editando ? (
          <Stepper active={passo} onStepClick={setPasso} size="sm">
            <Stepper.Step label={t("Appearance")}>{conteudoAparencia}</Stepper.Step>
            <Stepper.Step label={t("Authentication")}>{conteudoAutenticacao}</Stepper.Step>
          </Stepper>
        ) : (
          <Stepper
            active={passo}
            onStepClick={(proximo) => {
              if (proximo < passo) {
                setErro(null);
                setPasso(proximo);
              } else if (proximo > passo && validarPassoOrigem()) {
                setPasso(proximo);
              }
            }}
            size="sm"
          >
            <Stepper.Step label={t("Project & folder")}>{conteudoOrigem}</Stepper.Step>
            <Stepper.Step label={t("Appearance")}>
              {conteudoAparencia}
            </Stepper.Step>
            <Stepper.Step label={t("Authentication")}>
              {conteudoAutenticacao}
            </Stepper.Step>
          </Stepper>
        )}

        {erro && (
          <Alert color="red" variant="light">
            {erro}
          </Alert>
        )}

        <Group justify="space-between">
          <Button variant="subtle" onClick={onFechar}>
            {t("Cancelar")}
          </Button>
          <Group gap="xs">
            {passo > 0 && (
              <Button variant="default" onClick={voltar} disabled={ocupado}>
                {t("Back")}
              </Button>
            )}
            {passo < ultimoPasso && (
              <Button variant={editando ? "default" : "filled"} onClick={avancar} disabled={ocupado}>
                {t("Next")}
              </Button>
            )}
            {(editando || passo >= ultimoPasso) && (
              <Button onClick={concluir} loading={ocupado}>
                {t(
                  editando
                    ? "Save project"
                    : modo === "criar"
                      ? "Criar projeto"
                      : "Importar projeto",
                )}
              </Button>
            )}
          </Group>
        </Group>
      </Stack>
      {projetoParaEditar && (
        <GitHubConnectModal
          opened={githubModalAberto}
          onClose={() => setGithubModalAberto(false)}
          projectPath={projetoParaEditar.root}
          projectName={projetoParaEditar.name}
          onConnected={(status) => setGithubStatus(status)}
        />
      )}
    </Modal>
  );
}
