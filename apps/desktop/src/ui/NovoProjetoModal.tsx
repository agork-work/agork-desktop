import { useEffect, useState } from "react";
import {
  ActionIcon,
  Alert,
  Badge,
  Button,
  Checkbox,
  ColorSwatch,
  Group,
  Input,
  Modal,
  Paper,
  Progress,
  ScrollArea,
  SegmentedControl,
  Select,
  Stack,
  Stepper,
  Text,
  Textarea,
  TextInput,
  ThemeIcon,
  Tooltip,
} from "@mantine/core";
import { IconCheck, IconFolder, IconFolderPlus, IconX } from "@tabler/icons-react";
import { listen } from "@tauri-apps/api/event";
import {
  cancelarClonagem,
  escolherPasta,
  inspecionarProjeto,
  pastaPadraoDosProjetos,
  PROJETO_RASCUNHO,
  salvarProjeto,
  type ProjectSetupInput,
  type ProjectSetupResult,
} from "../api/project";
import {
  desconectarGitHubApp,
  escolherChaveSsh,
  lerConfiguracaoGit,
  statusGitHubApp,
  type GitHubAppStatus,
  type GitHubOwnerRepo,
  type SshProfile,
} from "../api/git";
import { GitHubConnectModal } from "./GitHubConnectModal";
import { SeletorRepositorios } from "./SeletorRepositorios";
import type { ProjectGitConfig, ProjectInfo } from "../api/types";
import { useT, useTextoDoErro } from "./i18n";
import { useConfirmar } from "./Confirmacao";
import "./project-modal.css";
import { CORES_PROJETO, corDoProjeto, ICONES_PROJETO, iconeDoProjeto } from "./project-appearance";
import { getProjectLocalSettings, saveProjectLocalSettings, type ProjectFocus } from "./project-settings-store";
import { getProjectWorkProfile, saveProjectWorkProfile } from "../api/work-profiles";

interface Props {
  aberto: boolean;
  onFechar: () => void;
  onCriado: (projeto: ProjectInfo) => void;
  projetoParaEditar?: ProjectInfo | null;
}

const GIT_PADRAO: ProjectGitConfig = { protocol: null, sshKeyPaths: [], sshHost: null };
const ULTIMO_PASSO = 2;

const nomeDaPasta = (caminho: string) => caminho.split(/[/\\]/).filter(Boolean).pop() ?? caminho;

// Mesma regra de `nome_de_pasta` no backend: o usuário vê onde os clones vão ficar.
const pastaDoNome = (nome: string) =>
  nome.split(/[^\p{L}\p{N}\-_.]+/u).filter(Boolean).join("-").replace(/^\.+|\.+$/g, "") || "projeto";

const ehHostGit = (perfil: SshProfile) =>
  perfil.user === "git" || /git|bitbucket|azure/i.test(`${perfil.host} ${perfil.hostname ?? ""}`);

