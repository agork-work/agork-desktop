import assert from "node:assert/strict";
import test from "node:test";
import { consumirDecisaoPassos, iniciarPlanoUmaVez, publicarDecisaoPassos } from "../src/ui/inbox-decisions.ts";

const decision = (id, approved) => ({
  item: { id, threadId: `thread-${id}`, steps: [{ id: "1", title: "Um", prompt: "Um" }, { id: "2", title: "Dois", prompt: "Dois" }] },
  approved, feedback: approved ? "" : "Ajustar",
});

test("aprovação é consumida uma vez mesmo com dois ouvintes", () => {
  const value = decision("approve", true);
  assert.equal(publicarDecisaoPassos(value), true);
  assert.equal(publicarDecisaoPassos(value), false);
  const first = consumirDecisaoPassos("approve");
  assert.equal(consumirDecisaoPassos("approve"), undefined);
  assert.equal(publicarDecisaoPassos(value), false);
  assert.equal(iniciarPlanoUmaVez(first.item.threadId), true);
  assert.equal(iniciarPlanoUmaVez(first.item.threadId), false);
  assert.equal(first.item.steps.length, 2);
});

test("pedido de ajustes é entregue uma única vez", () => {
  const value = decision("reject", false);
  assert.equal(publicarDecisaoPassos(value), true);
  assert.equal(consumirDecisaoPassos("reject").feedback, "Ajustar");
  assert.equal(consumirDecisaoPassos("reject"), undefined);
});
