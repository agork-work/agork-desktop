import { execSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const desktopDir = path.resolve(__dirname, "..");
const repoDir = path.resolve(desktopDir, "../..");
const outDir = path.join(desktopDir, "src", "generated");
const outFile = path.join(outDir, "release-notes.json");
const mediaDir = path.join(repoDir, "docs", "media", "releases");

function runGit(cmd) {
  try {
    return execSync(cmd, { cwd: repoDir, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
  } catch {
    return "";
  }
}

function resolveGithubRawBase() {
  const remote = runGit("git remote get-url origin");
  const branch = runGit("git rev-parse --abbrev-ref HEAD") || "main";
  const match = remote.match(/[:/]([^/:]+)\/([^/.]+)(?:\.git)?$/);
  if (!match) return null;
  return `https://raw.githubusercontent.com/${match[1]}/${match[2]}/${branch}`;
}

const pkg = JSON.parse(fs.readFileSync(path.join(desktopDir, "package.json"), "utf8"));
const version = pkg.version || "0.0.0";
const shortSha = runGit("git rev-parse --short HEAD") || "local";
const isDirty = Boolean(runGit("git status --porcelain"));
const builtAt = new Date().toISOString();
const buildId = isDirty ? `${version}+${shortSha}.${Date.now()}` : `${version}+${shortSha}`;

// Somente as mudanças do commit atual
const commitSubject = runGit("git log -1 --pretty=format:%s");
const commitBody = runGit("git log -1 --pretty=format:%b");

// Referencia screenshots de UI da versão atual em docs/media/releases/ via URL remota (sem embutir no bundle)
const rawBase = resolveGithubRawBase();
const mediaLines = [];
if (rawBase && fs.existsSync(mediaDir)) {
  const prefix = `v${version}-`;
  const files = fs
    .readdirSync(mediaDir)
    .filter((f) => f.startsWith(prefix) && /\.(png|jpe?g|webp|gif)$/i.test(f))
    .sort();
  for (const file of files) {
    const label = file.slice(prefix.length).replace(/\.[^.]+$/, "").replace(/[-_]+/g, " ");
    mediaLines.push(`![${label || file}](${rawBase}/docs/media/releases/${encodeURIComponent(file)})`);
  }
}

const sections = [
  `## Notas da versão \`v${version}\``,
  "",
];

if (commitSubject) {
  sections.push(`- ${commitSubject} (\`${shortSha}\`)`);
}
if (commitBody) {
  for (const line of commitBody.split("\n").map((l) => l.trim()).filter(Boolean)) {
    sections.push(line.startsWith("-") ? line : `- ${line}`);
  }
}
if (!commitSubject && !commitBody) {
  sections.push("- Build local gerado.");
}

if (mediaLines.length > 0) {
  sections.push("", "### Prévia das mudanças de UI", ...mediaLines);
}

const payload = {
  version,
  buildId,
  builtAt,
  title: `Notas da versão v${version}`,
  summary: `Build ${shortSha} gerado em ${new Date().toLocaleString("pt-BR")}.`,
  body: sections.join("\n"),
};

fs.mkdirSync(outDir, { recursive: true });
fs.writeFileSync(outFile, `${JSON.stringify(payload, null, 2)}\n`, "utf8");
console.log(`[release-notes] Gerado ${path.relative(desktopDir, outFile)} (${buildId})`);
