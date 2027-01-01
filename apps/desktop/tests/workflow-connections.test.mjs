import test from "node:test";
import assert from "node:assert/strict";
import { podeConectarWorkflow } from "../src/ui/workflow-connections.ts";

const agents = [{ id: "a", parentId: "user" }, { id: "b", parentId: "a" }, { id: "c", parentId: "b" }];

test("conecta agentes válidos e impede ciclos e alvos desconhecidos", () => {
  assert.equal(podeConectarWorkflow(agents, "user", "user", "b"), true);
  assert.equal(podeConectarWorkflow(agents, "user", "a", "c"), true);
  assert.equal(podeConectarWorkflow(agents, "user", "c", "a"), false);
  assert.equal(podeConectarWorkflow(agents, "user", "a", "a"), false);
  assert.equal(podeConectarWorkflow(agents, "user", "a", "user"), false);
  assert.equal(podeConectarWorkflow(agents, "user", "missing", "a"), false);
});

test("recusa origem que já contém ciclo", () => {
  assert.equal(podeConectarWorkflow([{ id: "a", parentId: "b" }, { id: "b", parentId: "a" }, { id: "c" }], "user", "a", "c"), false);
});
