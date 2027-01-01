import {
  IconFilePlus,
  IconFileText,
  IconFolder,
  IconListCheck,
  IconPencil,
  IconPlugConnected,
  IconPuzzle,
  IconRefresh,
  IconRobot,
  IconSearch,
  IconTerminal2,
  IconTool,
  IconWorld,
} from "@tabler/icons-react";
import type { ComponentType } from "react";
import type { ToolActivityItem } from "./chat-types";

export type CategoriaFerramenta =
  | "ler"
  | "editar"
  | "criar"
  | "comando"
  | "buscar"
  | "listar"
  | "web"
  | "subagente"
  | "tarefas"
  | "skill"
  | "mcp"
  | "tentativa"
  | "outra";

const NOMES_POR_CATEGORIA: Record<Exclude<CategoriaFerramenta, "mcp" | "outra">, Set<string>> = {
  ler: new Set(["read", "read_file", "view_file", "view", "open"]),
  editar: new Set([
    "edit",
    "multiedit",
    "edit_file",
    "notebookedit",
    "apply_patch",
    "patch",
    "str_replace",
    "replace_file_content",
    "file_change",
  ]),
  criar: new Set(["write", "write_file", "write_to_file"]),
  comando: new Set(["bash", "run_command", "shell", "sh", "exec", "command_execution", "terminal", "command"]),
  buscar: new Set(["grep", "glob", "search_code", "find"]),
  listar: new Set(["ls", "list_dir", "list"]),
  web: new Set(["webfetch", "websearch", "web_search"]),
  subagente: new Set(["task", "agent", "delegate_to_subagent", "delegate_parallel", "manage_subagent_worktree"]),
  tarefas: new Set(["todowrite", "todo_list"]),
  skill: new Set(["skill"]),
  tentativa: new Set(["retry"]),
};

/**
 * Classifica o nome de uma ferramenta em uma categoria visual única (#138).
 * MCP é verificado primeiro para que nomes como `mcp__github__search_code` não virem busca local.
 */
export function categoriaDaFerramenta(nome: string): CategoriaFerramenta {
  const normalizado = nome.trim().toLowerCase();
  if (!normalizado) return "outra";
  if (
    normalizado === "mcp"
    || normalizado === "mcp_tool_call"
    || normalizado.startsWith("mcp__")
    || normalizado.startsWith("mcp:")
  ) {
    return "mcp";
  }
  for (const [categoria, conjunto] of Object.entries(NOMES_POR_CATEGORIA) as [
    Exclude<CategoriaFerramenta, "mcp" | "outra">,
    Set<string>,
  ][]) {
    if (conjunto.has(normalizado)) return categoria;
  }
  return "outra";
}

export function ehAlteracaoDeArquivo(nome: string): boolean {
  const cat = categoriaDaFerramenta(nome);
  return cat === "editar" || cat === "criar";
}

/**
 * Indica se um comando de terminal só explora o projeto (leitura/navegação),
 * podendo ficar recolhido no resumo de exploração (#141).
 * Em comandos compostos (`&&`, `||`, `;`, `|`), todas as partes precisam ser de exploração.
 * Redirecionamentos (`>`, `>>`), `tee`, `sed -i`, `find -delete` e `find -exec` nunca contam.
 */
