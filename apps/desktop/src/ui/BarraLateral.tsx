import { useState } from "react";
import { ActionIcon, Badge, Box, Divider, Group, Loader, Menu, NavLink, ScrollArea, SegmentedControl, Stack, Text, Tooltip } from "@mantine/core";
import { spotlight } from "@mantine/spotlight";
import {
  IconArrowLeft,
  IconArrowRight,
  IconBox,
  IconBriefcase,
  IconCircleCheck,
  IconCode,
  IconDatabase,
  IconDeviceDesktop,
  IconDots,
  IconFolder,
  IconLayoutSidebarLeftCollapse,
  IconNetwork,
  IconPalette,
  IconPhoto,
  IconPin,
  IconPinnedFilled,
  IconPlayerPlay,
  IconPlayerStop,
  IconPlus,
  IconRocket,
  IconSearch,
  IconSettings,
  IconPuzzle,
  IconStack2,
  IconTrash,
  IconWorld,
} from "@tabler/icons-react";
import type { ProjectInfo } from "../api/types";
import type { SkillInfo } from "../api/skills";
import type { DockerStack } from "../api/docker";
import type { DockerSelection } from "./DockerWorkspace";
import { useT } from "./i18n";
import type { ChatSession } from "./chat-types";
import type { InboxItem } from "./inbox-types";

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

export interface ProjectThreadItem {
  id: string;
  title: string;
  status?: "running" | "in_progress" | "done" | "completed";
}

interface Props {
  projetos: ProjectInfo[];
  chats: ChatSession[];
  chatAtualId: string | null;
  projetoAtual: ProjectInfo | null;
  threadsPorProjeto: Record<string, ProjectThreadItem[]>;
  threadStatusPorId: Record<string, "running" | "completed">;
  threadSelecionadaId: string | null;
  showCompletedThreads?: boolean;
  busca: string;
  onMudarModo: (chat: boolean) => void;
  onAdicionar: () => void;
  modoChatAtivo: boolean;
  skillsAtivo?: boolean;
  skills?: SkillInfo[];
  skillSelecionadaPath?: string | null;
  onAbrirSkills?: () => void;
  onAbrirSkill?: (skill: SkillInfo) => void;
  containersAtivo?: boolean;
  onAbrirContainers?: () => void;
  inboxAtivo?: boolean;
  inboxItems?: InboxItem[];
  inboxSelecionadoId?: string | null;
  onSelecionarInboxItem?: (item: InboxItem) => void;
  webAtivo?: boolean;
  onAbrirWeb?: () => void;
  dockerStacks?: DockerStack[];
  dockerSelection?: DockerSelection | null;
  onSelectDocker?: (selection: DockerSelection) => void;
  onDockerContainerAction?: (action: "start" | "stop" | "remove", id: string) => void;
  onAbrirProjeto: (projeto: ProjectInfo) => void;
  onAbrirThread: (projeto: ProjectInfo, threadId: string) => void;
  onAbrirChat: (chat: ChatSession) => void;
  onExcluirChat: (chat: ChatSession) => void;
  onExcluirProjeto: (projeto: ProjectInfo) => void;
  onEditarProjeto?: (projeto: ProjectInfo) => void;
  onConfiguracoes: () => void;
  onMinimizarSidebar?: () => void;
  podeVoltar?: boolean;
  podeAvancar?: boolean;
  onVoltar?: () => void;
  onAvancar?: () => void;
}

