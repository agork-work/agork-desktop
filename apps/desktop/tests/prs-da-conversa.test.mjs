import test from "node:test";
import assert from "node:assert/strict";
import { agruparPrs, ciDoPr } from "../src/ui/prs-da-conversa.ts";

const pr = (repo, numero) => ({ url: `https://github.com/o/${repo}/pull/${numero}`, owner: "o", repo, numero });
const info = (extra = {}) => ({ title: "x", state: "open", isDraft: false, mergedAt: null, createdAt: null, headRefName: "b", ...extra });
const checks = (extra) => ({ open: true, access: true, total: 2, passed: 0, failed: 0, pending: 0, ...extra });

test("CI do PR: falha vence pendência, e sem acesso ou sem verificação não há situação", () => {
  assert.equal(ciDoPr(checks({ failed: 1, pending: 1 })), "falhou");
  assert.equal(ciDoPr(checks({ passed: 1, pending: 1 })), "rodando");
  assert.equal(ciDoPr(checks({ passed: 2 })), "passou");
  assert.equal(ciDoPr(checks({ total: 0 })), null);
  assert.equal(ciDoPr(checks({ access: false, failed: 1 })), null);
});

test("abertos vêm com a falha primeiro; mesclados, fechados e sem informação ficam separados", () => {
  const prs = [pr("a", 1), pr("a", 2), pr("b", 3), pr("b", 4), pr("c", 5), pr("c", 6)];
  const mapa = new Map([
    [prs[0].url, { detalhes: info({ state: "closed", mergedAt: "2026-01-01" }), ci: null }],
    [prs[1].url, { detalhes: info(), ci: "passou" }],
    [prs[2].url, { detalhes: info(), ci: "falhou" }],
    [prs[3].url, { detalhes: info({ isDraft: true }), ci: null }],
    [prs[4].url, { detalhes: info({ state: "closed" }), ci: null }],
    [prs[5].url, { detalhes: null, ci: null }],
  ]);
  const grupos = agruparPrs(prs, mapa);
  assert.deepEqual(grupos.abertos.map((p) => p.numero), [3, 2, 4]);
  assert.deepEqual(grupos.encerrados.map((p) => p.numero), [1, 5]);
  assert.deepEqual(grupos.semInformacao.map((p) => p.numero), [6]);
  assert.deepEqual([grupos.mesclados, grupos.falhas, grupos.completo], [1, 1, true]);
});

test("a contagem só é completa depois de consultar todos", () => {
  const prs = [pr("a", 1), pr("a", 2)];
  const grupos = agruparPrs(prs, new Map([[prs[0].url, { detalhes: info(), ci: null }]]));
  assert.equal(grupos.completo, false);
  assert.equal(grupos.semInformacao.length, 1);
});
