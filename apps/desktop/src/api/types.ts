// Tipos espelhando apps/desktop/CONTRATO.md. Nomes de tipos seguem o contrato.
// Qualquer mudança aqui exige mudança no contrato e no backend Rust.

export type Tool = "claude-code" | "codex" | "antigravity" | "opencode" | "deepseek" | "openai-compatible";
export type Permission = "plan" | "accept-edits" | "auto";
export type ReasoningEffort = "low" | "medium" | "high";

export interface Profile {
  name: string;
  avatar: string;
}

export interface AgentDefaults {
  tool: Tool | null;
  permission: Permission;
  chatAgentId: string | null;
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
  allowedEnvironmentIds?: string[];
  parentId?: string | null;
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
  allowLocalDiskSearch?: boolean;
  /** Política de criação de threads por agentes neste projeto (#180). */
  agentThreadCreation?: "auto" | "ask" | "deny";
  description?: string | null;
  /** Pastas do contexto fora da raiz. */
  directories?: string[];
}

export interface McpServerConfig {
  id: string;
  name: string;
  transport: "stdio" | "http";
  command: string | null;
  args: string[];
  env: Record<string, string>;
  headers: Record<string, string>;
  envSecretBindings?: Record<string, string>;
  headerSecretBindings?: Record<string, string>;
  projectSecretBindings?: Record<string, { env: Record<string, string>; headers: Record<string, string> }>;
  url: string | null;
  enabledGlobally: boolean;
  projectRoots: string[];
}

export interface ProjectAppearance {
  /** Ids de ui/project-appearance.ts. */
  icon: string;
  color: string;
  displayName?: string | null;
  chatTheme?: boolean;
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
  requireApproval?: boolean;
  onlyIfAssigned?: boolean;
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
  workspaceRoot?: string | null;
  original: string | null;
  updated: string | null;
  additions: number;
  deletions: number;
  diffAvailable?: boolean;
  redacted?: boolean;
  diffRefs?: { beforeHash: string | null; afterHash: string | null };
}

export type RunEvent = (
  | { kind: "log"; text: string }
  // Pedaço do texto do modelo enquanto ele é gerado; junta-se ao anterior sem quebra de linha.
  | { kind: "text-delta"; text: string }
  | { kind: "node-started"; nodeId: string; agentId: string | null }
  | { kind: "node-finished"; nodeId: string }
  | {
      kind: "subagent-status";
      subagentRunId: string;
      parentAgentId: string;
      agentId: string;
      agentName: string;
      task: string;
      status: "running" | "completed" | "failed" | "cancelled";
    }
  | { kind: "agent"; id: string; name: string; avatar: string; model: string; tool: Tool | null; role: string }
  | {
      kind: "tool-use";
      callId?: string;
      name: string;
      summary: string;
      status?: "running" | "completed" | "failed";
      input?: string;
      output?: string;
      edits?: {
        path: string;
        kind: "created" | "modified" | "deleted" | "renamed";
        from?: string;
        additions: number | null;
        deletions: number | null;
        patch: string | null;
      }[];
    }
  | { kind: "usage"; inputTokens: number; outputTokens: number; tool: Tool; mode: "delta" | "snapshot" }
  | { kind: "context-window"; usedTokens: number; limitTokens: number | null }
  | { kind: "approval"; plan: string; approvalId: string; nodeId: string; stepApproval: boolean }
  | { kind: "tasks-awaiting-release"; approvalId: string }
  | { kind: "task-update"; batchId: string; threadId: string; taskId: string; title: string; description: string; context: string; agentId: string; agentName: string; status: WorkflowTask["status"]; progress: number; closingLog: string | null }
  // Aviso do Agork, traduzido pela chave `event.<code>` (ver CONTRATO.md).
  | { kind: "notice"; code: string; params: Record<string, string>; message: string }
  // `error` segue o formato dos erros dos comandos; `text` é o resumo em português (reserva).
  | { kind: "done"; status: "completed" | "cancelled" | "failed"; error: ErroBackend | null; warnings: string[]; text: string; changes: FileChange[] }
) & {
  /** Metadados aditivos do envelope versionado do backend. */
  schemaVersion?: 1;
  qualityFix?: boolean;
  runId?: string;
  threadId?: string;
  sequence?: number;
  nodeId?: string;
};

/** Erro dos comandos e motivo de falha da execução (ver "Erros" no CONTRATO.md). */
export interface ErroBackend {
  code: string;
  params: Record<string, string>;
  message: string; // texto em português; reserva quando o código não tem tradução
  cause?: ErroBackend; // erro de origem, encaixado no marcador {cause}
}

export interface TerminalDataPayload {
  id: string;
  data: string;
}

// Rótulos de tela para os valores de enum do contrato.
export const FERRAMENTAS: { valor: Tool; rotulo: string }[] = [
  { valor: "claude-code", rotulo: "Claude Code" },
  { valor: "codex", rotulo: "Codex" },
  { valor: "antigravity", rotulo: "Antigravity" },
  { valor: "opencode", rotulo: "OpenCode" },
  { valor: "deepseek", rotulo: "DeepSeek" },
  { valor: "openai-compatible", rotulo: "Provedores de API (OpenAI)" },
];

export const PERMISSOES: { valor: Permission; rotulo: string }[] = [
  { valor: "plan", rotulo: "Plano" },
  { valor: "accept-edits", rotulo: "Editar" },
  { valor: "auto", rotulo: "Auto" },
];

export interface WorkflowSummary {
  id: string;
  name: string;
}

export interface WorkflowList {
  activeId: string | null;
  workflows: WorkflowSummary[];
}