// Conteúdo da sidebar: novo projeto/chat, lista de projetos com suas threads como subitens
// e o ícone de configurações no rodapé.
export function BarraLateral({
  projetos,
  chats,
  chatAtualId,
  projetoAtual,
  threadsPorProjeto,
  threadStatusPorId,
  threadSelecionadaId,
  showCompletedThreads = false,
  busca,
  onMudarModo: _onMudarModo,
  onAdicionar,
  modoChatAtivo,
  skillsAtivo = false,
  skills = [],
  skillSelecionadaPath = null,
  onAbrirSkills: _onAbrirSkills,
  onAbrirSkill,
  containersAtivo = false,
  onAbrirContainers: _onAbrirContainers,
  inboxAtivo = false,
  inboxItems = [],
  inboxSelecionadoId = null,
  onSelecionarInboxItem,
  webAtivo: _webAtivo = false,
  onAbrirWeb: _onAbrirWeb,
  dockerStacks = [],
  dockerSelection = null,
  onSelectDocker,
  onDockerContainerAction,
  onAbrirProjeto,
  onAbrirThread,
  onAbrirChat,
  onExcluirChat,
  onExcluirProjeto,
  onEditarProjeto,
  onConfiguracoes: _onConfiguracoes,
  onMinimizarSidebar,
  podeVoltar = false,
  podeAvancar = false,
  onVoltar,
  onAvancar,
}: Props) {
  const t = useT();
  const [abertos, setAbertos] = useState<Record<string, boolean>>({});
  const [stacksAbertas, setStacksAbertas] = useState<Record<string, boolean>>({});
  const [containersAbertos, setContainersAbertos] = useState<Record<string, boolean>>({});
  const [projetoHover, setProjetoHover] = useState<string | null>(null);
  const [menuProjetoAberto, setMenuProjetoAberto] = useState<string | null>(null);
  const [inboxFiltro, setInboxFiltro] = useState<"unread" | "all">("all");
  const [pinnedRoots, setPinnedRoots] = useState<string[]>(() => {
    try {
      const raw = localStorage.getItem("agork.pinnedProjects");
      return raw ? (JSON.parse(raw) as string[]) : [];
    } catch {
      return [];
    }
  });
  const alternarPin = (root: string) => {
    setPinnedRoots((atual) => {
      const proximo = atual.includes(root) ? atual.filter((item) => item !== root) : [root, ...atual];
      try {
        localStorage.setItem("agork.pinnedProjects", JSON.stringify(proximo));
      } catch {
        // Ignora falha de armazenamento local.
      }
      return proximo;
    });
  };
  const termo = busca.trim().toLowerCase();
  const projetosBase = termo
    ? projetos.filter((p) => {
        if (p.name.toLowerCase().includes(termo)) return true;
        const threads = threadsPorProjeto[p.root] ?? [];
        return threads.some((thread) => thread.title.toLowerCase().includes(termo));
      })
    : projetos;
  const projetosFiltrados = [...projetosBase].sort((a, b) => {
    const aPin = pinnedRoots.includes(a.root) ? 1 : 0;
    const bPin = pinnedRoots.includes(b.root) ? 1 : 0;
    return bPin - aPin;
  });
  const chatsFiltrados = termo
    ? chats.filter((chat) => (chat.title || t("Novo chat")).toLowerCase().includes(termo))
    : chats;
  const skillsFiltradas = termo
    ? skills.filter((skill) =>
        skill.name.toLowerCase().includes(termo) ||
        skill.description.toLowerCase().includes(termo),
      )
    : skills;

  return (
    <Stack h="100%" gap="sm">
      <Group
        h={52}
        justify="flex-start"
        align="center"
        gap={4}
        wrap="nowrap"
        data-tauri-drag-region
        style={{
          flexShrink: 0,
          margin: "-16px -8px 0 -8px",
          padding: "0 8px 0 12px",
        }}
      >
        {onMinimizarSidebar && (
          <Tooltip label={t("Recolher sidebar")} position="bottom">
            <ActionIcon variant="subtle" color="gray" size="sm" onClick={onMinimizarSidebar} aria-label={t("Recolher sidebar")}>
              <IconLayoutSidebarLeftCollapse size={16} />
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

      <ScrollArea flex={1} mih={0} type="auto">
        <Stack gap={1}>
          {inboxAtivo && (
            <Box px={4} pb="xs">
              <SegmentedControl
                fullWidth
                size="xs"
                value={inboxFiltro}
                onChange={(val) => setInboxFiltro(val as "unread" | "all")}
                data={[
                  { label: t("Todas"), value: "all" },
                  { label: `${t("Não lidas")} (${inboxItems.filter((i) => !i.read).length})`, value: "unread" },
                ]}
              />
            </Box>
          )}
          {!inboxAtivo && !containersAtivo && (
            <Tooltip label={t(skillsAtivo ? "Nova skill" : modoChatAtivo ? "Novo chat" : "Novo projeto")} position="right">
              <NavLink
                className="sidebar-list-item"
                leftSection={<IconPlus size={17} />}
                label={t("New")}
                onClick={onAdicionar}
                aria-label={t("New")}
              />
            </Tooltip>
          )}
          {inboxAtivo && (() => {
            const filtrados = inboxFiltro === "unread" ? inboxItems.filter((i) => !i.read) : inboxItems;
            if (filtrados.length === 0) {
              return (
                <Text size="sm" c="dimmed" px="xs" py="xs">
                  {inboxFiltro === "unread" ? t("Nenhuma mensagem não lida.") : t("Caixa de entrada vazia.")}
                </Text>
              );
            }
            return filtrados.map((item) => (
              <NavLink
                key={item.id}
                className="sidebar-list-item"
                active={inboxSelecionadoId === item.id}
                onClick={() => onSelecionarInboxItem?.(item)}
                leftSection={
                  <span
                    style={{
                      display: "inline-block",
                      width: 8,
                      height: 8,
                      borderRadius: "50%",
                      background: item.read ? "transparent" : "var(--mantine-color-blue-5)",
                      flexShrink: 0,
                    }}
                  />
                }
                label={
                  <Group justify="space-between" gap={4} wrap="nowrap">
                    <Text size="xs" fw={item.read ? 400 : 650} truncate="end">
                      {item.title}
                    </Text>
                    <Text size="xs" c="dimmed" ff="monospace" style={{ fontSize: 10, flexShrink: 0 }}>
                      {item.id}
                    </Text>
                  </Group>
                }
                description={
                  <Group justify="space-between" gap={4} wrap="nowrap">
                    <Text size="xs" c="dimmed" truncate="end" style={{ fontSize: 11 }}>
                      {item.projectName}
                    </Text>
                    <Badge
                      size="xs"
                      variant="light"
                      color={
                        item.status === "pending" ? "yellow"
                          : item.status === "approved" ? "green"
                            : item.status === "rejected" ? "red"
                              : "teal"
                      }
                    >
                      {item.status === "pending" ? t("Pendente")
                        : item.status === "approved" ? t("Aprovado")
                          : item.status === "rejected" ? t("Reprovado")
                            : t("Concluído")}
                    </Badge>
                  </Group>
                }
              />
            ));
          })()}
          {!inboxAtivo && containersAtivo && dockerStacks.length === 0 && (
            <Text size="sm" c="dimmed">
              {t("Nenhum container ou stack Docker encontrado.")}
            </Text>
          )}
          {!inboxAtivo && !containersAtivo && skillsAtivo && skillsFiltradas.length === 0 && (
            <Text size="sm" c="dimmed">
              {skills.length === 0 ? t("Nenhuma skill ainda") : t("Nenhum resultado")}
            </Text>
          )}
          {!inboxAtivo && !containersAtivo && !skillsAtivo && modoChatAtivo && chatsFiltrados.length === 0 && (
            <Text size="sm" c="dimmed">
              {chats.length === 0 ? t("Nenhum chat ainda") : t("Nenhum resultado")}
            </Text>
          )}
          {!inboxAtivo && !containersAtivo && !skillsAtivo && !modoChatAtivo && projetosFiltrados.length === 0 && (
            <Text size="sm" c="dimmed">
              {projetos.length === 0 ? t("Nenhum projeto ainda") : t("Nenhum resultado")}
            </Text>
          )}
          {inboxAtivo ? null : containersAtivo
            ? dockerStacks.map((stack, stackIndex) => {
                const aberta = Boolean(stacksAbertas[stack.name]);
                const stackSelecionada =
                  dockerSelection?.stackName === stack.name;
                return (
                  <Box key={stack.name}>
                    {stackIndex > 0 && <Divider my="xs" />}
                    <NavLink
                      className="sidebar-list-item"
                      leftSection={<IconStack2 size={16} />}
                      label={
                        <Group justify="space-between" wrap="nowrap" gap={4}>
                          <Text size="sm" fw={600} truncate="end">
                            {stack.name}
                          </Text>
                          <Badge size="xs" variant="light">
                            {stack.containers.length}
                          </Badge>
                        </Group>
                      }
                      active={stackSelecionada}
                      onClick={() => {
                        setStacksAbertas((prev) => ({ ...prev, [stack.name]: !aberta }));
                        onSelectDocker?.({ kind: "stack", stackName: stack.name, section: "containers" });
                      }}
                    />
                    {aberta && (
                      <Stack gap={2} pl="sm">
                        <NavLink
                          className="sidebar-list-item"
                          leftSection={<IconBox size={14} />}
                          label={<Text size="xs" fw={600}>{t("Containers")}</Text>}
                          active={dockerSelection?.kind === "stack" && dockerSelection.stackName === stack.name && dockerSelection.section === "containers"}
                          onClick={() => {
                            setContainersAbertos((prev) => ({ ...prev, [stack.name]: !(prev[stack.name] ?? true) }));
                            onSelectDocker?.({ kind: "stack", stackName: stack.name, section: "containers" });
                          }}
                        />
                        {(containersAbertos[stack.name] ?? true) && (
                          <Stack gap={2} pl="sm">
                            {stack.containers.map((c) => {
                              const running = c.state === "running";
                              return (
                                <NavLink
                                  key={c.id}
                                  className="sidebar-list-item"
                                  active={dockerSelection?.kind === "container" && dockerSelection.containerId === c.id}
                                  label={
                                    <Text size="xs" truncate="end" title={c.name}>
                                      {c.name}
                                    </Text>
                                  }
                                  description={
                                    <Text size="10px" c={running ? "green" : "dimmed"} truncate="end">
                                      {c.status || c.state}
                                    </Text>
                                  }
                                  onClick={() => onSelectDocker?.({ kind: "container", stackName: stack.name, containerId: c.id })}
                                  rightSection={
                                    <Group gap={2} wrap="nowrap" onClick={(e) => e.stopPropagation()}>
                                      {running ? (
                                        <ActionIcon
                                          variant="subtle"
                                          color="orange"
                                          size="xs"
                                          aria-label={t("Parar")}
                                          onClick={() => onDockerContainerAction?.("stop", c.id)}
                                        >
                                          <IconPlayerStop size={12} />
                                        </ActionIcon>
                                      ) : (
                                        <ActionIcon
                                          variant="subtle"
                                          color="green"
                                          size="xs"
                                          aria-label={t("Iniciar")}
                                          onClick={() => onDockerContainerAction?.("start", c.id)}
                                        >
                                          <IconPlayerPlay size={12} />
                                        </ActionIcon>
                                      )}
                                      <ActionIcon
                                        variant="subtle"
                                        color="red"
                                        size="xs"
                                        aria-label={t("Excluir")}
                                        onClick={() => onDockerContainerAction?.("remove", c.id)}
                                      >
                                        <IconTrash size={12} />
                                      </ActionIcon>
                                    </Group>
                                  }
                                />
                              );
                            })}
                          </Stack>
                        )}
                        <NavLink
                          className="sidebar-list-item"
                          leftSection={<IconNetwork size={14} />}
                          label={<Text size="xs">{t("Networking")}</Text>}
                          active={dockerSelection?.kind === "stack" && dockerSelection.stackName === stack.name && dockerSelection.section === "networking"}
                          onClick={() => onSelectDocker?.({ kind: "stack", stackName: stack.name, section: "networking" })}
                        />
                        <NavLink
                          className="sidebar-list-item"
                          leftSection={<IconFolder size={14} />}
                          label={<Text size="xs">{t("Bind mounts")}</Text>}
                          active={dockerSelection?.kind === "stack" && dockerSelection.stackName === stack.name && dockerSelection.section === "mounts"}
                          onClick={() => onSelectDocker?.({ kind: "stack", stackName: stack.name, section: "mounts" })}
                        />
                        <NavLink
                          className="sidebar-list-item"
                          leftSection={<IconPhoto size={14} />}
                          label={<Text size="xs">{t("Imagens utilizadas")}</Text>}
                          active={dockerSelection?.kind === "stack" && dockerSelection.stackName === stack.name && dockerSelection.section === "images"}
                          onClick={() => onSelectDocker?.({ kind: "stack", stackName: stack.name, section: "images" })}
                        />
                      </Stack>
                    )}
                  </Box>
                );
              })
            : skillsAtivo
            ? skillsFiltradas.map((skill) => (
                <NavLink
                  key={`${skill.source}:${skill.path ?? skill.name}`}
                  className="sidebar-list-item"
                  leftSection={<IconPuzzle size={16} stroke={1.5} />}
                  label={
                    <Text size="sm" truncate="end" title={skill.name}>
                      {skill.name}
                    </Text>
                  }
                  description={
                    <Text size="xs" c="dimmed" truncate="end">
                      {skill.source === "project" ? t("Projeto") : t("Global")}
                    </Text>
                  }
                  active={Boolean(skill.path && skillSelecionadaPath === skill.path)}
                  onClick={() => onAbrirSkill?.(skill)}
                />
              ))
            : modoChatAtivo
            ? chatsFiltrados.map((chat) => {
                const tituloLimpo = (chat.title || "").replace(/(?:^|\s)@[^\s]+/g, " ").replace(/\s+/g, " ").trim() || t("Novo chat");
                const nomeAgente = chat.messages.find((m) => m.role === "assistant" && m.name)?.name;
                const qtdMensagens = chat.messages.length;
                const textoQtd = qtdMensagens === 1 ? "1 mensagem" : `${qtdMensagens} mensagens`;
                const subtitulo = nomeAgente ? `${nomeAgente} · ${textoQtd}` : textoQtd;
                return (
                <NavLink
                  key={chat.id}
                  className="sidebar-list-item"
                  label={
                    <Text size="sm" truncate="end" title={tituloLimpo}>
                      {tituloLimpo}
                    </Text>
                  }
                  description={
                    <Text size="xs" c="dimmed" truncate="end" style={{ fontVariantNumeric: "tabular-nums" }}>
                      {subtitulo}
                    </Text>
                  }
                  active={chatAtualId === chat.id}
                  onClick={() => onAbrirChat(chat)}
                  rightSection={
                    <Box onClick={(event) => event.stopPropagation()}>
                      <Menu position="bottom-end" withinPortal>
                        <Menu.Target>
                          <ActionIcon
                            variant="subtle"
                            color="gray"
                            size="xs"
                            aria-label={t("Ações do chat")}
                          >
                            <IconDots size={14} />
                          </ActionIcon>
                        </Menu.Target>
                        <Menu.Dropdown>
                          <Menu.Item
                            color="red"
                            leftSection={<IconTrash size={14} />}
                            onClick={() => onExcluirChat(chat)}
                          >
                            {t("Excluir chat")}
                          </Menu.Item>
                        </Menu.Dropdown>
                      </Menu>
                    </Box>
                  }
                />
                );
              })
            : projetosFiltrados.map((projeto) => {
                const todasThreads = (threadsPorProjeto[projeto.root] ?? []).filter(
                  (thread) => showCompletedThreads || thread.status !== "done",
                );
                const threadsVisiveis =
                  termo && !(projeto.appearance?.displayName || projeto.name).toLowerCase().includes(termo)
                    ? todasThreads.filter((thread) => thread.title.toLowerCase().includes(termo))
                    : todasThreads;
                const ProjectIcon = projectIcon[projeto.appearance?.icon ?? "folder"];
                const temThreads = threadsVisiveis.length > 0;
                const expandido =
                  abertos[projeto.root] ??
                  (projetoAtual?.root === projeto.root || Boolean(termo));

                const fixado = pinnedRoots.includes(projeto.root);
                const emHover = projetoHover === projeto.root;
                return (
                  <Stack key={projeto.root} gap={1}>
                  <NavLink
                    className="sidebar-list-item"
                    disableRightSectionRotation
                    onMouseEnter={() => setProjetoHover(projeto.root)}
                    onMouseLeave={() => setProjetoHover((atual) => (atual === projeto.root ? null : atual))}
                    leftSection={
                      <ProjectIcon
                        size={17}
                        color={`var(--mantine-color-${projeto.appearance?.color ?? "blue"}-6)`}
                      />
                    }
                    label={projeto.appearance?.displayName || projeto.name}
                    active={projetoAtual?.root === projeto.root && !threadSelecionadaId}
                    onClick={() => {
                      if (temThreads) {
                        setAbertos((atual) => ({ ...atual, [projeto.root]: !expandido }));
                      }
                      onAbrirProjeto(projeto);
                    }}
                    rightSection={
                      emHover || menuProjetoAberto === projeto.root ? (
                        <Box onClick={(event) => event.stopPropagation()}>
                          <Menu
                            position="bottom-end"
                            withinPortal
                            opened={menuProjetoAberto === projeto.root}
                            onChange={(opened) => setMenuProjetoAberto(opened ? projeto.root : null)}
                          >
                            <Menu.Target>
                              <ActionIcon
                                variant="subtle"
                                color="gray"
                                size="xs"
                                aria-label={t("Ações do projeto")}
                              >
                                <IconDots size={14} />
                              </ActionIcon>
                            </Menu.Target>
                            <Menu.Dropdown>
                              <Menu.Item
                                leftSection={fixado ? <IconPinnedFilled size={14} /> : <IconPin size={14} />}
                                onClick={() => alternarPin(projeto.root)}
                              >
                                {fixado ? t("Desafixar projeto") : t("Fixar no topo")}
                              </Menu.Item>
                              {onEditarProjeto && projeto.kind !== "google-drive" && (
                                <Menu.Item
                                  leftSection={<IconSettings size={14} />}
                                  onClick={() => onEditarProjeto(projeto)}
                                >
                                  {t("Propriedades do projeto")}
                                </Menu.Item>
                              )}
                              <Menu.Divider />
                              <Menu.Item
                                color="red"
                                leftSection={<IconTrash size={14} />}
                                onClick={() => onExcluirProjeto(projeto)}
                              >
                                {t("Excluir projeto")}
                              </Menu.Item>
                            </Menu.Dropdown>
                          </Menu>
                        </Box>
                      ) : fixado ? (
                        <IconPinnedFilled size={12} color="var(--mantine-color-blue-6)" />
                      ) : null
                    }
                  />
                  {temThreads && expandido && (
                    <Stack gap={1}>
                    {threadsVisiveis.map((thread) => {
                      const runtimeStatus = threadStatusPorId[thread.id];
                      const isRunning = runtimeStatus === "running";
                      const isDone = thread.status === "done";
                      return (
                      <NavLink
                        key={thread.id}
                        className="sidebar-list-item"
                        style={{ paddingLeft: 37 }}
                        label={
                          <Text size="xs" truncate="end" title={thread.title}>
                            {thread.title}
                          </Text>
                        }
                        active={
                          projetoAtual?.root === projeto.root &&
                          threadSelecionadaId === thread.id
                        }
                        rightSection={
                          isRunning ? (
                            <Loader size={12} />
                          ) : isDone ? (
                            <Tooltip label="Concluída" withinPortal>
                              <IconCircleCheck size={14} color="var(--mantine-color-green-6)" />
                            </Tooltip>
                          ) : (
                            <Tooltip label="Em progresso" withinPortal>
                              <span
                                aria-label="Em progresso"
                                style={{
                                  display: "inline-block",
                                  width: 8,
                                  height: 8,
                                  borderRadius: "50%",
                                  background: "var(--mantine-color-yellow-6)",
                                }}
                              />
                            </Tooltip>
                          )
                        }
                        onClick={() => onAbrirThread(projeto, thread.id)}
                      />
                      );
                    })}
                    </Stack>
                  )}
                  </Stack>
                );
              })}
        </Stack>
      </ScrollArea>
    </Stack>
  );
}
