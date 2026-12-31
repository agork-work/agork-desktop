import { invoke } from "@tauri-apps/api/core";
import type { FileChange, FileEntry, ProjectGitConfig, ProjectInfo } from "./types";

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
export const cancelarClonagem = () => invoke<void>("cancel_project_setup");

// Abre o seletor nativo de pasta; null se o usuário cancelar.
export const escolherPasta = () => invoke<string | null>("pick_folder");

// path "" = raiz do projeto.
export const listarDiretorio = (path: string) =>
  invoke<FileEntry[]>("list_dir", { path });

export const listarImagensDoProjeto = () => invoke<FileEntry[]>("list_project_images");
export const lerImagemDoProjeto = (path: string) => invoke<number[]>("read_project_image", { path });

export const lerArquivo = (path: string) => invoke<string>("read_file", { path });

export const gravarArquivo = (path: string, content: string) =>
  invoke<void>("write_file", { path, content });

export const criarArquivoProjeto = (directory: string, name: string) =>
  invoke<string>("create_project_file", { directory, name });

export const excluirItemProjeto = (path: string) =>
  invoke<void>("delete_project_item", { path });

export const transferirItemProjeto = (source: string, destination: string, moveItem: boolean) =>
  invoke<string>("transfer_project_item", { source, destination, moveItem });

export const restaurarArquivos = (changes: FileChange[]) => invoke<void>("restore_files", { changes });
