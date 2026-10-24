import { invoke } from "@tauri-apps/api/core";
import type { Role } from "./types";

export const listarPapeis = () => invoke<Role[]>("list_roles");

// Grava a lista inteira; devolve os papéis limpos (nomes sem espaços nas pontas, skills sem repetição).
export const salvarPapeis = (roles: Role[]) => invoke<Role[]>("save_roles", { roles });

// Ordem efetiva: sem papéis removidos e com os novos no fim.
export const lerOrdemWorkflow = () => invoke<string[]>("get_workflow_order");

export const salvarOrdemWorkflow = (order: string[]) => invoke<string[]>("set_workflow_order", { order });
