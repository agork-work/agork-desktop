import { invoke } from "@tauri-apps/api/core";
import type { FileChange, FileEntry, ProjectAppearance, ProjectGitConfig, ProjectInfo } from "./types";

// Projetos recentes que ainda existem no disco, do mais recente para o mais antigo.
export const listarProjetos = () => invoke<ProjectInfo[]>("list_projects");
export const removerProjetoRecente = (path: string) => invoke<void>("remove_recent_project", { path });

// Projeto atual, ou null quando nenhum está aberto.
export const projetoAtual = () => invoke<ProjectInfo | null>("current_project");

export const abrirProjetoPorCaminho = (path: string) =>
  invoke<ProjectInfo>("open_project", { path });

export const criarProjetoGoogleDrive = () => invoke<ProjectInfo>("google_drive_create_project");

export const criarProjetoEm = (parent: string, name: string) =>
  invoke<ProjectInfo>("create_project", { parent, name });

export const salvarConfiguracaoGitProjeto = (config: ProjectGitConfig | null) =>
  invoke<ProjectInfo>("save_project_git_config", { config });

export const salvarAparenciaProjeto = (appearance: ProjectAppearance | null) =>
  invoke<ProjectInfo>("save_project_appearance", { appearance });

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
