import { useState } from "react";
import { ActionIcon, Badge, Box, Button, Divider, Group, Indicator, Loader, Menu, NavLink, ScrollArea, SegmentedControl, Stack, Text, Tooltip, UnstyledButton } from "@mantine/core";
import { spotlight } from "@mantine/spotlight";
import {
  IconAlertCircle,
  IconArrowLeft,
  IconArrowRight,
  IconBriefcase,
  IconCircleCheck,
  IconCode,
  IconDatabase,
  IconDeviceDesktop,
  IconDots,
  IconFolder,
  IconInbox,
  IconMessage,
  IconLayoutSidebarLeftCollapse,
  IconPalette,
  IconPin,
  IconPinnedFilled,
  IconPlus,
  IconRocket,
  IconRoute,
  IconSearch,
  IconSettings,
  IconPuzzle,
  IconTrash,
  IconWorld,
} from "@tabler/icons-react";
import type { ProjectInfo } from "../api/types";
import type { SkillInfo } from "../api/skills";
import { useT } from "./i18n";
import { useConfirmar } from "./Confirmacao";
import type { ChatSession } from "./chat-types";
import type { InboxItem } from "./inbox-types";
import { ControlesJanela } from "./BarraJanela";
import { plataforma } from "./plataforma";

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
  modulesAtivo?: boolean;
  workflowAtivo?: boolean;
  onAbrirWorkflow?: () => void;
  inboxNaoLidas?: number;
  onAbrirInbox?: () => void;
  settingsAtivo?: boolean;
  appVersion?: string | null;
  updateVersion?: string | null;
  onOpenUpdate?: () => void;
  /** No Linux, com a coluna à direita, os botões da janela ficam no cabeçalho dela. */
  controlesJanela?: boolean;
  ladoDireito?: boolean;
  inboxAtivo?: boolean;
  inboxItems?: InboxItem[];
  inboxSelecionadoId?: string | null;
  onSelecionarInboxItem?: (item: InboxItem) => void;
  onLimparInboxLidas?: () => void;
  webAtivo?: boolean;
  onAbrirWeb?: () => void;
  onAbrirProjeto: (projeto: ProjectInfo) => void;
  onAbrirThread: (projeto: ProjectInfo, threadId: string) => void;
  onRenomearThread?: (projeto: ProjectInfo, threadId: string, novoTitulo: string) => void;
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

