# Contrato entre o backend Tauri e o frontend

Este arquivo é a fonte da verdade da comunicação entre `apps/desktop/src-tauri` (Rust) e
`apps/desktop/src` (React). Mudanças aqui exigem atualizar os dois lados.

Convenções:
- Comandos Rust em `snake_case`; no frontend são chamados com o mesmo nome via `invoke`.
- Argumentos: o Tauri converte `snake_case` para `camelCase` no frontend (ex.: `cwd_path` → `cwdPath`).
- Erros: todo comando devolve `Result<T, ErroApp>` (`src-tauri/src/erro.rs`); o `invoke`
  rejeita com o objeto `ErroBackend` (ver "Erros" abaixo). O frontend mostra
  `useTextoDoErro()(erro)`, nunca `String(erro)`.
- Tipos JSON em `camelCase` (`#[serde(rename_all = "camelCase")]`).
- Valores de enum em texto kebab-case, como no `agork-core`:
  - ferramenta: `claude-code`, `codex`, `antigravity`, `opencode`, `deepseek`
  - permissão: `plan`, `accept-edits`, `auto`

## Tipos

```ts
type Tool = "claude-code" | "codex" | "antigravity" | "opencode" | "deepseek";
type Permission = "plan" | "accept-edits" | "auto";
type ReasoningEffort = "low" | "medium" | "high";

interface Profile { name: string; avatar: string }
interface AgentDefaults { tool: Tool | null; permission: Permission; chatAgentId: string | null }

interface Agent {
  id: string;            // UUID; vazio ao criar
  name: string;
  avatar: string;        // id built-in ou data URL importada; vazio = sem avatar
  role: string;          // papel, obrigatório para usar em workflow
  tool: Tool | null;
  model: string;
  /** Esforço de raciocínio enviado ao harness; padrão: medium. */
  effort: ReasoningEffort;
  skills: string[];
  permission: Permission;
  issues: string[];      // pendências em texto (ex.: "falta o papel"); vazio = completo
}

interface Role { name: string; skills: string[] } // nome único, sem diferenciar maiúsculas

interface ProjectGitConfig { protocol: "ssh" | "https" | null; sshKeyPaths: string[]; sshHost: string | null }
interface ProjectAppearance { icon: string; color: string; displayName?: string | null } // ids em ui/project-appearance.ts
interface ProjectInfo { name: string; root: string; kind?: "local" | "google-drive"; gitConfig: ProjectGitConfig | null; appearance: ProjectAppearance | null; description?: string | null; directories?: string[] } // directories: pastas do contexto fora da raiz
interface ProjectSetupInput { root: string | null; name: string; description: string; icon: string; color: string; gitConfig: ProjectGitConfig | null; baseDir: string; directories: string[]; repositories: string[] }
interface ProjectSetupResult { project: ProjectInfo; failures: { repository: string; message: string }[] }
interface GitHubOwner { login: string; kind: "user" | "organization" }
interface GitHubOwnerRepo { fullName: string; private: boolean; archived: boolean; sizeKb: number; description: string | null }
interface McpServerConfig { id: string; name: string; transport: "stdio" | "http"; command: string | null; args: string[]; env: Record<string, string>; headers: Record<string, string>; url: string | null; enabledGlobally: boolean; projectRoots: string[] }
interface FileEntry { name: string; path: string; isDir: boolean } // path relativo à raiz do projeto
interface ToolStatus { tool: Tool; installed: boolean }
interface RtkToolStatus { tool: Tool; supported: boolean; configured: boolean; working: boolean }
interface SshProfile { host: string; hostname: string | null; user: string | null; identityFile: string | null; identitiesOnly: boolean | null }
interface GitAuthConfig { gitProtocol: "ssh" | "https"; sshKeyPath: string | null; githubProtocol: "ssh" | "https"; sshProfiles: SshProfile[] }
interface GitHubRepository { nameWithOwner: string; url: string }
interface GitHubIssue { number: number; title: string; state: string; url: string; updatedAt: string | null; author: { login: string } | null; labels: { name: string }[] }
interface GitHubRun { databaseId: number; displayTitle: string; event: string; status: string; conclusion: string | null; createdAt: string | null; updatedAt: string | null; url: string; headBranch: string | null; workflowName: string | null }
interface GitHubDashboard { repository: GitHubRepository; issues: GitHubIssue[]; runs: GitHubRun[] }
interface GitChange { path: string; status: string; additions: number; deletions: number; diff: string }
interface GitRepositoryStatus { branch: string; hasUpstream: boolean; changes: GitChange[] }
interface GitActionResult { message: string; status: GitRepositoryStatus }
interface SkillInfo { name: string; description: string; source: "global" | "project"; path: string | null }
interface SkillFile { name: string; description: string; path: string } // path relativo à raiz do projeto

interface WorkflowPreview {
  nodes: {
    id: string;            // estável: "papel:<nome em minúsculas>", "agente:<id>" ou "aprovacao"
    label: string;         // nome do agente, "Sem agente" ou "Aprovação do plano"
    kind: "agent" | "approval";
    agentId: string | null;
    role: string | null;   // papel do nó quando há papéis
    agentRole: string | null; // papel configurado no agente
    model: string | null; // modelo selecionado para o agente
    issue: string | null;  // o que impede o nó de rodar (papel sem agente, agente incompleto)
  }[];
  edges: {
    from: string;
    to: string;
    label: string; // "Sempre" | "Pedido" | "Aprovado" | "Reprovado"
    condition: "always" | "request" | "approved" | "rejected";
    maxLoops: number | null; // null = sem limite; entre 1 e 1000 quando definido
    whenContains: string | null; // exige que a saída anterior contenha esse trecho
  }[];
}

interface WorkflowEdgeRule {
  from: string;
  to: string;
  condition: "always" | "request" | "approved" | "rejected";
  maxLoops: number | null;
  whenContains: string | null;
}

interface Position { x: number; y: number }
interface FileChange { path: string; original: string | null; updated: string | null; additions: number; deletions: number; diffAvailable?: boolean }

type RunEvent =
  | { kind: "log"; text: string }
  // `text-delta` é o texto do modelo enquanto ele escreve (Claude Code); junta-se ao anterior sem quebra de linha.
  | { kind: "text-delta"; text: string }
  | { kind: "node-started"; nodeId: string; agentId: string | null }
  | { kind: "node-finished"; nodeId: string }
  | { kind: "agent"; id: string; name: string; avatar: string; model: string; tool: Tool | null; role: string }
  | { kind: "tool-use"; callId?: string; name: string; summary: string; status?: "running" | "completed" | "failed"; input?: string; output?: string }
  // OpenCode emite incrementos; os demais adaptadores atuais emitem snapshots cumulativos.
  | { kind: "usage"; inputTokens: number; outputTokens: number; tool: Tool; mode: "delta" | "snapshot" }
  | { kind: "approval"; plan: string; approvalId: string; nodeId: string; stepApproval: boolean }
  | { kind: "tasks-awaiting-release"; approvalId: string }
  | { kind: "task-update"; batchId: string; taskId: string; title: string; agentId: string; agentName: string; status: "pending" | "in-progress" | "completed" | "failed" }
  // `log` é só texto do modelo (não se traduz). Avisos do Agork vêm em `notice`, com código,
  // traduzidos pela chave `event.<code>` (tabela em "Erros").
  | { kind: "notice"; code: string; params: Record<string, string>; message: string }
  // `error` (só em "failed") segue o formato `ErroBackend`; `text` é o resumo em português (reserva).
  | { kind: "done"; status: "completed" | "cancelled" | "failed"; error: ErroBackend | null; warnings: string[]; text: string; changes: FileChange[] };
```

