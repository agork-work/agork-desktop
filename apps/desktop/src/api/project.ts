import { invoke } from "@tauri-apps/api/core";
import type { FileChange, FileEntry, ProjectAppearance, ProjectGitConfig, ProjectInfo } from "./types";

// Projetos recentes que ainda existem no disco, do mais recente para o mais antigo.
export const listarProjetos = () => invoke<ProjectInfo[]>("list_projects");
export const removerProjetoRecente = (path: string) => invoke<void>("remove_recent_project", { path });

// Projeto atual, ou null quando nenhum está aberto.
export const projetoAtual = () => invoke<ProjectInfo | null>("current_project");

export const abrirProjetoPorCaminho = (path: string) =>
  invoke<ProjectInfo>("open_project", { path });

export interface ProjectSetupInput {
  /** Raiz do projeto em edição; null ao criar. */
  root: string | null;
  name: string;
  description: string;
  icon: string;
  color: string;
  gitConfig: ProjectGitConfig | null;
  baseDir: string;
  /** Ao criar, a primeira pasta é a raiz do projeto. */
  directories: string[];
  repositories: string[];
}

export interface ProjectSetupResult {
  project: ProjectInfo;
  failures: { repository: string; message: string }[];
}

/** Caminho fictício que guarda a conexão do GitHub até o projeto ter uma raiz. */
export const PROJETO_RASCUNHO = "agork:new-project";

export const pastaPadraoDosProjetos = () => invoke<string>("default_projects_dir");
export const salvarProjeto = (input: ProjectSetupInput) =>
  invoke<ProjectSetupResult>("save_project_setup", { input });
export const inspecionarProjeto = (path: string) => invoke<ProjectInfo>("inspect_project_setup", { path });
export const cancelarClonagem = () => invoke<void>("cancel_project_setup");

export const salvarConfiguracoesProjeto = (
  allowLocalDiskSearch: boolean,
  agentThreadCreation?: "auto" | "ask" | "deny"
) =>
  invoke<ProjectInfo>("save_project_settings", {
    allowLocalDiskSearch,
    agentThreadCreation,
  });

export const salvarAparenciaProjeto = (appearance: ProjectAppearance | null) =>
  invoke<ProjectInfo>("save_project_appearance", { appearance });

export const salvarConfiguracaoGitProjeto = (config: ProjectGitConfig | null) =>
  invoke<ProjectInfo>("save_project_git_config", { config });

// Abre o seletor nativo de pasta; null se o usuário cancelar.
export const escolherPasta = () => invoke<string | null>("pick_folder");

// path "" = raiz do projeto.
export const listarDiretorio = (path: string) =>
  invoke<FileEntry[]>("list_dir", { path });

export const lerImagemDoProjeto = (path: string) => invoke<number[]>("read_project_image", { path });

export const lerArquivo = (path: string) => invoke<string>("read_file", { path });

export const gravarArquivo = (path: string, content: string) =>
  invoke<void>("write_file", { path, content });

export const restaurarArquivos = (changes: FileChange[]) => invoke<void>("restore_files", { changes });
