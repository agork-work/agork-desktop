import { invoke } from "@tauri-apps/api/core";

export interface SkillInfo {
  name: string;
  description: string;
  source: "global" | "project";
  path?: string | null;
}

export interface SkillFile {
  name: string;
  description: string;
  path: string;
}

export interface MarketplaceSkill {
  id: string;
  registry: "skills.sh" | "clawhub.ai" | string;
  name: string;
  slug: string;
  description: string;
  developer: string;
  repo?: string | null;
  installs: number;
  githubStars?: number | null;
  url: string;
  official: boolean;
}

export interface MarketplaceReport {
  items: MarketplaceSkill[];
  failedSources: string[];
}

export const listarSkills = () => invoke<SkillInfo[]>("list_skills");

export const criarSkillDraft = (name: string) =>
  invoke<string>("create_skill_draft", { name });

export const importarSkillConteudo = (content: string) =>
  invoke<SkillFile>("import_skill_content", { content });

export const instalarSkillsDoRepositorio = (repoUrl: string) =>
  invoke<SkillFile[]>("install_skills_from_repo", { repoUrl });

export const excluirSkill = (path: string) =>
  invoke<void>("delete_skill", { path });

export const listarMarketplaceSkills = (source?: string, query?: string) =>
  invoke<MarketplaceReport>("list_marketplace_skills", {
    source: source ?? null,
    query: query?.trim() ? query.trim() : null,
  });

export const instalarSkillMarketplace = (skill: MarketplaceSkill) =>
  invoke<SkillFile>("install_marketplace_skill", {
    registry: skill.registry,
    slug: skill.slug,
    developer: skill.developer,
    repo: skill.repo ?? null,
  });

export interface SkillSecurityFinding {
  severity: "critical" | "high" | "medium" | "low" | string;
  category: "download" | "credential" | "execution" | "prompt-injection" | "destructive" | string;
  title: string;
  file: string;
  line: number;
  snippet: string;
}

export interface SkillSecurityReport {
  path: string;
  name: string;
  status: "safe" | "warning" | "danger" | string;
  findings: SkillSecurityFinding[];
  filesScanned: number;
}

export const escanearSkillsInstaladas = () =>
  invoke<SkillSecurityReport[]>("scan_installed_skills");

export const escanearSkill = (path: string) =>
  invoke<SkillSecurityReport>("scan_skill", { path });
