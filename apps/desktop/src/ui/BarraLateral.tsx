import { useMemo, useState } from "react";
import { ActionIcon, Badge, Box, Button, Divider, Group, Indicator, Loader, Menu, NavLink, ScrollArea, SegmentedControl, Stack, Text, Tooltip, UnstyledButton } from "@mantine/core";
import { spotlight } from "@mantine/spotlight";
import {
  IconAlertCircle,
  IconArrowLeft,
  IconArrowRight,
  IconCircleCheck,
  IconDots,
  IconCode,
  IconInbox,
  IconMessage,
  IconTicket,
  IconLayoutSidebarLeftCollapse,
  IconPlus,
  IconReportAnalytics,
  IconRocket,
  IconRoute,
  IconSearch,
  IconPuzzle,
  IconSettings,
  IconShield,
  IconShieldCheck,
  IconShieldX,
  IconTrash,
} from "@tabler/icons-react";
import type { ProjectInfo } from "../api/types";
import type { SkillInfo } from "../api/skills";
import { useT } from "./i18n";
import { useConfirmar } from "./Confirmacao";
import type { ChatSession } from "./chat-types";
import type { EstadoThread } from "./estado-thread";
import { IconeEstadoThread, rotuloEstadoThread } from "./EstadoThreadBarra";
import type { InboxItem } from "./inbox-types";
import { ControlesJanela } from "./BarraJanela";
import { plataforma } from "./plataforma";
import { BlocoRepositorios } from "./BlocoRepositorios";
import type { Repositorio } from "./repositorios";
import { SeletorProjeto, type AvisoDoProjeto } from "./SeletorProjeto";
import { gravarFixados, lerFixados } from "./projetos-fixados";
import { estadoDoGate, seloDaThread, type ResumoGate } from "./estado-quality-gate";
import { qualityCheckName } from "./quality-output";

export interface ProjectThreadItem {
  id: string;
  title: string;
  status?: "running" | "in_progress" | "done" | "completed";
  estado?: EstadoThread;
  motivo?: string;
}

function UnstyledRepository({ name, branch, label, icon, onClick }: {
  name: string; branch: string | null; label: string; icon: React.ReactNode; onClick: () => void;
}) {
  return <UnstyledButton onClick={onClick} aria-label={`${name} · ${branch ?? "—"} · ${label}`}>
    <Group gap={6} wrap="nowrap">{icon}<Text size="xs" truncate>{name}{branch ? ` · ${branch}` : ""}</Text></Group>
  </UnstyledButton>;
}

interface Props {
  projetos: ProjectInfo[];
  chats: ChatSession[];
  chatAtualId: string | null;
  projetoAtual: ProjectInfo | null;
  threadsPorProjeto: Record<string, ProjectThreadItem[]>;
  threadStatusPorId: Record<string, "running" | "completed" | "queued">;
  qualityResults: ResumoGate[];
  onOpenQuality: (gateId: string) => void;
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
  updateCheckError?: string | null;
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
  reportArtifactProjectRoot?: string | null;
  onAbrirReportArtifact?: (projeto: ProjectInfo) => void;
  onAbrirThread: (projeto: ProjectInfo, threadId: string) => void;
  onRenomearThread?: (projeto: ProjectInfo, threadId: string, novoTitulo: string) => void;
  onAbrirChat: (chat: ChatSession) => void;
  onExcluirChat: (chat: ChatSession) => void;
  onExcluirProjeto: (projeto: ProjectInfo) => void;
  onEditarProjeto?: (projeto: ProjectInfo) => void;
  repositorios: Repositorio[];
  reposDaConversa: Set<string>;
  onAbrirRepositorio: (path: string) => void;
  /** Tickets abertos no Jira; `null` quando o plugin não está conectado. */
  tickets: number | null;
  onAbrirTickets: () => void;
  onConfiguracoes: () => void;
  onMinimizarSidebar?: () => void;
  podeVoltar?: boolean;
  podeAvancar?: boolean;
  onVoltar?: () => void;
  onAvancar?: () => void;
}

