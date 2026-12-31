import { useEffect, useMemo, useState } from "react";
import { Alert, Anchor, Badge, Button, Checkbox, Group, Loader, Paper, ScrollArea, Select, Stack, Text, TextInput } from "@mantine/core";
import { IconSearch } from "@tabler/icons-react";
import { invoke } from "@tauri-apps/api/core";
import { listarDonosGitHub, listarRepositoriosDoDono, type GitHubOwner, type GitHubOwnerRepo } from "../api/git";
import { useT, useTextoDoErro } from "./i18n";

const URL_AUTORIZAR_ORGANIZACAO = "https://github.com/settings/connections/applications/Ov23liHC7SVqJe2Yj18r";

interface Props {
  /** Projeto dono da conexão do GitHub. */
  projectPath: string;
  selecionados: GitHubOwnerRepo[];
  onChange: (repositorios: GitHubOwnerRepo[]) => void;
}

function tamanhoLegivel(kb: number): string {
  if (kb < 1024) return `${kb} KB`;
  if (kb < 1024 * 1024) return `${Math.round(kb / 1024)} MB`;
  return `${(kb / 1024 / 1024).toFixed(1)} GB`;
}

// Escolha de um repositório, de vários ou de uma organização inteira da conta conectada.
export function SeletorRepositorios({ projectPath, selecionados, onChange }: Props) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const [donos, setDonos] = useState<GitHubOwner[]>([]);
  const [login, setLogin] = useState<string | null>(null);
  const [repositorios, setRepositorios] = useState<GitHubOwnerRepo[] | null>(null);
  const [busca, setBusca] = useState("");
  const [erro, setErro] = useState<string | null>(null);

  useEffect(() => {
    let ativo = true;
    listarDonosGitHub(projectPath)
      .then((lista) => {
        if (!ativo) return;
        setDonos(lista);
        // Quem tem organização costuma criar projetos dela; a conta pessoal continua na lista.
        setLogin((lista.find((dono) => dono.kind === "organization") ?? lista[0])?.login ?? null);
      })
      .catch((e) => {
        if (ativo) setErro(textoDoErro(e));
      });
    return () => {
      ativo = false;
    };
  }, [projectPath, textoDoErro]);

  const dono = donos.find((item) => item.login === login) ?? null;

  useEffect(() => {
    if (!dono) return;
    let ativo = true;
    setRepositorios(null);
    setErro(null);
    setBusca("");
    listarRepositoriosDoDono(projectPath, dono)
      .then((lista) => {
        if (ativo) setRepositorios(lista);
      })
      .catch((e) => {
        if (ativo) setErro(textoDoErro(e));
      });
    return () => {
      ativo = false;
    };
  }, [dono, projectPath, textoDoErro]);

  const nomesSelecionados = useMemo(() => new Set(selecionados.map((repo) => repo.fullName)), [selecionados]);
  const ativos = useMemo(() => (repositorios ?? []).filter((repo) => !repo.archived), [repositorios]);
  const termo = busca.trim().toLowerCase();
  const visiveis = (repositorios ?? []).filter((repo) => repo.fullName.toLowerCase().includes(termo));
  const marcados = ativos.filter((repo) => nomesSelecionados.has(repo.fullName)).length;
  const todos = ativos.length > 0 && marcados === ativos.length;

  const alternar = (repo: GitHubOwnerRepo) =>
    onChange(
      nomesSelecionados.has(repo.fullName)
        ? selecionados.filter((item) => item.fullName !== repo.fullName)
        : [...selecionados, repo],
    );

  const alternarTodos = () => {
    const nomes = new Set(ativos.map((repo) => repo.fullName));
    const outros = selecionados.filter((repo) => !nomes.has(repo.fullName));
    onChange(todos ? outros : [...outros, ...ativos]);
  };

  const tamanho = tamanhoLegivel(selecionados.reduce((soma, repo) => soma + repo.sizeKb, 0));

  return (
    <Stack gap="xs">
      <Group grow align="flex-end" gap="xs">
        <Select
          label={t("Conta ou organização")}
          data={donos.map((item) => item.login)}
          value={login}
          onChange={(value) => value && setLogin(value)}
          allowDeselect={false}
        />
        <TextInput
          label={t("Buscar repositório")}
          leftSection={<IconSearch size={14} />}
          value={busca}
          onChange={(e) => setBusca(e.currentTarget.value)}
        />
      </Group>

      {erro ? (
        <Alert color="red" variant="light">{erro}</Alert>
      ) : repositorios === null ? (
        <Group gap="xs" py="sm">
          <Loader size="xs" />
          <Text size="sm" c="dimmed">{t("Carregando repositórios…")}</Text>
        </Group>
      ) : (
        <Paper withBorder radius="md">
          {ativos.length > 0 && (
            <Checkbox
              p="xs"
              style={{ borderBottom: "1px solid var(--mantine-color-default-border)" }}
              checked={todos}
              indeterminate={marcados > 0 && !todos}
              onChange={alternarTodos}
              label={t(
                dono?.kind === "organization"
                  ? "Adicionar toda a organização ({count})"
                  : "Adicionar todos os meus repositórios ({count})",
                { count: ativos.length },
              )}
              description={ativos.length < repositorios.length ? t("Arquivados ficam de fora.") : undefined}
            />
          )}
          <ScrollArea.Autosize mah={200} type="auto">
            <Stack gap="xs" p="xs">
              {visiveis.map((repo) => (
                <Checkbox
                  key={repo.fullName}
                  checked={nomesSelecionados.has(repo.fullName)}
                  onChange={() => alternar(repo)}
                  label={
                    <Group gap={6}>
                      <Text size="sm">
                        {repo.fullName.startsWith(`${login}/`) ? repo.fullName.slice(login!.length + 1) : repo.fullName}
                      </Text>
                      {repo.private && <Badge size="xs" variant="default">{t("Privado")}</Badge>}
                      {repo.archived && <Badge size="xs" variant="default">{t("Arquivado")}</Badge>}
                    </Group>
                  }
                  description={repo.description ?? undefined}
                />
              ))}
              {visiveis.length === 0 && <Text size="sm" c="dimmed">{t("Nenhum repositório encontrado.")}</Text>}
            </Stack>
          </ScrollArea.Autosize>
        </Paper>
      )}

      <Group justify="space-between" gap="xs">
        {selecionados.length > 0 ? (
          <Group gap="xs">
            <Text size="sm" fw={500}>
              {t(
                selecionados.length === 1
                  ? "1 repositório selecionado ({tamanho})"
                  : "{count} repositórios selecionados ({tamanho})",
                { count: selecionados.length, tamanho },
              )}
            </Text>
            <Button size="compact-xs" variant="subtle" onClick={() => onChange([])}>{t("Limpar seleção")}</Button>
          </Group>
        ) : <span />}
        <Anchor
          component="button"
          type="button"
          size="xs"
          onClick={() => void invoke("open_external_url", { url: URL_AUTORIZAR_ORGANIZACAO })}
        >
          {t("Não vê sua organização? Autorize o Agork no GitHub")}
        </Anchor>
      </Group>
    </Stack>
  );
}