export function ehComandoDeExploracao(comando: string): boolean {
  const texto = comando.trim();
  if (!texto) return false;
  // Redirecionamento de saída ou substituição de comando nunca é só exploração.
  if (/(?:^|[^0-9&])>>?(?![>&])|`|\$\(|<\(/.test(texto)) return false;
  if (/\btee\b/.test(texto)) return false;

  const partes = texto
    .split(/\s*(?:&&|\|\||;|\||\r?\n)\s*/)
    .map((p) => p.trim())
    .filter(Boolean);
  if (partes.length === 0) return false;

  const COMANDOS_SIMPLES = new Set([
    "cd",
    "ls",
    "pwd",
    "cat",
    "head",
    "tail",
    "grep",
    "rg",
    "tree",
    "wc",
    "which",
    "type",
    "file",
    "stat",
    "du",
    "df",
  ]);
  const SUBCOMANDOS_GIT = new Set(["status", "log", "diff", "show", "branch", "rev-parse"]);

  for (const parte of partes) {
    // Remove atribuições de variáveis de ambiente iniciais (ex.: `GIT_PAGER=cat git diff`).
    const semEnv = parte.replace(/^(?:[A-Za-z_][A-Za-z0-9_]*=(?:"[^"]*"|'[^']*'|[^\s]*)\s+)+/, "").trim();
    if (!semEnv) return false;
    const tokens = semEnv.split(/\s+/);
    const bin = tokens[0].replace(/^.*[/\\]/, "");
    if (tokens.some(tok => /^(?:--(?:output|ext-diff|textconv|pre|pre-glob|hostname-bin)(?:=|$)|-C$)/.test(tok))
      && bin !== "git") return false;

    if (bin === "sed") return false;
    if (bin === "find") {
      if (tokens.some((tok) => /^-(?:delete|exec|execdir|ok|okdir|fprint|fprintf|fls)$/.test(tok))) {
        return false;
      }
      continue;
    }
    if (bin === "git") {
      // Pula flags globais como `-C <dir>` ou `--no-pager` antes do subcomando.
      let idx = 1;
      while (idx < tokens.length && tokens[idx].startsWith("-")) {
        if (tokens[idx] === "-c") return false;
        if (tokens[idx] === "-C" || tokens[idx] === "-c" || tokens[idx] === "--git-dir" || tokens[idx] === "--work-tree") {
          idx += 2;
        } else {
          idx += 1;
        }
      }
      const sub = tokens[idx] ?? "";
      if (!SUBCOMANDOS_GIT.has(sub)) return false;
      if (tokens.slice(idx + 1).some(tok => /^--(?:output|ext-diff|textconv)(?:=|$)/.test(tok))) return false;
      if (sub === "branch" && tokens.slice(idx + 1).some((tok) => /^-(?:d|D|m|M|c|C)$/.test(tok) || !tok.startsWith("-"))) {
        // `git branch` ou `git branch -a` lista; criar/apagar/renomear branch altera repositório.
        const args = tokens.slice(idx + 1);
        const soListagem = args.every((tok) => /^-(?:a|r|v|vv|-all|-remotes|-list|-show-current)$/.test(tok));
        if (!soListagem) return false;
      }
      continue;
    }
    if (!COMANDOS_SIMPLES.has(bin)) return false;
  }
  return true;
}

const CAMPOS_UTEIS = [
  "file_path",
  "filePath",
  "path",
  "command",
  "cmd",
  "pattern",
  "query",
  "url",
  "skill",
  "agent",
  "subagent_type",
  "description",
] as const;

const CHAVE_SEGREDO_RE = /(?:^|[_-])(?:token|password|passwd|secret|api_?key|authorization|bearer|credential|private_?key)(?:$|[_-])/i;

export function ehCampoDeSegredo(chave: string): boolean {
  return CHAVE_SEGREDO_RE.test(chave.trim());
}

function normalizarSeparadores(caminho: string): string {
  return caminho.replace(/\\/g, "/");
}

export function removerRaizDoCaminho(valor: string, raiz?: string): string {
  const texto = valor.trim();
  if (!raiz || !texto) return texto;
  const raizNorm = normalizarSeparadores(raiz.trim()).replace(/\/+$/, "");
  if (!raizNorm) return texto;
  const textoNorm = normalizarSeparadores(texto);
  if (textoNorm === raizNorm) return ".";
  const lowerTexto = textoNorm.toLowerCase();
  const lowerRaiz = raizNorm.toLowerCase();
  if (lowerTexto.startsWith(`${lowerRaiz}/`)) {
    return textoNorm.slice(raizNorm.length + 1);
  }
  return texto;
}

function formatarNomeMcp(nome: string): string | null {
  const limpo = nome.trim();
  if (limpo.toLowerCase().startsWith("mcp__")) {
    const partes = limpo.slice(5).split("__").filter(Boolean);
    if (partes.length >= 2) return `${partes[0]} · ${partes.slice(1).join("__")}`;
    if (partes.length === 1) return partes[0];
  }
  if (limpo.toLowerCase().startsWith("mcp:")) {
    const partes = limpo.slice(4).split(/:|\//).filter(Boolean);
    if (partes.length >= 2) return `${partes[0]} · ${partes.slice(1).join("/")}`;
    if (partes.length === 1) return partes[0];
  }
  return null;
}

function extrairCampoDeJson(bruto: string): { valor: string | null; eraJson: boolean } {
  const texto = bruto.trim();
  if (!texto.startsWith("{") && !texto.startsWith("[")) {
    return { valor: null, eraJson: false };
  }
  try {
    const parsed: unknown = JSON.parse(texto);
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
      return { valor: null, eraJson: true };
    }
    const obj = parsed as Record<string, unknown>;
    // Servidor + ferramenta em chamadas MCP estruturadas (ex.: Codex `mcp_tool_call`).
    if (typeof obj.server === "string" && typeof obj.tool === "string" && obj.server.trim() && obj.tool.trim()) {
      return { valor: `${obj.server.trim()} · ${obj.tool.trim()}`, eraJson: true };
    }
    for (const campo of CAMPOS_UTEIS) {
      if (ehCampoDeSegredo(campo)) continue;
      const v = obj[campo];
      if (typeof v === "string" && v.trim()) {
        return { valor: v.trim(), eraJson: true };
      }
    }
    // Se houver outro campo textual que não seja segredo, usa apenas se for curto.
    for (const [chave, v] of Object.entries(obj)) {
      if (ehCampoDeSegredo(chave)) continue;
      if (typeof v === "string" && v.trim() && v.trim().length <= 120) {
        return { valor: v.trim(), eraJson: true };
      }
    }
    return { valor: null, eraJson: true };
  } catch {
    // JSON truncado no meio: tenta resgatar um campo útil conhecido sem lançar erro, mascarando segredos.
    for (const campo of CAMPOS_UTEIS) {
      const re = new RegExp(`"${campo}"\\s*:\\s*"([^"\\\\]*(?:\\\\.[^"\\\\]*)*)`, "i");
      const match = re.exec(texto);
      if (match?.[1]) {
        const desescapado = match[1].replace(/\\"/g, "\"").replace(/\\n/g, "\n").replace(/\\\\/g, "\\").trim();
        if (desescapado) return { valor: desescapado, eraJson: true };
      }
    }
    // Remove valores de chaves sensíveis em JSON cortado antes de devolver como texto.
    const mascarado = texto.replace(
      /"([^"]*(?:token|password|passwd|secret|api_?key|authorization|credential)[^"]*)"\s*:\s*"[^"]*"?/gi,
      "\"$1\":\"***\"",
    );
    return { valor: mascarado, eraJson: false };
  }
}

