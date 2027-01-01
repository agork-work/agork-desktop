import { createHighlighterCore, type HighlighterCore } from "@shikijs/core";
import { createJavaScriptRegexEngine } from "@shikijs/engine-javascript";

const languages = {
  typescript: () => import("@shikijs/langs/typescript"),
  tsx: () => import("@shikijs/langs/tsx"),
  javascript: () => import("@shikijs/langs/javascript"),
  json: () => import("@shikijs/langs/json"),
  yaml: () => import("@shikijs/langs/yaml"),
  toml: () => import("@shikijs/langs/toml"),
  rust: () => import("@shikijs/langs/rust"),
  python: () => import("@shikijs/langs/python"),
  go: () => import("@shikijs/langs/go"),
  java: () => import("@shikijs/langs/java"),
  sql: () => import("@shikijs/langs/sql"),
  html: () => import("@shikijs/langs/html"),
  css: () => import("@shikijs/langs/css"),
  markdown: () => import("@shikijs/langs/markdown"),
  bash: () => import("@shikijs/langs/bash"),
  dockerfile: () => import("@shikijs/langs/dockerfile"),
  hcl: () => import("@shikijs/langs/hcl"),
  xml: () => import("@shikijs/langs/xml"),
  makefile: () => import("@shikijs/langs/makefile"),
  dotenv: () => import("@shikijs/langs/dotenv"),
};
type Language = keyof typeof languages;
const extensions: Record<string, Language> = {
  ts: "typescript", tsx: "tsx", js: "javascript", jsx: "javascript", mjs: "javascript", cjs: "javascript",
  json: "json", yaml: "yaml", yml: "yaml", toml: "toml", rs: "rust", py: "python", go: "go", java: "java",
  sql: "sql", html: "html", htm: "html", css: "css", md: "markdown", sh: "bash", bash: "bash",
  zsh: "bash", tf: "hcl", hcl: "hcl", xml: "xml",
};
function languageFor(path: string): Language | null {
  const name = path.replace(/\\/g, "/").split("/").pop()?.toLowerCase() ?? "";
  if (name === "dockerfile" || name.startsWith("dockerfile.")) return "dockerfile";
  if (name === "makefile" || name === "gnumakefile") return "makefile";
  if (name === ".env" || name.startsWith(".env.")) return "dotenv";
  return extensions[name.split(".").pop() ?? ""] ?? null;
}

let highlighter: Promise<HighlighterCore> | undefined;
const loaded = new Map<Language, Promise<void>>();
function getHighlighter() {
  return highlighter ??= Promise.all([
    import("@shikijs/themes/github-light"), import("@shikijs/themes/github-dark"),
  ]).then(([light, dark]) => createHighlighterCore({
    engine: createJavaScriptRegexEngine(), themes: [light.default, dark.default], langs: [],
  }));
}

export interface SyntaxToken { content: string; light?: string; dark?: string; }
export async function highlightDiffText(path: string, text: string): Promise<SyntaxToken[][] | null> {
  const lang = languageFor(path);
  if (!lang || text.length > 200_000 || text.split("\n").length > 2000 || text.split("\n").some(line => line.length > 2000)) return null;
  try {
    const core = await getHighlighter();
    let loading = loaded.get(lang);
    if (!loading) {
      loading = languages[lang]().then(module => core.loadLanguage(module.default));
      loaded.set(lang, loading);
    }
    await loading;
    return core.codeToTokensWithThemes(text, { lang, themes: { light: "github-light", dark: "github-dark" } })
      .map(line => line.map(token => ({ content: token.content, light: token.variants.light?.color, dark: token.variants.dark?.color })));
  } catch {
    loaded.delete(lang);
    return null;
  }
}
