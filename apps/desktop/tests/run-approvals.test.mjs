import assert from "node:assert/strict";
import test from "node:test";
import {
  concluirAprovacao, concluirAprovacoesDaExecucao, listarAprovacoesPendentes, registrarAprovacao,
} from "../src/ui/run-approvals.ts";

const approval = (runId, approvalId, kind = "plan") => ({
  runId, approvalId, kind, threadId: `thread-${runId}`, plan: "Plano", stepApproval: false,
});

test("terminar uma execução preserva a aprovação de outra", () => {
  registrarAprovacao(approval("a", "approval-a"));
  registrarAprovacao(approval("b", "approval-b", "tasks"));
  concluirAprovacoesDaExecucao("b");
  assert.deepEqual(listarAprovacoesPendentes().map((item) => item.approvalId), ["approval-a"]);
  concluirAprovacoesDaExecucao(undefined);
  assert.equal(listarAprovacoesPendentes().length, 1);
  concluirAprovacao("approval-a");
  assert.equal(listarAprovacoesPendentes().length, 0);
});

test("responder aprovação antiga não remove a nova da mesma execução", () => {
  registrarAprovacao(approval("a", "antiga"));
  registrarAprovacao(approval("a", "nova"));
  concluirAprovacao("antiga");
  assert.equal(listarAprovacoesPendentes()[0].approvalId, "nova");
  concluirAprovacao("nova");
});
