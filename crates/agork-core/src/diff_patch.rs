//! Geração de diff unificado de linhas (Myers/LCS), contagem real de adições/remoções e proteção
//! de arquivos `.env` e patches grandes (#141).

use crate::runner::{FileEdit, FileEditKind};

/// Limite máximo de bytes de um patch armazenado por edição (200 KB).
pub const MAX_PATCH_BYTES: usize = 200 * 1024;

/// Operação de linha produzida pela comparação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineOp<'a> {
    Equal(&'a str),
    Delete(&'a str),
    Insert(&'a str),
}

fn split_lines_normalized(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    if text.ends_with('\n') {
        lines.pop();
    }
    lines
}

fn is_env_file(path: &str) -> bool {
    let file_name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase();
    file_name == ".env"
        || (file_name.starts_with(".env.")
            && !matches!(
                file_name.as_str(),
                ".env.example" | ".env.sample" | ".env.template"
            ))
}

/// Mascara os valores de variáveis em linhas de `.env`, preservando apenas o nome da chave.
pub fn mask_env_content(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let ends_nl = text.ends_with('\n');
    let lines = split_lines_normalized(text);
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            out.push(line.to_string());
            continue;
        }
        let body = trimmed.strip_prefix("export ").unwrap_or(trimmed);
        if let Some((key, val)) = body.split_once('=') {
            let key_trimmed = key.trim();
            if !key_trimmed.is_empty()
                && key_trimmed
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                let prefix_ws = &line[..line.len() - trimmed.len()];
                let export_prefix = if trimmed.starts_with("export ") {
                    "export "
                } else {
                    ""
                };
                if val.trim().is_empty() {
                    out.push(format!("{prefix_ws}{export_prefix}{key_trimmed}="));
                } else {
                    out.push(format!("{prefix_ws}{export_prefix}{key_trimmed}=***"));
                }
                continue;
            }
        }
        out.push(line.to_string());
    }
    let mut joined = out.join("\n");
    if ends_nl {
        joined.push('\n');
    }
    joined
}

/// Computa as operações de diff linha a linha preservando prefixo/sufixo comuns e usando Myers/LCS
/// na região central alterada.
pub fn diff_lines<'a>(old_text: &'a str, new_text: &'a str) -> Vec<LineOp<'a>> {
    let old_lines = split_lines_normalized(old_text);
    let new_lines = split_lines_normalized(new_text);

    let mut prefix = 0;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }

    let mut suffix = 0;
    while prefix + suffix < old_lines.len()
        && prefix + suffix < new_lines.len()
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let mut ops = Vec::with_capacity(old_lines.len() + new_lines.len());
    for &line in &old_lines[..prefix] {
        ops.push(LineOp::Equal(line));
    }

    let mid_old = &old_lines[prefix..old_lines.len() - suffix];
    let mid_new = &new_lines[prefix..new_lines.len() - suffix];

    if mid_old.is_empty() {
        for &line in mid_new {
            ops.push(LineOp::Insert(line));
        }
    } else if mid_new.is_empty() {
        for &line in mid_old {
            ops.push(LineOp::Delete(line));
        }
    } else {
        myers_diff(mid_old, mid_new, &mut ops);
    }

    for &line in &old_lines[old_lines.len() - suffix..] {
        ops.push(LineOp::Equal(line));
    }
    ops
}

