import test from "node:test";
import assert from "node:assert/strict";
import { computeDiffLines, parseUnifiedPatch } from "../src/ui/diff-lines.ts";
import { appendTextPart, appendToolPart } from "../src/ui/response-parts.ts";
import { categoriaDaFerramenta, alvoDaFerramenta, comandoDaFerramenta, separarAtividades } from "../src/ui/ferramentas.ts";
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
test("ferramentas seguidas formam um grupo só; edições ficam fora", () => {
  const cmd = (callId, summary, status = "completed") => ({ callId, name: "Bash", summary, status });
  const edit = { callId: "e", name: "Edit", summary: "a.ts", status: "completed", edits: [{ path: "a.ts" }] };
  const entradas = separarAtividades([
    cmd("1", "cat a.ts"), cmd("2", "gh run list"), cmd("3", "npm test", "failed"), cmd("4", "ls", "running"),
    edit, { ...edit, callId: "e2" }, cmd("5", "git diff"),
  ]);
  assert.deepEqual(entradas.map(e => [e.kind, e.tools.map(t => t.callId)]),
    [["grupo", ["1", "2", "3", "4"]], ["edit", ["e", "e2"]], ["grupo", ["5"]]]);
});
test("alvo do comando pula a troca de pasta e o JSON da entrada", () => {
  const bash = (input, summary = "") => ({ callId: "1", name: "Bash", summary, input });
  assert.equal(alvoDaFerramenta(bash("cd /Users/g/projeto && gh run list --limit 5")), "gh run list --limit 5");
  assert.equal(alvoDaFerramenta(bash("cd '/a b'; git status")), "git status");
  assert.equal(alvoDaFerramenta(bash("cd infra")), "cd infra");
  const json = JSON.stringify({ command: "cd x && npm test", description: "Testes", timeout: 10, file_path: "y" });
  assert.equal(alvoDaFerramenta(bash(json, "cd x && npm…")), "npm test");
  assert.equal(comandoDaFerramenta(bash(json)), "cd x && npm test");
  assert.equal(alvoDaFerramenta(bash(undefined, "Bash")), "Bash");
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
