import { Box } from "@mantine/core";
import { useState } from "react";
import type { DiffLineComment } from "./CodeDiffViewer";
import type { FileEditItem, ToolActivityItem } from "./chat-types";
import { categoriaDaFerramenta, ehAlteracaoDeArquivo, ehComandoDeExploracao } from "./ferramentas";
import { LinhaDeFerramenta, ToolActivityCard } from "./ToolActivityCard";
import { LinhaDeEdicao } from "./LinhaDeEdicao";

export function ehExploracao(tool: ToolActivityItem): boolean {
  if (tool.status === "failed" || tool.status === "interrupted") return false;
  const category = categoriaDaFerramenta(tool.name);
  return ["ler", "buscar", "listar"].includes(category)
    || (category === "comando" && ehComandoDeExploracao(tool.input ?? tool.summary));
}

type Entry = { kind: "explore"; tools: ToolActivityItem[] }
  | { kind: "edit"; tools: ToolActivityItem[]; edits: FileEditItem[] }
  | { kind: "tool"; tool: ToolActivityItem };

export function separarAtividades(tools: ToolActivityItem[]): Entry[] {
  const out: Entry[] = [];
  for (const tool of tools) {
    const last = out.at(-1);
    if (ehExploracao(tool)) {
      if (last?.kind === "explore") last.tools.push(tool);
      else out.push({ kind: "explore", tools: [tool] });
    } else if (tool.edits?.length && ehAlteracaoDeArquivo(tool.name)) {
      for (const edit of tool.edits) {
        const previous = out.at(-1);
        if (previous?.kind === "edit" && previous.edits[0].path === edit.path
          && previous.tools.every(t => t.status === "completed") && tool.status === "completed") {
          previous.edits.push(edit);
          if (!previous.tools.includes(tool)) previous.tools.push(tool);
        } else out.push({ kind: "edit", tools: [tool], edits: [edit] });
      }
    } else out.push({ kind: "tool", tool });
  }
  return out;
}

function LinhaIndividual({ tool, projectRoot, t }: {
  tool: ToolActivityItem; projectRoot?: string; t: (key: string, vars?: Record<string, string | number>) => string;
}) {
  const [open, setOpen] = useState(false);
  return <LinhaDeFerramenta tool={tool} projectRoot={projectRoot} isExpanded={open} onToggle={() => setOpen(!open)}
    hasTopBorder={false} now={Date.now()} t={t} />;
}

export function ToolActivitySequence({ tools, projectRoot, t, onCommentLine }: {
  tools: ToolActivityItem[]; projectRoot?: string;
  t: (key: string, vars?: Record<string, string | number>) => string;
  onCommentLine?: (payload: DiffLineComment) => void;
}) {
  return <Box mt="xs">{separarAtividades(tools).map((entry, index) => {
    if (entry.kind === "explore") return <ToolActivityCard key={index} tools={entry.tools} projectRoot={projectRoot} hideHeaderTimer t={t} />;
    if (entry.kind === "edit") return <LinhaDeEdicao key={index} edits={entry.edits} tools={entry.tools} projectRoot={projectRoot} onCommentLine={onCommentLine} />;
    return <LinhaIndividual key={entry.tool.callId || index} tool={entry.tool} projectRoot={projectRoot} t={t} />;
  })}</Box>;
}
