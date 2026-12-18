import { ActionIcon, Box, Indicator, Stack, Tooltip } from "@mantine/core";
import {
  IconCode,
  IconInbox,
  IconLayoutSidebarLeftExpand,
  IconMessage,
  IconPuzzle,
  IconRoute,
  IconSettings,
} from "@tabler/icons-react";
import { useT } from "./i18n";

export const ICON_RAIL_WIDTH = 92;

interface Props {
  inboxAtivo?: boolean;
  inboxUnreadCount?: number;
  modoChatAtivo: boolean;
  workflowAtivo?: boolean;
  skillsAtivo: boolean;
  settingsAtivo?: boolean;
  sidebarAberta?: boolean;
  onAlternarSidebar?: () => void;
  onAbrirInbox?: () => void;
  onMudarModo: (chat: boolean) => void;
  onAbrirWorkflow?: () => void;
  onAbrirSkills: () => void;
  onConfiguracoes: () => void;
}

export function IconRail({
  inboxAtivo = false,
  inboxUnreadCount = 0,
  modoChatAtivo,
  workflowAtivo = false,
  skillsAtivo,
  settingsAtivo = false,
  sidebarAberta = true,
  onAlternarSidebar,
  onAbrirInbox,
  onMudarModo,
  onAbrirWorkflow,
  onAbrirSkills,
  onConfiguracoes,
}: Props) {
  const t = useT();
  const chatAtivo = !settingsAtivo && !inboxAtivo && !workflowAtivo && !skillsAtivo && modoChatAtivo;
  const codigoAtivo = !settingsAtivo && !inboxAtivo && !workflowAtivo && !skillsAtivo && !modoChatAtivo;

  const items = [
    {
      key: "inbox",
      label: t("Caixa de entrada"),
      active: !settingsAtivo && inboxAtivo,
      onClick: () => onAbrirInbox?.(),
      icon: (
        <Indicator
          inline
          label={inboxUnreadCount > 99 ? "99+" : inboxUnreadCount}
          size={16}
          color="blue"
          disabled={inboxUnreadCount <= 0}
          offset={2}
        >
          <IconInbox size={26} stroke={1.6} />
        </Indicator>
      ),
    },
    {
      key: "chat",
      label: t("Modo chat"),
      active: chatAtivo,
      onClick: () => onMudarModo(true),
      icon: <IconMessage size={26} stroke={1.6} />,
    },
    {
      key: "code",
      label: t("Modo código"),
      active: codigoAtivo,
      onClick: () => onMudarModo(false),
      icon: <IconCode size={26} stroke={1.6} />,
    },
    {
      key: "workflow",
      label: t("Workflow"),
      active: !settingsAtivo && workflowAtivo,
      onClick: () => onAbrirWorkflow?.(),
      icon: <IconRoute size={26} stroke={1.6} />,
    },
    {
      key: "skills",
      label: t("Skills"),
      active: !settingsAtivo && skillsAtivo,
      onClick: onAbrirSkills,
      icon: <IconPuzzle size={26} stroke={1.6} />,
    },
  ];

  return (
    <Box
      component="nav"
      aria-label={t("Modo de trabalho")}
      className="agork-icon-rail"
      style={{
        position: "fixed",
        top: 0,
        left: 0,
        bottom: 0,
        width: ICON_RAIL_WIDTH,
        zIndex: 200,
        display: "flex",
        flexDirection: "column",
        alignItems: "center",
        background: "var(--agork-sidebar-bg)",
        borderRight: "1px solid var(--mantine-color-default-border)",
      }}
    >
      {/* Área superior reservada aos controles de janela nativos */}
      <Box w="100%" h={52} style={{ flexShrink: 0 }} data-tauri-drag-region />

      <Stack gap={10} align="center" pt="sm" style={{ flex: 1 }}>
        {!sidebarAberta && !workflowAtivo && !skillsAtivo && onAlternarSidebar && (
          <Tooltip label={t("Expandir sidebar")} position="right" withArrow>
            <ActionIcon
              variant="subtle"
              color="gray"
              onClick={onAlternarSidebar}
              aria-label={t("Expandir sidebar")}
              w={56}
              h={36}
              radius="xl"
            >
              <IconLayoutSidebarLeftExpand size={22} stroke={1.6} />
            </ActionIcon>
          </Tooltip>
        )}
        {items.map((item) => (
          <Tooltip key={item.key} label={item.label} position="right" withArrow>
            <ActionIcon
              variant={item.active ? "light" : "subtle"}
              color={item.active ? "blue" : "gray"}
              onClick={item.onClick}
              aria-label={item.label}
              aria-pressed={item.active}
              w={56}
              h={42}
              radius="xl"
            >
              {item.icon}
            </ActionIcon>
          </Tooltip>
        ))}
      </Stack>

      <Box pb="md" style={{ flexShrink: 0 }}>
        <Tooltip label={t("Configurações")} position="right" withArrow>
          <ActionIcon
            variant={settingsAtivo ? "light" : "subtle"}
            color={settingsAtivo ? "blue" : "gray"}
            onClick={onConfiguracoes}
            aria-label={t("Configurações")}
            aria-pressed={settingsAtivo}
            w={56}
            h={42}
            radius="xl"
          >
            <IconSettings size={26} stroke={1.6} />
          </ActionIcon>
        </Tooltip>
      </Box>
    </Box>
  );
}
