import { invoke } from "@tauri-apps/api/core";

export interface DockerMount {
  source: string;
  destination: string;
  mode: string;
}

export interface DockerContainer {
  id: string;
  name: string;
  image: string;
  status: string;
  state: string;
  stack: string;
  ports: string;
  networks: string[];
  mounts: DockerMount[];
}

export interface DockerStack {
  name: string;
  containers: DockerContainer[];
  networks: string[];
  mounts: DockerMount[];
  images: string[];
}

export interface DockerImage {
  id: string;
  repository: string;
  tag: string;
  size: string;
  created: string;
}

export interface DockerExecResult {
  exitCode: number;
  stdout: string;
  stderr: string;
}

export const listarStacksDocker = () => invoke<DockerStack[]>("docker_list_stacks");
export const iniciarContainerDocker = (id: string) => invoke<void>("docker_start_container", { id });
export const pararContainerDocker = (id: string) => invoke<void>("docker_stop_container", { id });
export const excluirContainerDocker = (id: string) => invoke<void>("docker_remove_container", { id });
export const logsContainerDocker = (id: string, tail = 200) => invoke<string>("docker_container_logs", { id, tail });
export const logsStackDocker = (stack: string, tail = 100) => invoke<string>("docker_stack_logs", { stack, tail });
export const execContainerDocker = (id: string, command: string) =>
  invoke<DockerExecResult>("docker_exec_command", { id, command });
export const listarImagensDocker = () => invoke<DockerImage[]>("docker_list_images");
export const pruneImagensDocker = () => invoke<string>("docker_prune_images");
export const pullImagemDocker = (image: string) => invoke<string>("docker_pull_image", { image });
export const inspecionarRedeDocker = (name: string) => invoke<string>("docker_inspect_network", { name });
