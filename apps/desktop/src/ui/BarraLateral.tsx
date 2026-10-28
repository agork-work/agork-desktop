import { ActionIcon, Button, Group, NavLink, ScrollArea, Stack, Text, TextInput, Tooltip } from "@mantine/core";
import { IconBriefcase, IconCode, IconDatabase, IconDeviceDesktop, IconFolder, IconMessage, IconPalette, IconPlus, IconRocket, IconSearch, IconSettings, IconTrash, IconWorld } from "@tabler/icons-react";
import type { ProjectInfo } from "../api/types";
import { useT } from "./i18n";
import type { ChatSession } from "./chat-types";

const projectIcon = { folder: IconFolder, code: IconCode, device: IconDeviceDesktop, globe: IconWorld, database: IconDatabase, palette: IconPalette, rocket: IconRocket, briefcase: IconBriefcase } as const;

interface Props {
  projetos: ProjectInfo[];
  chats: ChatSession[];
  chatAtualId: string | null;
  projetoAtual: ProjectInfo | null;
  busca: string;
  onBusca: (texto: string) => void;
  onMudarModo: (chat: boolean) => void;
  onAdicionar: () => void;
  modoChatAtivo: boolean;
  onAbrirProjeto: (projeto: ProjectInfo) => void;
  onAbrirChat: (chat: ChatSession) => void;
  onExcluirChat: (chat: ChatSession) => void;
  onExcluirProjeto: (projeto: ProjectInfo) => void;
  onConfiguracoes: () => void;
}

// Conteúdo da sidebar: busca, novo projeto, lista de projetos com o histórico de chats de cada um,
// e o ícone de configurações no rodapé.
export function BarraLateral({
  projetos,
  chats,
  chatAtualId,
  projetoAtual,
  busca,
  onBusca,
  onMudarModo,
  onAdicionar,
  modoChatAtivo,
  onAbrirProjeto,
  onAbrirChat,
  onExcluirChat,
  onExcluirProjeto,
  onConfiguracoes,
}: Props) {
  const t = useT();
  const termo = busca.trim().toLowerCase();
  const projetosFiltrados = termo
    ? projetos.filter((p) => p.name.toLowerCase().includes(termo))
    : projetos;
  const chatsFiltrados = termo
    ? chats.filter((chat) => (chat.title || t("Novo chat")).toLowerCase().includes(termo))
    : chats;

  return (
    <Stack h="100%" gap="sm">
      <TextInput
        placeholder={t("Buscar")}
        leftSection={<IconSearch size={16} />}
        value={busca}
        onChange={(e) => onBusca(e.currentTarget.value)}
        aria-label={t("Buscar")}
      />

      <Group gap="xs" align="center">
        <Group
          className="sidebar-mode-toggle"
          gap={2}
          p={3}
          role="group"
          aria-label={t("Modo de trabalho")}
          style={{ borderRadius: "var(--mantine-radius-md)", background: "var(--mantine-color-default)" }}
        >
          <Tooltip label={t("Modo chat")} position="right">
            <ActionIcon
              variant={modoChatAtivo ? "light" : "subtle"}
              color={modoChatAtivo ? "blue" : "gray"}
              onClick={() => onMudarModo(true)}
              aria-label={t("Modo chat")}
              aria-pressed={modoChatAtivo}
              size="md"
              radius="sm"
            >
              <IconMessage size={17} />
            </ActionIcon>
          </Tooltip>
          <Tooltip label={t("Modo código")} position="right">
            <ActionIcon
              variant={!modoChatAtivo ? "light" : "subtle"}
              color={!modoChatAtivo ? "blue" : "gray"}
              onClick={() => onMudarModo(false)}
              aria-label={t("Modo código")}
              aria-pressed={!modoChatAtivo}
              size="md"
              radius="sm"
            >
              <IconCode size={17} />
            </ActionIcon>
          </Tooltip>
        </Group>

        <Tooltip label={t(modoChatAtivo ? "Novo chat" : "Novo projeto")} position="right">
          <Button variant="subtle" color="gray" size="compact-sm" leftSection={<IconPlus size={16} />} onClick={onAdicionar} aria-label={t("New")}>
            {t("New")}
          </Button>
        </Tooltip>
      </Group>

      <Text size="xs" c="dimmed" fw={600} tt="uppercase">
        {t(modoChatAtivo ? "Histórico de mensagens" : "Projetos")}
      </Text>

      <ScrollArea flex={1} mih={0} type="auto">
        <Stack gap={2}>
          {modoChatAtivo && chatsFiltrados.length === 0 && (
            <Text size="sm" c="dimmed">
              {chats.length === 0 ? t("Nenhum chat ainda") : t("Nenhum resultado")}
            </Text>
          )}
          {!modoChatAtivo && projetosFiltrados.length === 0 && (
            <Text size="sm" c="dimmed">{projetos.length === 0 ? t("Nenhum projeto ainda") : t("Nenhum resultado")}</Text>
          )}
          {modoChatAtivo
            ? chatsFiltrados.map((chat) => (
                <NavLink
                  key={chat.id}
                  className="sidebar-list-item"
                  label={chat.title || t("Novo chat")}
                  active={chatAtualId === chat.id}
                  onClick={() => onAbrirChat(chat)}
                  rightSection={<ActionIcon variant="subtle" color="red" size="sm" aria-label={t("Excluir chat {name}", { name: chat.title || t("Novo chat") })} onClick={(event) => { event.stopPropagation(); onExcluirChat(chat); }}><IconTrash size={14} /></ActionIcon>}
                />
              ))
            : projetosFiltrados.map((projeto) => (
                <NavLink
                  key={projeto.root}
                  className="sidebar-list-item"
                  leftSection={(() => {
                    const ProjectIcon = projectIcon[projeto.appearance?.icon ?? "folder"];
                    return <ProjectIcon size={17} color={`var(--mantine-color-${projeto.appearance?.color ?? "blue"}-6)`} />;
                  })()}
                  label={projeto.name}
                  active={projetoAtual?.root === projeto.root}
                  onClick={() => onAbrirProjeto(projeto)}
                  rightSection={<ActionIcon variant="subtle" color="red" size="sm" aria-label={t("Remover projeto {name}", { name: projeto.name })} onClick={(event) => { event.stopPropagation(); onExcluirProjeto(projeto); }}><IconTrash size={14} /></ActionIcon>}
                />
              ))}
        </Stack>
      </ScrollArea>

      <Tooltip label={t("Configurações")} position="right">
        <ActionIcon variant="subtle" color="gray" onClick={onConfiguracoes} aria-label={t("Configurações")} size="lg">
          <IconSettings size={18} stroke={1.6} />
        </ActionIcon>
      </Tooltip>
    </Stack>
  );
}
