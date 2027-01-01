import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Alert, Button, Checkbox, Group, NumberInput, Paper, Select, Stack, Switch, Text, Textarea, TextInput } from "@mantine/core";
import { useConfirmar } from "./Confirmacao";
import { useT } from "./i18n";
import { loadQualityPreferences, saveQualityPreferences, type QualityPreferences } from "../api/quality-gate";

type Rule = { id: string; name: string; command: string; commandWindows?: string | null; kind: string;
  when: string; required: boolean; paths?: string[] | null; workingDir?: string | null; timeoutSeconds?: number | null };
type Rules = { version: number; autoFix: { enabled: boolean; maxAttempts: number }; checks: Rule[] };
type Editor = { raw: string | null; error: string | null; warnings: string[]; snapshot: string; canSave: boolean; repositories: string[]; suggested: Rules };

function diffText(before: string, after: string) {
  const a = before.split("\n"), b = after.split("\n");
  let start = 0, end = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start++;
  while (end < a.length - start && end < b.length - start && a[a.length - end - 1] === b[b.length - end - 1]) end++;
  return ["--- agork.quality.json", "+++ agork.quality.json",
    ...a.slice(start, a.length - end).map(s => `- ${s}`),
    ...b.slice(start, b.length - end).map(s => `+ ${s}`)].join("\n");
}

