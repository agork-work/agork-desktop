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

export const listarSkills = () => invoke<SkillInfo[]>("list_skills");

export const criarSkillDraft = (name: string) =>
  invoke<string>("create_skill_draft", { name });

export const importarSkillConteudo = (content: string) =>
  invoke<SkillFile>("import_skill_content", { content });

export const instalarSkillsDoRepositorio = (repoUrl: string) =>
  invoke<SkillFile[]>("install_skills_from_repo", { repoUrl });