// Coluna lateral única (#135): zona global no topo (destinos, seletor Chat/Código e pendências),
// separada por divisor do seletor de projeto e seus itens (Report Artifact, Chat e Conversas),
// e no rodapé configurações e versão.
export function BarraLateral({
  projetos,
  chats,
  chatAtualId,
  projetoAtual,
  threadsPorProjeto,
  threadStatusPorId,
  qualityResults,
  onOpenQuality,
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
  updateCheckError = null,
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
  reportArtifactProjectRoot = null,
  onAbrirReportArtifact,
  onAbrirThread,
  onRenomearThread,
  onAbrirChat,
  onExcluirChat,
  onExcluirProjeto,
  onEditarProjeto,
  repositorios,
  reposDaConversa,
  onAbrirRepositorio,
  tickets,
  onAbrirTickets,
  onConfiguracoes,
  onMinimizarSidebar,
  podeVoltar = false,
  podeAvancar = false,
  onVoltar,
  onAvancar,
}: Props) {
  const t = useT();
  const confirmar = useConfirmar();
  const [threadEmEdicao, setThreadEmEdicao] = useState<{ root: string; id: string } | null>(null);
  const [tituloThreadEdicao, setTituloThreadEdicao] = useState("");
  const [inboxFiltro, setInboxFiltro] = useState<"unread" | "all">("all");
  const [pinnedRoots, setPinnedRoots] = useState<string[]>(lerFixados);
  const alternarPin = (root: string) => {
    setPinnedRoots((atual) => {
      const proximo = atual.includes(root) ? atual.filter((item) => item !== root) : [root, ...atual];
      gravarFixados(proximo);
      return proximo;
    });
  };
  const termo = busca.trim().toLowerCase();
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
  const rotuloVersao = updateCheckError
    ? t("Falha ao verificar atualizações")
    : updateVersion
    ? t("Atualização disponível: v{version}", { version: updateVersion })
    : t("Agork v{version} · Verificar atualizações", { version: appVersion ?? "" });

  // Algo pendente ou rodando em cada projeto, para o seletor avisar sobre os que não estão na tela.
  const avisos: Record<string, AvisoDoProjeto> = {};
  for (const projeto of projetos) {
    const threads = threadsPorProjeto[projeto.root] ?? [];
    if (threads.some(thread => thread.estado === "falhou" || thread.estado === "precisa_de_voce")) avisos[projeto.root] = "atencao";
    else if (threads.some((thread) => threadStatusPorId[thread.id] === "running")) avisos[projeto.root] = "rodando";
  }
  for (const item of inboxItems) {
    if (item.status === "pending" && item.projectRoot) avisos[item.projectRoot] = "atencao";
  }
  // O seletor vale no modo código; na lista de skills não há projeto a escolher.
  const comSeletor = !modoChatAtivo && !skillsAtivo;
  const threadsDoProjeto = (projetoAtual ? threadsPorProjeto[projetoAtual.root] ?? [] : [])
    .filter((thread) => showCompletedThreads || thread.status !== "done")
    .filter((thread) => !termo || thread.title.toLowerCase().includes(termo));
  const qualityByThread = useMemo(() => {
    const groups = new Map<string, ResumoGate[]>();
    for (const g of qualityResults) if (g.threadId) groups.set(g.threadId, [...(groups.get(g.threadId) ?? []), g]);
    return new Map([...groups].map(([id, gates]) => {
      const state = seloDaThread(gates, id);
      const check = gates.flatMap((g) => g.checks).find((c) => ["failed", "timed_out"].includes(c.status));
      return [id, { state, check: check ? qualityCheckName(check.kind) : null }];
    }));
  }, [qualityResults]);
  const qualityRepos = useMemo(() => {
    if (!projetoAtual) return [];
    const repos = new Map<string, ResumoGate>();
    for (const g of [...qualityResults].filter((g) => g.trigger !== "fix").sort((a, b) => b.startedAt - a.startedAt)) {
      const inside = g.repoPath === projetoAtual.root || g.repoPath.startsWith(projetoAtual.root.replace(/[\\/]$/, "") + "/")
        || g.repoPath.startsWith(projetoAtual.root.replace(/[\\/]$/, "") + "\\");
      const existing = repos.get(g.repoPath);
      if (g.projectRoot === projetoAtual.root && inside && !/[\\/]\.agork[\\/]/.test(g.repoPath)
        && (!existing || (existing.branch !== existing.currentBranch && g.branch === g.currentBranch))) repos.set(g.repoPath, g);
    }
    return [...repos.values()];
  }, [qualityResults, projetoAtual]);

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

      <Stack component="nav" aria-label={t("Navegação")} gap={1} style={{ flexShrink: 0 }}>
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

      {comSeletor && !inboxAtivo && (() => {
        const pendentes = inboxItems.filter((item) => item.status === "pending");
        const visiveis = pendentes.slice(0, 3);
        return (
          <>
            {pendentes.length > 0 && (
              <Stack gap={1} style={{ flexShrink: 0 }}>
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
                {visiveis.map((item) => {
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
                {pendentes.length > 3 && onAbrirInbox && (
                  <NavLink
                    component="button"
                    type="button"
                    className="sidebar-list-item"
                    label={
                      <Text size="xs" c="orange" fw={500}>
                        {t("Ver todas ({count})", { count: pendentes.length })}
                      </Text>
                    }
                    onClick={() => onAbrirInbox()}
                  />
                )}
              </Stack>
            )}
            <Divider my={2} opacity={0.4} />
            <SeletorProjeto
              projetos={projetos}
              projetoAtual={projetoAtual}
              fixados={pinnedRoots}
              avisos={avisos}
              onSelecionar={onAbrirProjeto}
              onNovo={onAdicionar}
              onAlternarPin={alternarPin}
          onEditar={onEditarProjeto}
              onExcluir={onExcluirProjeto}
            />
          </>
        );
      })()}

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
          {!inboxAtivo && (!comSeletor || projetos.length === 0) && (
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
          {!inboxAtivo && comSeletor && projetos.length === 0 && (
            <Text size="sm" c="dimmed">
              {t("Nenhum projeto ainda")}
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
                {projetoAtual && (
                  <>
                    {onAbrirReportArtifact && projetoAtual.kind !== "google-drive" && (
                      <NavLink
                        className="sidebar-list-item"
                        component="button"
                        type="button"
                        leftSection={<IconReportAnalytics size={16} stroke={1.6} />}
                        label={t("Report Artifact")}
                        active={reportArtifactProjectRoot === projetoAtual.root}
                        onClick={() => onAbrirReportArtifact(projetoAtual)}
                      />
                    )}
                    <NavLink
                      className="sidebar-list-item"
                      component="button"
                      type="button"
                      leftSection={<IconMessage size={16} stroke={1.6} />}
                      label={t("Chat do projeto")}
                      active={!emOutraTela && !threadSelecionadaId && reportArtifactProjectRoot !== projetoAtual.root}
                      onClick={() => onAbrirProjeto(projetoAtual)}
                    />
                    {qualityRepos.length > 0 && <Stack gap={2} px={8}>
                      <Text size="xs" fw={600} c="dimmed">{t("Repositórios")}</Text>
                      {qualityRepos.map((repo) => {
                        const state = repo.branch === repo.currentBranch ? estadoDoGate(repo) : "nao_verificado";
                        const label = state === "passou" ? t("Verificação passou") : state === "falhou" ? t("Falhou na verificação")
                          : state === "desatualizado" ? t("Desatualizado") : state === "verificando" ? t("Verificando o código") : t("Não verificado");
                        const Icon = state === "passou" ? IconShieldCheck : state === "falhou" ? IconShieldX : IconShield;
                        return <Tooltip key={repo.repoPath} label={label}><UnstyledRepository
                          name={repo.repoPath.split(/[\\/]/).filter(Boolean).at(-1) ?? repo.repoPath}
                          branch={repo.currentBranch} label={label} icon={<Icon size={15} color={state === "falhou" ? "var(--mantine-color-red-6)" : state === "passou" ? "var(--mantine-color-green-6)" : "var(--mantine-color-dimmed)"} />}
                          onClick={() => onOpenQuality(repo.id)} /></Tooltip>;
                      })}
                    </Stack>}
                    <Text size="xs" fw={600} c="dimmed" px={8} pt={8}>{t("Conversas")}</Text>
                    {threadsDoProjeto.length === 0 && (
                      <Text size="xs" c="dimmed" px={8}>{t("Nenhuma conversa ainda")}</Text>
                    )}
                    {threadsDoProjeto.map((thread) => {
                      const runtimeStatus = threadStatusPorId[thread.id];
                      const isRunning = runtimeStatus === "running";
                      const pending = inboxItems.some(item => item.threadId === thread.id && item.status === "pending"
                        && (item.kind === "question" || item.kind === "workflow-approval" || item.kind === "step-plan"));
                      const estado: EstadoThread = pending && (isRunning || thread.estado === "precisa_de_voce") ? "precisa_de_voce" : isRunning ? "trabalhando"
                        : runtimeStatus === "queued" ? "na_fila" : thread.status === "done" ? "concluida" : thread.estado ?? "sua_vez";
                      const editandoThread = threadEmEdicao?.root === projetoAtual.root && threadEmEdicao?.id === thread.id;
                      return (
                      <NavLink
                        key={thread.id}
                        className="sidebar-list-item"
                        style={{ paddingLeft: 12 }}
                        component={editandoThread ? "div" : "button"}
                        onKeyDown={(event: React.KeyboardEvent) => {
                          if (event.key !== "F2" || editandoThread || !onRenomearThread) return;
                          event.preventDefault();
                          setThreadEmEdicao({ root: projetoAtual.root, id: thread.id });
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
                                  if (limpo && onRenomearThread) onRenomearThread(projetoAtual, thread.id, limpo);
                                  setThreadEmEdicao(null);
                                } else if (event.key === "Escape") {
                                  setThreadEmEdicao(null);
                                }
                              }}
                              onBlur={() => {
                                const limpo = tituloThreadEdicao.trim();
                                if (limpo && onRenomearThread) onRenomearThread(projetoAtual, thread.id, limpo);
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
                                setThreadEmEdicao({ root: projetoAtual.root, id: thread.id });
                                setTituloThreadEdicao(thread.title);
                              }}
                            >
                              {thread.title}
                            </Text>
                          )
                        }
                        active={!emOutraTela && threadSelecionadaId === thread.id}
                        rightSection={
                          estado === "falhou" || estado === "precisa_de_voce" ? (
                            <Tooltip label={thread.motivo && estado === "falhou" ? thread.motivo : t(rotuloEstadoThread(estado))} withinPortal>
                              <span><IconeEstadoThread estado={estado} /></span>
                            </Tooltip>
                          ) : qualityByThread.get(thread.id)?.state === "falhou" ? (
                            <Tooltip label={`${t("Falhou na verificação")}${qualityByThread.get(thread.id)?.check ? ` · ${t(qualityByThread.get(thread.id)!.check!)}` : ""}`} withinPortal><IconShieldX size={15} color="var(--mantine-color-red-6)" aria-label={t("Falhou na verificação")} /></Tooltip>
                          ) : qualityByThread.get(thread.id)?.state === "verificando" ? (
                            <Tooltip label={t("Verificando o código")} withinPortal><Loader size={12} aria-label={t("Verificando o código")} /></Tooltip>
                          ) : (
                            <Tooltip label={t(rotuloEstadoThread(estado))} withinPortal>
                              <span><IconeEstadoThread estado={estado} /></span>
                            </Tooltip>
                          )
                        }
                        onClick={() => onAbrirThread(projetoAtual, thread.id)}
                      />
                      );
                    })}
                  </>
                )}
              </>
            )}
        </Stack>
      </ScrollArea>

      {comSeletor && !inboxAtivo && tickets !== null && (
        <NavLink
          component="button"
          type="button"
          className="sidebar-list-item"
          style={{ flexShrink: 0 }}
          leftSection={<IconTicket size={16} stroke={1.6} />}
          rightSection={tickets > 0 ? <Text size="xs" c="dimmed">{tickets}</Text> : undefined}
          label="Tickets"
          onClick={onAbrirTickets}
        />
      )}

      {comSeletor && !inboxAtivo && (
        <BlocoRepositorios key={projetoAtual?.root} repos={repositorios} daConversa={reposDaConversa} onAbrir={onAbrirRepositorio} />
      )}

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
            <Indicator inline size={8} offset={2} color={updateCheckError ? "orange" : "blue"} processing={!!updateVersion} disabled={!updateVersion && !updateCheckError}>
              <UnstyledButton
                onClick={onOpenUpdate}
                aria-label={rotuloVersao}
                style={{
                  padding: "3px 8px",
                  borderRadius: 999,
                  fontSize: "calc(var(--agork-font-size, 13px) * 0.78)",
                  whiteSpace: "nowrap",
                  fontWeight: updateVersion ? 600 : 500,
                  color: updateCheckError ? "var(--mantine-color-orange-filled)" : updateVersion ? "var(--mantine-color-blue-filled)" : "var(--mantine-color-dimmed)",
                  background: updateVersion ? "var(--mantine-color-blue-light)" : "transparent",
                }}
              >
                {updateCheckError && <IconAlertCircle size={13} style={{ verticalAlign: "middle", marginRight: 3 }} />}
                v{appVersion}
              </UnstyledButton>
            </Indicator>
          </Tooltip>
        ) : null}
      </Group>
    </Stack>
  );
}