export function QualitySettings({ projectRoot, onSuggest }: { projectRoot: string; onSuggest: () => void }) {
  const t = useT(), confirmar = useConfirmar();
  const [editor, setEditor] = useState<Editor | null>(null);
  const [prefs, setPrefs] = useState<QualityPreferences | null>(null);
  const [raw, setRaw] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [advanced, setAdvanced] = useState(false);
  const [repo, setRepo] = useState(".");
  const [saving, setSaving] = useState(false);
  useEffect(() => {
    let live = true;
    setEditor(null); setPrefs(null); setError(null); setAdvanced(false);
    void Promise.all([
      invoke<Editor>("quality_rules_editor", { projectRootPath: projectRoot, repoPath: repo }),
      loadQualityPreferences(projectRoot),
    ]).then(([e, p]) => {
      if (!live) return;
      if (repo === "." && e.repositories.length && !e.repositories.includes(".")) {
        setRepo(e.repositories[0]); return;
      }
      setEditor(e); setPrefs(p); setRaw(e.raw ?? JSON.stringify(e.suggested, null, 2));
      if (e.error) setAdvanced(true);
    }).catch(e => { if (live) setError(String(e?.message ?? e)); });
    return () => { live = false; };
  }, [projectRoot, repo]);
  let rules: Rules | null = null;
  try {
    const parsed = JSON.parse(raw) as Rules;
    if (Array.isArray(parsed.checks) && parsed.autoFix && typeof parsed.autoFix === "object") rules = parsed;
  } catch { /* O editor de texto permite recuperar JSON inválido. */ }
  const update = (next: Rules) => setRaw(JSON.stringify(next, null, 2));
  const updateRule = (i: number, patch: Partial<Rule>) => {
    if (rules) update({ ...rules, checks: rules.checks.map((c, index) => index === i ? { ...c, ...patch } : c) });
  };
  const savePrefs = async (patch: Partial<QualityPreferences>) => {
    if (!prefs) return;
    const next = { ...prefs, ...patch };
    try { await saveQualityPreferences(projectRoot, next); setPrefs(next); }
    catch (e) { setError(String((e as { message?: string })?.message ?? e)); }
  };
  const save = async () => {
    if (!editor || !editor.canSave) return;
    if (!(await confirmar({ titulo: t("Revisar regras do Quality Gate"), texto: diffText(editor.raw ?? "", raw), acao: t("Salvar no repositório") }))) return;
    setSaving(true); setError(null);
    try {
      await invoke("save_quality_rules", { projectRootPath: projectRoot, repoPath: repo, raw, expectedSnapshot: editor.snapshot });
      const next = await invoke<Editor>("quality_rules_editor", { projectRootPath: projectRoot, repoPath: repo });
      setEditor(next); setRaw(next.raw ?? "");
    } catch (e) { setError(String((e as { message?: string })?.message ?? e)); }
    finally { setSaving(false); }
  };
  const add = () => {
    if (!rules) return;
    let n = rules.checks.length + 1;
    while (rules.checks.some(c => c.id === `check-${n}`)) n++;
    update({ ...rules, checks: [...rules.checks, { id: `check-${n}`, name: t("Nova verificação"), command: "", kind: "custom", when: "delivery", required: true, workingDir: "." }] });
  };
  return <Paper p="md" withBorder radius="md">
    <Stack gap="sm">
      <Text fw={600}>Quality Gate</Text>
      {error && <Alert color="red">{error}</Alert>}
      {editor && prefs && <>
        <Switch label={t("Verificar depois de cada entrega")} checked={prefs.autoEnabled ?? true}
          onChange={e => void savePrefs({ autoEnabled: e.currentTarget.checked })} />
        <Switch label={t("Corrigir falhas automaticamente")} checked={prefs.autoFixEnabled ?? rules?.autoFix.enabled ?? true}
          onChange={e => void savePrefs({ autoFixEnabled: e.currentTarget.checked })} />
        <NumberInput label={t("Tentativas")} min={0} max={5} value={prefs.maxFixAttempts ?? rules?.autoFix.maxAttempts ?? 2}
          onChange={v => { if (typeof v === "number") void savePrefs({ maxFixAttempts: v }); }} />
        {editor.repositories.length > 1 && <Select label={t("Repositório")} value={repo}
          data={editor.repositories.map(r => ({ value: r, label: r }))} onChange={v => { if (v) {
            if (raw !== (editor.raw ?? JSON.stringify(editor.suggested, null, 2))) {
              void confirmar({ titulo: t("Descartar alterações?"), texto: t("As alterações não salvas serão descartadas."), acao: t("Descartar") })
                .then(ok => { if (ok) setRepo(v); });
            } else setRepo(v);
          } }} />}
        <Text size="xs" c="dimmed">{t(editor.raw === null ? "Origem: detectado automaticamente" : "Origem: regras do repositório")}</Text>
        {editor.error && <Alert color="red">{editor.error}</Alert>}
        {editor.warnings.map((w, i) => <Alert key={i} color="yellow">{w}</Alert>)}
        {advanced || !rules ? <Textarea label="agork.quality.json" value={raw} onChange={e => setRaw(e.currentTarget.value)} autosize minRows={8} />
          : rules.checks.map((c, i) => <Paper key={c.id} withBorder p="sm">
            <Stack gap="xs">
              <TextInput label={t("Nome")} value={c.name} onChange={e => updateRule(i, { name: e.currentTarget.value })} />
              <TextInput label={t("Command")} value={c.command} onChange={e => updateRule(i, { command: e.currentTarget.value })} />
              <TextInput label={t("Tipo")} value={c.kind} onChange={e => updateRule(i, { kind: e.currentTarget.value })} />
              <TextInput label="Windows" value={c.commandWindows ?? ""} onChange={e => updateRule(i, { commandWindows: e.currentTarget.value || null })} />
              <Group grow>
                <Select label={t("Quando")} value={c.when} data={[
                  { value: "delivery", label: t("Cada entrega") }, { value: "pre-pr", label: t("Antes do PR") },
                  { value: "manual", label: t("Manual") },
                ]} onChange={v => v && updateRule(i, { when: v })} />
                <Checkbox label={t("Obrigatória")} checked={c.required} onChange={e => updateRule(i, { required: e.currentTarget.checked })} />
              </Group>
              <TextInput label="workingDir" value={c.workingDir ?? "."} onChange={e => updateRule(i, { workingDir: e.currentTarget.value })} />
              <TextInput label={t("Caminhos (separados por vírgula)")} defaultValue={(c.paths ?? []).join(", ")}
                onBlur={e => updateRule(i, { paths: e.currentTarget.value.trim() ? e.currentTarget.value.split(",").map(v => v.trim()).filter(Boolean) : null })} />
              <NumberInput label={t("Tempo limite em segundos")} min={1} max={7200} value={c.timeoutSeconds ?? ""}
                onChange={v => updateRule(i, { timeoutSeconds: typeof v === "number" ? v : null })} />
              <Button size="xs" variant="subtle" color="red" onClick={() => update({ ...rules!, checks: rules!.checks.filter((_, j) => j !== i) })}>{t("Remover")}</Button>
            </Stack>
          </Paper>)}
        {!advanced && rules && <Group>
          <Button size="xs" variant="light" onClick={add}>{t("Adicionar verificação")}</Button>
          {editor.raw && editor.suggested.checks.some(c => !rules!.checks.some(r => r.id === c.id)) &&
            <Button size="xs" variant="light" onClick={() => update({ ...rules!, checks: [...rules!.checks,
              ...editor.suggested.checks.filter(c => !rules!.checks.some(r => r.id === c.id))] })}>{t("Adicionar verificações detectadas")}</Button>}
        </Group>}
        <Group>
          <Button size="xs" variant="default" onClick={() => setAdvanced(!advanced)}>{t("Editar JSON")}</Button>
          <Button size="xs" variant="default" onClick={onSuggest}>{t("Sugerir com IA")}</Button>
          <Button size="xs" loading={saving} disabled={!editor.canSave} onClick={() => void save()}>{t("Salvar no repositório")}</Button>
        </Group>
        {!editor.canSave && <Text size="xs" c="dimmed">{t("É necessário um repositório Git com arquivo gravável para salvar regras.")}</Text>}
      </>}
    </Stack>
  </Paper>;
}
