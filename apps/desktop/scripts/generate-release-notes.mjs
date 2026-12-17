import { execSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const desktopDir = path.resolve(__dirname, "..");
const repoDir = path.resolve(desktopDir, "../..");
const outDir = path.join(desktopDir, "src", "generated");
const outFile = path.join(outDir, "release-notes.json");

function runGit(cmd) {
  try {
    return execSync(cmd, { cwd: repoDir, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
  } catch {
    return "";
  }
}

const pkg = JSON.parse(fs.readFileSync(path.join(desktopDir, "package.json"), "utf8"));
const version = pkg.version || "0.0.0";
const shortSha = runGit("git rev-parse --short HEAD") || "local";
const isDirty = Boolean(runGit("git status --porcelain"));
const builtAt = new Date().toISOString();
const buildId = isDirty ? `${version}+${shortSha}.${Date.now()}` : `${version}+${shortSha}`;

// Coleta commits recentes (desde a última tag ou últimos 15 commits)
const lastTag = runGit("git describe --tags --abbrev=0");
const gitRange = lastTag ? `${lastTag}..HEAD` : "-n 15";
const gitLogRaw = runGit(`git log ${gitRange} --pretty=format:"- %s (%h)"`);
const commitLines = gitLogRaw
  ? gitLogRaw.split("\n").map((l) => l.trim()).filter(Boolean).slice(0, 25)
  : [];

// Também inclui entradas recentes do changelog do projeto (quando disponível)
const changelogPath = path.resolve(repoDir, "../../changelog/agork.md");
const changelogLines = [];
if (fs.existsSync(changelogPath)) {
  const raw = fs.readFileSync(changelogPath, "utf8");
  const blocks = raw.split(/\n(?=## \d{4}-\d{2}-\d{2})/).slice(0, 8);
  for (const block of blocks) {
    const header = block.match(/^## ([^\n]+)/)?.[1]?.trim();
    const rawChange = block.match(/- Alteração:\s*([\s\S]+?)(?:\n\n|$)/)?.[1]?.replace(/\s+/g, " ").trim();
    if (rawChange) {
      const cleanChange = rawChange.replace(/\[([^\]]+)\]\(file:\/\/[^)]+\)/g, "`$1`");
      changelogLines.push(`- ${header ? `**${header.slice(0, 16)}** — ` : ""}${cleanChange}`);
    }
  }
}

const sections = [];
if (changelogLines.length > 0) {
  sections.push("### Últimas alterações registradas", ...changelogLines);
}
if (commitLines.length > 0) {
  sections.push("", lastTag ? `### Commits desde ${lastTag}` : "### Commits recentes", ...commitLines);
}
if (sections.length === 0) {
  sections.push("Build gerado sem novas alterações registradas.");
}

const payload = {
  version,
  buildId,
  builtAt,
  title: `Notas da versão ${version} (${shortSha})`,
  summary: `Novo build gerado em ${new Date().toLocaleString("pt-BR")}. Veja todas as mudanças incluídas.`,
  body: sections.join("\n"),
};

fs.mkdirSync(outDir, { recursive: true });
fs.writeFileSync(outFile, `${JSON.stringify(payload, null, 2)}\n`, "utf8");
console.log(`[release-notes] Gerado ${path.relative(desktopDir, outFile)} (${buildId})`);
