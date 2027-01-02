import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface ArtifactRecord {
  id: string;
  projectRoot: string;
  kind: "system" | "user";
  title: string;
  description: string;
  /** 0 enquanto nenhuma página foi gerada. */
  currentVersion: number;
  themeMode: "app" | "custom";
  instructions: string;
  agentId?: string | null;
  threadId?: string | null;
  createdAt: number;
  updatedAt: number;
  deletedAt?: number | null;
  /** A versão atual foi escrita por um agente. */
  hasContent: boolean;
  /** Preenchido enquanto o agente trabalha. */
  generationRunId?: string | null;
  /** Erro da última geração, com código para tradução. */
  generationError?: unknown;
  /** Arquivos do projeto que mudaram durante a última geração. */
  changedFiles: string[];
}

export interface ArtifactEvent {
  artifactId: string;
  kind: "progress" | "finished";
  text: string;
}

export const listarArtifacts = (projectRoot: string) =>
  invoke<ArtifactRecord[]>("list_artifacts", { projectRoot });

export const criarArtifact = (params: { projectRoot: string; title: string; instructions: string }) =>
  invoke<ArtifactRecord>("create_artifact", params);

// Só confirma o início; o fim chega por artifact-event. `change` é o que mudar na versão atual.
export const gerarArtifact = (artifactId: string, agentId: string, change?: string) =>
  invoke<void>("generate_artifact", { artifactId, agentId, change: change ?? null, today: new Date().toLocaleDateString("sv-SE") });

export const ouvirArtifacts = (tratar: (evento: ArtifactEvent) => void): Promise<UnlistenFn> =>
  listen<ArtifactEvent>("artifact-event", ({ payload }) => tratar(payload));

export const lerHtmlArtifact = (artifactId: string) =>
  invoke<string>("get_artifact_html", { artifactId });

export const excluirArtifact = (artifactId: string) =>
  invoke<void>("delete_artifact", { artifactId });
