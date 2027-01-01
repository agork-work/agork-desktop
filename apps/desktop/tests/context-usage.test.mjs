import assert from "node:assert/strict";
import test from "node:test";
import { analyzeContextUsage, limiteContextoModelo } from "../src/ui/context-usage.ts";

const agent = { id: "dev", name: "Dev", model: "claude-opus-5-5" };
const message = (contextWindow, usage = { inputTokens: 450_000, outputTokens: 100 }) => ({
  role: "assistant", text: "Resposta", agentId: agent.id, model: agent.model, contextWindow, usage,
});
const analyze = (messages, selectedAgent = agent) => analyzeContextUsage({
  mensagensContexto: messages, allMessages: messages, selectedAgent,
  resolveAgent: (m) => m.agentId === agent.id ? agent : undefined,
  chatOnly: false, hasActiveThread: true,
});

test("consumo de várias chamadas não determina ocupação", () => {
  const result = analyze([message({ usedTokens: 45_000, limitTokens: 1_000_000 })]);
  assert.equal(result.displayPct, 5);
  assert.equal(result.totalAccumulatedTokens, 450_100);
  assert.equal(result.level, "normal");
});

test("respostas antigas sem contexto usam estimativa", () => {
  const result = analyze([message({ usedTokens: 900_000, limitTokens: 1_000_000 }), message(undefined)]);
  assert.equal(result.isEstimated, true);
  assert.equal(result.activeWindowTokens, 4);
  assert.equal(result.level, "normal");
});

test("limite desconhecido não produz percentual", () => {
  const unknown = { ...agent, model: "modelo-desconhecido" };
  const result = analyze([{ ...message({ usedTokens: 90_000, limitTokens: null }), model: unknown.model }], unknown);
  assert.equal(limiteContextoModelo(unknown.model), null);
  assert.equal(result.displayPct, null);
  assert.equal(result.level, "normal");
});

test("agente ativo determina a janela exibida", () => {
  const result = analyze([
    message({ usedTokens: 45_000, limitTokens: 1_000_000 }),
    { ...message({ usedTokens: 190_000, limitTokens: 200_000 }), agentId: "other" },
  ]);
  assert.equal(result.displayPct, 5);
});