function primeiraLinhaTruncada(valor: string, limite = 80): string {
  const primeiraLinha = valor.split(/\r?\n/)[0]?.trim() ?? "";
  if (primeiraLinha.length <= limite) return primeiraLinha;
  return `${primeiraLinha.slice(0, limite - 1).trimEnd()}…`;
}

/**
 * Extrai o alvo legível da ferramenta (caminho relativo, 1ª linha do comando, busca, URL ou `servidor · ferramenta`).
 */
export function alvoDaFerramenta(item: ToolActivityItem, raiz?: string): string {
  const categoria = categoriaDaFerramenta(item.name);
  const nomeMcp = categoria === "mcp" ? formatarNomeMcp(item.name) : null;

  let candidato = "";
  for (const fonte of [item.summary, item.input]) {
    const bruto = fonte?.trim() ?? "";
    if (!bruto) continue;
    const { valor, eraJson } = extrairCampoDeJson(bruto);
    if (valor) {
      candidato = valor;
      break;
    }
    if (!eraJson && bruto !== item.name.trim()) {
      candidato = bruto;
      break;
    }
  }

  if (categoria === "mcp") {
    if (nomeMcp && candidato && candidato !== nomeMcp) {
      return primeiraLinhaTruncada(`${nomeMcp} (${removerRaizDoCaminho(candidato, raiz)})`, 84);
    }
    if (nomeMcp) return nomeMcp;
    if (candidato) return primeiraLinhaTruncada(removerRaizDoCaminho(candidato, raiz), 84);
    return item.name.trim() || "MCP";
  }

  if (!candidato) {
    return item.name.trim();
  }

  const limpo = removerRaizDoCaminho(candidato, raiz);
  return primeiraLinhaTruncada(limpo, 84);
}

