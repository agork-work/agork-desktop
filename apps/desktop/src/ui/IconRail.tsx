import { ActionIcon, Box, Indicator, Stack, Tooltip, UnstyledButton } from "@mantine/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  IconCode,
  IconInbox,
  IconMessage,
  IconPuzzle,
  IconRoute,
  IconSettings,
  IconX,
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
  appVersion?: string | null;
  updateVersion?: string | null;
  onOpenUpdate?: () => void;
}

export function IconRail({
  inboxAtivo = false,
  inboxUnreadCount = 0,
  modoChatAtivo,
  workflowAtivo = false,
  skillsAtivo,
  settingsAtivo = false,
  sidebarAberta = true,
  onAbrirInbox,
  onMudarModo,
  onAbrirWorkflow,
  onAbrirSkills,
  onConfiguracoes,
  appVersion = null,
  updateVersion = null,
  onOpenUpdate,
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
      label: t("Modules"),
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
        borderRight: sidebarAberta ? "1px solid var(--mantine-color-default-border)" : "none",
      }}
    >
      {/* Área superior: no Linux exibe apenas o botão fechar estilo GNOME (CSD); no macOS reserva espaço para os controles nativos */}
      {typeof navigator !== "undefined" && /linux/i.test(navigator.userAgent) ? (
        <Box
          w="100%"
          h={48}
          data-tauri-drag-region
          style={{
            flexShrink: 0,
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
          }}
        >
          <Tooltip label={t("Fechar")} position="right" withArrow>
            <button
              type="button"
              className="gnome-window-btn gnome-window-btn--close"
              aria-label={t("Fechar")}
              onClick={() => void getCurrentWindow().close()}
            >
              <IconX size={14} stroke={2} />
            </button>
          </Tooltip>
        </Box>
      ) : (
        <Box w="100%" h={52} style={{ flexShrink: 0 }} data-tauri-drag-region />
      )}

      <Stack gap={10} align="center" pt="sm" style={{ flex: 1 }}>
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

      <Stack gap={6} align="center" pb="md" style={{ flexShrink: 0 }}>
        {appVersion ? (
          <Tooltip
            label={
              updateVersion
                ? t("Atualização disponível: v{version}", { version: updateVersion })
                : t("Agork v{version} · Verificar atualizações", { version: appVersion })
            }
            position="right"
            withArrow
          >
            <Indicator
              inline
              size={8}
              offset={2}
              color="blue"
              processing
              disabled={!updateVersion}
            >
              <UnstyledButton
                onClick={onOpenUpdate}
                aria-label={
                  updateVersion
                    ? t("Atualização disponível: v{version}", { version: updateVersion })
                    : t("Agork v{version}", { version: appVersion })
                }
                style={{
                  padding: "3px 8px",
                  borderRadius: 999,
                  fontSize: "calc(var(--agork-font-size, 13px) * 0.78)",
                  lineHeight: 1.2,
                  fontWeight: updateVersion ? 600 : 500,
                  color: updateVersion ? "var(--mantine-color-blue-filled)" : "var(--mantine-color-dimmed)",
                  background: updateVersion ? "var(--mantine-color-blue-light)" : "transparent",
                  transition: "background 120ms ease, color 120ms ease",
                }}
              >
                v{appVersion}
              </UnstyledButton>
            </Indicator>
          </Tooltip>
        ) : null}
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
      </Stack>
    </Box>
  );
}