## Comandos

| Comando | Argumentos | Retorno | Observação |
|---|---|---|---|
| `get_profile` | — | `Profile` | |
| `set_profile` | `profile: Profile` | `void` | nome vazio é erro; avatar vazio, built-in ou imagem data URL |
| `get_agent_defaults` | — | `AgentDefaults` | |
| `set_agent_defaults` | `defaults: AgentDefaults` | `void` | |
| `list_agents` | — | `Agent[]` | ordem de cadastro |
| `save_agent` | `agent: Agent` | `Agent` | cria se `id` vazio; devolve com `id` e `issues` atualizados; respeita o limite ao criar |
| `delete_agent` | `id: string` | `void` | |
| `get_agent_limit` | — | `number` | padrão 10 |
| `set_agent_limit` | `limit: number` | `void` | faixa 1 a 500; reduzir não apaga agentes |
| `clear_agork_data` | — | `void` | remove `~/.agork`; a interface fecha o app após confirmação |
| `tool_statuses` | — | `ToolStatus[]` | detecta se a CLI está instalada |
| `git_dependency_statuses` | — | `GitDependencyStatus[]` | verifica `git`, `gh`, autenticação GitHub e comando de instalação disponível |
| `git_auth_config` | — | `GitAuthConfig` | lê protocolo e caminho SSH salvos pelo Agork, além de aliases e opções do `~/.ssh/config` (sem abrir chaves) |
| `save_git_auth_config` | `config: GitAuthConfig` | `GitAuthConfig` | valida e salva protocolos e caminho da chave; nunca lê nem copia o conteúdo da chave |
| `pick_ssh_private_key` | — | `string[] | null` | abre seletor múltiplo e devolve caminhos sem copiar as chaves |
| `github_list_owners` | `projectPath: string \| null` | `GitHubOwner[]` | conta conectada ao projeto e as organizações dela |
| `github_list_owner_repos` | `projectPath: string \| null; owner: string; kind: string` | `GitHubOwnerRepo[]` | todos os repositórios da organização ou da própria conta |
| `list_mcp_servers` | — | `McpServerConfig[]` | lista servidores MCP e recupera credenciais do cofre do sistema |
| `save_mcp_servers` | `servers: McpServerConfig[]` | `McpServerConfig[]` | valida e grava configurações e escopos; variáveis e cabeçalhos secretos ficam no cofre do sistema |
| `github_dashboard` | — | `GitHubDashboard` | lista issues e execuções recentes do repositório do projeto aberto; exige `gh` autenticado |
| `git_repository_status` | — | `GitRepositoryStatus` | lista alterações locais e diff por arquivo, mesmo sem autenticação no GitHub |
| `git_create_branch` | `name: string` | `GitActionResult` | valida o nome e cria/troca para a branch no repositório aberto |
| `git_commit_changes` | `message: string` | `GitActionResult` | adiciona e commita todas as alterações, arquivos excluídos e não rastreados |
| `git_push` | — | `GitActionResult` | envia a branch atual; configura `origin` como upstream quando ainda não houver um |
| `rtk_status` | — | `{ installed: boolean; version: string | null }` | verifica a instalação do RTK ao iniciar o app |
| `rtk_tool_statuses` | — | `RtkToolStatus[]` | verifica quais CLIs têm integração RTK suportada, configurada e funcionando |
| `configure_rtk_tool` | `tool: Tool` | `RtkToolStatus` | configura a integração global e revalida a reescrita de comandos; DeepSeek ainda não é suportado |
| `list_tool_models` | `tool: Tool` | `string[]` | lista modelos locais quando a CLI oferece catálogo; vazio quando não há detecção confiável |
| `openrouter_api_key_configured` | — | `boolean` | informa se a chave do OpenRouter está no cofre do sistema |
| `save_openrouter_api_key` | `apiKey: string` | `void` | grava a chave do OpenRouter no cofre do sistema |
| `list_openrouter_models` | — | `string[]` | lista modelos de texto com suporte a ferramentas no catálogo OpenRouter; retorna IDs com prefixo `openrouter/` |
| `list_roles` | — | `Role[]` | ordem de cadastro |
| `save_roles` | `roles: Role[]` | `Role[]` | grava a lista inteira, limpa; nome vazio ou repetido é erro |
| `get_workflow_order` | — | `string[]` | ordem efetiva: sem papéis removidos, com os novos no fim |
| `set_workflow_order` | `order: string[]` | `string[]` | grava e devolve a ordem efetiva |
| `list_skills` | — | `SkillInfo[]` | skills globais disponíveis para agentes em todos os projetos |
| `create_skill_draft` | `name: string` | `string` | cria `~/.agork/skills/<nome>/SKILL.md` e retorna caminho virtual `@skills/...` |
| `import_skill_content` | `content: string` | `SkillFile` | valida e instala um `SKILL.md` em `~/.agork/skills/`; não sobrescreve |
| `install_skills_from_repo` | `repoUrl: string` | `SkillFile[]` | clona e instala skills válidas em `~/.agork/skills/`, sem sobrescrever |
| `current_project` | — | `ProjectInfo \| null` | |
| `open_project` | `path: string` | `ProjectInfo` | |
| `default_projects_dir` | — | `string` | `~/Agork`, sugestão para os projetos criados pelo app |
| `save_project_setup` | `input: ProjectSetupInput` | `ProjectSetupResult` | cria (`root` null) ou edita um projeto e clona `repositories` em `<baseDir>/<nome>`; emite `project-setup-progress` (`{ done, total }`). Raiz ao criar: a primeira pasta, senão o único repositório, senão `<baseDir>/<nome>`. Descrição e pastas extras ficam no banco do app, nunca em `.agork/` |
| `cancel_project_setup` | — | `void` | interrompe os clones; o que foi criado na operação é apagado |
| `google_docs_status` | — | `GoogleDocsStatus` | status do plugin, conta e Client ID configurado; não inclui tokens |
| `google_docs_set_enabled` | `enabled: boolean` | `GoogleDocsStatus` | ativa/desativa o plugin; desativado, oculta projetos Drive e bloqueia chamadas de leitura |
| `google_docs_set_client_id` | `clientId: string` | `GoogleDocsStatus` | grava o Client ID público do app no banco local |
| `google_docs_connect` | — | `GoogleDocsStatus` | OAuth desktop com navegador do sistema, loopback e PKCE; refresh token no cofre do sistema |
| `google_docs_disconnect` | — | `GoogleDocsStatus` | remove a credencial Google guardada localmente |
| `google_drive_create_project` | — | `ProjectInfo` | adiciona a conexão Google Drive como projeto persistente; exige conta conectada |
| `google_docs_list` | — | `GoogleDocSummary[]` | lista documentos Google acessíveis pelo app |
| `google_docs_read` | `id: string` | `string` | extrai texto simples de um documento Google; somente leitura |
| `pick_folder` | — | `string \| null` | abre o seletor nativo de pasta |
| `list_dir` | `path: string` | `FileEntry[]` | `""` = raiz; pastas primeiro, ordem alfabética; ignora `.git` |
| `read_file` | `path: string` | `string` | dentro do projeto ou skill global por caminho `@skills/...` |
| `read_chat_image` | `path: string` | `number[]` | imagem referenciada na resposta do agente, dentro do projeto ou de `~/.gemini/antigravity-cli/brain`; limite de 20 MB |
| `write_file` | `path: string; content: string` | `void` | dentro do projeto ou skill global por caminho `@skills/...` |
| `workflow_preview` | — | `WorkflowPreview` | a mesma sequência e ordem que o `start_run` rodaria; pendências vêm em `issue` em vez de erro; arestas e ordem ficam separadas por projeto (configuração global antiga é copiada como base na primeira abertura) |
| `set_workflow_edges` | `edges: WorkflowEdgeRule[]` | `void` | substitui as transições do workflow do projeto ativo; `request` inicia o primeiro agente, aprovado/reprovado saem da aprovação; `maxLoops` limita quantas vezes uma transição pode ser usada |
| `get_workflow_order` | — | `string[]` | ordem das etapas do workflow ativo; separada por projeto |
| `set_workflow_order` | `order: string[]` | `string[]` | atualiza a ordem das etapas do projeto ativo |
| `get_canvas_layout` | — | `Record<string, Position>` | posições do canvas salvas separadamente por projeto; vazio se nunca gravado |
| `set_canvas_layout` | `layout: Record<string, Position>` | `void` | grava o mapa do projeto ativo; coordenada não finita é erro |
| `start_run` | `request: string; selectedAgent?: string; chatOnly?: boolean; planMode?: boolean; attachments?: string[]; threadId?: string; runId?: string; editorMode?: boolean; editorWorkspaceRoot?: string` | `void` | tarefas no workspace seguem o workflow configurado com planejamento, aprovação e execução pelos agentes; conversas independentes sem projeto usam um agente marcado com `@`, copiam anexos para uma pasta temporária e a removem ao fim da execução; progresso sai pelo evento `run-event` |
| `decide_plan` | `approvalId: string; approved: boolean; feedback: string` | `void` | responde uma única vez à aprovação específica; IDs expirados ou duplicados são rejeitados |
| `cancel_run` | — | `void` | |
| `terminal_start` | `id: string; cols: number; rows: number` | `void` | abre um shell identificado no projeto (ou na pasta pessoal) |
| `terminal_write` | `id: string; data: string` | `void` | entrada do usuário na sessão indicada |
| `terminal_resize` | `id: string; cols: number; rows: number` | `void` | redimensiona a sessão indicada |
| `terminal_stop` | `id: string` | `void` | encerra a sessão indicada |