/** Caminho local completo ou relativo quando a ferramenta opera sobre arquivo/pasta, para abrir no editor. */
export function caminhoLocalDaFerramenta(item: ToolActivityItem, raiz?: string): string | null {
  const cat = categoriaDaFerramenta(item.name);
  if (cat !== "ler" && cat !== "editar" && cat !== "criar" && cat !== "listar") return null;
  for (const fonte of [item.summary, item.input]) {
    const bruto = fonte?.trim() ?? "";
    if (!bruto) continue;
    const { valor, eraJson } = extrairCampoDeJson(bruto);
    const caminho = (valor ?? (!eraJson ? bruto : "")).split(/\r?\n/)[0]?.trim() ?? "";
    if (!caminho || caminho === item.name.trim()) continue;
    if (/^[a-zA-Z]+:\/\//.test(caminho)) continue;
    if (caminho.startsWith("/") || /^[A-Za-z]:[\\/]/.test(caminho)) return caminho;
    if (raiz) return `${raiz.replace(/[\\/]+$/, "")}/${caminho.replace(/^[\\/]+/, "")}`;
    return caminho;
  }
  return null;
}

export function iconeDaCategoria(categoria: CategoriaFerramenta): ComponentType<{ size?: number | string; color?: string; "aria-hidden"?: boolean | "true" | "false" }> {
  switch (categoria) {
    case "ler":
      return IconFileText;
    case "editar":
      return IconPencil;
    case "criar":
      return IconFilePlus;
    case "comando":
      return IconTerminal2;
    case "buscar":
      return IconSearch;
    case "listar":
      return IconFolder;
    case "web":
      return IconWorld;
    case "subagente":
      return IconRobot;
    case "tarefas":
      return IconListCheck;
    case "skill":
      return IconPuzzle;
    case "mcp":
      return IconPlugConnected;
    case "tentativa":
      return IconRefresh;
    case "outra":
      return IconTool;
  }
}

export function verboDaFerramenta(
  categoria: CategoriaFerramenta,
  emExecucao: boolean,
  t: (key: string, vars?: Record<string, string | number>) => string,
): string {
  switch (categoria) {
    case "ler":
      return emExecucao ? t("Lendo") : t("Leu");
    case "editar":
      return emExecucao ? t("Editando") : t("Editou");
    case "criar":
      return emExecucao ? t("Criando") : t("Criou");
    case "comando":
      return emExecucao ? t("Rodando") : t("Rodou");
    case "buscar":
      return emExecucao ? t("Buscando") : t("Buscou");
    case "listar":
      return emExecucao ? t("Listando") : t("Listou");
    case "web":
      return emExecucao ? t("Consultando") : t("Consultou");
    case "subagente":
      return emExecucao ? t("Delegando") : t("Delegou");
    case "tarefas":
      return emExecucao ? t("Atualizando tarefas") : t("Atualizou tarefas");
    case "skill":
      return emExecucao ? t("Usando skill") : t("Usou skill");
    case "mcp":
    case "outra":
      return emExecucao ? t("Usando") : t("Usou");
    case "tentativa":
      return emExecucao ? t("Tentando de novo") : t("Tentou de novo");
  }
}

/**
 * Monta o resumo do grupo fechado por categoria ("leu 2 arquivos, rodou 1 comando · 1 falhou"),
 * contando arquivos repetidos na mesma categoria apenas uma vez (#138).
 */
export function resumirGrupoDeFerramentas(
  tools: ToolActivityItem[],
  t: (key: string, vars?: Record<string, string | number>) => string,
  raiz?: string,
): string {
  const alvosPorCategoria = new Map<CategoriaFerramenta, Set<string>>();
  const contagensPorCategoria = new Map<CategoriaFerramenta, number>();
  let falhas = 0;

  for (let i = 0; i < tools.length; i += 1) {
    const tool = tools[i];
    if (tool.status === "failed") falhas += 1;
    const cat = categoriaDaFerramenta(tool.name);
    if (cat === "ler" || cat === "editar" || cat === "criar") {
      const alvo = alvoDaFerramenta(tool, raiz).toLowerCase() || `#${i}`;
      const conj = alvosPorCategoria.get(cat) ?? new Set<string>();
      conj.add(alvo);
      alvosPorCategoria.set(cat, conj);
    } else {
      contagensPorCategoria.set(cat, (contagensPorCategoria.get(cat) ?? 0) + 1);
    }
  }

  const ordem: CategoriaFerramenta[] = [
    "ler",
    "editar",
    "criar",
    "comando",
    "buscar",
    "listar",
    "web",
    "subagente",
    "tarefas",
    "skill",
    "mcp",
    "tentativa",
    "outra",
  ];

  const partes: string[] = [];
  for (const cat of ordem) {
    const n = cat === "ler" || cat === "editar" || cat === "criar"
      ? (alvosPorCategoria.get(cat)?.size ?? 0)
      : (contagensPorCategoria.get(cat) ?? 0);
    if (n <= 0) continue;
    switch (cat) {
      case "ler":
        partes.push(n === 1 ? t("leu 1 arquivo") : t("leu {count} arquivos", { count: n }));
        break;
      case "editar":
        partes.push(n === 1 ? t("editou 1 arquivo") : t("editou {count} arquivos", { count: n }));
        break;
      case "criar":
        partes.push(n === 1 ? t("criou 1 arquivo") : t("criou {count} arquivos", { count: n }));
        break;
      case "comando":
        partes.push(n === 1 ? t("rodou 1 comando") : t("rodou {count} comandos", { count: n }));
        break;
      case "buscar":
        partes.push(n === 1 ? t("buscou 1 vez") : t("buscou {count} vezes", { count: n }));
        break;
      case "listar":
        partes.push(n === 1 ? t("listou 1 pasta") : t("listou {count} pastas", { count: n }));
        break;
      case "web":
        partes.push(n === 1 ? t("1 consulta web") : t("{count} consultas web", { count: n }));
        break;
      case "subagente":
        partes.push(n === 1 ? t("delegou 1 tarefa") : t("delegou {count} tarefas", { count: n }));
        break;
      case "tarefas":
        partes.push(t("atualizou tarefas"));
        break;
      case "skill":
        partes.push(n === 1 ? t("usou 1 skill") : t("usou {count} skills", { count: n }));
        break;
      case "mcp":
        partes.push(n === 1 ? t("1 chamada MCP") : t("{count} chamadas MCP", { count: n }));
        break;
      case "tentativa":
        partes.push(n === 1 ? t("1 nova tentativa") : t("{count} novas tentativas", { count: n }));
        break;
      case "outra":
        partes.push(n === 1 ? t("usou 1 ferramenta") : t("usou {count} ferramentas", { count: n }));
        break;
    }
  }

  if (falhas > 0) {
    partes.push(falhas === 1 ? t("1 falhou") : t("{count} falharam", { count: falhas }));
  }

  return partes.join(", ");
}
