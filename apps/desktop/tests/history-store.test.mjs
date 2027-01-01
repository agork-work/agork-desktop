import assert from "node:assert/strict";
import { registerHooks } from "node:module";
import test from "node:test";

// Substitui apenas a ponte Tauri. O fluxo de paginação e os deltas são os reais.
const bridge = `export const dbApplyConversation = (...a) => globalThis.historyTest.apply(...a);
export const dbDeleteConversation = (...a) => globalThis.historyTest.remove(...a);
export const dbHistoryMigrated = (...a) => globalThis.historyTest.migrated(...a);
export const dbListMessagesPage = (...a) => globalThis.historyTest.page(...a);`;
const url = `data:text/javascript,${encodeURIComponent(bridge)}`;
registerHooks({
  resolve(specifier, context, next) {
    if (specifier === "./messages_db" && context.parentURL?.endsWith("/history-store.ts")) {
      return { url, shortCircuit: true };
    }
    return next(specifier, context);
  },
});
const history = await import("../src/api/history-store.ts");
const conversation = { id: "chat:pagination-test", kind: "chat", title: "Histórico", updatedAt: 1 };
const makeRow = seq => ({
  id: JSON.stringify([conversation.id, `m${seq}`]), conversationId: conversation.id,
  seq, role: "user", payload: JSON.stringify({ id: `m${seq}`, role: "user", text: `${seq}` }), createdAt: seq,
});

test("carrega só a última página e grava deltas sem excluir páginas ausentes", async () => {
  const rows = Array.from({ length: 245 }, (_, i) => makeRow(i + 1));
  const reads = [], writes = [];
  globalThis.historyTest = {
    page: async (_, cursor, limit) => {
      reads.push(cursor);
      return rows.filter(row => cursor == null || row.seq < cursor).slice(-limit);
    },
    apply: async (...args) => { writes.push(args); return true; },
  };
  const latest = await history.carregarConversa(conversation.id, conversation);
  assert.deepEqual(reads, [null]);
  assert.equal(latest.length, 100);
  assert.equal(latest[0].id, "m146");
  assert.equal(history.temPaginaAnterior(conversation.id), true);
  const edited = latest.map(m => m.id === "m200" ? { ...m, text: "editado" } : m);
  await history.salvarConversa(conversation, edited);
  assert.equal(writes[0][1].length, 1);
  assert.deepEqual(writes[0][2], []);
  const older = await history.carregarPaginaAnterior(conversation.id);
  assert.equal(older[0].id, "m46");
  assert.equal(older.length, 100);
  const oldest = await history.carregarPaginaAnterior(conversation.id);
  assert.equal(oldest.length, 45);
  assert.equal(history.temPaginaAnterior(conversation.id), false);
  assert.deepEqual(reads, [null, 146, 46]);
  await history.salvarConversa(conversation, [...oldest, ...older, ...edited]);
  assert.equal(writes[1][1].length, 0);
  assert.deepEqual(writes[1][2], []);
});

test("falha na leitura mantém cursor e falha na gravação não confirma o snapshot", async () => {
  const conv = { ...conversation, id: "chat:failure-test" };
  const rows = Array.from({ length: 101 }, (_, i) => ({
    ...makeRow(i + 1), id: JSON.stringify([conv.id, `m${i + 1}`]), conversationId: conv.id,
  }));
  let failRead = false, failWrite = true;
  const writes = [];
  globalThis.historyTest = {
    page: async (_, cursor, limit) => {
      if (failRead) throw new Error("leitura");
      return rows.filter(row => cursor == null || row.seq < cursor).slice(-limit);
    },
    apply: async (...args) => { writes.push(args); if (failWrite) throw new Error("gravação"); return true; },
  };
  const latest = await history.carregarConversa(conv.id, conv);
  failRead = true;
  await assert.rejects(history.carregarPaginaAnterior(conv.id), /leitura/);
  assert.equal(history.temPaginaAnterior(conv.id), true);
  failRead = false;
  assert.equal((await history.carregarPaginaAnterior(conv.id)).length, 1);
  const edited = latest.map((m, i) => i === 0 ? { ...m, text: "editado" } : m);
  await assert.rejects(history.salvarConversa(conv, edited), /gravação/);
  failWrite = false;
  await history.salvarConversa(conv, edited);
  assert.equal(writes[0][1].length, 1);
  assert.equal(writes[1][1].length, 1);
});

test("migração envia IDs e ordem originais com proteção migrate-only", async () => {
  let args;
  globalThis.historyTest = { apply: async (...a) => { args = a; return true; } };
  await history.migrarConversa(conversation, [
    { id: "original", role: "user", text: "primeira" },
    { role: "assistant", text: "segunda" },
  ]);
  assert.equal(args[3], true);
  assert.deepEqual(args[1].map(row => JSON.parse(row.payload).id), ["original", "legacy-1"]);
  assert.deepEqual(args[1].map(row => row.seq), [1, 2]);
});
