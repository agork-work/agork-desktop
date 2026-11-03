// Tipos espelhando apps/desktop/CONTRATO.md. Nomes de tipos seguem o contrato.
// Qualquer mudança aqui exige mudança no contrato e no backend Rust.

export type Tool = "claude-code" | "codex" | "antigravity" | "opencode" | "deepseek";
export type Permission = "plan" | "accept-edits" | "auto";
export type ReasoningEffort = "low" | "medium" | "high";

export interface Profile {
  name: string;
  avatar: string;
}

export interface AgentDefaults {
  tool: Tool | null;
  permission: Permission;
}

export interface Agent {
  id: string; // UUID; vazio ao criar
  name: string;
  avatar: string; // id de avatar built-in ou data URL de imagem importada
  role: string; // papel, obrigatório para usar em workflow
  tool: Tool | null;
  model: string;
  effort: ReasoningEffort;
  skills: string[];
  permission: Permission;
  issues: string[]; // pendências em texto; vazio = completo
}

export interface Role {
  name: string;
  skills: string[];
}

export interface ProjectInfo {
  name: string;
  root: string;
  kind?: "local" | "google-drive";
  gitConfig: ProjectGitConfig | null;
  appearance: ProjectAppearance | null;
}

export interface McpServerConfig {
  id: string;
  name: string;
  transport: "stdio" | "http";
  command: string | null;
  args: string[];
  env: Record<string, string>;
  headers: Record<string, string>;
  url: string | null;
  enabledGlobally: boolean;
  projectRoots: string[];
}

export interface ProjectAppearance {
  icon: "folder" | "code" | "device" | "globe" | "database" | "palette" | "rocket" | "briefcase";
  color: "blue" | "cyan" | "grape" | "green" | "orange" | "pink" | "red" | "teal" | "violet" | "yellow";
  chatTheme: boolean;
}

export interface ProjectGitConfig {
  protocol: "ssh" | "https" | null;
  sshKeyPaths: string[];
  sshHost: string | null;
}

export interface FileEntry {
  name: string;
  path: string; // relativo à raiz do projeto
  isDir: boolean;
}

export interface ToolStatus {
  tool: Tool;
  installed: boolean;
}

export interface RtkToolStatus {
  tool: Tool;
  supported: boolean;
  configured: boolean;
  working: boolean;
}

export interface WorkflowNode {
  id: string; // estável: "papel:<nome>", "agente:<id>" ou "aprovacao"
  label: string; // nome do agente, "Sem agente" ou o rótulo da aprovação
  kind: "agent" | "approval";
  agentId: string | null;
  role: string | null;
  agentRole: string | null;
  model: string | null;
  avatar: string;
  issue: string | null; // o que impede o nó de rodar
}

export interface Position {
  x: number;
  y: number;
}

export interface WorkflowEdge {
  from: string;
  to: string;
  label: string;
  condition: WorkflowCondition;
  maxLoops: number | null;
  whenContains: string | null;
}

export type WorkflowCondition = "always" | "request" | "approved" | "rejected";

export interface WorkflowPreview {
  nodes: WorkflowNode[];
  edges: WorkflowEdge[];
}

export interface WorkflowTask {
  batchId: string;
  threadId: string;
  id: string;
  title: string;
  description: string;
  context: string;
  agentId: string;
  agentName: string;
  status: "pending" | "in-progress" | "completed" | "failed";
  progress: number;
  closingLog: string | null;
}

export interface FileChange {
  path: string;
  original: string | null;
  updated: string | null;
  additions: number;
  deletions: number;
  diffAvailable?: boolean;
}

export type RunEvent =
  | { kind: "log"; text: string }
  // Pedaço do texto do modelo enquanto ele é gerado; junta-se ao anterior sem quebra de linha.
  | { kind: "text-delta"; text: string }
  | { kind: "node-started"; nodeId: string; agentId: string | null }
  | { kind: "node-finished"; nodeId: string }
  | { kind: "agent"; id: string; name: string; avatar: string; model: string; tool: Tool | null; role: string }
  | { kind: "tool-use"; name: string; summary: string }
  | { kind: "approval"; plan: string }
  | { kind: "task-update"; batchId: string; threadId: string; taskId: string; title: string; description: string; context: string; agentId: string; agentName: string; status: WorkflowTask["status"]; progress: number; closingLog: string | null }
  // Aviso do Agork, traduzido pela chave `event.<code>` (ver CONTRATO.md).
  | { kind: "notice"; code: string; params: Record<string, string>; message: string }
  // `error` segue o formato dos erros dos comandos; `text` é o resumo em português (reserva).
  | { kind: "done"; status: "completed" | "cancelled" | "failed"; error: ErroBackend | null; warnings: string[]; text: string; changes: FileChange[] };

/** Erro dos comandos e motivo de falha da execução (ver "Erros" no CONTRATO.md). */
export interface ErroBackend {
  code: string;
  params: Record<string, string>;
  message: string; // texto em português; reserva quando o código não tem tradução
  cause?: ErroBackend; // erro de origem, encaixado no marcador {cause}
}

export interface TerminalDataPayload {
  data: string;
}

// Rótulos de tela para os valores de enum do contrato.
export const FERRAMENTAS: { valor: Tool; rotulo: string }[] = [
  { valor: "claude-code", rotulo: "Claude Code" },
  { valor: "codex", rotulo: "Codex" },
  { valor: "antigravity", rotulo: "Antigravity" },
  { valor: "opencode", rotulo: "OpenCode" },
  { valor: "deepseek", rotulo: "DeepSeek" },
];

export const PERMISSOES: { valor: Permission; rotulo: string }[] = [
  { valor: "plan", rotulo: "Plano" },
  { valor: "accept-edits", rotulo: "Editar" },
  { valor: "auto", rotulo: "Auto" },
];
