import test from "node:test";
import assert from "node:assert/strict";
import { calcularRelatorioProjeto } from "../src/ui/relatorio-projeto.ts";

test("soma raízes, respostas e mensagens sem thread sem duplicar", () => {
  const root = { id: "t", role: "user", text: "pedido", usage: { inputTokens: 2, outputTokens: 1 } };
  const answer = { id: "a", threadId: "t", role: "assistant", agentId: "dev", name: "Dev", text: "resposta", usage: { inputTokens: 10, outputTokens: 5 } };
  const outside = { id: "x", role: "assistant", name: "Agork", text: "aviso", usage: { inputTokens: 1, outputTokens: 2 } };
  const result = calcularRelatorioProjeto([{ id: "t", title: "T", status: "done", messages: [root, answer] }], [root, answer, outside]);
  assert.equal(result.totalTokens, 21);
  assert.equal(result.threadRows[0].total, 18);
  assert.equal(result.unassigned.total, 3);
  assert.equal(result.agentsCount, 1);
  assert.equal(result.doneThreads, 1);
});

test("uso ausente é parcial e mais de 100 threads mantêm totais", () => {
  const threads = Array.from({ length: 120 }, (_, i) => ({ id: String(i), title: String(i) }));
  const messages = threads.map(t => ({ id: "a" + t.id, threadId: t.id, role: "assistant", name: "Dev", text: "", usage: { inputTokens: 1, outputTokens: 1 } }));
  messages.push({ id: "missing", threadId: "0", role: "assistant", name: "Dev", text: "" });
  const result = calcularRelatorioProjeto(threads, messages);
  assert.equal(result.totalTokens, 240);
  assert.equal(result.openThreads, 120);
  assert.equal(result.missingUsage, true);
  assert.equal(result.threadRows.find(r => r.id === "0").missingUsage, true);
});
