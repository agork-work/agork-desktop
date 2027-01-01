import test from "node:test";
import assert from "node:assert/strict";
import { resumoPr } from "../src/ui/resumo-pr.ts";

test("descrição informa resultados reais sem incluir saída de comandos", () => {
  const summary = resumoPr([
    { label: "Lint", status: "passed", durationMs: 214000, output: "secret" },
    { label: "Testes", status: "failed", durationMs: 100 },
    { label: "Build", status: "skipped", durationMs: 0 },
  ]);
  assert.match(summary, /Lint: passou \(214 s\)/);
  assert.match(summary, /Testes: falhou/);
  assert.match(summary, /Build: não executado/);
  assert.doesNotMatch(summary, /secret/);
});
test("rótulos não podem inserir linhas ou blocos na descrição", () => {
  const summary = resumoPr([{ label: "lint\n```inject", status: "cancelled", durationMs: 0 }]);
  assert.equal(summary.split("\n").length, 2);
  assert.doesNotMatch(summary, /`/);
});
