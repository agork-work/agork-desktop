export type Trecho = { tipo: "texto"; texto: string } | { tipo: "link"; url: string; texto: string };

export function urlExternaSegura(value: string): boolean {
  try {
    const url = new URL(value);
    return (url.protocol === "http:" || url.protocol === "https:") && !!url.hostname && !url.username && !url.password;
  } catch { return false; }
}

function trimSentence(value: string): string {
  let end = value.length;
  const balance = (open: string, close: string) => [...value.slice(0, end)].reduce(
    (n, c) => n + (c === open ? 1 : c === close ? -1 : 0), 0);
  while (end > 0) {
    const last = value[end - 1];
    if (/[.,;:!?*'"”’]/u.test(last) || (last === ")" && balance("(", ")") < 0)
      || (last === "]" && balance("[", "]") < 0) || (last === "}" && balance("{", "}") < 0)) end--;
    else break;
  }
  return value.slice(0, end);
}

export function separarLinks(texto: string, streaming = false): Trecho[] {
  const result: Trecho[] = [];
  let plain = 0, i = 0;
  const add = (end: number, url: string, label: string) => {
    if (plain < i) result.push({ tipo: "texto", texto: texto.slice(plain, i) });
    result.push({ tipo: "link", url, texto: label });
    i = end; plain = end;
  };
  while (i < texto.length) {
    // Links Markdown, com parênteses balanceados no destino.
    if (texto[i] === "[") {
      const image = i > 0 && texto[i - 1] === "!";
      const labelEnd = texto.indexOf("](", i + 1);
      if (labelEnd >= 0 && !texto.slice(i, labelEnd).includes("\n")) {
        const start = labelEnd + 2;
        let j = start, depth = 1;
        while (j < texto.length && texto[j] !== "\n" && depth) {
          if (texto[j] === "(") depth++;
          if (texto[j] === ")") depth--;
          if (depth) j++;
        }
        if (!depth) {
          if (image) { i = j + 1; continue; }
          const url = texto.slice(start, j).trim().replace(/^<(.+)>$/, "$1");
          if (urlExternaSegura(url)) { add(j + 1, url, texto.slice(i + 1, labelEnd)); continue; }
        }
      }
    }
    // Código inline só é clicável quando contém exclusivamente o endereço.
    if (texto[i] === "`") {
      const end = texto.indexOf("`", i + 1);
      if (end >= 0) {
        const inner = texto.slice(i + 1, end);
        if (urlExternaSegura(inner) && /^https?:\/\/\S+$/i.test(inner)) {
          result.push({ tipo: "texto", texto: texto.slice(plain, i + 1) });
          i++; plain = i;
          add(end, inner, inner);
          plain = end; i = end + 1;
          continue;
        }
        i = end + 1; continue;
      }
    }
    const angle = texto[i] === "<" && /^<https?:\/\//i.test(texto.slice(i));
    const start = angle ? i + 1 : i;
    if (/^https?:\/\//i.test(texto.slice(start, start + 8))) {
      const raw = texto.slice(start).match(/^[^\s<>"`]+/u)?.[0] ?? "";
      if (streaming && start + raw.length === texto.length) { i = texto.length; continue; }
      const url = trimSentence(raw);
      if (urlExternaSegura(url)) {
        const end = start + url.length;
        if (angle && texto[end] === ">") add(end + 1, url, url);
        else add(end, url, url);
        continue;
      }
      i = start + Math.max(raw.length, 1); continue;
    }
    i++;
  }
  if (plain < texto.length) result.push({ tipo: "texto", texto: texto.slice(plain) });
  return result;
}

export function lerPullRequest(value: string): { host: string; owner: string; repo: string; numero: number } | null {
  if (!urlExternaSegura(value)) return null;
  const url = new URL(value);
  const match = url.pathname.match(/^\/([a-z\d_.-]+)\/([a-z\d_.-]+)\/pull\/([1-9]\d*)(?:\/.*)?$/i);
  if (!match) return null;
  const numero = Number(match[3]);
  if (!Number.isSafeInteger(numero)) return null;
  return { host: url.host.toLowerCase(), owner: match[1], repo: match[2], numero };
}

export function prsDaResposta(text: string): { url: string; owner: string; repo: string; numero: number }[] {
  const found = new Map<string, { url: string; owner: string; repo: string; numero: number }>();
  let fence = false;
  const prose = text.split("\n").filter((line) => {
    if (/^\s*```/.test(line)) { fence = !fence; return false; }
    return !fence;
  }).join("\n");
  for (const part of separarLinks(prose)) {
    if (part.tipo !== "link") continue;
    const pr = lerPullRequest(part.url);
    if (!pr) continue;
    const key = `${pr.host}/${pr.owner}/${pr.repo}#${pr.numero}`.toLowerCase();
    if (!found.has(key)) found.set(key, { url: `${new URL(part.url).origin}/${pr.owner}/${pr.repo}/pull/${pr.numero}`, owner: pr.owner, repo: pr.repo, numero: pr.numero });
  }
  return [...found.values()];
}

export function prsDeFerramenta(name: string, input: string | undefined, summary: string, output: string | undefined) {
  if (!output || (!/(?:^|[._:/-])create_pull_request$/i.test(name)
    && !/\bgh\s+pr\s+create\b/i.test(`${input ?? ""} ${summary}`))) return [];
  return prsDaResposta(output);
}

export function prsParaMensagem(text: string, saved?: { url: string; owner: string; repo: string; numero: number }[], projectHosts: string[] = []) {
  const allowed = (url: string) => {
    try { const host = new URL(url).hostname.toLowerCase(); return host === "github.com" || projectHosts.includes(host); }
    catch { return false; }
  };
  if (saved?.length) return saved.filter((pr) => allowed(pr.url));
  const prs = prsDaResposta(text).filter((pr) => allowed(pr.url));
  return prs.length === 1 ? prs : [];
}
