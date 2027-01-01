import test from "node:test";
import assert from "node:assert/strict";
import { estadoDoGate, seloDaThread, seloDoRepositorio, acoesDeQualidade, resumoRelatorioQualidade } from "../src/ui/estado-quality-gate.ts";

function gate(overrides = {}) {
  return { id: "g", projectRoot: "/p", repoPath: "/p", branch: "main", currentBranch: "main",
    threadId: "t", originRunId: "run", trigger: "delivery", status: "failed", fingerprint: "hash",
    stale: false, startedAt: 1, finishedAt: 2, changed: true, attempt: 0, fixState: null,
    fixGateId: null, autoFixEnabled: false, tokens: 0, firstError: "error",
    checks: [{ kind: "lint", label: "Lint", status: "failed", durationMs: 10 }], ...overrides };
}
test("thread usa um indicador e esconde sucesso ou aceite", () => {
  assert.equal(seloDaThread([gate()], "t"), "falhou");
  assert.equal(seloDaThread([gate({ fixState: "fixing" })], "t"), "verificando");
  assert.equal(seloDaThread([gate({ fixState: "accepted" })], "t"), null);
  assert.equal(estadoDoGate(gate({ fixState: "accepted", stale: true })), "desatualizado");
  assert.equal(seloDaThread([gate(), gate({ id: "new", startedAt: 3, status: "passed" })], "t"), null);
});
test("repositório considera branch e falhas acionáveis são únicas por thread e repo", () => {
  assert.equal(seloDoRepositorio([gate()], "/p", "other"), "nao_verificado");
  assert.equal(seloDoRepositorio([gate({ stale: true })], "/p", "main"), "desatualizado");
  assert.equal(acoesDeQualidade([gate({ autoFixEnabled: true })]).length, 0);
  assert.equal(acoesDeQualidade([gate({ fixState: "exhausted" })]).length, 1);
  assert.equal(acoesDeQualidade([gate(), gate({ id: "next", startedAt: 2, status: "passed" })]).length, 0);
  assert.equal(acoesDeQualidade([gate({ stale: true })]).length, 0);
});
test("relatório separa incompletos e ignora entregas sem alteração", () => {
  const results = Array.from({ length: 5 }, (_, i) => gate({ id: String(i), originRunId: String(i), status: "passed", checks: [] }));
  results.push(gate({ id: "bad", originRunId: "bad", status: "incomplete" }), gate({ id: "empty", changed: false }));
  const stats = resumoRelatorioQualidade(results);
  assert.equal(stats.deliveries, 6);
  assert.equal(stats.firstPass, 5);
  assert.equal(stats.incomplete, 1);
  assert.equal(stats.rate, 100);
  assert.equal(resumoRelatorioQualidade(results.slice(0, 4)).rate, null);
});
test("índices suportam múltiplos projetos e resultados", () => {
  const results = Array.from({ length: 2000 }, (_, i) => gate({ id: String(i), threadId: `t${i % 100}`,
    projectRoot: `/p${i % 10}`, repoPath: `/p${i % 10}`, startedAt: i }));
  assert.equal(acoesDeQualidade(results).length, 100);
});
