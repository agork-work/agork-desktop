import { invoke } from "@tauri-apps/api/core";

export interface ArtifactRecord {
  id: string;
  projectRoot: string;
  kind: "system" | "user";
  title: string;
  description: string;
  currentVersion: number;
  themeMode: "app" | "custom";
  instructions: string;
  agentId?: string | null;
  threadId?: string | null;
  createdAt: number;
  updatedAt: number;
  deletedAt?: number | null;
}

export const listarArtifacts = (projectRoot: string) =>
  invoke<ArtifactRecord[]>("list_artifacts", { projectRoot });

export const criarArtifact = (params: {
  projectRoot: string;
  title: string;
  description?: string;
  instructions?: string;
  html: string;
}) => invoke<ArtifactRecord>("create_artifact", params);

export const lerHtmlArtifact = (artifactId: string) =>
  invoke<string>("get_artifact_html", { artifactId });

export const excluirArtifact = (artifactId: string) =>
  invoke<void>("delete_artifact", { artifactId });
