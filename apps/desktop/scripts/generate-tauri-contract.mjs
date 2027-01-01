#!/usr/bin/env node
/**
 * Gera o contrato TypeScript de comandos Tauri a partir de `src-tauri/src/main.rs` (#113).
 * Uso:
 *   node scripts/generate-tauri-contract.mjs          # gera/atualiza src/generated/tauri-commands.ts
 *   node scripts/generate-tauri-contract.mjs --check  # falha (exit 1) se o arquivo divergir do Rust
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const desktopRoot = path.resolve(__dirname, "..");
const mainRsPath = path.join(desktopRoot, "src-tauri", "src", "main.rs");
const outPath = path.join(desktopRoot, "src", "generated", "tauri-commands.ts");

const mainRs = fs.readFileSync(mainRsPath, "utf8");
const match = mainRs.match(/tauri::generate_handler!\[([\s\S]*?)\]/);
if (!match) {
  console.error("[tauri-contract] Não foi possível localizar tauri::generate_handler![...] em main.rs");
  process.exit(1);
}

const commands = match[1]
  .split("\n")
  .map((line) => line.replace(/\/\/.*$/, "").trim())
  .filter((line) => line.length > 0)
  .map((line) => line.replace(/,$/, "").trim())
  .map((entry) => entry.split("::").pop())
  .filter(Boolean);

const uniqueSorted = [...new Set(commands)].sort();

const generated = `// Arquivo gerado automaticamente por scripts/generate-tauri-contract.mjs a partir de src-tauri/src/main.rs.
// Não edite manualmente. Execute \`npm run build\` para atualizar ou \`npm run check:contract\` para validar.

export const TAURI_COMMANDS = [
${uniqueSorted.map((cmd) => `  "${cmd}",`).join("\n")}
] as const;

export type TauriCommandName = (typeof TAURI_COMMANDS)[number];
`;

const checkOnly = process.argv.includes("--check");
if (checkOnly) {
  const current = fs.existsSync(outPath) ? fs.readFileSync(outPath, "utf8") : "";
  if (current !== generated) {
    console.error("[tauri-contract] Divergência detectada entre main.rs e src/generated/tauri-commands.ts. Execute `npm run build`.");
    process.exit(1);
  }
  console.log(`[tauri-contract] OK (${uniqueSorted.length} comandos sincronizados).`);
  process.exit(0);
}

fs.mkdirSync(path.dirname(outPath), { recursive: true });
fs.writeFileSync(outPath, generated, "utf8");
console.log(`[tauri-contract] Gerado src/generated/tauri-commands.ts (${uniqueSorted.length} comandos).`);
