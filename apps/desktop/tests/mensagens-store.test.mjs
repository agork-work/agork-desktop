import assert from "node:assert/strict";
import test from "node:test";
import { performance } from "node:perf_hooks";
import { MensagensStore, mudaramMetadadosThreads } from "../src/ui/mensagens-store.ts";

test("alterações notificam apenas a conversa assinada e preservam outras referências", () => {
  const store = new MensagensStore();
  const a = [{ id: "a", role: "assistant", text: "" }];
  const b = [{ id: "b", role: "assistant", text: "" }];
  store.set("a", a);
  store.set("b", b);
  let chamadasA = 0, chamadasB = 0;
  const remover = store.subscribe("a", () => chamadasA++);
  store.subscribe("b", () => chamadasB++);
  store.set("a", current => [{ ...current[0], text: "novo" }]);
  assert.equal(chamadasA, 1);
  assert.equal(chamadasB, 0);
  assert.equal(store.get("b"), b);
  remover();
  store.set("a", []);
  assert.equal(chamadasA, 1);
});

test("hidratação não grava e texto de resposta não altera metadados da thread", () => {
  const store = new MensagensStore();
  let gravacoes = 0;
  store.subscribeAll(() => gravacoes++);
  const raiz = { id: "r", role: "user", text: "pedido" };
  const resposta = { id: "a", threadId: "r", role: "assistant", text: "" };
  const antes = [raiz, resposta];
  store.hydrate("projeto", antes);
  assert.equal(gravacoes, 0);
  assert.equal(mudaramMetadadosThreads(antes, [raiz, { ...resposta, text: "trecho" }]), false);
  assert.equal(mudaramMetadadosThreads(antes, [{ ...raiz, threadStatus: "done" }, resposta]), true);
  assert.equal(mudaramMetadadosThreads(antes, [...antes, resposta]), true);
});

test("mensagens novas sem ID mantêm identidade durante streaming e hidratação", () => {
  const store = new MensagensStore();
  store.set("a", [{ role: "user", text: "pedido" }, { role: "assistant", text: "" }]);
  const ids = store.get("a").map(message => message.id);
  assert.ok(ids.every(Boolean));
  assert.notEqual(ids[0], ids[1]);
  store.set("a", current => current.map(message =>
    message.role === "assistant" ? { ...message, text: message.text + "trecho" } : message));
  assert.deepEqual(store.get("a").map(message => message.id), ids);
  store.hydrate("b", store.get("a"));
  assert.deepEqual(store.get("b").map(message => message.id), ids);
});

test("200 mensagens e 100 trechos não notificam conversas vizinhas", () => {
  const store = new MensagensStore();
  const mensagens = Array.from({ length: 200 }, (_, i) => ({ id: String(i), role: "assistant", text: "" }));
  store.set("ativa", mensagens);
  let ativa = 0, vizinhas = 0;
  store.subscribe("ativa", () => ativa++);
  for (let i = 0; i < 200; i++) store.subscribe(`outra-${i}`, () => vizinhas++);
  const atualizar = current => [...current.slice(0, -1), { ...current.at(-1), text: "x".repeat(100) }];
  const ouvintesGlobais = Array.from({ length: 201 }, () => () => contadorGlobal++);
  let contadorGlobal = 0;
  let antigo = mensagens;
  const inicioGlobal = performance.now();
  for (let i = 0; i < 100; i++) {
    antigo = atualizar(antigo);
    for (const listener of ouvintesGlobais) listener();
  }
  const tempoGlobal = performance.now() - inicioGlobal;
  const inicio = performance.now();
  for (let i = 0; i < 100; i++) store.set("ativa", atualizar);
  const tempo = performance.now() - inicio;
  assert.equal(ativa, 100);
  assert.equal(vizinhas, 0);
  assert.equal(contadorGlobal, 20100);
  console.log(`Sintético: global ${tempoGlobal.toFixed(2)} ms / ${contadorGlobal} notificações; por conversa ${tempo.toFixed(2)} ms / ${ativa} notificações`);
});