// Três passos, nesta ordem: projeto, conexão e contexto. A conexão vem antes porque o contexto
// lista os repositórios da conta conectada. O mesmo formulário edita um projeto existente.
export function NovoProjetoModal({ aberto, onFechar, onCriado, projetoParaEditar = null }: Props) {
  const t = useT();
  const confirmar = useConfirmar();
  const textoDoErro = useTextoDoErro();
  const editando = projetoParaEditar !== null;
  const conexao = projetoParaEditar?.root ?? PROJETO_RASCUNHO;

  const [passo, setPasso] = useState(0);
  const [nome, setNome] = useState("");
  const [descricao, setDescricao] = useState("");
  const [foco, setFoco] = useState<ProjectFocus>("general");
  const [modo, setModo] = useState<"create" | "import">("create");
  const [pastaImportada, setPastaImportada] = useState<string | null>(null);
  const [erroPasta, setErroPasta] = useState(false);
  const [icone, setIcone] = useState("folder");
  const [cor, setCor] = useState("blue");
  const [gitConfig, setGitConfig] = useState<ProjectGitConfig>(GIT_PADRAO);
  const [perfisSsh, setPerfisSsh] = useState<SshProfile[]>([]);
  const [chavesDisponiveis, setChavesDisponiveis] = useState<string[]>([]);
  const [github, setGithub] = useState<GitHubAppStatus | null>(null);
  const [githubModalAberto, setGithubModalAberto] = useState(false);
  // Ao criar, a primeira pasta é a principal. Ao editar, a principal é fixa e fica fora da lista.
  const [pastas, setPastas] = useState<string[]>([]);
  const [repositorios, setRepositorios] = useState<GitHubOwnerRepo[]>([]);
  const [pastaBase, setPastaBase] = useState("");
  const [erroNome, setErroNome] = useState<string | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [ocupado, setOcupado] = useState(false);
  const [cancelando, setCancelando] = useState(false);
  const [progresso, setProgresso] = useState<{ done: number; total: number } | null>(null);
  const [resultado, setResultado] = useState<ProjectSetupResult | null>(null);
  const conexaoGithub = !editando && modo === "import" && pastaImportada ? pastaImportada : conexao;

  useEffect(() => {
    if (!aberto) return;
    let ativo = true;
    setPasso(0);
    setNome(projetoParaEditar?.appearance?.displayName || projetoParaEditar?.name || "");
    setDescricao(projetoParaEditar?.description ?? "");
    setFoco(projetoParaEditar ? getProjectLocalSettings(projetoParaEditar.root).focus : "general");
    if (projetoParaEditar) {
      const initialFocus = getProjectLocalSettings(projetoParaEditar.root).focus;
      void getProjectWorkProfile(projetoParaEditar.root)
        .then((focus) => {
          if (ativo && focus) setFoco((current) => current === initialFocus ? focus : current);
        })
        .catch((e) => { if (ativo) setErro(textoDoErro(e)); });
    }
    setModo("create");
    setPastaImportada(null);
    setErroPasta(false);
    setIcone(projetoParaEditar?.appearance?.icon ?? "folder");
    setCor(projetoParaEditar?.appearance?.color ?? "blue");
    setGitConfig(projetoParaEditar?.gitConfig ?? GIT_PADRAO);
    setPastas(projetoParaEditar?.directories ?? []);
    setRepositorios([]);
    setErro(null);
    setErroNome(null);
    setResultado(null);
    setGithub(null);
    void pastaPadraoDosProjetos()
      .then((pasta) => { if (ativo) setPastaBase(pasta); })
      .catch((e) => { if (ativo) setErro(textoDoErro(e)); });
    void lerConfiguracaoGit()
      .then((config) => {
        if (!ativo) return;
        setPerfisSsh(config.sshProfiles);
        setChavesDisponiveis([
          ...new Set(
            [...config.sshProfiles.map((perfil) => perfil.identityFile), config.sshKeyPath].filter(
              (path): path is string => Boolean(path),
            ),
          ),
        ]);
      })
      .catch(() => {
        if (!ativo) return;
        setPerfisSsh([]);
        setChavesDisponiveis([]);
      });
    return () => { ativo = false; };
  }, [aberto, conexao, projetoParaEditar, textoDoErro]);

  useEffect(() => {
    if (!aberto) return;
    let ativo = true;
    setGithub(null);
    void statusGitHubApp(conexaoGithub)
      .then((status) => { if (ativo) setGithub(status); })
      .catch(() => {});
    return () => { ativo = false; };
  }, [aberto, conexaoGithub]);

  useEffect(() => {
    if (!ocupado) return;
    let parar: (() => void) | undefined;
    let encerrado = false;
    void listen<{ done: number; total: number }>("project-setup-progress", (event) => setProgresso(event.payload))
      .then((unlisten) => { if (encerrado) unlisten(); else parar = unlisten; })
      .catch(() => {});
    return () => {
      encerrado = true;
      parar?.();
    };
  }, [ocupado]);

  const fechar = () => {
    if (ocupado) return;
    onFechar();
  };

  const irPara = (proximo: number) => {
    if (ocupado) return;
    if (!editando && proximo > 0 && modo === "import" && !pastaImportada) {
      setErroPasta(true);
      setPasso(0);
      return;
    }
    if (proximo > passo && !nome.trim()) {
      setErroNome(t("Informe o nome do projeto."));
      setPasso(0);
      return;
    }
    setErro(null);
    setPasso(proximo);
  };

  const tentar = async (acao: () => Promise<void>) => {
    try {
      setErro(null);
      await acao();
    } catch (e) {
      setErro(textoDoErro(e));
    }
  };

  const adicionarPasta = () =>
    tentar(async () => {
      const pasta = await escolherPasta();
      if (pasta && pasta !== projetoParaEditar?.root) setPastas((atuais) => (atuais.includes(pasta) ? atuais : [...atuais, pasta]));
    });

  const importarPasta = () => tentar(async () => {
    const pasta = await escolherPasta();
    if (!pasta) return;
    const existente = await inspecionarProjeto(pasta);
    setPastaImportada(pasta);
    setErroPasta(false);
    setNome(existente.appearance?.displayName || existente.name || nomeDaPasta(pasta));
    setDescricao(existente.description ?? "");
    setIcone(existente.appearance?.icon ?? "folder");
    setCor(existente.appearance?.color ?? "blue");
    setGitConfig(existente.gitConfig ?? GIT_PADRAO);
    setPastas(existente.directories ?? []);
    const initialFocus = getProjectLocalSettings(existente.root).focus;
    setFoco(initialFocus);
    const focus = await getProjectWorkProfile(existente.root);
    if (focus) setFoco((current) => current === initialFocus ? focus : current);
  });

  const mudarLocal = () =>
    tentar(async () => {
      const pasta = await escolherPasta();
      if (pasta) setPastaBase(pasta);
    });

  const adicionarChaves = () =>
    tentar(async () => {
      const paths = await escolherChaveSsh();
      if (!paths?.length) return;
      setChavesDisponiveis((atuais) => [...new Set([...atuais, ...paths])]);
      setGitConfig((atual) => ({ ...atual, sshKeyPaths: [...new Set([...atual.sshKeyPaths, ...paths])] }));
    });

  const enviar = async (input: ProjectSetupInput) => {
    setOcupado(true);
    setCancelando(false);
    setProgresso(null);
    setErro(null);
    try {
      const salvo = await salvarProjeto(input);
      saveProjectLocalSettings(salvo.project.root, { focus: foco });
      onCriado(salvo.project);
      try {
        await saveProjectWorkProfile(salvo.project.root, foco);
      } catch (error) {
        setErro(`Projeto salvo. Não foi possível persistir o perfil de trabalho. ${textoDoErro(error)}`);
        return;
      }
      if (salvo.failures.length > 0) setResultado(salvo);
      else onFechar();
    } catch (e) {
      setErro(textoDoErro(e));
    } finally {
      setOcupado(false);
    }
  };

  const dadosDoProjeto = {
    name: nome.trim(),
    description: descricao.trim(),
    icon: icone,
    color: cor,
    gitConfig: gitConfig.protocol ? gitConfig : null,
    baseDir: pastaBase,
  };

  const concluir = () => {
    if (!nome.trim()) {
      irPara(passo + 1);
      return;
    }
    void enviar({
      ...dadosDoProjeto,
      root: projetoParaEditar?.root ?? null,
      directories: !editando && modo === "import" && pastaImportada
        ? [pastaImportada, ...pastas.filter((pasta) => pasta !== pastaImportada)]
        : pastas,
      repositories: repositorios.map((repo) => repo.fullName),
    });
  };

  const tentarClonarDeNovo = () => {
    if (!resultado) return;
    void enviar({
      ...dadosDoProjeto,
      root: resultado.project.root,
      // Uma pasta que já tinha configuração Git a manteve na criação.
      gitConfig: resultado.project.gitConfig,
      directories: resultado.project.directories ?? [],
      repositories: resultado.failures.map((falha) => falha.repository),
    });
  };

  const Icone = iconeDoProjeto(icone);
  const hex = corDoProjeto(cor);

  const conteudoProjeto = (
    <Stack gap="md">
      {!editando && (
        <>
          <SegmentedControl
            fullWidth
            aria-label={t("Tipo de projeto")}
            value={modo}
            onChange={(valor) => { setModo(valor as "create" | "import"); setErroPasta(false); }}
            data={[
              { value: "create", label: t("Criar novo projeto") },
              { value: "import", label: t("Importar projeto existente") },
            ]}
          />
          {modo === "import" && (
            <Group>
              <Button variant="default" onClick={() => void importarPasta()}>{t("Escolher pasta")}</Button>
              {pastaImportada && <Text size="sm" style={{ overflowWrap: "anywhere" }}>{pastaImportada}</Text>}
              {erroPasta && <Input.Error role="alert">{t("Escolha a pasta do projeto existente.")}</Input.Error>}
            </Group>
          )}
        </>
      )}
      <Group align="flex-end" gap="sm" wrap="nowrap">
        <ThemeIcon size={36} radius="md" variant="light" color={hex}>
          <Icone size={20} />
        </ThemeIcon>
        <TextInput
          flex={1}
          label={t("Nome do projeto")}
          placeholder={t("ex.: Loja virtual")}
          value={nome}
          onChange={(e) => {
            setNome(e.currentTarget.value);
            setErroNome(null);
          }}
          maxLength={80}
          required
          data-autofocus
        />
      </Group>
      {erroNome && <Input.Error role="alert">{erroNome}</Input.Error>}
      <Textarea
        label={t("Descrição")}
        description={t("O que é este projeto? Os agentes recebem este texto.")}
        value={descricao}
        onChange={(e) => setDescricao(e.currentTarget.value)}
        maxLength={2000}
        autosize
        minRows={2}
        maxRows={5}
      />
      <Input.Wrapper label={t("Foco do projeto")} labelElement="div">
        <SegmentedControl
          mt={4}
          fullWidth
          aria-label={t("Foco do projeto")}
          value={foco}
          onChange={(valor) => setFoco(valor as ProjectFocus)}
          data={[
            { value: "general", label: "General" },
            { value: "devops", label: "DevOps" },
            { value: "developer", label: "Developer" },
          ]}
        />
      </Input.Wrapper>
      <Input.Wrapper label={t("Ícone")} labelElement="div">
          <Group gap={2} mt={4} role="group" aria-label={t("Ícone")}>
            {ICONES_PROJETO.map(([id, Opcao]) => (
              <Tooltip key={id} label={t(`icone.${id}`)}>
                <ActionIcon
                  size={32}
                  variant={icone === id ? "light" : "subtle"}
                  color={icone === id ? hex : "gray"}
                  aria-label={t(`icone.${id}`)}
                  aria-pressed={icone === id}
                  onClick={() => setIcone(id)}
                >
                  <Opcao size={19} stroke={1.6} />
                </ActionIcon>
              </Tooltip>
            ))}
          </Group>
      </Input.Wrapper>
      <Input.Wrapper label={t("Cor")} labelElement="div">
        <Group gap={8} mt={4} role="group" aria-label={t("Cor")}>
          {CORES_PROJETO.map(([id, valor]) => (
            <Tooltip key={id} label={t(`cor.${id}`)}>
              <ColorSwatch
                component="button"
                type="button"
                color={valor}
                size={26}
                aria-label={t(`cor.${id}`)}
                aria-pressed={cor === id}
                onClick={() => setCor(id)}
                style={{ cursor: "pointer", color: "white" }}
              >
                {cor === id && <IconCheck size={15} stroke={3} />}
              </ColorSwatch>
            </Tooltip>
          ))}
        </Group>
      </Input.Wrapper>
    </Stack>
  );

  const opcaoDoPerfil = (perfil: SshProfile) => ({
    value: perfil.host,
    label: perfil.hostname && perfil.hostname !== perfil.host ? `${perfil.host} (${perfil.hostname})` : perfil.host,
  });
  const cartaoGitHub = (texto: string) => (
    <Paper p="sm" radius="md" withBorder>
      <Group justify="space-between" wrap="nowrap" gap="sm">
        <Stack gap={2} style={{ minWidth: 0 }}>
          <Group gap="xs">
            <Text size="sm" fw={500}>GitHub</Text>
            {github?.connected && <Badge size="xs" variant="light" color="green">{t("Conectado")}</Badge>}
          </Group>
          <Text size="xs" c="dimmed">
            {github?.connected ? `@${github.login}${github.name ? ` · ${github.name}` : ""}` : texto}
          </Text>
          {github?.errorKind && (
            <Text size="xs" c="orange" role="status">{t(github.errorKind === "offline"
              ? "Sem conexão com o GitHub."
              : github.errorKind === "invalid_token"
                ? "Token do GitHub inválido ou expirado."
                : "GitHub temporariamente indisponível.")}</Text>
          )}
        </Stack>
        <Group gap="xs" wrap="nowrap">
          {github?.connected && (
            <Button
              size="xs"
              variant="subtle"
              color="red"
              onClick={() => void tentar(async () => {
                if (editando && !(await confirmar({ titulo: t("Desconectar GitHub?"), texto: t("O Agork deixa de ver pull requests, issues e pipelines até você conectar de novo."), acao: t("Desconectar") }))) return;
                await desconectarGitHubApp(conexaoGithub);
                setGithub(null);
                setRepositorios([]);
              })}
            >
              {t("Desconectar")}
            </Button>
          )}
          <Button size="xs" variant="light" onClick={() => setGithubModalAberto(true)}>
            {t(github?.connected ? "Trocar conta" : "Conectar")}
          </Button>
        </Group>
      </Group>
    </Paper>
  );

  const conteudoConexao = (
    <Stack gap="md">
      {perfisSsh.length > 0 ? (
        <Select
          label={t("Perfil do Git")}
          description={t("Hosts encontrados em ~/.ssh/config. Escolher um perfil usa SSH.")}
          placeholder={t("Configuração padrão do Git")}
          clearable
          data={[
            { group: t("Hosts do Git"), items: perfisSsh.filter(ehHostGit).map(opcaoDoPerfil) },
            { group: t("Outros hosts"), items: perfisSsh.filter((perfil) => !ehHostGit(perfil)).map(opcaoDoPerfil) },
          ].filter((grupo) => grupo.items.length > 0)}
          value={gitConfig.sshHost}
          onChange={(sshHost) =>
            setGitConfig((atual) => ({ ...atual, sshHost, protocol: sshHost ? "ssh" : atual.protocol }))
          }
        />
      ) : (
        <Text size="sm" c="dimmed">
          {t("Nenhum perfil encontrado em ~/.ssh/config. O projeto usa a configuração padrão do Git.")}
        </Text>
      )}
      <Input.Wrapper
        label={t("Transporte")}
        description={t("Como o Git baixa e envia código neste projeto.")}
        labelElement="div"
      >
        <SegmentedControl
          mt={6}
          fullWidth
          aria-label={t("Transporte")}
          value={gitConfig.protocol ?? "padrao"}
          onChange={(valor) =>
            setGitConfig((atual) =>
              valor === "ssh" ? { ...atual, protocol: "ssh" } : { ...GIT_PADRAO, protocol: valor === "https" ? "https" : null },
            )
          }
          data={[
            { value: "padrao", label: t("Padrão") },
            { value: "ssh", label: "SSH" },
            { value: "https", label: "HTTPS" },
          ]}
        />
      </Input.Wrapper>
      {gitConfig.protocol === "ssh" && (
        <Stack gap="xs">
          <Checkbox.Group
            label={t("SSH keys for this project")}
            value={gitConfig.sshKeyPaths}
            onChange={(sshKeyPaths) => setGitConfig((atual) => ({ ...atual, sshKeyPaths }))}
          >
            <Stack gap="xs" mt="xs">
              {[...new Set([...chavesDisponiveis, ...gitConfig.sshKeyPaths])].map((path) => (
                <Checkbox key={path} value={path} label={path} />
              ))}
            </Stack>
          </Checkbox.Group>
          <Button size="xs" variant="default" style={{ alignSelf: "flex-start" }} onClick={() => void adicionarChaves()}>
            {t("Choose SSH keys")}
          </Button>
        </Stack>
      )}
      {cartaoGitHub(t("Conecte para escolher repositórios no próximo passo. Projetos só com pastas locais não precisam."))}
    </Stack>
  );

  const linhaDaPasta = (pasta: string, principal: boolean, acoes?: React.ReactNode) => (
    <Paper key={pasta} withBorder p="xs" radius="md">
      <Group justify="space-between" wrap="nowrap" gap="xs">
        <Group gap="xs" wrap="nowrap" style={{ minWidth: 0 }}>
          <IconFolder size={18} stroke={1.6} style={{ flexShrink: 0 }} />
          <Stack gap={0} style={{ minWidth: 0 }}>
            <Group gap={6} wrap="nowrap">
              <Text size="sm" fw={500} truncate>{nomeDaPasta(pasta)}</Text>
              {principal && <Badge size="xs" variant="light">{t("Principal")}</Badge>}
            </Group>
            <Text size="xs" c="dimmed" truncate title={pasta}>{pasta}</Text>
          </Stack>
        </Group>
        {acoes}
      </Group>
    </Paper>
  );

  const usaPastaDoAgork = repositorios.length > 0 || (!editando && pastas.length === 0 && !(modo === "import" && pastaImportada));
  const separador = pastaBase.includes("\\") ? "\\" : "/";

  const conteudoContexto = (
    <Stack gap="md">
      <Stack gap="xs">
        <Group justify="space-between">
          <Text size="sm" fw={500}>{t("Pastas")}</Text>
          <Button size="xs" variant="default" leftSection={<IconFolderPlus size={15} />} onClick={() => void adicionarPasta()}>
            {t("Adicionar pasta")}
          </Button>
        </Group>
        {projetoParaEditar && linhaDaPasta(projetoParaEditar.root, true)}
        {pastas.map((pasta, indice) =>
          linhaDaPasta(
            pasta,
            !editando && indice === 0,
            <Group gap={4} wrap="nowrap">
              {!editando && indice > 0 && (
                <Button
                  size="compact-xs"
                  variant="subtle"
                  onClick={() => setPastas((atuais) => [pasta, ...atuais.filter((item) => item !== pasta)])}
                >
                  {t("Tornar principal")}
                </Button>
              )}
              <ActionIcon
                variant="subtle"
                color="gray"
                aria-label={t("Remover {nome} do contexto", { nome: nomeDaPasta(pasta) })}
                onClick={() => setPastas((atuais) => atuais.filter((item) => item !== pasta))}
              >
                <IconX size={16} />
              </ActionIcon>
            </Group>,
          ),
        )}
        <Text size="xs" c="dimmed">
          {!editando && pastas.length === 0
            ? t("Nenhuma pasta adicionada.")
            : t("Os agentes trabalham na pasta principal e também podem usar as outras.")}
        </Text>
      </Stack>

      <Stack gap="xs">
        <Text size="sm" fw={500}>{t("Repositórios do GitHub")}</Text>
        {github?.connected ? (
          <SeletorRepositorios
            key={`${conexaoGithub}:${github.login}`}
            projectPath={conexaoGithub}
            selecionados={repositorios}
            onChange={setRepositorios}
          />
        ) : (
          cartaoGitHub(t("Conecte sua conta para adicionar um repositório, vários ou uma organização inteira."))
        )}
      </Stack>
    </Stack>
  );

  const destino = usaPastaDoAgork && pastaBase && (
        <Group justify="space-between" wrap="nowrap" gap="xs">
          <Text size="xs" c="dimmed" style={{ overflowWrap: "anywhere" }}>
            {repositorios.length > 0
              ? t("Os repositórios serão clonados em")
              : t("Sem pastas nem repositórios, o projeto começa em uma pasta vazia")}
            {": "}
            <Text span inherit c="var(--mantine-color-text)">
              {pastaBase.replace(/[/\\]$/, "")}{separador}{pastaDoNome(nome)}
            </Text>
          </Text>
          <Button size="compact-xs" variant="subtle" style={{ flexShrink: 0 }} onClick={() => void mudarLocal()}>
            {t("Mudar local")}
          </Button>
        </Group>
      );

  const clonando = ocupado && progresso !== null && progresso.total > 0;

  return (
    <Modal
      opened={aberto}
      onClose={fechar}
      closeOnClickOutside={false}
      title={t(editando ? "Edit project settings" : "Novo projeto")}
      size={780}
      centered
      classNames={{ content: "project-modal__content", header: "project-modal__header", body: "project-modal__body" }}
    >
        {!resultado && !clonando && (
          <Stepper active={passo} onStepClick={irPara} size="sm" className="project-modal__fixed">
            <Stepper.Step label={t("Projeto")} />
            <Stepper.Step label={t("Conexão")} />
            <Stepper.Step label={t("Contexto")} />
          </Stepper>
        )}

        {resultado ? (
          <Alert color="yellow" variant="light" title={t("O projeto foi salvo, mas alguns repositórios não foram clonados")}>
            <ScrollArea.Autosize mah={260} type="auto">
              <Stack gap="xs">
                {resultado.failures.map((falha) => (
                  <div key={falha.repository}>
                    <Text size="sm" fw={500}>{falha.repository}</Text>
                    <Text size="xs" style={{ overflowWrap: "anywhere", whiteSpace: "pre-wrap" }}>{falha.message}</Text>
                  </div>
                ))}
              </Stack>
            </ScrollArea.Autosize>
          </Alert>
        ) : (
          // Durante a clonagem só o progresso interessa; o formulário volta se algo falhar.
          <div key={passo} className="project-modal__scroll" hidden={clonando}>
            <fieldset disabled={ocupado} style={{ border: 0, padding: 0, margin: 0, minWidth: 0 }}>
              {[conteudoProjeto, conteudoConexao, conteudoContexto][passo]}
            </fieldset>
          </div>
        )}

        {!resultado && !clonando && passo === ULTIMO_PASSO && destino}

        {clonando && (
          <Stack gap={6}>
            <Text size="sm" role="status">
              {cancelando ? t("Cancelando…") : t("Clonando repositórios: {done} de {total}", progresso)}
            </Text>
            <Progress value={(progresso.done / progresso.total) * 100} animated aria-label={t("Repositórios do GitHub")} />
          </Stack>
        )}

        {erro && (
          <Alert color="red" variant="light" style={{ overflowWrap: "anywhere" }}>
            {erro}
          </Alert>
        )}

        <Group
          justify="space-between"
          className="project-modal__fixed"
        >
          {clonando ? (
            <Button
              variant="subtle"
              disabled={cancelando}
              onClick={() => {
                setCancelando(true);
                void cancelarClonagem().catch(() => setCancelando(false));
              }}
            >
              {t("Cancelar clonagem")}
            </Button>
          ) : resultado ? (
            <span />
          ) : (
            <Button variant="subtle" onClick={fechar} disabled={ocupado}>
              {t("Cancelar")}
            </Button>
          )}
          {resultado ? (
            <Group gap="xs">
              <Button variant="default" onClick={tentarClonarDeNovo} loading={ocupado}>{t("Tentar de novo")}</Button>
              <Button onClick={fechar} disabled={ocupado}>{t("Concluir")}</Button>
            </Group>
          ) : (
            <Group gap="xs">
              {passo > 0 && (
                <Button variant="default" onClick={() => irPara(passo - 1)} disabled={ocupado}>
                  {t("Back")}
                </Button>
              )}
              {passo < ULTIMO_PASSO && (
                <Button variant={editando ? "default" : "filled"} onClick={() => irPara(passo + 1)} disabled={ocupado}>
                  {t("Next")}
                </Button>
              )}
              {(editando || passo === ULTIMO_PASSO) && (
                <Button onClick={concluir} loading={ocupado} disabled={usaPastaDoAgork && !pastaBase}>
                  {t(editando ? "Save project" : "Criar projeto")}
                </Button>
              )}
            </Group>
          )}
        </Group>
      <GitHubConnectModal
        opened={githubModalAberto}
        onClose={() => setGithubModalAberto(false)}
        projectPath={conexaoGithub}
        projectName={nome.trim() || null}
        onConnected={(status) => {
          setRepositorios([]);
          setGithub(status);
        }}
      />
    </Modal>
  );
}