## Eventos (backend → frontend)

| Evento | Payload | Quando |
|---|---|---|
| `run-event` | `RunEvent` com `schemaVersion: 1`, `runId`, `threadId` e `sequence` monotônica; `nodeId` quando conhecido | progresso, aprovação, tarefas atribuídas/atualizadas, bloqueio aguardando liberação e fim da execução. `sequence` começa em zero e cresce por execução; campos do envelope são aditivos para consumidores antigos |
| `terminal-data` | `{ id: string; data: string }` | saída do shell indicado, em trechos de texto UTF-8 |

## Erros

```ts
interface ErroBackend {
  code: string;                    // estável, ex.: "role.duplicate"
  params: Record<string, string>;  // valores dos marcadores {nome} do texto traduzido
  message: string;                 // texto em português; reserva quando o código não tem tradução
  cause?: ErroBackend;             // erro de origem, traduzido à parte e posto no marcador {cause}
}
```

O frontend traduz pela chave `error.<code>` (`src/ui/i18n.tsx`, bloco `errorMessages`). Código
novo no backend exige a chave nos três idiomas.

| Código | Parâmetros | Quando |
|---|---|---|
| `internal` | `detail` | falha técnica (banco, disco, terminal, JSON); o detalhe vai como está |
| `rtk.not_installed` | — | configurar RTK sem a CLI instalada |
| `rtk.tool_unsupported` | — | ferramenta sem integração RTK no Agork |
| `rtk.configure_failed` | `detail` | a CLI RTK não conseguiu criar a integração |
| `rtk.verify_failed` | `tool` | integração criada, mas a verificação de reescrita não passou |
| `state.unavailable` | — | `Mutex` envenenado; pedir para reiniciar |
| `home.missing` | — | variável `HOME` ausente |
| `profile.name_empty` | — | `set_profile` com nome vazio |
| `agent.name_missing` | — | `save_agent` sem nome |
| `agent.limit_reached` | `limit` | criar agente acima do limite |
| `agent.limit_out_of_range` | `value`, `min`, `max` | `set_agent_limit` fora da faixa |
| `avatar.too_large` · `avatar.invalid` · `avatar.unsupported_type` | — | avatar recusado |
| `mcp.*` | — | configuração MCP inválida, limite excedido ou cofre do sistema indisponível |
| `role.name_empty` · `role.duplicate` · `role.no_agent` | `name` (exceto o primeiro) | papéis inválidos; papel sem agente completo no `start_run` |
| `project.none_open` | — | comando que exige projeto aberto |
| `project.not_a_directory` · `project.already_exists` · `project.outside` | `path` | abrir, criar ou resolver caminho |
| `project.invalid_name` | `name` | nome de projeto inválido |
| `project.repository_invalid` · `project.clone_failed` | `name` (e `detail` no segundo) | repositório recusado; nenhum repositório pôde ser clonado |
| `project.description_too_long` · `project.appearance_invalid` · `project.setup_cancelled` | `max` no primeiro | dados do projeto recusados; clonagem cancelada |
| `github.not_connected` · `github.forbidden` · `github.request_failed` · `github.owner_invalid` | `status` no terceiro | listagem de organizações e repositórios |
| `project.io` · `files.io` · `skill.io` | `detail` | erro de arquivo |
| `files.not_a_directory` | `path` | `list_dir` em algo que não é pasta |
| `skill.missing_frontmatter` · `skill.unterminated_frontmatter` · `skill.none_found` | — | SKILL.md inválido; repositório sem skills |
| `skill.missing_field` · `skill.empty_field` | `field` | campo do SKILL.md |
| `skill.invalid_repo_url` | `url` | URL recusada |
| `skill.git_failed` | `detail` | `git clone` falhou |
| `skill.already_installed` | `names` | skills já instaladas |
| `skill.already_exists` | `name` | criar ou importar skill com pasta existente |
| `skill.invalid_path` · `skill.not_skill_md` · `skill.outside_global_dir` · `skill.invalid_name` | — | caminho ou nome de skill recusado |
| `skill.global_dir_unavailable` · `skill.unavailable` | `detail` | pasta de skills inacessível |
| `layout.invalid_position` | `id` | `set_canvas_layout` com coordenada não finita |
| `run.request_empty` · `run.chat_needs_agent` · `run.agent_gone` · `run.no_agents` · `run.already_running` | — | `start_run` recusado |
| `run.agent_incomplete` · `run.agent_without_tool` | `name` | agente sem configuração completa |
| `run.tool_not_supported` | `tool` | ferramenta sem integração |
| `run.cli_not_found` | `name`, `tool`, `cli` | CLI da ferramenta não instalada |
| `run.not_running` · `run.no_pending_approval` · `run.finished` | — | `decide_plan` sem plano pendente |
| `run.approval_expired` | — | `decide_plan` com ID expirado ou já consumido |
| `run.persistence_failed` | — | estado inicial não pôde ser gravado; a execução não começa |
| `workflow.empty` | — | workflow sem nós |
| `workflow.duplicate_node` · `workflow.unknown_node` · `workflow.unknown_agent` | `id` | workflow inválido |
| `workflow.incomplete_agent` | `name`, `missing` | agente incompleto; `missing` traz as pendências como o backend as escreve ("falta o papel, falta a ferramenta"), e o frontend traduz cada uma |
| `workflow.edge_invalid` | `detail` | transição aponta para nó inválido, condição incompatível, duplicada ou limite de voltas fora de 1 a 1000 |
| `terminal.not_open` | — | `terminal_write` sem terminal |

