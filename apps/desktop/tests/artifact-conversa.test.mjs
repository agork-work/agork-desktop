import assert from "node:assert/strict";
import { registerHooks } from "node:module";
import test from "node:test";

registerHooks({
  resolve(specifier, context, next) {
    if (specifier === "./chat-types") {
      return { url: "data:text/javascript,export const avatarGuardavel = (avatar) => avatar;", shortCircuit: true };
    }
    return next(specifier === "./response-parts" ? "./response-parts.ts" : specifier, context);
  },
});
const { aplicarEvento, fecharResposta, historicoDaConversa, novaResposta, semPagina } =
  await import("../src/ui/artifact-conversa.ts");

const agente = { kind: "agent", id: "a1", name: "Ana", avatar: "robot", model: "m", tool: "claude-code", role: "Dev" };
const receber = (eventos, resposta = novaResposta("r1")) => ({
  resposta,
  messages: eventos.reduce((messages, event) => aplicarEvento(messages, resposta, event, "raiz", () => "aviso", 1), []),
});

test("a resposta do agente vem antes das ferramentas e o texto repetido não duplica", () => {
  const { messages } = receber([
    agente,
    { kind: "text-delta", text: "Vou trocar " },
    { kind: "text-delta", text: "a tabela." },
    { kind: "log", text: "Vou trocar a tabela." },
    { kind: "tool-use", callId: "t1", name: "Write", summary: "index.html", status: "running" },
    { kind: "tool-use", callId: "t1", name: "", summary: "", status: "completed", output: "ok" },
    { kind: "log", text: "Pronto." },
  ]);
  assert.equal(messages.length, 1);
  assert.equal(messages[0].threadId, "raiz");
  assert.deepEqual(messages[0].partes.map((parte) => parte.texto ?? parte.callIds), ["Vou trocar a tabela.", ["t1"], "\nPronto."]);
  assert.equal(messages[0].tools.length, 1);
  assert.deepEqual([messages[0].tools[0].name, messages[0].tools[0].status, messages[0].tools[0].output], ["Write", "completed", "ok"]);
});

test("o fim tira o HTML do texto e encerra o que ficou aberto", () => {
  const { messages, resposta } = receber([
    agente,
    { kind: "tool-use", callId: "t1", name: "Bash", summary: "git log", status: "running" },
    { kind: "log", text: "Segue:\n```html\n<!doctype html><html><body>x</body></html>\n```\nTroquei a tabela." },
  ]);
  const [fechada] = fecharResposta(messages, resposta, false, 2);
  assert.equal(fechada.text, "Segue:\n\nTroquei a tabela.");
  assert.equal(fechada.tools[0].status, "interrupted");
  assert.equal(fechada.finishedAt, 2);
  assert.equal(semPagina("Use a tag <b> no título."), "Use a tag <b> no título.");
});

test("o histórico mantém as mensagens recentes dentro do limite", () => {
  assert.equal(historicoDaConversa([]), null);
  const messages = Array.from({ length: 30 }, (_, i) => ({ role: i % 2 ? "assistant" : "user", name: "Ana", text: `m${i}` }));
  const historico = historicoDaConversa([...messages, { role: "assistant", text: "" }]);
  assert.ok(historico.startsWith("Usuário:\nm20") && historico.endsWith("Ana:\nm29"));
  const longo = historicoDaConversa(Array.from({ length: 10 }, () => ({ role: "user", text: "x".repeat(50_000) })));
  assert.ok(longo.length < 13_000 && longo.includes("[trecho omitido]"));
});
