import { Fragment, useMemo, useState, type ReactNode } from "react";
import { Box, Button, Group, SegmentedControl, Text, TextInput } from "@mantine/core";
import { useT } from "./i18n";

export interface DiffLineComment {
  path: string;
  lineNumber: number;
  lineText: string;
  comment: string;
}

export interface DiffLine {
  tipo: "igual" | "adicionada" | "removida";
  texto: string;
  oldNum?: number;
  newNum?: number;
}

interface SideBySideRow {
  left?: DiffLine;
  right?: DiffLine;
}

const KEYWORDS = new Set([
  "const", "let", "var", "function", "return", "if", "else", "for", "while", "switch", "case",
  "break", "continue", "import", "export", "from", "default", "type", "interface", "enum",
  "async", "await", "try", "catch", "finally", "throw", "new", "class", "extends", "implements",
  "true", "false", "null", "undefined", "void", "as", "in", "of", "typeof", "keyof",
  "fn", "pub", "struct", "impl", "trait", "mod", "use", "match", "mut", "ref", "where", "crate",
  "super", "self", "Self", "Some", "None", "Ok", "Err", "Result", "Option", "Vec", "String",
  "SELECT", "FROM", "WHERE", "INSERT", "INTO", "VALUES", "UPDATE", "SET", "DELETE", "CREATE",
  "TABLE", "ALTER", "DROP", "INDEX", "JOIN", "LEFT", "RIGHT", "INNER", "ON", "AND", "OR", "NOT",
  "NULL", "PRIMARY", "KEY", "REFERENCES", "DEFAULT", "BEGIN", "COMMIT", "ROLLBACK",
  "select", "from", "where", "insert", "into", "values", "update", "set", "delete", "create",
  "table", "alter", "drop", "index", "join", "on", "and", "or", "not", "primary", "key",
]);

