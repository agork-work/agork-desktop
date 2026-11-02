import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ActionIcon, Alert, Button, Checkbox, ColorSwatch, Group, Modal, Paper, Radio, SegmentedControl, Select, SimpleGrid, Stack, Switch, Text, TextInput, Tooltip } from "@mantine/core";
import { IconBriefcase, IconCode, IconDatabase, IconDeviceDesktop, IconFolder, IconFolderOpen, IconPalette, IconRocket, IconWorld } from "@tabler/icons-react";
import { abrirProjetoPorCaminho, criarProjetoEm, criarProjetoGoogleDrive, escolherPasta, salvarAparenciaProjeto, salvarConfiguracaoGitProjeto } from "../api/project";
import { escolherChaveSsh, lerConfiguracaoGit, type SshProfile } from "../api/git";
import type { ProjectAppearance, ProjectGitConfig, ProjectInfo } from "../api/types";
import { useT, useTextoDoErro } from "./i18n";

interface Props {
  aberto: boolean;
  onFechar: () => void;
  onCriado: (projeto: ProjectInfo) => void;
  projetoParaEditar?: ProjectInfo | null;
  googleDrivePluginEnabled: boolean;
}

// Modal para criar um projeto novo ou abrir uma pasta existente como projeto.
export function NovoProjetoModal({ aberto, onFechar, onCriado, projetoParaEditar = null, googleDrivePluginEnabled }: Props) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const [modo, setModo] = useState<"criar" | "importar" | "google-drive">("criar");
  const [googleClientId, setGoogleClientId] = useState("");
  const [googleClientIdConfigured, setGoogleClientIdConfigured] = useState(false);
  const [googleConnected, setGoogleConnected] = useState(false);
  const [nome, setNome] = useState("");
  const [pastaPai, setPastaPai] = useState<string | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [ocupado, setOcupado] = useState(false);
  const [gitConfig, setGitConfig] = useState<ProjectGitConfig>({ protocol: null, sshKeyPaths: [], sshHost: null });
  const [gitConfigAlterada, setGitConfigAlterada] = useState(false);
  const [appearance, setAppearance] = useState<ProjectAppearance>({ icon: "folder", color: "blue", chatTheme: false });
  const [appearanceAlterada, setAppearanceAlterada] = useState(false);
  const [chavesDisponiveis, setChavesDisponiveis] = useState<string[]>([]);
  const [perfisSsh, setPerfisSsh] = useState<SshProfile[]>([]);
  const editando = projetoParaEditar !== null;

  useEffect(() => {
    if (!aberto) return;
    if (!projetoParaEditar) {
      void invoke<{ clientId: string | null; clientIdConfigured: boolean; connected: boolean }>("google_docs_status")
        .then((status) => { setGoogleClientId(status.clientId ?? ""); setGoogleClientIdConfigured(status.clientIdConfigured); setGoogleConnected(status.connected); })
        .catch(() => { setGoogleClientId(""); setGoogleClientIdConfigured(false); setGoogleConnected(false); });
    }
    setGitConfig(projetoParaEditar?.gitConfig ?? { protocol: null, sshKeyPaths: [], sshHost: null });
    setGitConfigAlterada(false);
    setAppearance(projetoParaEditar?.appearance ?? { icon: "folder", color: "blue", chatTheme: false });
    setAppearanceAlterada(false);
    void lerConfiguracaoGit().then((config) => {
      setPerfisSsh(config.sshProfiles);
      setChavesDisponiveis([...new Set([
        ...config.sshProfiles.map((profile) => profile.identityFile).filter((path): path is string => Boolean(path)),
        ...(config.sshKeyPath ? [config.sshKeyPath] : []),
      ])]);
    }).catch(() => { setChavesDisponiveis([]); setPerfisSsh([]); });
  }, [aberto, projetoParaEditar]);

  const escolher = async () => {
    try {
      const pasta = await escolherPasta();
      if (pasta) setPastaPai(pasta);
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
        setGitConfig((current) => ({ ...current, sshKeyPaths: [...new Set([...current.sshKeyPaths, ...paths])] }));
      }
    } catch (e) {
      setErro(textoDoErro(e));
    }
  };

  const concluir = async () => {
    if (!editando && modo === "criar" && !nome.trim()) return setErro(t("Digite o nome do projeto"));
    if (!editando && modo !== "google-drive" && !pastaPai) return setErro(t(modo === "criar" ? "Escolha a pasta onde o projeto será criado" : "Escolha a pasta do projeto para importar"));
    if (!editando && modo === "google-drive" && !googleDrivePluginEnabled) return setErro("Ative o plugin Google Drive em Configurações > Plugins para continuar.");
    if (!editando && modo === "google-drive" && !googleClientIdConfigured && !googleClientId.trim()) return setErro("Informe o OAuth Client ID do Google para computador.");
    setOcupado(true);
    setErro(null);
    try {
      if (!editando && modo === "google-drive") {
        if (googleClientId.trim()) await invoke("google_docs_set_client_id", { clientId: googleClientId.trim() });
        if (!googleConnected) await invoke("google_docs_connect");
        const projetoDrive = await criarProjetoGoogleDrive();
        onCriado(projetoDrive);
        setModo("criar");
        onFechar();
        return;
      }
      const projeto = editando
        ? await abrirProjetoPorCaminho(projetoParaEditar.root)
        : modo === "criar"
          ? await criarProjetoEm(pastaPai!, nome.trim())
          : await abrirProjetoPorCaminho(pastaPai!);
      const config = gitConfig.protocol === "ssh" || gitConfig.protocol === "https" || gitConfig.sshKeyPaths.length || gitConfig.sshHost
        ? { ...gitConfig, protocol: gitConfig.protocol ?? "ssh" as const }
        : null;
      const podePularConfig = modo === "importar" && !editando && !gitConfigAlterada;
      const comGit = podePularConfig ? projeto : await salvarConfiguracaoGitProjeto(config);
      const podePularAparencia = modo === "importar" && !editando && !appearanceAlterada;
      const atualizado = podePularAparencia ? comGit : await salvarAparenciaProjeto(
        appearance.icon === "folder" && appearance.color === "blue" && !appearance.chatTheme
          ? null
          : appearance,
      );
      onCriado(atualizado);
      setNome("");
      setPastaPai(null);
      setModo("criar");
      onFechar();
    } catch (e) {
      setErro(textoDoErro(e));
    } finally {
      setOcupado(false);
    }
  };

  return (
    <Modal opened={aberto} onClose={onFechar} title={t(editando ? "Edit project settings" : "Novo projeto")} centered>
      <Stack gap="md">
        {!editando && <>
        <SegmentedControl
          value={modo}
          onChange={(value) => { setModo(value as "criar" | "importar" | "google-drive"); setPastaPai(null); setErro(null); }}
          data={[
            { label: t("Criar pasta nova"), value: "criar" },
            { label: t("Importar projeto existente"), value: "importar" },
            { label: "Google Drive", value: "google-drive" },
          ]}
        />
        {modo === "google-drive" ? (
          <Stack gap="sm">
            <Text size="sm" c="dimmed">Conecte uma conta Google Drive como projeto. Nesta versão, o Agork lista documentos Google e lê seu texto sem alterá-los.</Text>
            {!googleDrivePluginEnabled && <Alert color="yellow" title="Plugin desativado">
              Ative o plugin antes de adicionar uma conexão.
              <Button mt="xs" size="compact-sm" onClick={() => window.dispatchEvent(new Event("agork:settings-plugins"))}>Abrir Configurações de plugins</Button>
            </Alert>}
            {googleDrivePluginEnabled && !googleClientIdConfigured && <TextInput label="OAuth Client ID para computador" placeholder="123...apps.googleusercontent.com" value={googleClientId} onChange={(event) => setGoogleClientId(event.currentTarget.value)} />}
          </Stack>
        ) : modo === "criar" ? (
          <TextInput
            label={t("Nome")}
            placeholder={t("meu-projeto")}
            value={nome}
            onChange={(e) => setNome(e.currentTarget.value)}
            data-autofocus
          />
        ) : (
          <Text size="sm" c="dimmed">{t("A pasta será aberta como projeto sem copiar ou alterar os arquivos.")}</Text>
        )}
        {modo !== "google-drive" && <Group justify="space-between" wrap="nowrap">
          <Text size="sm" c="dimmed" truncate>
            {pastaPai ?? t("Nenhuma pasta escolhida")}
          </Text>
          <Tooltip label={t(modo === "criar" ? "Escolher pasta" : "Escolher pasta do projeto")}>
            <ActionIcon variant="default" size="lg" onClick={escolher} aria-label={t(modo === "criar" ? "Escolher pasta" : "Escolher pasta do projeto")}>
              <IconFolderOpen size={18} stroke={1.6} />
            </ActionIcon>
          </Tooltip>
        </Group>}
        </>}
        {(!editando && modo === "google-drive") ? null : <>
        <Paper withBorder p="sm" radius="md">
          <Stack gap="sm">
            <Text size="sm" fw={600}>{t("Project appearance")}</Text>
            <Text size="xs" c="dimmed">{t("Choose a preset icon and color for this project.")}</Text>
            <SimpleGrid cols={4} spacing="xs">
              {([
                ["folder", IconFolder], ["code", IconCode], ["device", IconDeviceDesktop], ["globe", IconWorld],
                ["database", IconDatabase], ["palette", IconPalette], ["rocket", IconRocket], ["briefcase", IconBriefcase],
              ] as const).map(([icon, Icon]) => (
                <Button key={icon} variant={appearance.icon === icon ? "light" : "default"} color={appearance.color} leftSection={<Icon size={16} />} onClick={() => { setAppearanceAlterada(true); setAppearance((current) => ({ ...current, icon })); }}>{t(icon)}</Button>
              ))}
            </SimpleGrid>
            <Group gap="xs">
              {([
                ["blue", "#228be6"], ["cyan", "#15aabf"], ["grape", "#be4bdb"], ["green", "#40c057"], ["orange", "#fd7e14"],
                ["pink", "#e64980"], ["red", "#fa5252"], ["teal", "#12b886"], ["violet", "#7950f2"], ["yellow", "#fab005"],
              ] as const).map(([color, hex]) => (
                <Tooltip key={color} label={t(color)}><ActionIcon variant={appearance.color === color ? "light" : "subtle"} color={color} aria-label={t(color)} onClick={() => { setAppearanceAlterada(true); setAppearance((current) => ({ ...current, color })); }}><ColorSwatch color={hex} size={18} /></ActionIcon></Tooltip>
              ))}
            </Group>
            <Switch checked={appearance.chatTheme} label={t("Assumir tema do chat")} description={t("Use this project color for chat buttons and message markers.")} onChange={(event) => { setAppearanceAlterada(true); setAppearance((current) => ({ ...current, chatTheme: event.currentTarget.checked })); }} />
          </Stack>
        </Paper>
        <Paper withBorder p="sm" radius="md">
          <Stack gap="sm">
            <Text size="sm" fw={600}>{t("Repository authentication")}</Text>
            <Text size="xs" c="dimmed">{t("These settings belong only to this project and do not change the repository files or global Git configuration.")}</Text>
            <Radio.Group value={gitConfig.protocol ?? "inherit"} onChange={(value) => { setGitConfigAlterada(true); setGitConfig((current) => {
              const protocol = value === "inherit" ? null : value as "ssh" | "https";
              return { ...current, protocol, sshKeyPaths: protocol === "ssh" ? current.sshKeyPaths : [], sshHost: protocol === "ssh" ? current.sshHost : null };
            }); }} label={t("Git transport protocol")}>
              <Group mt="xs"><Radio value="inherit" label={t("Use global Git settings")} /><Radio value="ssh" label="SSH" /><Radio value="https" label="HTTPS" /></Group>
            </Radio.Group>
            {gitConfig.protocol === "ssh" && <>
              {perfisSsh.length > 0 && <Select
                label={t("SSH host profile")}
                placeholder={t("Select a profile from ~/.ssh/config")}
                clearable
                data={perfisSsh.map((profile) => ({ value: profile.host, label: `${profile.host}${profile.hostname ? ` → ${profile.hostname}` : ""}` }))}
                value={gitConfig.sshHost}
                onChange={(sshHost) => { setGitConfigAlterada(true); setGitConfig((current) => ({ ...current, sshHost })); }}
              />}
              <Text size="sm" fw={500}>{t("SSH keys for this project")}</Text>
              {chavesDisponiveis.length > 0 && <Checkbox.Group value={gitConfig.sshKeyPaths} onChange={(paths) => { setGitConfigAlterada(true); setGitConfig((current) => ({ ...current, sshKeyPaths: paths })); }}>
                <Stack gap="xs">{chavesDisponiveis.map((path) => <Checkbox key={path} value={path} label={path} />)}</Stack>
              </Checkbox.Group>}
              <Button size="xs" variant="default" onClick={() => void selecionarChavesSsh()}>{t("Choose SSH keys")}</Button>
              {gitConfig.sshKeyPaths.map((path) => !chavesDisponiveis.includes(path) && <Group key={path} justify="space-between"><Text size="xs" truncate>{path}</Text><ActionIcon size="sm" variant="subtle" color="red" aria-label={t("Remove SSH key")} onClick={() => { setGitConfigAlterada(true); setGitConfig((current) => ({ ...current, sshKeyPaths: current.sshKeyPaths.filter((item) => item !== path) })); }}>×</ActionIcon></Group>)}
              {chavesDisponiveis.length === 0 && gitConfig.sshKeyPaths.length === 0 && <Text size="xs" c="dimmed">{t("No SSH keys selected.")}</Text>}
            </>}
            {(gitConfig.protocol !== null || gitConfig.sshKeyPaths.length > 0 || gitConfig.sshHost !== null) && <Button size="compact-xs" variant="subtle" color="red" onClick={() => { setGitConfigAlterada(true); setGitConfig({ protocol: null, sshKeyPaths: [], sshHost: null }); }}>{t("Remove project Git settings")}</Button>}
          </Stack>
        </Paper>
        </>}
        {erro && (
          <Alert color="red" variant="light">
            {erro}
          </Alert>
        )}
        <Group justify="flex-end">
          <Button variant="subtle" onClick={onFechar}>
            {t("Cancelar")}
          </Button>
          <Button onClick={concluir} loading={ocupado}>
            {t(editando ? "Save project" : modo === "criar" ? "Criar projeto" : modo === "google-drive" ? "Conectar Google Drive" : "Importar projeto")}
          </Button>
        </Group>
      </Stack>
    </Modal>
  );
}
