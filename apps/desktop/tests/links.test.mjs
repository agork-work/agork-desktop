import test from "node:test";
import assert from "node:assert/strict";
import { separarLinks, lerPullRequest, prsDaResposta, prsDeFerramenta, prsParaMensagem, urlExternaSegura } from "../src/ui/links.ts";
const links = (s, streaming = false) => separarLinks(s, streaming).filter((p) => p.tipo === "link");
test("links Markdown, soltos, entre sinais, em negrito e código", () => {
  for (const [text, expected] of [
    ["[PR 134](https://github.com/o/r/pull/134)", "https://github.com/o/r/pull/134"],
    ["PR criado: https://github.com/o/r/pull/134.", "https://github.com/o/r/pull/134"],
    ["<https://a.com/x>", "https://a.com/x"],
    ["**https://a.com/pull/1**", "https://a.com/pull/1"],
    ["`https://a.com/pull/1`", "https://a.com/pull/1"],
    ["https://a.com/minha_pagina_nova", "https://a.com/minha_pagina_nova"],
    ["[ver](https://pt.wikipedia.org/wiki/Rio_(filme))", "https://pt.wikipedia.org/wiki/Rio_(filme)"],
    ["(https://a.com/a_(b)).", "https://a.com/a_(b)"],
  ]) assert.equal(links(text)[0]?.url, expected, text);
  assert.equal(links("`echo https://a.com`").length, 0);
  assert.equal(links("config.yaml agork.dev").length, 0);
  assert.equal(links("https://user:token@host.test/path").length, 0);
  assert.equal(urlExternaSegura("javascript:alert(1)"), false);
});
test("streaming aguarda fim do endereço", () => {
  assert.equal(links("Veja https://a.com/pa", true).length, 0);
  assert.equal(links("Veja https://a.com/path ", true)[0].url, "https://a.com/path");
  assert.equal(links("Veja https://a.com/path")[0].url, "https://a.com/path");
});
test("PRs canônicos e evidência de ferramentas", () => {
  assert.equal(lerPullRequest("https://github.com/o/r/pull/new/main"), null);
  assert.equal(lerPullRequest("https://github.com/o/r/compare/a"), null);
  const text = "https://github.com/o/r/pull/1/files https://github.com/o/r/pull/1#issuecomment-2";
  assert.equal(prsDaResposta(text).length, 1);
  assert.equal(prsParaMensagem(text).length, 1);
  assert.equal(prsParaMensagem(text + " https://github.com/o/r/pull/2").length, 0);
  assert.equal(prsParaMensagem("https://gitlab.com/o/r/pull/1").length, 0);
  assert.equal(prsDeFerramenta("shell", "gh pr create", "", text).length, 1);
  assert.equal(prsDeFerramenta("mcp.github.create_pull_request", "", "", text).length, 1);
  assert.equal(prsDeFerramenta("shell", "echo", "", text).length, 0);
});
