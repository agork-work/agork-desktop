import type { Language } from "./i18n";

export type AppTheme = "default" | "dark" | "light" | "claude-light" | "claude-dark" | "codex-light" | "codex-dark" | "sublime-mariana";
export type PanelSide = "left" | "right";
export type PanelSideKey = "terminal" | "documento" | "explorador" | "workflow" | "git" | "google-docs";

export interface AppPreferences {
  language: Language;
  sidebarSide: PanelSide;
  sidebarWidth: number;
  panelWidth: number;
  panelSides: Record<PanelSideKey, PanelSide>;
  theme: AppTheme;
  appFont: string;
  appFontSize: number;
  terminalFont: string;
  terminalFontSize: number;
}

export const DEFAULT_PREFERENCES: AppPreferences = {
  language: "pt-BR",
  sidebarSide: "left",
  sidebarWidth: 260,
  panelWidth: 420,
  panelSides: { terminal: "right", documento: "right", explorador: "right", workflow: "right", git: "right", "google-docs": "right" },
  theme: "default",
  appFont: "Fira Sans",
  appFontSize: 14,
  terminalFont: "Fira Mono",
  terminalFontSize: 13,
};
