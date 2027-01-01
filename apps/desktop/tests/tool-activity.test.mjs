import test from "node:test";
import assert from "node:assert/strict";
import { computeDiffLines, parseUnifiedPatch } from "../src/ui/diff-lines.ts";
import { appendTextPart, appendToolPart } from "../src/ui/response-parts.ts";
import { categoriaDaFerramenta, ehComandoDeExploracao, alvoDaFerramenta } from "../src/ui/ferramentas.ts";
import { highlightDiffText } from "../src/ui/diff-syntax.ts";

test("duas alterações distantes mantêm o contexto e a contagem", () => {
  const old = Array.from({length: 200}, (_, i) => "linha " + i);
  const next = [...old]; next[4] = "nova 4"; next[189] = "nova 189";
  const lines = computeDiffLines(old.join("\r\n"), next.join("\n"));
  assert.equal(lines.filter(l => l.tipo === "removida").length, 2);
  assert.equal(lines.filter(l => l.tipo === "adicionada").length, 2);
  assert.equal(lines.filter(l => l.tipo === "igual").length, 198);
  assert.equal(computeDiffLines(null, "um\n").length, 1);
  assert.equal(computeDiffLines("um", null).length, 1);
});
test("patch de fragmento omite números inventados", () => {
  const lines = parseUnifiedPatch("--- a/x\n+++ b/x\n@@ fragment @@\n-antigo\n+novo\n");
  assert.equal(lines[0].oldNum, undefined);
  assert.equal(lines[1].newNum, undefined);
  const numbered = parseUnifiedPatch("@@ -12,1 +14,1 @@\n-a\n+b\n");
  assert.equal(numbered[0].oldNum, 12);
  assert.equal(numbered[1].newNum, 14);
});
test("classificação central e alvos protegem a ordem e segredos", () => {
  assert.equal(categoriaDaFerramenta(" MCP__github__search_code "), "mcp");
  assert.equal(categoriaDaFerramenta("MultiEdit"), "editar");
  assert.equal(categoriaDaFerramenta("write_file"), "criar");
  assert.equal(alvoDaFerramenta({name:"Read",summary:'{"file_path":"/repo/a b.rs","token":"segredo"}'}, "/repo"), "a b.rs");
  assert.equal(alvoDaFerramenta({name:"Read",summary:'{"token":"segredo"}'}), "Read");
});
test("exploração exige comandos somente de leitura", () => {
  for (const cmd of ["cd infra && ls", "git diff", "find . -name '*.rs'", "rg foo | head"]) assert.equal(ehComandoDeExploracao(cmd), true, cmd);
  for (const cmd of ["npm test", "git commit", "ls > out", "find . -delete", "find . -exec rm {} +", "sed -i x", "git diff --output=out", "git remote add x y", "rg --pre=cmd foo"]) assert.equal(ehComandoDeExploracao(cmd), false, cmd);
});
test("partes preservam ordem e atualizações não duplicam ferramentas", () => {
  let m = {role:"assistant", text:""};
  m = appendTextPart(m, "Antes", "");
  m = appendToolPart(m, "a"); m = appendToolPart(m, "b"); m = appendToolPart(m, "a");
  m = appendTextPart(m, "Depois", "\n");
  assert.deepEqual(m.partes, [{tipo:"texto",texto:"Antes"},{tipo:"ferramentas",callIds:["a","b"]},{tipo:"texto",texto:"\nDepois"}]);
  assert.equal(m.text, "Antes\nDepois");
});
test("cerca de código aberta permanece íntegra", () => {
  let m = {role:"assistant",text:""};
  m = appendTextPart(m, "```ts\nconst x =", "");
  m = appendToolPart(m, "a");
  m = appendTextPart(m, " 1;\n```", "");
  assert.equal(m.partes[0].texto, "```ts\nconst x = 1;\n```");
  assert.equal(m.partes[1].tipo, "ferramentas");
});
test("gramáticas carregam sob demanda e linguagem desconhecida mantém texto simples", async () => {
  for (const path of ["a.ts","a.tsx","a.js","a.json","a.yaml","a.toml","a.rs","a.py","a.go","a.java","a.sql","a.html","a.css","a.md","a.sh","Dockerfile","a.tf","a.xml","Makefile",".env"]) {
    const tokens = await highlightDiffText(path, "name: value\n# comentário\n");
    assert.ok(tokens, path);
  }
  assert.equal(await highlightDiffText("file.unknown", "abc"), null);
});