/// Algoritmo de Myers O((N+M)D) com limite de segurança para arquivos gigantescos.
fn myers_diff<'a>(a: &[&'a str], b: &[&'a str], out: &mut Vec<LineOp<'a>>) {
    let n = a.len();
    let m = b.len();
    let max_d = n + m;
    // Se a janela central for extrema (> 8.000 linhas alteradas), evita explosão quadrática.
    if max_d > 8_000 {
        for &line in a {
            out.push(LineOp::Delete(line));
        }
        for &line in b {
            out.push(LineOp::Insert(line));
        }
        return;
    }

    let offset = max_d as isize;
    let size = 2 * max_d + 1;
    let mut v = vec![0usize; size];
    let mut trace: Vec<Vec<usize>> = Vec::new();

    let mut found_d = max_d;
    'outer: for d in 0..=max_d {
        trace.push(v.clone());
        let d_isize = d as isize;
        let mut k = -d_isize;
        while k <= d_isize {
            let idx = (k + offset) as usize;
            let mut x = if k == -d_isize
                || (k != d_isize && v[(k - 1 + offset) as usize] < v[(k + 1 + offset) as usize])
            {
                v[(k + 1 + offset) as usize]
            } else {
                v[(k - 1 + offset) as usize] + 1
            };
            let mut y = (x as isize - k) as usize;
            while x < n && y < m && a[x] == b[y] {
                x += 1;
                y += 1;
            }
            v[idx] = x;
            if x >= n && y >= m {
                found_d = d;
                break 'outer;
            }
            k += 2;
        }
    }

    let mut edits = Vec::with_capacity(n + m);
    let mut x = n;
    let mut y = m;
    for d in (1..=found_d).rev() {
        let prev_v = &trace[d];
        let k = x as isize - y as isize;
        let d_isize = d as isize;
        let prev_k = if k == -d_isize
            || (k != d_isize
                && prev_v[(k - 1 + offset) as usize] < prev_v[(k + 1 + offset) as usize])
        {
            k + 1
        } else {
            k - 1
        };
        let prev_x = prev_v[(prev_k + offset) as usize];
        let prev_y = (prev_x as isize - prev_k) as usize;

        while x > prev_x && y > prev_y {
            x -= 1;
            y -= 1;
            edits.push(LineOp::Equal(a[x]));
        }
        if x == prev_x {
            y -= 1;
            edits.push(LineOp::Insert(b[y]));
        } else {
            x -= 1;
            edits.push(LineOp::Delete(a[x]));
        }
    }
    while x > 0 && y > 0 {
        x -= 1;
        y -= 1;
        edits.push(LineOp::Equal(a[x]));
    }
    edits.reverse();
    out.extend(edits);
}

/// Conta o número real de linhas adicionadas e removidas entre `old_text` e `new_text`.
pub fn count_line_changes(old_text: &str, new_text: &str) -> (usize, usize) {
    let ops = diff_lines(old_text, new_text);
    let mut additions = 0usize;
    let mut deletions = 0usize;
    for op in ops {
        match op {
            LineOp::Insert(_) => additions += 1,
            LineOp::Delete(_) => deletions += 1,
            LineOp::Equal(_) => {}
        }
    }
    (additions, deletions)
}

/// Indica se a diferença entre dois textos é composta apenas por espaços em branco ou fim de linha (CRLF).
pub fn is_whitespace_only_change(old_text: &str, new_text: &str) -> bool {
    if old_text == new_text {
        return false;
    }
    let norm = |s: &str| -> Vec<String> {
        split_lines_normalized(s)
            .into_iter()
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|l| !l.is_empty())
            .collect()
    };
    norm(old_text) == norm(new_text)
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Gera um patch unificado com `context` linhas ao redor de cada hunk alterado.
/// Para arquivos `.env`, mascara os valores das variáveis antes de gerar o patch.
/// `start_line_override`: quando só temos um trecho isolado sem números reais de linha (`None` esconde números inventados usando cabeçalho `@@ -0,0 +0,0 @@` com marcador `[fragment]` ou linha real localizada).
pub fn build_unified_patch(
    path: &str,
    old_raw: &str,
    new_raw: &str,
    context: usize,
) -> (usize, usize, Option<String>) {
    let normalized_path = path.replace('\\', "/");
    let (old_cow, new_cow) = if is_env_file(&normalized_path) {
        (mask_env_content(old_raw), mask_env_content(new_raw))
    } else {
        (old_raw.to_string(), new_raw.to_string())
    };

    let ops = diff_lines(&old_cow, &new_cow);
    let mut additions = 0usize;
    let mut deletions = 0usize;
    for op in &ops {
        match op {
            LineOp::Insert(_) => additions += 1,
            LineOp::Delete(_) => deletions += 1,
            LineOp::Equal(_) => {}
        }
    }

    if additions == 0 && deletions == 0 {
        if old_raw != new_raw {
            return (
                0,
                0,
                Some(format!(
                    "--- a/{normalized_path}\n+++ b/{normalized_path}\n@@ whitespace-only @@\n"
                )),
            );
        }
        return (0, 0, None);
    }

    // Identifica índices das operações que mudaram.
    let changed_indices: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter_map(|(i, op)| (!matches!(op, LineOp::Equal(_))).then_some(i))
        .collect();
    if changed_indices.is_empty() {
        return (additions, deletions, None);
    }

    // Agrupa operações alteradas em janelas com `context` linhas antes e depois.
    let mut hunks: Vec<(usize, usize)> = Vec::new();
    for idx in changed_indices {
        let start = idx.saturating_sub(context);
        let end = (idx + context + 1).min(ops.len());
        if let Some(last) = hunks.last_mut() {
            if start <= last.1 {
                last.1 = last.1.max(end);
                continue;
            }
        }
        hunks.push((start, end));
    }

    // Calcula números de linha acumulados (1-based) antes de cada operação.
    let mut line_coords = Vec::with_capacity(ops.len() + 1);
    let (mut old_ln, mut new_ln) = (1usize, 1usize);
    for op in &ops {
        line_coords.push((old_ln, new_ln));
        match op {
            LineOp::Equal(_) => {
                old_ln += 1;
                new_ln += 1;
            }
            LineOp::Delete(_) => old_ln += 1,
            LineOp::Insert(_) => new_ln += 1,
        }
    }
    line_coords.push((old_ln, new_ln));

    let mut patch = format!("--- a/{normalized_path}\n+++ b/{normalized_path}\n");
    for (start, end) in hunks {
        let (old_start, new_start) = line_coords[start];
        let mut old_count = 0usize;
        let mut new_count = 0usize;
        for op in &ops[start..end] {
            match op {
                LineOp::Equal(_) => {
                    old_count += 1;
                    new_count += 1;
                }
                LineOp::Delete(_) => old_count += 1,
                LineOp::Insert(_) => new_count += 1,
            }
        }
        let eff_old_start = if old_count == 0 {
            old_start.saturating_sub(1)
        } else {
            old_start
        };
        let eff_new_start = if new_count == 0 {
            new_start.saturating_sub(1)
        } else {
            new_start
        };
        patch.push_str(&format!(
            "@@ -{eff_old_start},{old_count} +{eff_new_start},{new_count} @@\n"
        ));
        for op in &ops[start..end] {
            match op {
                LineOp::Equal(line) => {
                    patch.push(' ');
                    patch.push_str(line);
                    patch.push('\n');
                }
                LineOp::Delete(line) => {
                    patch.push('-');
                    patch.push_str(line);
                    patch.push('\n');
                }
                LineOp::Insert(line) => {
                    patch.push('+');
                    patch.push_str(line);
                    patch.push('\n');
                }
            }
        }
        if patch.len() > MAX_PATCH_BYTES {
            let truncated = truncate_utf8_bytes(&patch, MAX_PATCH_BYTES);
            let clean_end = truncated.rfind('\n').map_or(truncated.len(), |pos| pos + 1);
            let mut cut = truncated[..clean_end].to_string();
            cut.push_str("... [patch truncado em 200 KB]\n");
            return (additions, deletions, Some(cut));
        }
    }

    (additions, deletions, Some(patch))
}

