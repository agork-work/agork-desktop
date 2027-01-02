import assert from "node:assert/strict";
import test from "node:test";
import { ordenarPorUso, registrarAbertura } from "../src/ui/artifact-uso.ts";

const DIA = 24 * 60 * 60 * 1000;
const agora = 100 * DIA;
const item = (id, diasAtras) => ({ id, updatedAt: (agora - diasAtras * DIA) / 1000 });
const ids = (itens, uso) => ordenarPorUso(itens, uso, agora).map(({ id }) => id).join("");

test("sem visitas, vale a atualização mais recente", () => {
  assert.equal(ids([item("a", 9), item("b", 1), item("c", 4)], {}), "bca");
});

test("o mais aberto sobe, e visitas antigas perdem peso", () => {
  let uso = {};
  for (let i = 0; i < 3; i += 1) uso = registrarAbertura(uso, "a", agora - DIA);
  assert.equal(ids([item("a", 30), item("b", 0)], uso), "ab");
  let antigo = {};
  for (let i = 0; i < 3; i += 1) antigo = registrarAbertura(antigo, "a", agora - 60 * DIA);
  assert.equal(ids([item("a", 60), item("b", 0)], antigo), "ba");
});