const TOKEN_RE =
  /(\/\/.*$|\/\*[\s\S]*?\*\/|--\s.*$|#.*$|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`|\b\d+(?:\.\d+)?\b|\b[A-Za-z_][A-Za-z0-9_]*\b)/g;

function highlightLine(line: string, ext: string): ReactNode {
  if (!line) return " ";
  const nodes: ReactNode[] = [];
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  TOKEN_RE.lastIndex = 0;

  while ((match = TOKEN_RE.exec(line)) !== null) {
    if (match.index > lastIndex) {
      nodes.push(line.slice(lastIndex, match.index));
    }
    const token = match[0];
    let cls: string | null = null;
    if (
      token.startsWith("//") ||
      token.startsWith("/*") ||
      (token.startsWith("--") && ext === "sql") ||
      (token.startsWith("#") && ["sh", "bash", "zsh", "py", "yml", "yaml", "toml"].includes(ext))
    ) {
      cls = "code-tok-comment";
    } else if (token.startsWith('"') || token.startsWith("'") || token.startsWith("`")) {
      cls = "code-tok-string";
    } else if (/^\d/.test(token)) {
      cls = "code-tok-number";
    } else if (KEYWORDS.has(token)) {
      cls = "code-tok-keyword";
    } else if (/^[A-Z][A-Za-z0-9_]*$/.test(token)) {
      cls = "code-tok-type";
    }

    if (cls) {
      nodes.push(
        <span key={match.index} className={cls}>
          {token}
        </span>,
      );
    } else {
      nodes.push(<Fragment key={match.index}>{token}</Fragment>);
    }
    lastIndex = TOKEN_RE.lastIndex;
  }

  if (lastIndex < line.length) {
    nodes.push(line.slice(lastIndex));
  }
  return nodes;
}

export function computeDiffLines(original?: string | null, updated?: string | null): DiffLine[] {
  const antigas = (original ?? "").split("\n");
  const novas = (updated ?? "").split("\n");
  if (original == null) {
    return novas.map((texto, i) => ({ tipo: "adicionada", texto, newNum: i + 1 }));
  }
  if (updated == null) {
    return antigas.map((texto, i) => ({ tipo: "removida", texto, oldNum: i + 1 }));
  }

  let prefix = 0;
  while (prefix < antigas.length && prefix < novas.length && antigas[prefix] === novas[prefix]) {
    prefix += 1;
  }
  let suffix = 0;
  while (
    suffix < antigas.length - prefix &&
    suffix < novas.length - prefix &&
    antigas[antigas.length - 1 - suffix] === novas[novas.length - 1 - suffix]
  ) {
    suffix += 1;
  }

  const out: DiffLine[] = [];
  for (let i = 0; i < prefix; i += 1) {
    out.push({ tipo: "igual", texto: antigas[i], oldNum: i + 1, newNum: i + 1 });
  }
  for (let i = prefix; i < antigas.length - suffix; i += 1) {
    out.push({ tipo: "removida", texto: antigas[i], oldNum: i + 1 });
  }
  for (let i = prefix; i < novas.length - suffix; i += 1) {
    out.push({ tipo: "adicionada", texto: novas[i], newNum: i + 1 });
  }
  for (let i = 0; i < suffix; i += 1) {
    const oldIdx = antigas.length - suffix + i;
    const newIdx = novas.length - suffix + i;
    out.push({ tipo: "igual", texto: antigas[oldIdx], oldNum: oldIdx + 1, newNum: newIdx + 1 });
  }
  return out;
}

function buildSideBySide(lines: DiffLine[]): SideBySideRow[] {
  const rows: SideBySideRow[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (line.tipo === "igual") {
      rows.push({ left: line, right: line });
      i += 1;
      continue;
    }
    const removed: DiffLine[] = [];
    const added: DiffLine[] = [];
    while (i < lines.length && lines[i].tipo === "removida") {
      removed.push(lines[i]);
      i += 1;
    }
    while (i < lines.length && lines[i].tipo === "adicionada") {
      added.push(lines[i]);
      i += 1;
    }
    const maxLen = Math.max(removed.length, added.length);
    for (let k = 0; k < maxLen; k += 1) {
      rows.push({ left: removed[k], right: added[k] });
    }
  }
  return rows;
}

export function CodeDiffViewer({
  path,
  original,
  updated,
  onCommentLine,
}: {
  path: string;
  original?: string | null;
  updated?: string | null;
  onCommentLine?: (payload: DiffLineComment) => void;
}) {
  const t = useT();
  const [mode, setMode] = useState<"unified" | "split">("unified");
  const [commentLineIdx, setCommentLineIdx] = useState<number | null>(null);
  const [commentText, setCommentText] = useState("");
  const ext = useMemo(() => path.split(".").pop()?.toLowerCase() ?? "", [path]);
  const lines = useMemo(() => computeDiffLines(original, updated), [original, updated]);
  const splitRows = useMemo(() => buildSideBySide(lines), [lines]);

  function submitComment(line: DiffLine) {
    const trimmed = commentText.trim();
    if (!trimmed || !onCommentLine) return;
    onCommentLine({
      path,
      lineNumber: line.newNum ?? line.oldNum ?? 1,
      lineText: line.texto,
      comment: trimmed,
    });
    setCommentText("");
    setCommentLineIdx(null);
  }

  return (
    <Box>
      <Group justify="space-between" mb="xs" wrap="nowrap">
        <Text size="xs" c="dimmed">
          {mode === "unified"
            ? onCommentLine
              ? t("Visualização unificada · Clique em uma linha para comentar e enviar ao agente")
              : t("Visualização unificada")
            : t("Visualização lado a lado")}
        </Text>
        <SegmentedControl
          size="xs"
          value={mode}
          onChange={(val) => setMode(val as "unified" | "split")}
          data={[
            { label: t("Unificado"), value: "unified" },
            { label: t("Lado a lado"), value: "split" },
          ]}
        />
      </Group>

      {mode === "unified" ? (
        <Box component="pre" className="chat-diff-code">
          {lines.map((line, index) => (
            <Fragment key={index}>
              <div
                className={`chat-diff-line chat-diff-line--${line.tipo}`}
                style={onCommentLine ? { cursor: "pointer" } : undefined}
                title={onCommentLine ? t("Clique para comentar nesta linha") : undefined}
                onClick={() => {
                  if (!onCommentLine) return;
                  setCommentLineIdx((cur) => (cur === index ? null : index));
                  setCommentText("");
                }}
              >
                <span className="chat-diff-gutter">{line.oldNum ?? ""}</span>
                <span className="chat-diff-gutter">{line.newNum ?? ""}</span>
                <span className="chat-diff-sign">
                  {line.tipo === "adicionada" ? "+" : line.tipo === "removida" ? "−" : " "}
                </span>
                <span className="chat-diff-text">{highlightLine(line.texto, ext)}</span>
              </div>
              {onCommentLine && commentLineIdx === index && (
                <Box
                  p="xs"
                  my={4}
                  mx={8}
                  style={{
                    background: "var(--mantine-color-body)",
                    border: "1px solid var(--mantine-color-default-border)",
                    borderRadius: 6,
                    fontFamily: "var(--mantine-font-family)",
                  }}
                >
                  <Group gap="xs" wrap="nowrap">
                    <TextInput
                      size="xs"
                      style={{ flex: 1 }}
                      autoFocus
                      placeholder={t("Escreva um comentário ou ajuste para o agente nesta linha...")}
                      value={commentText}
                      onChange={(e) => setCommentText(e.currentTarget.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" && !e.shiftKey) {
                          e.preventDefault();
                          submitComment(line);
                        } else if (e.key === "Escape") {
                          setCommentLineIdx(null);
                        }
                      }}
                    />
                    <Button size="xs" onClick={() => submitComment(line)} disabled={!commentText.trim()}>
                      {t("Enviar ao agente")}
                    </Button>
                    <Button size="xs" variant="subtle" color="gray" onClick={() => setCommentLineIdx(null)}>
                      {t("Cancelar")}
                    </Button>
                  </Group>
                </Box>
              )}
            </Fragment>
          ))}
        </Box>
      ) : (
        <Box className="chat-diff-split">
          <Box className="chat-diff-split__header">
            <span>{t("Antes")}</span>
            <span>{t("Depois")}</span>
          </Box>
          <Box component="pre" className="chat-diff-code chat-diff-code--split">
            {splitRows.map((row, index) => (
              <div key={index} className="chat-diff-split__row">
                <div className={`chat-diff-split__cell chat-diff-line--${row.left?.tipo ?? "vazia"}`}>
                  <span className="chat-diff-gutter">{row.left?.oldNum ?? ""}</span>
                  <span className="chat-diff-sign">{row.left?.tipo === "removida" ? "−" : " "}</span>
                  <span className="chat-diff-text">
                    {row.left ? highlightLine(row.left.texto, ext) : " "}
                  </span>
                </div>
                <div className={`chat-diff-split__cell chat-diff-line--${row.right?.tipo ?? "vazia"}`}>
                  <span className="chat-diff-gutter">{row.right?.newNum ?? ""}</span>
                  <span className="chat-diff-sign">{row.right?.tipo === "adicionada" ? "+" : " "}</span>
                  <span className="chat-diff-text">
                    {row.right ? highlightLine(row.right.texto, ext) : " "}
                  </span>
                </div>
              </div>
            ))}
          </Box>
        </Box>
      )}
    </Box>
  );
}
