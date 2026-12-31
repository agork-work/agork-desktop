import { useState } from "react";
import { ActionIcon, Box, NavLink, Stack, Text, Tooltip } from "@mantine/core";
import {
  IconClipboardList,
  IconCpu,
  IconGitBranch,
  IconHome,
  IconInfoCircle,
  IconPlus,
  IconRoute,
  IconTerminal2,
  IconX,
} from "@tabler/icons-react";
import type { ReactNode } from "react";
import { useT } from "./i18n";

export type SplitComponentId =
  | "home"
  | "terminal"
  | "changes"
  | "workflow"
  | "tasks"
  | "agents"
  | "git";

interface SplitTab {
  id: string;
  kind: SplitComponentId;
  title: string;
}

interface Props {
  renderComponent: (kind: Exclude<SplitComponentId, "home">) => ReactNode;
}

const ITENS_HOME: {
  kind: Exclude<SplitComponentId, "home">;
  title: string;
  description: string;
  icon: typeof IconTerminal2;
}[] = [
  { kind: "terminal", title: "Terminal", description: "Executar comandos no workspace", icon: IconTerminal2 },
  { kind: "changes", title: "Mudanças recentes", description: "Arquivos editados e atividades", icon: IconInfoCircle },
  { kind: "workflow", title: "Fluxo de trabalho", description: "Grafo de execução dos agentes", icon: IconRoute },
  { kind: "tasks", title: "Lista de tarefas", description: "Progresso e status das tarefas", icon: IconClipboardList },
  { kind: "agents", title: "Agentes", description: "Acompanhar agentes e subagentes", icon: IconCpu },
  { kind: "git", title: "Controle de versão", description: "Alterações, branches e commits", icon: IconGitBranch },
];

export function SplitWorkspaceView({ renderComponent }: Props) {
  const t = useT();
  const [tabs, setTabs] = useState<SplitTab[]>([{ id: "home-initial", kind: "home", title: "Início" }]);
  const [activeTabId, setActiveTabId] = useState<string>("home-initial");
  const activeTab = tabs.find((tab) => tab.id === activeTabId) ?? tabs[0];

  const ativarAba = (tab: SplitTab) => {
    setActiveTabId(tab.id);
  };

  const abrirComponente = (kind: SplitComponentId) => {
    if (kind === "home") {
      const homeTab = tabs.find((t) => t.kind === "home");
      if (homeTab) {
        ativarAba(homeTab);
        return;
      }
      const nova: SplitTab = { id: crypto.randomUUID(), kind: "home", title: "Início" };
      setTabs((prev) => [nova, ...prev]);
      ativarAba(nova);
      return;
    }
    const meta = ITENS_HOME.find((c) => c.kind === kind);
    const nova: SplitTab = {
      id: crypto.randomUUID(),
      kind,
      title: meta?.title ?? kind,
    };
    setTabs((prev) => [...prev, nova]);
    ativarAba(nova);
  };

  const fecharAba = (id: string) => {
    setTabs((prev) => {
      const filtradas = prev.filter((t) => t.id !== id);
      if (filtradas.length === 0) {
        const home: SplitTab = { id: "home-initial", kind: "home", title: "Início" };
        setActiveTabId(home.id);
        return [home];
      }
      if (activeTabId === id) {
        const proxima = filtradas[filtradas.length - 1];
        ativarAba(proxima);
      }
      return filtradas;
    });
  };

  const getTabIcon = (kind: SplitComponentId) => {
    if (kind === "home") return IconHome;
    return ITENS_HOME.find((item) => item.kind === kind)?.icon ?? IconHome;
  };

  return (
    <Stack h="100%" gap={0} className="split-workspace-shell" style={{ minHeight: 0 }}>
      <Box className="split-chrome-tabs-bar">
        <Box className="split-chrome-tabs-list" role="tablist" aria-label={t("Abas do painel lateral")}>
          {tabs.map((tab) => {
            const isActive = tab.id === activeTab?.id;
            const TabIcon = getTabIcon(tab.kind);
            return (
              <Box
                key={tab.id}
                component="button"
                type="button"
                role="tab"
                aria-selected={isActive}
                className={`split-chrome-tab${isActive ? " split-chrome-tab--active" : ""}`}
                onClick={() => ativarAba(tab)}
              >
                <TabIcon size={14} stroke={1.7} className="split-chrome-tab__icon" />
                <span className="split-chrome-tab__title">{t(tab.title)}</span>
                <ActionIcon
                  component="span"
                  size="xs"
                  variant="subtle"
                  color="gray"
                  className="split-chrome-tab__close"
                  onClick={(e) => {
                    e.stopPropagation();
                    fecharAba(tab.id);
                  }}
                  aria-label={t("Fechar aba {title}", { title: t(tab.title) })}
                >
                  <IconX size={11} />
                </ActionIcon>
              </Box>
            );
          })}
        </Box>
        <Tooltip label={t("Nova aba")}>
          <ActionIcon
            variant="subtle"
            color="gray"
            size="sm"
            className="split-chrome-tabs-add"
            onClick={() => abrirComponente("home")}
            aria-label={t("Nova aba")}
          >
            <IconPlus size={15} />
          </ActionIcon>
        </Tooltip>
      </Box>

      <Box className="split-tabs-body">
        <Box
          style={{
            flex: 1,
            width: "100%",
            minHeight: 0,
            overflow: activeTab?.kind === "terminal" ? "hidden" : "auto",
            display: "flex",
            flexDirection: "column",
          }}
          p={activeTab?.kind === "terminal" ? 0 : "xs"}
        >
          {activeTab?.kind === "home" ? (
            <Stack gap={2}>
              {ITENS_HOME.map((item) => {
                const Icone = item.icon;
                return (
                  <NavLink
                    key={item.kind}
                    leftSection={<Icone size={17} stroke={1.6} />}
                    label={<Text size="sm" fw={500}>{t(item.title)}</Text>}
                    description={<Text size="xs" c="dimmed">{t(item.description)}</Text>}
                    onClick={() => abrirComponente(item.kind)}
                  />
                );
              })}
            </Stack>
          ) : activeTab ? (
            renderComponent(activeTab.kind)
          ) : null}
        </Box>
      </Box>
    </Stack>
  );
}
