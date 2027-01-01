const RICH_HTML_TAG_RE = /<(?:ol|ul|li|h[1-6]|strong|b|em|i|pre|code|blockquote|a)\b/i;

export function hasRichHtmlFormatting(html: string): boolean {
  return RICH_HTML_TAG_RE.test(html);
}

export function hasMarkdownSyntax(text: string): boolean {
  return (
    text.includes("`") ||
    /(?:^|\n)\s*(?:#{1,6}\s+|>\s?|[-*+]\s+|\d+\.\s+)/.test(text) ||
    /\*\*[^*\n]+\*\*/.test(text) ||
    /(?:^|[^\w*])\*[^*\n]+\*(?:$|[^\w*])/.test(text)
  );
}

function normalizeInlineWhitespace(text: string): string {
  return text.replace(/\u00a0/g, " ").replace(/[ \t]+\n/g, "\n").replace(/\n[ \t]+/g, "\n");
}

function renderInlineChildren(node: Node): string {
  let out = "";
  for (const child of Array.from(node.childNodes)) {
    out += convertNode(child, 0);
  }
  return out;
}

function renderList(listEl: HTMLElement, depth: number): string {
  const ordered = listEl.tagName === "OL";
  const startAttr = Number.parseInt(listEl.getAttribute("start") ?? "1", 10);
  let index = Number.isFinite(startAttr) && startAttr > 0 ? startAttr : 1;
  const indent = "  ".repeat(depth);
  const lines: string[] = [];

  for (const child of Array.from(listEl.children)) {
    if (child.tagName === "OL" || child.tagName === "UL") {
      const nested = renderList(child as HTMLElement, depth + 1);
      if (nested) lines.push(nested);
      continue;
    }
    if (child.tagName !== "LI") continue;

    const inlineParts: string[] = [];
    const nestedParts: string[] = [];
    for (const liChild of Array.from(child.childNodes)) {
      if (liChild instanceof HTMLElement && (liChild.tagName === "OL" || liChild.tagName === "UL")) {
        const nested = renderList(liChild, depth + 1);
        if (nested) nestedParts.push(nested);
      } else {
        inlineParts.push(convertNode(liChild, depth));
      }
    }

    const marker = ordered ? `${index}. ` : "- ";
    index += 1;
    const body = inlineParts
      .join("")
      .replace(/^\n+|\n+$/g, "")
      .replace(/\n+/g, `\n${indent}  `);
    lines.push(`${indent}${marker}${body}`.trimEnd());
    for (const nested of nestedParts) {
      lines.push(nested);
    }
  }

  return lines.join("\n");
}

function convertNode(node: Node, listDepth: number): string {
  if (node.nodeType === Node.TEXT_NODE) {
    return normalizeInlineWhitespace(node.textContent ?? "");
  }
  if (!(node instanceof HTMLElement)) return "";

  const tag = node.tagName;
  if (tag === "SCRIPT" || tag === "STYLE" || tag === "META" || tag === "LINK") {
    return "";
  }
  if (tag === "BR") return "\n";
  if (tag === "HR") return "\n---\n";

  if (tag === "PRE") {
    const codeText = (node.textContent ?? "").replace(/\u00a0/g, " ").replace(/^\n+|\n+$/g, "");
    return `\n\`\`\`\n${codeText}\n\`\`\`\n`;
  }
  if (tag === "CODE") {
    const text = (node.textContent ?? "").replace(/\u00a0/g, " ");
    return text.includes("\n") ? `\n\`\`\`\n${text}\n\`\`\`\n` : `\`${text}\``;
  }

  if (tag === "STRONG" || tag === "B") {
    const inner = renderInlineChildren(node).trim();
    return inner ? `**${inner}**` : "";
  }
  if (tag === "EM" || tag === "I") {
    const inner = renderInlineChildren(node).trim();
    return inner ? `*${inner}*` : "";
  }
  if (tag === "A") {
    const inner = renderInlineChildren(node).trim();
    const href = node.getAttribute("href")?.trim();
    if (!inner) return "";
    return href && !href.startsWith("javascript:") ? `[${inner}](${href})` : inner;
  }

  if (/^H[1-6]$/.test(tag)) {
    const level = Number.parseInt(tag.slice(1), 10);
    const inner = renderInlineChildren(node).trim();
    return inner ? `\n${"#".repeat(level)} ${inner}\n` : "";
  }

  if (tag === "BLOCKQUOTE") {
    const inner = renderInlineChildren(node).trim();
    if (!inner) return "";
    const quoted = inner
      .split("\n")
      .map((line) => `> ${line}`)
      .join("\n");
    return `\n${quoted}\n`;
  }

  if (tag === "OL" || tag === "UL") {
    const rendered = renderList(node, listDepth);
    return rendered ? `\n${rendered}\n` : "";
  }

  const inner = renderInlineChildren(node);
  if (tag === "P" || tag === "DIV" || tag === "SECTION" || tag === "ARTICLE" || tag === "TR") {
    const trimmed = inner.replace(/^\n+|\n+$/g, "");
    return trimmed ? `${trimmed}\n` : "";
  }
  return inner;
}

export function htmlToMarkdown(html: string): string {
  const parser = new DOMParser();
  const doc = parser.parseFromString(html, "text/html");
  const raw = convertNode(doc.body, 0);
  return raw
    .replace(/\r\n?/g, "\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}
