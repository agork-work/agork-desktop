import assert from "node:assert/strict";
import test from "node:test";
import { agruparPorArquivo, conteudoDaThread, mesmoConteudo, separarApontamentos, valorVisivel } from "../src/ui/revisao.ts";

const change = (path, extra = {}) => ({ path, original: null, updated: null, additions: 1, deletions: 0, ...extra });
const nota = (path, repoPath = "/loja") => ({ path, line: 3, message: "x", gateId: "g", repoPath, verificacao: "Lint", saida: "" });

test("só as alterações da thread entram, na ordem", () => {
  const a = change("a.ts"), b = change("b.ts");
  const messages = [{ id: "t", changes: [a], qualityGateIds: ["g1"] }, { id: "x", threadId: "outra", changes: [change("z.ts")] },
    { id: "r", threadId: "t", changes: [b], qualityGateIds: ["g1", "g2"] }];
  const conteudo = conteudoDaThread(messages, "t");
  assert.deepEqual(conteudo, { alteracoes: [a, b], gateIds: ["g1", "g2"] });
  assert.ok(mesmoConteudo(conteudo, conteudoDaThread(messages.map((m) => ({ ...m })), "t")));
  assert.ok(!mesmoConteudo(conteudo, conteudoDaThread(messages.slice(0, 2), "t")));
});

test("edições do mesmo arquivo viram um item, mas repositórios diferentes não se misturam", () => {
  const arquivos = agruparPorArquivo([change("a.ts"), change("a.ts", { workspaceRoot: "/wt" }), change("a.ts")], "/loja");
  assert.deepEqual(arquivos.map((item) => [item.raiz, item.edicoes.length]), [["/loja", 2], ["/wt", 1]]);
});

test("falha encontra o arquivo por caminho relativo, absoluto ou de subpasta", () => {
  const arquivos = agruparPorArquivo([change("apps/web/src/total.ts"), change("src/a.ts")], "/loja");
  const { porArquivo, fora } = separarApontamentos(arquivos, [nota("src/total.ts"), nota("./src/a.ts"), nota("/loja/src/a.ts"), nota("src/outro.ts")]);
  assert.equal(porArquivo.get(arquivos[0].chave).length, 1);
  assert.equal(porArquivo.get(arquivos[1].chave).length, 2);
  assert.deepEqual(fora.map((item) => item.path), ["src/outro.ts"]);
});

test("caminho ambíguo ou de outro repositório não é adivinhado", () => {
  const arquivos = agruparPorArquivo([change("a/src/x.ts"), change("b/src/x.ts")], "/loja");
  assert.equal(separarApontamentos(arquivos, [nota("src/x.ts")]).fora.length, 1);
  assert.equal(separarApontamentos(agruparPorArquivo([change("x.ts")], "/loja"), [nota("x.ts", "/loja-api")]).fora.length, 1);
});

test("segredos não aparecem mesmo salvos como variável comum", () => {
  for (const [nome, valor] of [["STRIPE_KEY", "sk_1"], ["DATABASE_URL", "postgres://u:p@h/db"], ["DB_PASSWORD", "x"],
    ["SLACK_WEBHOOK", "https://hooks.slack.com/a/b"], ["API_URL", "https://u:p@host"], ["API_URL", "https://h/?token=1"],
    ["COISA", "a1b2c3d4e5f6a1b2c3d4e5f6a1b2"]]) assert.equal(valorVisivel(nome, valor), null, nome);
  assert.equal(valorVisivel("API_URL", "https://api.loja.dev"), "https://api.loja.dev");
  assert.equal(valorVisivel("NODE_ENV", "staging"), "staging");
});
