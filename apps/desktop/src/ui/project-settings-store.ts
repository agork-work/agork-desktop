export type ProjectFocus = "general" | "devops" | "developer";

export interface ProfileConfig {
  id: ProjectFocus;
  label: string;
  description: string;
  skills: string[];
  plugins: string[];
  connectors: string[];
}

export interface ProjectLocalSettings {
  focus: ProjectFocus;
  enabledAgentIds?: string[];
  mcpSecretRefs?: Record<string, string>;
}

const PROFILES_KEY = "agork.profiles.v1";
const PROJECT_SETTINGS_KEY = "agork.projectSettings.v1";

export const DEFAULT_PROFILES: ProfileConfig[] = [
  {
    id: "general",
    label: "General",
    description:
      "Uso geral (general-purpose): gestão de projetos, gestão de times, documentação e uso de IA no dia a dia.",
    skills: ["project-management", "brainstorming", "writing-plans"],
    plugins: ["docs", "notes"],
    connectors: ["github", "google-drive"],
  },
  {
    id: "devops",
    label: "DevOps",
    description:
      "Uso específico de DevOps: environments, segurança, cloud (AWS/EKS), pipelines CI/CD, containers e databases.",
    skills: ["devops-ops", "infra-architecture", "container-ops", "systematic-debugging"],
    plugins: ["vault", "environments", "kubernetes"],
    connectors: ["aws", "github", "postgres", "cloudflare"],
  },
  {
    id: "developer",
    label: "Developer",
    description:
      "Uso específico de desenvolvimento: código, containers, pull requests, reviews, deploys e monitoramento de aplicação.",
    skills: [
      "software-architecture",
      "frontend-ux",
      "issue-delivery",
      "github-management",
      "verification-before-completion",
    ],
    plugins: ["git", "terminal", "containers"],
    connectors: ["github", "postgres", "sentry"],
  },
];

export function loadProfiles(): ProfileConfig[] {
  try {
    const raw = localStorage.getItem(PROFILES_KEY);
    if (!raw) return DEFAULT_PROFILES;
    const parsed = JSON.parse(raw) as ProfileConfig[];
    if (!Array.isArray(parsed) || parsed.length === 0) return DEFAULT_PROFILES;
    return DEFAULT_PROFILES.map((def) => {
      const found = parsed.find((p) => p.id === def.id);
      return found
        ? {
            ...def,
            ...found,
            skills: Array.isArray(found.skills) ? found.skills : def.skills,
            plugins: Array.isArray(found.plugins) ? found.plugins : def.plugins,
            connectors: Array.isArray(found.connectors) ? found.connectors : def.connectors,
          }
        : def;
    });
  } catch {
    return DEFAULT_PROFILES;
  }
}

export function saveProfiles(profiles: ProfileConfig[]): void {
  try {
    localStorage.setItem(PROFILES_KEY, JSON.stringify(profiles));
  } catch {
    // ignore storage quota errors
  }
}

function loadAllProjectSettings(): Record<string, ProjectLocalSettings> {
  try {
    const raw = localStorage.getItem(PROJECT_SETTINGS_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as Record<string, ProjectLocalSettings>;
    return parsed && typeof parsed === "object" ? parsed : {};
  } catch {
    return {};
  }
}

export function getProjectLocalSettings(projectRoot: string): ProjectLocalSettings {
  const all = loadAllProjectSettings();
  return all[projectRoot] ?? { focus: "general" };
}

export function hasProjectLocalSettings(projectRoot: string): boolean {
  return Object.prototype.hasOwnProperty.call(loadAllProjectSettings(), projectRoot);
}

export function saveProjectLocalSettings(
  projectRoot: string,
  patch: Partial<ProjectLocalSettings>,
): ProjectLocalSettings {
  const all = loadAllProjectSettings();
  const next: ProjectLocalSettings = {
    ...(all[projectRoot] ?? { focus: "general" }),
    ...patch,
  };
  all[projectRoot] = next;
  try {
    localStorage.setItem(PROJECT_SETTINGS_KEY, JSON.stringify(all));
  } catch {
    // ignore storage quota errors
  }
  return next;
}