/// Constrói um `FileEdit` completo a partir do estado anterior (`None` se criado) e novo (`None` se excluído).
pub fn build_file_edit(path: &str, before: Option<&str>, after: Option<&str>) -> Option<FileEdit> {
    if before == after {
        return None;
    }
    let normalized_path = path.replace('\\', "/");
    let kind = match (before, after) {
        (None, Some(_)) => FileEditKind::Created,
        (Some(_), None) => FileEditKind::Deleted,
        (Some(_), Some(_)) => FileEditKind::Modified,
        (None, None) => return None,
    };
    let (additions, deletions, patch) = build_unified_patch(
        &normalized_path,
        before.unwrap_or(""),
        after.unwrap_or(""),
        3,
    );
    Some(FileEdit {
        path: normalized_path,
        kind,
        additions: Some(additions),
        deletions: Some(deletions),
        patch,
    })
}

/// Constrói um patch de fragmento quando só temos `old_snippet` e `new_snippet` (ex.: `Edit` do Claude Code),
/// tentando localizar `new_snippet` uma única vez em `file_after` para obter números de linha reais.
/// Se não puder determinar a linha exata com unicidade, marca o cabeçalho com `@@ fragment @@` para a UI
/// ocultar os números de linha em vez de inventá-los (#141).
pub fn build_snippet_edit(
    path: &str,
    old_snippet: &str,
    new_snippet: &str,
    file_after: Option<&str>,
) -> FileEdit {
    let normalized_path = path.replace('\\', "/");
    if let Some(full_after) = file_after {
        if !new_snippet.is_empty() {
            let matches: Vec<usize> = full_after
                .match_indices(new_snippet)
                .map(|(idx, _)| idx)
                .collect();
            if matches.len() == 1 {
                let pos = matches[0];
                let mut reconstructed_before =
                    String::with_capacity(full_after.len() - new_snippet.len() + old_snippet.len());
                reconstructed_before.push_str(&full_after[..pos]);
                reconstructed_before.push_str(old_snippet);
                reconstructed_before.push_str(&full_after[pos + new_snippet.len()..]);
                if let Some(edit) = build_file_edit(
                    &normalized_path,
                    Some(&reconstructed_before),
                    Some(full_after),
                ) {
                    return edit;
                }
            }
        }
    }

    let (old_cow, new_cow) = if is_env_file(&normalized_path) {
        (mask_env_content(old_snippet), mask_env_content(new_snippet))
    } else {
        (old_snippet.to_string(), new_snippet.to_string())
    };
    let ops = diff_lines(&old_cow, &new_cow);
    let mut additions = 0usize;
    let mut deletions = 0usize;
    let mut patch = format!("--- a/{normalized_path}\n+++ b/{normalized_path}\n@@ fragment @@\n");
    for op in ops {
        match op {
            LineOp::Equal(line) => {
                patch.push(' ');
                patch.push_str(line);
                patch.push('\n');
            }
            LineOp::Delete(line) => {
                deletions += 1;
                patch.push('-');
                patch.push_str(line);
                patch.push('\n');
            }
            LineOp::Insert(line) => {
                additions += 1;
                patch.push('+');
                patch.push_str(line);
                patch.push('\n');
            }
        }
    }
    if patch.len() > MAX_PATCH_BYTES {
        let truncated = truncate_utf8_bytes(&patch, MAX_PATCH_BYTES);
        let clean_end = truncated.rfind('\n').map_or(truncated.len(), |pos| pos + 1);
        patch = format!(
            "{}... [patch truncado em 200 KB]\n",
            &truncated[..clean_end]
        );
    }
    FileEdit {
        path: normalized_path,
        kind: FileEditKind::Modified,
        additions: Some(additions),
        deletions: Some(deletions),
        patch: Some(patch),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duas_mudancas_distantes_em_arquivo_de_200_linhas_contam_2_e_2() {
        let original: String = (1..=200).map(|i| format!("linha {i}\n")).collect();
        let mut linhas: Vec<String> = (1..=200).map(|i| format!("linha {i}")).collect();
        linhas[4] = "linha 5 alterada".to_string();
        linhas[189] = "linha 190 alterada".to_string();
        let atualizado = format!("{}\n", linhas.join("\n"));

        let (add, del, patch) = build_unified_patch("src/app.ts", &original, &atualizado, 3);
        assert_eq!(add, 2);
        assert_eq!(del, 2);
        let patch = patch.expect("gera patch");
        assert!(patch.contains("-linha 5\n+linha 5 alterada\n"));
        assert!(patch.contains("-linha 190\n+linha 190 alterada\n"));
        // Dois hunks separados em vez do arquivo inteiro.
        assert_eq!(patch.matches("@@ -").count(), 2);
    }

    #[test]
    fn criacao_exclusao_crlf_e_sem_quebra_no_fim() {
        let criado = build_file_edit("novo.txt", None, Some("a\nb")).expect("criado");
        assert_eq!(criado.kind, FileEditKind::Created);
        assert_eq!(criado.additions, Some(2));
        assert_eq!(criado.deletions, Some(0));

        let excluido = build_file_edit("velho.txt", Some("x\ny\nz\n"), None).expect("excluído");
        assert_eq!(excluido.kind, FileEditKind::Deleted);
        assert_eq!(excluido.additions, Some(0));
        assert_eq!(excluido.deletions, Some(3));

        // CRLF para LF apenas: zero linhas de conteúdo adicionadas/removidas e marcador whitespace-only.
        let (add, del, patch) = build_unified_patch("win.txt", "a\r\nb\r\n", "a\nb\n", 3);
        assert_eq!(add, 0);
        assert_eq!(del, 0);
        assert!(patch.unwrap_or_default().contains("whitespace-only"));
    }

    #[test]
    fn arquivo_env_mascara_valores_e_preserva_nomes() {
        let antes = "API_URL=https://api.agork.dev\nSECRET_KEY=super-secret-123\n";
        let depois = "API_URL=https://api.agork.dev\nSECRET_KEY=novo-segredo-456\nDB_PASS=9999\n";
        let (_, _, patch) = build_unified_patch(".env.production", antes, depois, 3);
        let patch = patch.expect("patch .env");
        assert!(patch.contains("SECRET_KEY=***"));
        assert!(patch.contains("+DB_PASS=***"));
        assert!(!patch.contains("super-secret-123"));
        assert!(!patch.contains("novo-segredo-456"));
        assert!(!patch.contains("9999"));
    }

    #[test]
    fn corta_patch_acima_de_200_kb_respeitando_utf8() {
        let linha_longa = format!("ação-{}\n", "áéíóú".repeat(80));
        let grande = linha_longa.repeat(1200);
        let (_, _, patch) = build_unified_patch("grande.txt", "", &grande, 3);
        let patch = patch.expect("patch grande");
        assert!(patch.contains("[patch truncado em 200 KB]"));
        assert!(patch.len() <= MAX_PATCH_BYTES + 128);
    }
}
