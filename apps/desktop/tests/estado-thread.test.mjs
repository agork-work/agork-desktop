import assert from "node:assert/strict";
import test from "node:test";
import { estadoDaThread, atualizarExecucaoThread } from "../src/ui/estado-thread.ts";

const raiz = { id: "thread", role: "user" };
const exec = (status, extra = {}) => ({ ...raiz, ultimaExecucao: { runId: "run", status, iniciadaEm: 1, ...extra } });

test("estados distinguem execução, fila e intervenção", () => {
  assert.equal(estadoDaThread({ raiz, executando: true }), "trabalhando");
  assert.equal(estadoDaThread({ raiz, naFila: true }), "na_fila");
  for (const pendencia of ["aprovacao", "autorizacao", "pergunta"]) {
    assert.equal(estadoDaThread({ raiz, executando: true, pendencia }), "precisa_de_voce");
  }
  assert.equal(estadoDaThread({ raiz: exec("completed", { pergunta: "Qual?" }) }), "precisa_de_voce");
});

test("resultados e execução interrompida são recuperados do histórico", () => {
  assert.equal(estadoDaThread({ raiz: exec("running") }), "falhou");
  assert.equal(estadoDaThread({ raiz: exec("failed") }), "falhou");
  assert.equal(estadoDaThread({ raiz: exec("cancelled") }), "cancelada");
  assert.equal(estadoDaThread({ raiz: { ...exec("completed"), threadStatus: "done" } }), "concluida");
  assert.equal(estadoDaThread({ raiz: exec("completed") }), "sua_vez");
});

test("atualizações atrasadas não encerram uma execução mais recente", () => {
  const atual = atualizarExecucaoThread([raiz], "thread", "novo", { status: "running" });
  assert.equal(atual[0].ultimaExecucao.runId, "novo");
  const atrasada = atualizarExecucaoThread(atual, "thread", "antigo", { status: "failed" });
  assert.deepEqual(atrasada, atual);
  const final = atualizarExecucaoThread(atual, "thread", "novo", { status: "completed" });
  assert.equal(final[0].ultimaExecucao.status, "completed");
  assert.deepEqual(atualizarExecucaoThread(final, "outra", "novo", { status: "failed" }), final);
});