// Coluna lateral única: destinos, seletor Chat/Código, lista de projetos com suas threads como
// subitens e, no rodapé, configurações e versão.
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
  onMudarModo,
  onAdicionar,
  modoChatAtivo,
  skillsAtivo = false,
  skills = [],
  skillSelecionadaPath = null,
  onAbrirSkills,
  onAbrirSkill,
  modulesAtivo = false,
  workflowAtivo = false,
  onAbrirWorkflow,
  inboxNaoLidas = 0,
  onAbrirInbox,
  settingsAtivo = false,
  appVersion = null,
  updateVersion = null,
  onOpenUpdate,
  controlesJanela = false,
  ladoDireito = false,
  inboxAtivo = false,
  inboxItems = [],
  inboxSelecionadoId = null,
  onSelecionarInboxItem,
  onLimparInboxLidas,
  webAtivo: _webAtivo = false,
  onAbrirWeb: _onAbrirWeb,
  onAbrirProjeto,
  onAbrirThread,
  onRenomearThread,
  onAbrirChat,
  onExcluirChat,
  onExcluirProjeto,
  onEditarProjeto,
  onConfiguracoes,
  onMinimizarSidebar,
  podeVoltar = false,
  podeAvancar = false,
  onVoltar,
  onAvancar,
}: Props) {
  const t = useT();
  const confirmar = useConfirmar();
  const [abertos, setAbertos] = useState<Record<string, boolean>>({});
  const [projetoHover, setProjetoHover] = useState<string | null>(null);
  const [menuProjetoAberto, setMenuProjetoAberto] = useState<string | null>(null);
  const [threadEmEdicao, setThreadEmEdicao] = useState<{ root: string; id: string } | null>(null);
  const [tituloThreadEdicao, setTituloThreadEdicao] = useState("");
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

  // Workflow, Módulos, inbox e configurações ocupam a tela; nelas nenhum modo fica marcado.
  const emOutraTela = settingsAtivo || inboxAtivo || workflowAtivo || modulesAtivo;
  const destinos = [
    { label: t("Caixa de entrada"), icone: IconInbox, ativo: !settingsAtivo && inboxAtivo, abrir: onAbrirInbox, contador: inboxNaoLidas },
    { label: t("Workflow"), icone: IconRoute, ativo: !settingsAtivo && workflowAtivo, abrir: onAbrirWorkflow, contador: 0 },
    { label: t("Modules"), icone: IconPuzzle, ativo: !settingsAtivo && modulesAtivo, abrir: onAbrirSkills, contador: 0 },
  ];
  const rotuloVersao = updateVersion
    ? t("Atualização disponível: v{version}", { version: updateVersion })
    : t("Agork v{version} · Verificar atualizações", { version: appVersion ?? "" });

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
          // Os botões nativos do macOS ficam sobre o canto superior esquerdo da janela.
          padding: ladoDireito || plataforma() !== "macos" ? "0 8px 0 12px" : "0 8px 0 88px",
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
        <Tooltip label={t("{valor} (Ctrl+K)", { valor: t("Buscar mensagens") })} position="bottom">
          <ActionIcon variant="subtle" color="gray" size="sm" onClick={() => spotlight.open()} aria-label={t("Buscar mensagens")}>
            <IconSearch size={16} />
          </ActionIcon>
        </Tooltip>
        {controlesJanela && (
          <Group justify="flex-end" style={{ flex: 1 }} data-tauri-drag-region>
            <ControlesJanela />
          </Group>
        )}
      </Group>

      <Stack component="nav" aria-label={t("Modo de trabalho")} gap={1} style={{ flexShrink: 0 }}>
        {destinos.map((destino) => (
          <NavLink
            key={destino.label}
            component="button"
            type="button"
            className="sidebar-list-item"
            leftSection={<destino.icone size={17} stroke={1.6} />}
            rightSection={destino.contador > 0 ? <Badge size="sm" color="blue" variant="filled">{destino.contador > 99 ? "99+" : destino.contador}</Badge> : undefined}
            label={destino.label}
            active={destino.ativo}
            aria-current={destino.ativo ? "page" : undefined}
            onClick={() => destino.abrir?.()}
          />
        ))}
      </Stack>

      <SegmentedControl
        fullWidth
        size="xs"
        style={{ flexShrink: 0 }}
        aria-label={t("Modo de trabalho")}
        value={emOutraTela ? "" : modoChatAtivo ? "chat" : "code"}
        onChange={(valor) => onMudarModo(valor === "chat")}
        data={[
          { value: "chat", label: <Group gap={6} justify="center" wrap="nowrap"><IconMessage size={14} />{t("Chat")}</Group> },
          { value: "code", label: <Group gap={6} justify="center" wrap="nowrap"><IconCode size={14} />{t("Código")}</Group> },
        ]}
      />

      <ScrollArea flex={1} mih={0} type="auto">
        <Stack gap={1}>
          {inboxAtivo && (() => {
            const readCount = inboxItems.filter((i) => i.read).length;
            const unreadCount = inboxItems.length - readCount;
            const clearTooltip = readCount === 0
              ? unreadCount > 0
                ? t("Marque as mensagens como lidas antes de limpar a caixa de entrada.")
                : t("Nenhuma mensagem lida para limpar.")
              : unreadCount > 0
                ? t("Remove apenas as mensagens já lidas. Marque as não lidas como lidas para removê-las também.")
                : t("Remove todas as mensagens já lidas da caixa de entrada.");
            return (
              <Stack gap={6} px={4} pb="xs">
                <SegmentedControl
                  fullWidth
                  size="xs"
                  value={inboxFiltro}
                  onChange={(val) => setInboxFiltro(val as "unread" | "all")}
                  data={[
                    { label: t("Todas"), value: "all" },
                    { label: `${t("Não lidas")} (${unreadCount})`, value: "unread" },
                  ]}
                />
                {onLimparInboxLidas && (
                  <Tooltip label={clearTooltip} multiline maw={260} position="right">
                    <Box>
                      <Button
                        fullWidth
                        size="compact-xs"
                        variant="subtle"
                        color="gray"
                        leftSection={<IconTrash size={13} />}
                        disabled={readCount === 0}
                        onClick={onLimparInboxLidas}
                      >
                        {readCount > 0 ? `${t("Limpar lidas")} (${readCount})` : t("Limpar lidas")}
                      </Button>
                    </Box>
                  </Tooltip>
                )}
              </Stack>
            );
          })()}
          {!inboxAtivo && (
            <Tooltip label={t(skillsAtivo ? "Nova skill" : modoChatAtivo ? "Novo chat" : "Novo projeto")} position="right">
              <NavLink
                className="sidebar-list-item"
                leftSection={<IconPlus size={17} />}
                label={t(skillsAtivo ? "Nova skill" : modoChatAtivo ? "Novo chat" : "Novo projeto")}
                onClick={onAdicionar}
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
                  <Box style={{ position: "relative", display: "inline-flex", alignItems: "center" }}>
                    {item.kind === "release-notes" ? (
                      <IconRocket size={15} stroke={1.6} color="var(--mantine-color-blue-5)" />
                    ) : item.kind === "delivery" ? (
                      <IconCircleCheck size={15} stroke={1.6} color="var(--mantine-color-teal-5)" />
                    ) : (
                      <IconAlertCircle size={15} stroke={1.6} color="var(--mantine-color-orange-5)" />
                    )}
                    {!item.read && (
                      <span
                        style={{
                          position: "absolute",
                          top: -2,
                          right: -3,
                          width: 7,
                          height: 7,
                          borderRadius: "50%",
                          background: "var(--mantine-color-blue-5)",
                        }}
                      />
                    )}
                  </Box>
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
          {!inboxAtivo && skillsAtivo && skillsFiltradas.length === 0 && (
            <Text size="sm" c="dimmed">
              {skills.length === 0 ? t("Nenhuma skill ainda") : t("Nenhum resultado")}
            </Text>
          )}
          {!inboxAtivo && !skillsAtivo && modoChatAtivo && chatsFiltrados.length === 0 && (
            <Text size="sm" c="dimmed">
              {chats.length === 0 ? t("Nenhum chat ainda") : t("Nenhum resultado")}
            </Text>
          )}
          {!inboxAtivo && !skillsAtivo && !modoChatAtivo && projetosFiltrados.length === 0 && (
            <Text size="sm" c="dimmed">
              {projetos.length === 0 ? t("Nenhum projeto ainda") : t("Nenhum resultado")}
            </Text>
          )}
          {inboxAtivo ? null : skillsAtivo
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
                const textoQtd = `${qtdMensagens} ${t(qtdMensagens === 1 ? "mensagem" : "mensagens")}`;
                const subtitulo = nomeAgente ? `${nomeAgente} · ${textoQtd}` : textoQtd;
                return (
                <Box key={chat.id} className="sidebar-item">
                <NavLink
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
                />
                    <Box className="sidebar-item-menu">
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
                            onClick={() => void (async () => {
                              if (await confirmar({ titulo: t("Excluir chat?"), texto: t("As mensagens de \"{nome}\" serão apagadas. Não dá para desfazer.", { nome: tituloLimpo }), acao: t("Excluir") })) onExcluirChat(chat);
                            })()}
                          >
                            {t("Excluir chat")}
                          </Menu.Item>
                        </Menu.Dropdown>
                      </Menu>
                    </Box>
                </Box>
                );
              })
            : (
              <>
                {(() => {
                  const pendentes = inboxItems.filter((item) => item.status === "pending");
                  if (pendentes.length === 0) return null;
                  return (
                    <Stack gap={2} mb={6}>
                      <Group justify="space-between" px={8} py={2}>
                        <Group gap={6}>
                          <IconAlertCircle size={13} color="var(--mantine-color-orange-6)" />
                          <Text size="xs" fw={600} c="orange">
                            {t("Precisa de atenção")}
                          </Text>
                        </Group>
                        <Badge size="xs" color="orange" variant="light" circle>
                          {pendentes.length}
                        </Badge>
                      </Group>
                      {pendentes.map((item) => {
                        const projetoAlvo = projetos.find((p) => p.root === item.projectRoot);
                        return (
                          <NavLink
                            key={`attention-${item.id}`}
                            className="sidebar-list-item"
                            leftSection={<IconAlertCircle size={14} color="var(--mantine-color-orange-6)" />}
                            label={
                              <Text size="xs" fw={600} truncate="end" title={item.title}>
                                {item.title}
                              </Text>
                            }
                            description={
                              <Text size="xs" c="dimmed" truncate="end">
                                {item.projectName} · {item.kind === "workflow-approval" ? t("Aprovação") : t("Plano")}
                              </Text>
                            }
                            onClick={() => {
                              if (onSelecionarInboxItem) {
                                onSelecionarInboxItem(item);
                              } else if (projetoAlvo && item.threadId) {
                                onAbrirThread(projetoAlvo, item.threadId);
                              }
                            }}
                          />
                        );
                      })}
                      <Divider my={4} opacity={0.4} />
                    </Stack>
                  );
                })()}
                {projetosFiltrados.map((projeto) => {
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
                  <Box
                    className="sidebar-item"
                    onMouseEnter={() => setProjetoHover(projeto.root)}
                    onMouseLeave={() => setProjetoHover((atual) => (atual === projeto.root ? null : atual))}
                  >
                  <NavLink
                    className="sidebar-list-item"
                    disableRightSectionRotation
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
                      fixado && !emHover && menuProjetoAberto !== projeto.root ? (
                          <IconPinnedFilled size={12} color="var(--mantine-color-blue-6)" />
                        ) : undefined
                    }
                  />
                        <Box
                          className="sidebar-item-actions sidebar-item-menu"
                          data-visible={emHover || menuProjetoAberto === projeto.root || undefined}
                        >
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
                                onClick={() => void (async () => {
                                  if (await confirmar({ titulo: t("Remover projeto da lista?"), texto: t("\"{nome}\" sai da lista do Agork. Os arquivos da pasta continuam no computador.", { nome: projeto.appearance?.displayName || projeto.name }), acao: t("Remover") })) onExcluirProjeto(projeto);
                                })()}
                              >
                                {t("Remover da lista")}
                              </Menu.Item>
                            </Menu.Dropdown>
                          </Menu>
                        </Box>
                  </Box>
                  {temThreads && expandido && (
                    <Stack gap={1}>
                    {threadsVisiveis.map((thread) => {
                      const runtimeStatus = threadStatusPorId[thread.id];
                      const isRunning = runtimeStatus === "running";
                      const isDone = thread.status === "done";
                      const editandoThread = threadEmEdicao?.root === projeto.root && threadEmEdicao?.id === thread.id;
                      return (
                      <NavLink
                        key={thread.id}
                        className="sidebar-list-item"
                        style={{ paddingLeft: 37 }}
                        component={editandoThread ? "div" : "button"}
                        onKeyDown={(event: React.KeyboardEvent) => {
                          if (event.key !== "F2" || editandoThread || !onRenomearThread) return;
                          event.preventDefault();
                          setThreadEmEdicao({ root: projeto.root, id: thread.id });
                          setTituloThreadEdicao(thread.title);
                        }}
                        label={
                          editandoThread ? (
                            <input
                              type="text"
                              value={tituloThreadEdicao}
                              autoFocus
                              onClick={(event) => event.stopPropagation()}
                              onChange={(event) => setTituloThreadEdicao(event.target.value)}
                              onKeyDown={(event) => {
                                if (event.key === "Enter") {
                                  event.preventDefault();
                                  const limpo = tituloThreadEdicao.trim();
                                  if (limpo && onRenomearThread) onRenomearThread(projeto, thread.id, limpo);
                                  setThreadEmEdicao(null);
                                } else if (event.key === "Escape") {
                                  setThreadEmEdicao(null);
                                }
                              }}
                              onBlur={() => {
                                const limpo = tituloThreadEdicao.trim();
                                if (limpo && onRenomearThread) onRenomearThread(projeto, thread.id, limpo);
                                setThreadEmEdicao(null);
                              }}
                              style={{
                                width: "100%",
                                fontSize: "inherit",
                                background: "var(--mantine-color-body)",
                                color: "inherit",
                                border: "1px solid var(--mantine-color-blue-6)",
                                borderRadius: 4,
                                padding: "1px 4px",
                                outline: "none",
                              }}
                            />
                          ) : (
                            <Text
                              size="xs"
                              truncate="end"
                              title={`${thread.title} (${t("Clique duas vezes para renomear")})`}
                              onDoubleClick={(event) => {
                                if (!onRenomearThread) return;
                                event.stopPropagation();
                                setThreadEmEdicao({ root: projeto.root, id: thread.id });
                                setTituloThreadEdicao(thread.title);
                              }}
                            >
                              {thread.title}
                            </Text>
                          )
                        }
                        active={
                          projetoAtual?.root === projeto.root &&
                          threadSelecionadaId === thread.id
                        }
                        rightSection={
                          isRunning ? (
                            <Loader size={12} />
                          ) : isDone ? (
                            <Tooltip label={t("Concluída")} withinPortal>
                              <IconCircleCheck size={14} color="var(--mantine-color-green-6)" />
                            </Tooltip>
                          ) : (
                            <Tooltip label={t("Em progresso")} withinPortal>
                              <span
                                role="img"
                                aria-label={t("Em progresso")}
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
              </>
            )}
        </Stack>
      </ScrollArea>

      <Group gap={4} wrap="nowrap" pt={6} style={{ flexShrink: 0, borderTop: "1px solid var(--mantine-color-default-border)" }}>
        <NavLink
          component="button"
          type="button"
          className="sidebar-list-item"
          style={{ flex: 1, minWidth: 0 }}
          leftSection={<IconSettings size={17} stroke={1.6} />}
          label={t("Configurações")}
          active={settingsAtivo}
          aria-current={settingsAtivo ? "page" : undefined}
          onClick={onConfiguracoes}
        />
        {appVersion ? (
          <Tooltip label={rotuloVersao} position="top" withArrow>
            <Indicator inline size={8} offset={2} color="blue" processing disabled={!updateVersion}>
              <UnstyledButton
                onClick={onOpenUpdate}
                aria-label={rotuloVersao}
                style={{
                  padding: "3px 8px",
                  borderRadius: 999,
                  fontSize: "calc(var(--agork-font-size, 13px) * 0.78)",
                  whiteSpace: "nowrap",
                  fontWeight: updateVersion ? 600 : 500,
                  color: updateVersion ? "var(--mantine-color-blue-filled)" : "var(--mantine-color-dimmed)",
                  background: updateVersion ? "var(--mantine-color-blue-light)" : "transparent",
                }}
              >
                v{appVersion}
              </UnstyledButton>
            </Indicator>
          </Tooltip>
        ) : null}
      </Group>
    </Stack>
  );
}
