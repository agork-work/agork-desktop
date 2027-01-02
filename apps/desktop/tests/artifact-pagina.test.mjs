import test from "node:test";
import assert from "node:assert/strict";
import { montarPagina, temaDaPagina } from "../src/ui/artifact-pagina.ts";

test("política e tema vêm antes do HTML do agente, que continua inteiro", () => {
  const html = "<!doctype html><html><body><h1>PRs</h1></body></html>";
  const pagina = montarPagina(html, ":root{}");
  assert.ok(pagina.endsWith(html));
  assert.ok(pagina.indexOf("Content-Security-Policy") < pagina.indexOf(html));
  assert.match(pagina, /default-src 'none'/);
  assert.doesNotMatch(pagina, /script-src/);
});

test("tema usa os valores do app e descarta os que quebrariam o CSS", () => {
  const valores = { "--mantine-color-body": " #262624 ", "--mantine-color-text": "red}</style>" };
  const tema = temaDaPagina((nome) => valores[nome] ?? "", true);
  assert.match(tema, /color-scheme:dark;--artifact-bg:#262624\}/);
  assert.doesNotMatch(tema, /<\/style>/);
});
