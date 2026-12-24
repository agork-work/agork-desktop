import { invoke } from "@tauri-apps/api/core";

export interface DefaultSkill {
  name: string;
  folder: string;
  description: string;
  category: "management" | "maintenance" | "operation" | string;
  version: string;
  /** `any` ou o papel sugerido (ex.: `devops`, `project-manager`). */
  agent: string;
  path: string;
}

export const listarSkillsPadrao = () => invoke<DefaultSkill[]>("list_default_skills");

/** `online=false` aplica só a cópia embutida no build; `true` também baixa a versão mais recente. */
export const sincronizarSkillsPadrao = (online: boolean) =>
  invoke<DefaultSkill[]>("sync_default_skills", { online });

/** Skills padrão sugeridas para um papel de agente: as de `agent: any` e as do papel correspondente. */
export function sugerirSkillsPadrao(skills: DefaultSkill[], role: string): DefaultSkill[] {
  const chave = role.trim().toLowerCase().replace(/[\s_]+/g, "-");
  const papeis: Record<string, string[]> = {
    devops: ["devops", "ops", "infra", "sre"],
    "project-manager": ["project-manager", "pm", "product-manager", "gerente-de-projeto", "gestor"],
  };
  return skills.filter((skill) => {
    if (skill.agent === "any") return true;
    if (!chave) return false;
    const aliases = papeis[skill.agent] ?? [skill.agent];
    return aliases.some((alias) => chave === alias || chave.includes(alias));
  });
}