Com mais de uma pendência no workflow, o código é o da primeira e a `message` lista todas.

### Fim da execução (`done.error`)

| Código | Parâmetros | Quando |
|---|---|---|
| `workflow.*` | (ver acima) | workflow inválido ao rodar |
| `engine.no_start_node` | — | toda etapa tem aresta de entrada |
| `engine.runner_missing` | `tool` | ferramenta sem adaptador |
| `engine.agent_failed` | `name`, `cause` | o agente falhou; `cause` é um `tool.*` |
| `engine.plan_rejected_limit` | `max` | o plano foi reprovado até o limite de voltas |
| `engine.loop_limit` | `from`, `to`, `max` | outro laço chegou ao limite |
| `engine.too_many_steps` | `limit` | passou do número máximo de etapas |
| `engine.ambiguous_edge` | `node` | mais de uma saída aplicável |
| `tool.not_installed` | `tool` | CLI fora do PATH |
| `tool.spawn_failed` · `tool.killed` · `tool.protocol` | `detail` | falha ao iniciar, processo interrompido, saída inesperada |
| `tool.exit_code` | `code`, `detail` | a CLI terminou com erro |
| `tool.cancelled` | — | cancelado |

`warnings` traz avisos técnicos do motor como texto; o frontend traduz só o rótulo.

### Avisos (`notice`)

| Código | Parâmetros | Quando |
|---|---|---|
| `run.waiting_approval` | — | o plano está esperando decisão |
| `run.agent_limit` | `message` | a ferramenta avisou de limite (texto dela, no idioma dela) |
| `run.agent_error` | `message` | a ferramenta reportou erro (texto dela) |

## Regras

- Caminhos relativos recusam `..`, caminhos absolutos e saída da raiz do projeto (ver
  `agork-core::Project::resolve`).
- Chaves de API nunca passam por este contrato.
- O backend usa o banco `~/.agork/agork.db` e as mesmas regras do `agork-core`.
