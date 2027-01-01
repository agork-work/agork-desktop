import test from "node:test";
import assert from "node:assert/strict";
import { parseQualityOutput, cleanQualityOutput } from "../src/ui/quality-output.ts";

test("extrai diagnósticos de Rust, TypeScript e ESLint", () => {
  const result = parseQualityOutput("error[E0001]: erro Rust\n --> src/lib.rs:12:3\nsrc/a.ts(4,2): error TS1000: erro TS\nsrc/b.ts\n  8:3  error  erro lint");
  assert.deepEqual(result.diagnostics.map(({ path, line }) => [path, line]), [["src/lib.rs", 12], ["src/a.ts", 4], ["src/b.ts", 8]]);
});
test("remove cores e limita erros e saída alternativa", () => {
  assert.equal(cleanQualityOutput("\x1b[31merro\x1b[0m\r"), "erro");
  assert.equal(parseQualityOutput(Array.from({ length: 20 }, (_, i) => `a.rs:${i + 1}:2: erro`).join("\n")).diagnostics.length, 5);
  assert.equal(parseQualityOutput(Array.from({ length: 20 }, (_, i) => String(i)).join("\n")).fallback.split("\n").length, 15);
});
test("extrai a localização de panic do cargo test", () => {
  const result = parseQualityOutput("thread 'test' panicked at src/lib.rs:42:7:\nassertion failed");
  assert.equal(result.diagnostics[0].path, "src/lib.rs");
  assert.equal(result.diagnostics[0].line, 42);
});
