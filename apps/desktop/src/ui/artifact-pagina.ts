// Variáveis que a página do artifact pode usar, e de onde vêm no tema do app.
const VARIAVEIS: [string, string][] = [
  ["--artifact-bg", "--mantine-color-body"],
  ["--artifact-surface", "--mantine-color-default"],
  ["--artifact-text", "--mantine-color-text"],
  ["--artifact-muted", "--mantine-color-dimmed"],
  ["--artifact-border", "--mantine-color-default-border"],
  ["--artifact-accent", "--mantine-primary-color-filled"],
  ["--artifact-success", "--mantine-color-green-text"],
  ["--artifact-warning", "--mantine-color-yellow-text"],
  ["--artifact-danger", "--mantine-color-red-text"],
  ["--artifact-font", "--agork-font-family"],
];

// O agente pode ter lido conteúdo de terceiros: a página não roda scripts nem acessa a internet.
const POLITICA = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; form-action 'none'; base-uri 'none'";

/** CSS do tema atual. `ler` devolve o valor já calculado de uma variável do app. */
export function temaDaPagina(ler: (variavel: string) => string, escuro: boolean): string {
  const valores = VARIAVEIS
    .map(([destino, origem]) => [destino, ler(origem).trim()])
    .filter(([, valor]) => valor && !/[<>{};]/.test(valor))
    .map(([destino, valor]) => `${destino}:${valor}`);
  return `:root{color-scheme:${escuro ? "dark" : "light"};${valores.join(";")}}`
    + "html{background:var(--artifact-bg);color:var(--artifact-text);font-family:var(--artifact-font,system-ui),sans-serif}"
    + "body{margin:0;padding:24px;line-height:1.5}";
}

/** A política e o tema vêm antes de tudo, para a página não conseguir passar na frente deles. */
export function montarPagina(html: string, tema: string): string {
  return `<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${POLITICA}"><style>${tema}</style>${html}`;
}
