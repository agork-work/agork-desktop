import { invoke } from "@tauri-apps/api/core";

export interface JiraTicket {
  key: string;
  summary: string;
  status: string;
  url: string;
}

export const jiraConectado = () => invoke<boolean>("jira_connected");
export const conectarJira = () => invoke<void>("jira_connect");
export const cancelarConexaoJira = () => invoke<void>("jira_cancel_connect");
export const desconectarJira = () => invoke<void>("jira_disconnect");
export const listarTicketsJira = () => invoke<JiraTicket[]>("jira_tickets");
