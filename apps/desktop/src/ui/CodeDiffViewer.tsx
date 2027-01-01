import { Fragment, useEffect, useMemo, useState, type ReactNode } from "react";
import { changedWordRanges, computeDiffLines, parseUnifiedPatch, type DiffLine } from "./diff-lines";
import type { SyntaxToken } from "./diff-syntax";
export { computeDiffLines, type DiffLine } from "./diff-lines";
import { Box, Button, Group, SegmentedControl, Text, TextInput } from "@mantine/core";
import { useT } from "./i18n";

export interface DiffLineComment {
  path: string;
  lineNumber: number;
  lineText: string;
  comment: string;
}

interface SideBySideRow {
  left?: DiffLine;
  right?: DiffLine;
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
  patch,
  embedded = false,
  inteiro = false,
  notas,
  onCommentLine,
}: {
  path: string;
  original?: string | null;
  updated?: string | null;
  patch?: string | null;
  embedded?: boolean;
  /** Sem altura máxima: quem contém o diff cuida da rolagem. */
  inteiro?: boolean;
  /** Conteúdo mostrado abaixo de uma linha do arquivo atual. */
  notas?: Map<number, ReactNode>;
  onCommentLine?: (payload: DiffLineComment) => void;
}) {
  const t = useT();
  const [mode, setMode] = useState<"unified" | "split">("unified");
  const [commentLineIdx, setCommentLineIdx] = useState<number | null>(null);
  const [commentText, setCommentText] = useState("");
  const lines = useMemo(() => patch != null ? parseUnifiedPatch(patch) : computeDiffLines(original, updated), [patch, original, updated]);
  const [syntax, setSyntax] = useState<{ lines: DiffLine[]; tokens: Map<DiffLine, SyntaxToken[]> } | null>(null);
  const [expandedContext, setExpandedContext] = useState<Set<number>>(() => new Set());
  const wordRanges = useMemo(() => changedWordRanges(lines), [lines]);
  useEffect(() => {
    let cancelled = false;
    if (lines.length > 2000 || lines.some(line => line.texto.length > 2000)) return;
    const oldLines = lines.filter(line => line.tipo !== "adicionada");
    const newLines = lines.filter(line => line.tipo !== "removida");
    void import("./diff-syntax").then(async ({ highlightDiffText }) => {
      const [before, after] = await Promise.all([
        highlightDiffText(path, oldLines.map(line => line.texto).join("\n")),
        highlightDiffText(path, newLines.map(line => line.texto).join("\n")),
      ]);
      if (cancelled || !before || !after) return;
      const tokens = new Map<DiffLine, SyntaxToken[]>();
      oldLines.forEach((line, i) => { if (line.tipo === "removida") tokens.set(line, before[i] ?? []); });
      newLines.forEach((line, i) => tokens.set(line, after[i] ?? []));
      setSyntax({ lines, tokens });
    }).catch(() => {});
    return () => { cancelled = true; };
  }, [lines, path]);
  function highlight(line: DiffLine): ReactNode {
    const tokens = syntax?.lines === lines ? syntax.tokens.get(line) : undefined;
    const range = wordRanges.get(line);
    if (!tokens?.length && !range) return line.texto || " ";
    let offset = 0;
    return (tokens?.length ? tokens : [{ content: line.texto }]).map((token, index) => {
      const start = offset, end = offset += token.content.length;
      const cuts = [start, end, ...(range ?? []).filter(pos => pos > start && pos < end)].sort((a, b) => a - b);
      return <span key={index} style={{
        color: token.light && token.dark ? "light-dark(" + token.light + ", " + token.dark + ")" : undefined,
      }}>{cuts.slice(0, -1).map((from, i) => {
        const to = cuts[i + 1], text = token.content.slice(from - start, to - start);
        return range && from >= range[0] && to <= range[1]
          ? <span key={i} className="chat-diff-word">{text}</span> : <Fragment key={i}>{text}</Fragment>;
      })}</span>;
    });
  }
  const folded = useMemo(() => {
    const groups = new Map<number, number>();
    for (let i = 0; i < lines.length;) {
      if (lines[i].tipo !== "igual") { i++; continue; }
      const start = i;
      while (i < lines.length && lines[i].tipo === "igual") i++;
      const keepStart = start === 0 ? 0 : 3;
      const keepEnd = i === lines.length ? 0 : 3;
      if (i - start > keepStart + keepEnd + 1) groups.set(start + keepStart, i - start - keepStart - keepEnd);
    }
    return groups;
  }, [lines]);
  // Nota numa linha que o diff não tem aparece no fim, para não sumir.
  const notasSoltas = useMemo(() => {
    if (!notas?.size) return [];
    const numeros = new Set(lines.map(line => line.newNum));
    return [...notas].filter(([numero]) => !numeros.has(numero));
  }, [notas, lines]);
  const splitRows = useMemo(() => buildSideBySide(lines), [lines]);

  const comNota = (start: number, count: number) => Boolean(notas?.size)
    && lines.slice(start, start + count).some(line => line.newNum !== undefined && notas!.has(line.newNum));

  function submitComment(line: DiffLine) {
    const trimmed = commentText.trim();
    const lineNumber = line.newNum ?? line.oldNum;
    if (!trimmed || !onCommentLine || lineNumber === undefined) return;
    onCommentLine({
      path,
      lineNumber,
      lineText: line.texto,
      comment: trimmed,
    });
    setCommentText("");
    setCommentLineIdx(null);
  }

  return (
    <Box>
      {!embedded && <Group justify="space-between" mb="xs" wrap="nowrap">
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
      </Group>}

      {mode === "unified" ? (
        <Box component="pre" className="chat-diff-code" style={embedded ? { height: "auto", maxHeight: inteiro ? "none" : 320 } : undefined}>
          {lines.map((line, index) => {
            for (const [start, count] of folded) {
              if (!expandedContext.has(start) && index >= start && index < start + count && !comNota(start, count)) {
                return index === start ? <button key={index} type="button" className="chat-diff-fold"
                  onClick={() => setExpandedContext(current => new Set(current).add(start))}>
                  {t("Mostrar {count} linhas", { count })}
                </button> : null;
              }
            }
            return <Fragment key={index}>
              <div
                className={`chat-diff-line chat-diff-line--${line.tipo}`}
                role={onCommentLine && (line.newNum ?? line.oldNum) !== undefined ? "button" : undefined}
                tabIndex={onCommentLine && (line.newNum ?? line.oldNum) !== undefined ? 0 : undefined}
                style={onCommentLine && (line.newNum ?? line.oldNum) !== undefined ? { cursor: "pointer" } : undefined}
                title={onCommentLine && (line.newNum ?? line.oldNum) !== undefined ? t("Clique para comentar nesta linha") : undefined}
                onKeyDown={(event) => {
                  if (onCommentLine && (line.newNum ?? line.oldNum) !== undefined && (event.key === "Enter" || event.key === " ")) {
                    event.preventDefault();
                    setCommentLineIdx(cur => cur === index ? null : index);
                    setCommentText("");
                  }
                }}
                onClick={() => {
                  if (!onCommentLine || (line.newNum ?? line.oldNum) === undefined) return;
                  setCommentLineIdx((cur) => (cur === index ? null : index));
                  setCommentText("");
                }}
              >
                <span className="chat-diff-gutter">{line.oldNum ?? ""}</span>
                <span className="chat-diff-gutter">{line.newNum ?? ""}</span>
                <span className="chat-diff-sign">
                  {line.tipo === "adicionada" ? "+" : line.tipo === "removida" ? "−" : " "}
                </span>
                <span className="chat-diff-text">{highlight(line)}</span>
              </div>
              {line.newNum !== undefined && notas?.get(line.newNum)}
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
            </Fragment>;
          })}
          {notasSoltas.map(([numero, nota]) => <Fragment key={`nota-${numero}`}>
            <div className="chat-diff-line"><span className="chat-diff-gutter" /><span className="chat-diff-gutter">{numero}</span></div>
            {nota}
          </Fragment>)}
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
                    {row.left ? highlight(row.left) : " "}
                  </span>
                </div>
                <div className={`chat-diff-split__cell chat-diff-line--${row.right?.tipo ?? "vazia"}`}>
                  <span className="chat-diff-gutter">{row.right?.newNum ?? ""}</span>
                  <span className="chat-diff-sign">{row.right?.tipo === "adicionada" ? "+" : " "}</span>
                  <span className="chat-diff-text">
                    {row.right ? highlight(row.right) : " "}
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
