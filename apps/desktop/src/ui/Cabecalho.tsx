import { ActionIcon, Button, Group, Menu, Text, Tooltip } from "@mantine/core";
import { Fragment } from "react";
import {
  IconChevronDown,
  IconFileText,
  IconFolders,
  IconGitBranch,
  IconArrowsMaximize,
  IconArrowsMinimize,
  IconLayoutSidebarLeftCollapse,
  IconLayoutSidebarLeftExpand,
  IconRoute,
  IconTerminal2,
  IconInfoCircle,
  IconSettings,
  IconBriefcase,
  IconCode,
  IconDatabase,
  IconDeviceDesktop,
  IconFolder,
  IconPalette,
  IconRocket,
  IconWorld,
} from "@tabler/icons-react";
import type { ProjectInfo } from "../api/types";
import { useT } from "./i18n";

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

/** Painéis que abrem pela barra superior. Só um fica aberto por vez. */
export type PainelId = "terminal" | "documento" | "explorador" | "workflow" | "git";

interface Props {
  sidebarAberta: boolean;
  onAlternarSidebar: () => void;
  projetoAtual: ProjectInfo | null;
  projetos: ProjectInfo[];
  onAbrirProjeto: (projeto: ProjectInfo) => void;
  onEditarProjeto: (projeto: ProjectInfo) => void;
  painelAberto: PainelId | null;
  onAlternarPainel: (painel: PainelId) => void;
  maximizado: boolean;
  onAlternarMaximizado: () => void;
  onAbrirAtividade: () => void;
}

// Barra superior: recolher/expandir a sidebar e o breadcrumb à esquerda; à direita, os ícones
// de terminal, documento, explorador de arquivos e workflow.
export function Cabecalho({
  sidebarAberta,
  onAlternarSidebar,
  projetoAtual,
  projetos,
  onAbrirProjeto,
  onEditarProjeto,
  painelAberto,
  onAlternarPainel,
  maximizado,
  onAlternarMaximizado,
  onAbrirAtividade,
}: Props) {
  const t = useT();
  const rotulo = sidebarAberta ? t("Recolher sidebar") : t("Expandir sidebar");
  const Icone = sidebarAberta ? IconLayoutSidebarLeftCollapse : IconLayoutSidebarLeftExpand;

  const botoesPainel: { chave: PainelId; rotulo: string; icone: typeof IconTerminal2 }[] = [
    { chave: "terminal", rotulo: t("Terminal"), icone: IconTerminal2 },
    { chave: "documento", rotulo: t("Documento"), icone: IconFileText },
    { chave: "explorador", rotulo: t("Explorador de arquivos"), icone: IconFolders },
    { chave: "workflow", rotulo: t("Workflow"), icone: IconRoute },
    { chave: "git", rotulo: t("Git"), icone: IconGitBranch },
  ];

  return (
    <Group h="100%" px="sm" gap="sm" wrap="nowrap" justify="space-between">
      <Group gap="sm" wrap="nowrap">
        <Tooltip label={rotulo}>
          <ActionIcon variant="subtle" color="gray" onClick={onAlternarSidebar} aria-label={rotulo}>
            <Icone size={18} stroke={1.6} />
          </ActionIcon>
        </Tooltip>
        <Menu position="bottom-start" withinPortal>
          <Menu.Target>
            <Button
              className="project-selector"
              variant="subtle"
              color="gray"
              size="compact-sm"
              radius="xl"
              rightSection={<IconChevronDown size={14} stroke={1.8} />}
              aria-label={t("Selecionar projeto")}
            >
              <Group gap={8} wrap="nowrap">
                {projetoAtual && (() => {
                  const ProjectIcon = projectIcon[projetoAtual.appearance?.icon ?? "folder"];
                  return <ProjectIcon size={16} color={`var(--mantine-color-${projetoAtual.appearance?.color ?? "blue"}-6)`} />;
                })()}
                <Text size="sm" c="dimmed">{t("Projetos")}</Text>
                <Text size="sm" fw={500} truncate>{projetoAtual ? projetoAtual.name : t("Nenhum projeto aberto")}</Text>
              </Group>
            </Button>
          </Menu.Target>
          <Menu.Dropdown>
            {projetos.length === 0 ? (
              <Menu.Item disabled>{t("Nenhum projeto ainda")}</Menu.Item>
            ) : projetos.map((projeto) => (
              <Menu.Item key={projeto.root} leftSection={(() => {
                const ProjectIcon = projectIcon[projeto.appearance?.icon ?? "folder"];
                return <ProjectIcon size={16} color={`var(--mantine-color-${projeto.appearance?.color ?? "blue"}-6)`} />;
              })()} onClick={() => onAbrirProjeto(projeto)} data-active={projeto.root === projetoAtual?.root || undefined}>
                {projeto.name}
              </Menu.Item>
            ))}
            {projetoAtual && <Menu.Item leftSection={<IconSettings size={15} />} onClick={() => onEditarProjeto(projetoAtual)}>{t("Edit project settings")}</Menu.Item>}
          </Menu.Dropdown>
        </Menu>
      </Group>

      <Group gap={4} wrap="nowrap">
        {botoesPainel.map(({ chave, rotulo: nome, icone: Painel }) => (
          <Fragment key={chave}>
            <Tooltip label={nome}>
              <ActionIcon
                variant={painelAberto === chave ? "light" : "subtle"}
                color={painelAberto === chave ? "blue" : "gray"}
                onClick={() => onAlternarPainel(chave)}
                aria-label={nome}
                aria-pressed={painelAberto === chave}
              >
                <Painel size={18} stroke={1.6} />
              </ActionIcon>
            </Tooltip>
            {chave === "terminal" && (
              <Tooltip label={t("Informações e alterações recentes")}>
                <ActionIcon variant="subtle" color="gray" onClick={onAbrirAtividade} aria-label={t("Informações e alterações recentes")}>
                  <IconInfoCircle size={18} stroke={1.6} />
                </ActionIcon>
              </Tooltip>
            )}
          </Fragment>
        ))}
        {painelAberto && (
          <Tooltip label={maximizado ? t("Restaurar drawer") : t("Maximizar drawer")}>
            <ActionIcon
              variant={maximizado ? "light" : "subtle"}
              color={maximizado ? "blue" : "gray"}
              onClick={onAlternarMaximizado}
              aria-label={maximizado ? t("Restaurar drawer") : t("Maximizar drawer")}
              aria-pressed={maximizado}
            >
              {maximizado ? <IconArrowsMinimize size={18} stroke={1.6} /> : <IconArrowsMaximize size={18} stroke={1.6} />}
            </ActionIcon>
          </Tooltip>
        )}
      </Group>
    </Group>
  );
}
