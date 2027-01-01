import type { Language } from "./i18n";

export type AppTheme = "default" | "dark" | "light" | "claude-light" | "claude-dark" | "codex-light" | "codex-dark" | "sublime-mariana";
export type PanelSide = "left" | "right";
export type PanelSideKey = "terminal" | "workflow" | "git";

export interface AppPreferences {
  language: Language;
  sidebarSide: PanelSide;
  sidebarWidth: number;
  panelWidth: number;
  reviewPanelWidth: number;
  panelSides: Record<PanelSideKey, PanelSide>;
  theme: AppTheme;
  appFont: string;
  appFontSize: number;
  terminalFont: string;
  terminalFontSize: number;
  showCompletedThreadsInSidebar: boolean;
  keepToolActivityInChat: boolean;
}

export const DEFAULT_PREFERENCES: AppPreferences = {
  language: "pt-BR",
  sidebarSide: "left",
  sidebarWidth: 260,
  panelWidth: 420,
  reviewPanelWidth: 640,
  panelSides: { terminal: "right", workflow: "right", git: "right" },
  theme: "default",
  appFont: "Fira Sans",
  appFontSize: 14,
  terminalFont: "Fira Mono",
  terminalFontSize: 13,
  showCompletedThreadsInSidebar: false,
  keepToolActivityInChat: true,
};
