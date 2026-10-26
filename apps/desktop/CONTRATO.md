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
interface AgentDefaults { tool: Tool | null; permission: Permission }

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

interface ProjectInfo { name: string; root: string }
interface FileEntry { name: string; path: string; isDir: boolean } // path relativo à raiz do projeto
interface ToolStatus { tool: Tool; installed: boolean }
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
    label: string; // "Sempre" | "Aprovado" | "Reprovado"
    condition: "always" | "approved" | "rejected";
    maxLoops: number | null; // null = sem limite; entre 1 e 1000 quando definido
    whenContains: string | null; // exige que a saída anterior contenha esse trecho
  }[];
}

interface WorkflowEdgeRule {
  from: string;
  to: string;
  condition: "always" | "approved" | "rejected";
  maxLoops: number | null;
  whenContains: string | null;
}

interface Position { x: number; y: number }
interface FileChange { path: string; original: string | null; updated: string | null; additions: number; deletions: number; diffAvailable?: boolean }

type RunEvent =
  | { kind: "log"; text: string }
  | { kind: "node-started"; nodeId: string; agentId: string | null }
  | { kind: "node-finished"; nodeId: string }
  | { kind: "agent"; id: string; name: string; avatar: string; model: string; tool: Tool | null; role: string }
  | { kind: "tool-use"; name: string; summary: string }
  | { kind: "approval"; plan: string }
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
| `rtk_status` | — | `{ installed: boolean; version: string | null }` | verifica a instalação do RTK ao iniciar o app |
| `list_tool_models` | `tool: Tool` | `string[]` | lista modelos locais quando a CLI oferece catálogo; vazio quando não há detecção confiável |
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
| `create_project` | `parent: string; name: string` | `ProjectInfo` | |
| `pick_folder` | — | `string \| null` | abre o seletor nativo de pasta |
| `list_dir` | `path: string` | `FileEntry[]` | `""` = raiz; pastas primeiro, ordem alfabética; ignora `.git` |
| `read_file` | `path: string` | `string` | dentro do projeto ou skill global por caminho `@skills/...` |
| `read_chat_image` | `path: string` | `number[]` | imagem referenciada na resposta do agente, dentro do projeto ou de `~/.gemini/antigravity-cli/brain`; limite de 20 MB |
| `write_file` | `path: string; content: string` | `void` | dentro do projeto ou skill global por caminho `@skills/...` |
| `workflow_preview` | — | `WorkflowPreview` | a mesma sequência que o `start_run` rodaria; pendências vêm em `issue` em vez de erro |
| `set_workflow_edges` | `edges: WorkflowEdgeRule[]` | `void` | substitui as transições do workflow; condições aprovado/reprovado só podem sair da etapa de aprovação; `maxLoops` limita quantas vezes uma transição pode ser usada |
| `get_canvas_layout` | — | `Record<string, Position>` | posições dos nós do canvas, por id de nó; vazio se nunca gravado |
| `set_canvas_layout` | `layout: Record<string, Position>` | `void` | grava o mapa inteiro; coordenada não finita é erro |
| `start_run` | `request: string; selectedAgent?: string; chatOnly?: boolean` | `void` | sem agente selecionado roda o workflow do projeto; com agente selecionado executa somente esse agente e herda as skills do papel. Chat sem projeto exige um agente marcado com `@` e usa uma pasta temporária; progresso sai pelo evento `run-event` |
| `decide_plan` | `approved: boolean; feedback: string` | `void` | responde à aprovação pendente |
| `cancel_run` | — | `void` | |
| `terminal_start` | `cols: number; rows: number` | `void` | abre o shell no projeto (ou na pasta pessoal) |
| `terminal_write` | `data: string` | `void` | entrada do usuário |
| `terminal_resize` | `cols: number; rows: number` | `void` | |
| `terminal_stop` | — | `void` | |

## Eventos (backend → frontend)

| Evento | Payload | Quando |
|---|---|---|
| `run-event` | `RunEvent` | progresso, aprovação pendente e fim da execução |
| `terminal-data` | `{ data: string }` | saída do shell, em trechos de texto UTF-8 |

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
| `state.unavailable` | — | `Mutex` envenenado; pedir para reiniciar |
| `home.missing` | — | variável `HOME` ausente |
| `profile.name_empty` | — | `set_profile` com nome vazio |
| `agent.name_missing` | — | `save_agent` sem nome |
| `agent.limit_reached` | `limit` | criar agente acima do limite |
| `agent.limit_out_of_range` | `value`, `min`, `max` | `set_agent_limit` fora da faixa |
| `avatar.too_large` · `avatar.invalid` · `avatar.unsupported_type` | — | avatar recusado |
| `role.name_empty` · `role.duplicate` · `role.no_agent` | `name` (exceto o primeiro) | papéis inválidos; papel sem agente completo no `start_run` |
| `project.none_open` | — | comando que exige projeto aberto |
| `project.not_a_directory` · `project.already_exists` · `project.outside` | `path` | abrir, criar ou resolver caminho |
| `project.invalid_name` | `name` | nome de projeto inválido |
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
