import { invoke } from "@tauri-apps/api/core";
import { usePrepararPr } from "./use-preparar-pr";
import { CartaoQualityGate } from "./CartaoQualityGate";
import { type QualityGateRecord, listenQualityGates, listQualityGates, cancelQualityGate, getQualityGate, loadQualityPreferences, previewQualityGate, saveQualityPreferences, startQualityGate, type GateRequest } from "../api/quality-gate";
import { useEffect, useRef, useState } from "react";
import {
  ActionIcon,
  Badge,
  Box,
  Button,
  Checkbox,
  Code,
  Group,
  Loader,
  Modal,
  NumberInput,
  Paper,
  ScrollArea,
  Stack,
  Switch,
  Tabs,
  Text,
  TextInput,
} from "@mantine/core";
import {
  IconCheck,
  IconGitBranch,
  IconPlayerPlay,
  IconPlayerStop,
  IconPlus,
  IconRefresh,
  IconSend2,
  IconShieldCheck,
  IconSparkles,
  IconTerminal2,
  IconTrash,
  IconX,
} from "@tabler/icons-react";
import {
  criarWorktreeTarefa,
  detectarDevChecks,
  iniciarDevServer,
  listarWorktreesTarefa,
  pararDevServer,
  removerWorktreeTarefa,
  revisarRemocaoWorktree,
  resumoDiffWorktree,
  statusDevServer,
  type DevCheckCommand,
  type DevCheckResult,
  type DevServerStatus,
  type TaskWorktreeInfo,
} from "../api/dev_harness";
import { useT, useTextoDoErro } from "./i18n";
import { useConfirmar } from "./Confirmacao";

interface Props {
  opened: boolean;
  projectRoot: string | null;
  projectName: string;
  activeWorktreePath?: string | null;
  onSelectWorktree?: (wt: TaskWorktreeInfo | null) => void;
  onClose: () => void;
  onSendFailuresToAgent: (prompt: string) => void;
  onQualityFix: (prompt: string, label: string, gate: QualityGateRecord) => void;
  focusKind?: string | null;
}

export function DevChecksModal({
  opened,
  projectRoot,
  projectName,
  activeWorktreePath = null,
  onSelectWorktree,
  onClose,
  onSendFailuresToAgent,
  onQualityFix,
  focusKind = null,
}: Props) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const prQuality = usePrepararPr();
  const confirmar = useConfirmar();
  useEffect(() => {
    if (!opened || !focusKind) return;
    setActiveTab("quality");
    const timer = window.setTimeout(() => {
      const el = document.querySelector<HTMLElement>(`[data-check-kind="${CSS.escape(focusKind)}"]`);
      if (!el) return;
      el.closest("details")?.setAttribute("open", "");
      el.scrollIntoView({ block: "center", behavior: "smooth" });
      el.style.outline = "2px solid var(--mantine-color-blue-5)";
      el.style.borderRadius = "6px";
      window.setTimeout(() => { el.style.outline = ""; }, 1600);
    }, 200);
    return () => window.clearTimeout(timer);
  }, [opened, focusKind]);
  const [stacks, setStacks] = useState<string[]>([]);
  const [checks, setChecks] = useState<DevCheckCommand[]>([]);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [sharedRules, setSharedRules] = useState(false);
  const [results, setResults] = useState<Record<string, DevCheckResult>>({});
  const [loading, setLoading] = useState(false);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [activeTab, setActiveTab] = useState<string | null>("quality");
  const [worktrees, setWorktrees] = useState<TaskWorktreeInfo[]>([]);
  const [newBranch, setNewBranch] = useState("");
  const [wtBusy, setWtBusy] = useState(false);
  const [devServer, setDevServer] = useState<DevServerStatus | null>(null);
  const [devServerCmd, setDevServerCmd] = useState("");
  const [devServerBusy, setDevServerBusy] = useState(false);
  const [lastGateIds, setLastGateIds] = useState<string[]>([]);
  useEffect(() => {
    if (!opened || !projectRoot) return;
    let live = true;
    const reload = () => {
      void listQualityGates(projectRoot, undefined, 20).then((gates) => {
        if (!live) return;
        const latest = gates[0];
        setLastGateIds(latest ? gates.filter((gate) => gate.runId && gate.runId === latest.runId || gate.id === latest.id).map((gate) => gate.id) : []);
      }).catch((error: unknown) => { if (live) setError(String(error)); });
    };
    reload();
    let stop: (() => void) | undefined;
    void listenQualityGates((event) => { if (event.projectRoot === projectRoot && (event.kind === "check-finished" || event.kind === "finished")) reload(); })
      .then((unlisten) => { if (live) stop = unlisten; else unlisten(); });
    return () => { live = false; stop?.(); };
  }, [opened, projectRoot]);
  const [customCheckCmd, setCustomCheckCmd] = useState("");
  const [customChecks, setCustomChecks] = useState<DevCheckCommand[]>([]);
  const [autoFixEnabled, setAutoFixEnabled] = useState(true);
  const [maxFixAttempts, setMaxFixAttempts] = useState(2);

  function saveFixPreferences(enabled: boolean, attempts: number) {
    if (!projectRoot) return;
    void loadQualityPreferences(projectRoot).then((p) =>
      saveQualityPreferences(projectRoot, { ...p, autoFixEnabled: enabled, maxFixAttempts: attempts }))
      .catch((error: unknown) => setError(String(error)));
  }

  function saveCustomChecks(root: string, list: DevCheckCommand[]) {
    setCustomChecks(list);
    void loadQualityPreferences(root)
      .then((preferences) => saveQualityPreferences(root, { ...preferences, customChecks: list }))
      .catch((error: unknown) => setError(String(error)));
  }

  const DEV_TEMPLATES = [
    {
      id: "feature-full",
      title: t("Feature Completa (Planejador → Dev → Revisor → QA)"),
      description: t("Planeja a arquitetura, implementa em etapas pequenas, revisa o diff e valida com testes."),
      prompt:
        "Vamos implementar uma nova funcionalidade seguindo o fluxo completo de engenharia:\n1. **Planejamento:** proponha a arquitetura, arquivos afetados e critérios de aceite.\n2. **Implementação:** aplique as mudanças de forma incremental e limpa.\n3. **Revisão:** audite o diff buscando edge cases, segurança e clareza.\n4. **Quality Gate:** rode build, lint e testes até ficar tudo verde.\n\n**Objetivo da feature:** ",
    },
    {
      id: "bug-hunt",
      title: t("Bug Hunt & Correção com Teste de Regressão"),
      description: t("Investiga causa raiz, corrige o bug e adiciona teste automatizado para evitar regressão."),
      prompt:
        "Investigue o bug abaixo seguindo depuração sistemática:\n1. Reproduza ou localize a causa raiz exata no código.\n2. Implemente a correção mínima e segura.\n3. Adicione um teste de regressão que falharia sem a correção.\n4. Rode os testes e o build para confirmar.\n\n**Sintoma / Bug:** ",
    },
    {
      id: "code-review",
      title: t("Code Review Rigoroso (Segurança + Performance + Qualidade)"),
      description: t("Audita as alterações atuais da branch priorizando severidade e correções objetivas."),
      prompt:
        "Faça um code review rigoroso das alterações atuais da branch (`git diff`), reportando achados por severidade (Crítico, Alto, Médio, Baixo) cobrindo:\n- Corretude e edge cases\n- Segurança e validação de entradas\n- Performance e vazamentos de estado/memória\n- Cobertura de testes e clareza do código",
    },
    {
      id: "safe-refactor",
      title: t("Refatoração Segura com Quality Gate"),
      description: t("Simplifica e modulariza código preservando comportamento, validado por testes."),
      prompt:
        "Vamos refatorar o trecho/módulo abaixo preservando 100% do comportamento atual:\n1. Mapeie dependências e testes existentes antes de alterar.\n2. Aplique simplificações focadas e coesas.\n3. Rode lint, typecheck e testes ao final.\n\n**Alvo da refatoração:** ",
    },
  ];

  async function carregarDevServer() {
    if (!projectRoot) return;
    try {
      const st = await statusDevServer(projectRoot);
      setDevServer(st);
      if (!devServerCmd && (st.commandLine || st.suggestedCommand)) {
        setDevServerCmd(st.commandLine || st.suggestedCommand || "");
      }
    } catch {
      // ignora
    }
  }

  async function carregarWorktrees() {
    if (!projectRoot) return;
    try {
      setWorktrees(await listarWorktreesTarefa(projectRoot));
    } catch {
      setWorktrees([]);
    }
  }

  async function carregar() {
    if (!projectRoot) return;
    setLoading(true);
    setError(null);
    try {
      const detected = await detectarDevChecks(projectRoot);
      const preferences = await loadQualityPreferences(projectRoot);
      const savedCustom = preferences.customChecks;
      const editor = await invoke<{ raw: string | null; error: string | null }>("quality_rules_editor", { projectRootPath: projectRoot });
      const rules = editor.raw && !editor.error ? JSON.parse(editor.raw) as {
        autoFix?: { enabled: boolean; maxAttempts: number };
        checks: { id: string; name: string; kind: string; command: string }[];
      } : null;
      setSharedRules(!!rules);
      if (editor.error) setError(editor.error);
      setAutoFixEnabled(preferences.autoFixEnabled ?? rules?.autoFix?.enabled ?? true);
      setMaxFixAttempts(preferences.maxFixAttempts ?? rules?.autoFix?.maxAttempts ?? 2);
      setStacks(detected.stacks);
      setCustomChecks(savedCustom);
      const checks = rules ? rules.checks.map(c => ({
        id: `rule-${c.id}`, label: c.name, kind: c.kind, stack: "Repository", command: "sh", args: ["-lc", c.command],
      })) : editor.error ? [] : detected.checks;
      setChecks(checks);
      const available = [...checks, ...savedCustom].map(c => c.id);
      setSelectedIds(preferences.selectedCheckIds?.filter(id => available.includes(id)) ?? available);
    } catch (e) {
      setError(textoDoErro(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    if (opened && projectRoot) {
      void carregar();
      void carregarWorktrees();
      void carregarDevServer();
    }
  }, [opened, projectRoot]);

  useEffect(() => {
    if (!opened || !projectRoot || activeTab !== "devserver") return;
    const timer = window.setInterval(() => {
      void carregarDevServer();
    }, 1500);
    return () => window.clearInterval(timer);
  }, [opened, projectRoot, activeTab]);

  async function handleStartDevServer() {
    if (!projectRoot || !devServerCmd.trim()) return;
    setDevServerBusy(true);
    setError(null);
    try {
      const st = await iniciarDevServer(projectRoot, devServerCmd.trim());
      setDevServer(st);
    } catch (e) {
      setError(textoDoErro(e));
    } finally {
      setDevServerBusy(false);
    }
  }

  async function handleStopDevServer() {
    if (!projectRoot) return;
    setDevServerBusy(true);
    setError(null);
    try {
      await pararDevServer(projectRoot);
      await carregarDevServer();
    } catch (e) {
      setError(textoDoErro(e));
    } finally {
      setDevServerBusy(false);
    }
  }

  async function handleCreateWorktree() {
    if (!projectRoot || !newBranch.trim()) return;
    setWtBusy(true);
    setError(null);
    try {
      await criarWorktreeTarefa(projectRoot, newBranch.trim());
      setNewBranch("");
      await carregarWorktrees();
    } catch (e) {
      setError(textoDoErro(e));
    } finally {
      setWtBusy(false);
    }
  }

  async function handleRemoveWorktree(wtPath: string) {
    if (!projectRoot) return;
    setWtBusy(true);
    setError(null);
    try {
      const preview = await revisarRemocaoWorktree(projectRoot, wtPath);
      const dirty = preview.statusLines.length > 0;
      const confirmed = await confirmar({
        titulo: t("Remover worktree?"),
        texto: dirty
          ? `${t("Os arquivos abaixo serão apagados permanentemente.")}\n\n${preview.statusLines.join("\n")}`
          : t("A pasta da worktree será apagada."),
        acao: t("Remover"),
      });
      if (!confirmed) return;
      await removerWorktreeTarefa(projectRoot, wtPath, dirty, dirty ? preview.snapshot : undefined);
      await carregarWorktrees();
    } catch (e) {
      setError(textoDoErro(e));
    } finally {
      setWtBusy(false);
    }
  }

  async function handlePrAssist(wt: TaskWorktreeInfo) {
    if (!projectRoot) return;
    setWtBusy(true);
    setError(null);
    try {
      const quality = await prQuality.preparar(projectRoot, wt.path);
      if (quality.action === "cancel") return;
      const summary = await resumoDiffWorktree(wt.path);
      const prompt = [
        `Revise as alterações da branch \`${summary.branch || wt.branch}\` em \`${wt.path}\` e prepare um commit limpo + abertura de Pull Request:`,
        quality.action === "fix" ? "Corrija as verificações que falharam e execute-as novamente antes de abrir o PR." : "",
        quality.summary,
        "Inclua a seção de verificações na descrição do PR, atualizando o resultado se executar novas verificações.",
        "",
        summary.statusLines.length > 0
          ? `### Arquivos alterados\n\`\`\`\n${summary.statusLines.join("\n")}\n\`\`\``
          : "_Sem alterações não commitadas no working tree._",
        summary.diffStat ? `\n### Diff stat\n\`\`\`\n${summary.diffStat}\n\`\`\`` : "",
      ]
        .filter(Boolean)
        .join("\n");
      onSendFailuresToAgent(prompt);
      onClose();
    } catch (e) {
      setError(textoDoErro(e));
    } finally {
      setWtBusy(false);
    }
  }

  const allChecks = [...checks, ...customChecks];

  const manualGate = useRef<string | null>(null);
  const lastManualGate = useRef<string | null>(null);
  const stopGateListener = useRef<(() => void) | null>(null);
  useEffect(() => () => { stopGateListener.current?.(); }, []);

  async function rodarSelecionados(lista?: DevCheckCommand[]) {
    if (!projectRoot) return;
    const alvo = lista ?? allChecks.filter((c) => selectedIds.includes(c.id));
    if (alvo.length === 0) return;
    setRunning(true);
    setError(null);
    const apply = (gate: QualityGateRecord) => {
      setResults((prev) => {
        const next = { ...prev };
        for (const check of gate.checks) {
          if (check.status === "queued" || check.status === "running") continue;
          const id = check.checkId.replace(/^custom-/, "");
          next[id] = {
            id, label: check.label, kind: check.kind, passed: check.status === "passed",
            exitCode: check.exitCode ?? -1, durationMs: check.durationMs, output: check.output,
            status: check.status,
          };
        }
        return next;
      });
      if (gate.status !== "running") {
        stopGateListener.current?.();
        stopGateListener.current = null;
        manualGate.current = null;
        setRunning(false);
      }
    };
    try {
      const request: GateRequest = {
        root: projectRoot, projectRoot, threadId: null, runId: null, trigger: "manual",
        changedFiles: [], customChecks: sharedRules ? customChecks : alvo,
        ...(sharedRules ? { checkIds: alvo.map(c => c.id.startsWith("rule-") ? c.id : `custom-${c.id}`) } : {}),
      };
      const plan = await previewQualityGate(request);
      if (plan.sharedRules) {
        const prefs = await loadQualityPreferences(projectRoot);
        const root = plan.approvalRoot ?? projectRoot;
        if (prefs.approvedSignatures?.[root] !== plan.signature) {
          const ok = await confirmar({
            titulo: t("Confirmar comandos do Quality Gate"),
            texto: (plan.approvalCommands?.length ? plan.approvalCommands : plan.checks.map(c => `${c.cwd}: ${c.command} ${c.args.join(" ")}`)).join("\n"),
            acao: t("Executar"),
          });
          if (!ok) { setRunning(false); return; }
          await saveQualityPreferences(projectRoot, { ...prefs, approvedSignatures: { ...prefs.approvedSignatures, [root]: plan.signature } });
        }
      }
      let id: string | null = null;
      stopGateListener.current = await listenQualityGates((event) => {
        if (event.gateId === id) apply(event.gate);
      });
      id = await startQualityGate({ ...request, approvedSignature: plan.signature });
      manualGate.current = id;
      lastManualGate.current = id;
      const current = await getQualityGate(id);
      if (current) apply(current);
    } catch (e) {
      stopGateListener.current?.();
      stopGateListener.current = null;
      manualGate.current = null;
      setRunning(false);
      setError(textoDoErro(e));
    }
  }

  async function cancelarExecucao() {
    if (!manualGate.current) return;
    try {
      await cancelQualityGate(manualGate.current);
    } catch (e) {
      setError(textoDoErro(e));
    }
  }

  const failedResults = Object.values(results).filter((r) => !r.passed && (!r.status || r.status === "failed" || r.status === "timed_out"));

  async function enviarFalhas() {
    if (failedResults.length === 0) return;
    const blocos = failedResults.map((r) =>
      [
        `### Falha em \`${r.label}\` (exit ${r.exitCode})`,
        "```",
        r.output || "(sem saída)",
        "```",
      ].join("\n"),
    );
    const prompt = [
      `Os seguintes checks do Quality Gate falharam no projeto **${projectName}**. Analise os erros e corrija o código:`,
      "",
      ...blocos,
    ].join("\n");
    const gate = lastManualGate.current ? await getQualityGate(lastManualGate.current) : null;
    if (gate) onQualityFix(prompt, "Quality Gate", gate);
    onClose();
  }

  return (
    <Modal
      opened={opened}
      onClose={onClose}
      title={
        <Group gap="xs">
          <IconShieldCheck size={16} />
          <Text fw={600} size="sm">
            {t("Quality Gate · Desenvolvimento")}
          </Text>
          <Badge size="xs" variant="light" color="grape">
            Beta
          </Badge>
          {stacks.map((s) => (
            <Badge key={s} size="xs" variant="light" color="blue">
              {s}
            </Badge>
          ))}
        </Group>
      }
      size="lg"
      centered
      withinPortal
    >
      {prQuality.dialog}
      <Tabs value={activeTab} onChange={setActiveTab}>
        <Tabs.List mb="sm">
          <Tabs.Tab value="quality" leftSection={<IconShieldCheck size={14} />}>
            {t("Quality Gate")}
          </Tabs.Tab>
          <Tabs.Tab value="worktrees" leftSection={<IconGitBranch size={14} />}>
            {t("Worktrees & PR")} ({worktrees.length})
          </Tabs.Tab>
          <Tabs.Tab value="devserver" leftSection={<IconTerminal2 size={14} />}>
            {t("Dev Server")} {devServer?.running ? "●" : ""}
          </Tabs.Tab>
          <Tabs.Tab value="templates" leftSection={<IconSparkles size={14} />}>
            {t("Templates Dev")}
          </Tabs.Tab>
        </Tabs.List>

        <Tabs.Panel value="quality">
      <Stack gap="sm">
        <Switch label={t("Corrigir falhas automaticamente")} checked={autoFixEnabled} onChange={(event) => {
          const enabled = event.currentTarget.checked;
          setAutoFixEnabled(enabled);
          saveFixPreferences(enabled, maxFixAttempts);
        }} />
        <NumberInput label={t("Máximo de tentativas")} min={0} max={5} allowDecimal={false}
          disabled={!autoFixEnabled} value={maxFixAttempts} onChange={(value) => {
            const attempts = Math.max(0, Math.min(5, Number(value) || 0));
            setMaxFixAttempts(attempts);
            saveFixPreferences(autoFixEnabled, attempts);
          }} />
        {lastGateIds.length > 0 && <CartaoQualityGate ids={lastGateIds} showOpen={false}
          onFix={onQualityFix}
          onAddGate={(id, previousId) => setLastGateIds((ids) => ids.map((old) => old === previousId ? id : old))}
        />}
        <Group justify="space-between">
          <Text size="xs" c="dimmed">
            {t("Checks detectados automaticamente para")} <strong>{projectName}</strong>.
          </Text>
          <Group gap="xs">
            <Button
              size="compact-xs"
              variant="subtle"
              leftSection={<IconRefresh size={13} />}
              loading={loading}
              onClick={() => void carregar()}
            >
              {t("Atualizar")}
            </Button>
          </Group>
        </Group>

        {error && (
          <Text size="xs" c="red">
            {error}
          </Text>
        )}

        {loading && allChecks.length === 0 ? (
          <Group justify="center" py="lg">
            <Loader size="sm" />
          </Group>
        ) : (
          <ScrollArea.Autosize mah={340}>
            <Stack gap="xs">
              {allChecks.length === 0 && (
                <Text size="sm" c="dimmed" ta="center" py="sm">
                  {t("Nenhum check automático detectado. Adicione um check customizado abaixo.")}
                </Text>
              )}
              {allChecks.map((check) => {
                const res = results[check.id];
                const checked = selectedIds.includes(check.id);
                const isCustom = check.stack === "Custom";
                return (
                  <Paper key={check.id} withBorder p="xs" radius="md">
                    <Stack gap={6}>
                      <Group justify="space-between" wrap="nowrap">
                        <Group gap="xs" wrap="nowrap" style={{ minWidth: 0 }}>
                          <Checkbox
                            size="xs"
                            aria-label={t("Incluir {label}", { label: check.label })}
                            checked={checked}
                            onChange={(e) => {
                              const isChecked = e.currentTarget.checked;
                              const next = isChecked ? [...selectedIds, check.id] : selectedIds.filter(id => id !== check.id);
                              setSelectedIds(next);
                              if (projectRoot) void loadQualityPreferences(projectRoot)
                                .then(p => saveQualityPreferences(projectRoot, { ...p, selectedCheckIds: next }))
                                .catch(e => setError(textoDoErro(e)));
                            }}
                          />
                          <Badge size="xs" variant="outline" color={isCustom ? "grape" : "gray"}>
                            {check.kind}
                          </Badge>
                          <Text size="xs" fw={600} truncate="end">
                            {check.label}
                          </Text>
                        </Group>
                        <Group gap={6} wrap="nowrap">
                          {res && (
                            <Badge
                              size="xs"
                              variant="light"
                              color={res.passed ? "green" : res.status === "unavailable" ? "gray" : "red"}
                              leftSection={res.passed ? <IconCheck size={11} /> : <IconX size={11} />}
                            >
                              {res.passed ? "OK" : res.status === "unavailable" ? t("Não foi possível rodar") : t("Falhou ({exitCode})", { exitCode: res.exitCode })} · {(res.durationMs / 1000).toFixed(1)}s
                            </Badge>
                          )}
                          <Button
                            size="compact-xs"
                            variant="subtle"
                            loading={running}
                            onClick={() => void rodarSelecionados([check])}
                          >
                            {t("Rodar")}
                          </Button>
                          {isCustom && projectRoot && (
                            <ActionIcon
                              size="xs"
                              variant="subtle"
                              color="red"
                              aria-label={t("Excluir")}
                              onClick={() => {
                                const next = customChecks.filter((c) => c.id !== check.id);
                                saveCustomChecks(projectRoot, next);
                                setSelectedIds((prev) => prev.filter((id) => id !== check.id));
                              }}
                            >
                              <IconTrash size={12} />
                            </ActionIcon>
                          )}
                        </Group>
                      </Group>
                      {res && !res.passed && res.output && (
                        <Box>
                          <Code block mah={160} style={{ overflow: "auto", fontSize: 11 }}>
                            {res.output}
                          </Code>
                        </Box>
                      )}
                    </Stack>
                  </Paper>
                );
              })}
            </Stack>
          </ScrollArea.Autosize>
        )}

        <Group gap="xs" wrap="nowrap">
          <TextInput
            size="xs"
            style={{ flex: 1 }}
            placeholder={t("Adicionar check customizado (ex.: make test)")}
            value={customCheckCmd}
            onChange={(e) => setCustomCheckCmd(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && customCheckCmd.trim() && projectRoot) {
                e.preventDefault();
                const cmd = customCheckCmd.trim();
                const item: DevCheckCommand = {
                  id: `custom-${Date.now()}`,
                  label: cmd,
                  kind: "custom",
                  stack: "Custom",
                  command: "sh",
                  args: ["-lc", cmd],
                };
                saveCustomChecks(projectRoot, [...customChecks, item]);
                setSelectedIds((prev) => [...prev, item.id]);
                setCustomCheckCmd("");
              }
            }}
          />
          <Button
            size="xs"
            variant="light"
            leftSection={<IconPlus size={13} />}
            disabled={!customCheckCmd.trim() || !projectRoot}
            onClick={() => {
              if (!customCheckCmd.trim() || !projectRoot) return;
              const cmd = customCheckCmd.trim();
              const item: DevCheckCommand = {
                id: `custom-${Date.now()}`,
                label: cmd,
                kind: "custom",
                stack: "Custom",
                command: "sh",
                args: ["-lc", cmd],
              };
              saveCustomChecks(projectRoot, [...customChecks, item]);
              setSelectedIds((prev) => [...prev, item.id]);
              setCustomCheckCmd("");
            }}
          >
            {t("Adicionar")}
          </Button>
        </Group>

        <Group justify="space-between" mt="xs">
          {failedResults.length > 0 ? (
            <Button
              size="xs"
              color="orange"
              variant="light"
              leftSection={<IconSend2 size={14} />}
              onClick={enviarFalhas}
            >
              {t("Enviar falhas para o agente corrigir")} ({failedResults.length})
            </Button>
          ) : (
            <Box />
          )}
          <Group gap="xs">
            <Button size="xs" variant="subtle" onClick={onClose}>
              {t("Fechar")}
            </Button>
            {running && (
              <Button size="xs" color="red" variant="light" onClick={() => void cancelarExecucao()}>
                {t("Cancelar")}
              </Button>
            )}
            <Button
              size="xs"
              leftSection={<IconPlayerPlay size={14} />}
              loading={running}
              disabled={selectedIds.length === 0}
              onClick={() => void rodarSelecionados()}
            >
              {t("Executar checks")} ({selectedIds.length})
            </Button>
          </Group>
        </Group>
      </Stack>
        </Tabs.Panel>

        <Tabs.Panel value="worktrees">
          <Stack gap="sm">
            <Text size="xs" c="dimmed">
              {t("Crie worktrees Git isoladas por tarefa para desenvolver em paralelo sem conflitar com sua branch principal.")}
            </Text>
            <Group gap="xs" wrap="nowrap">
              <TextInput
                size="xs"
                style={{ flex: 1 }}
                placeholder={t("ex.: feat/nova-funcionalidade")}
                value={newBranch}
                onChange={(e) => setNewBranch(e.currentTarget.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    void handleCreateWorktree();
                  }
                }}
              />
              <Button
                size="xs"
                leftSection={<IconPlus size={14} />}
                loading={wtBusy}
                disabled={!newBranch.trim()}
                onClick={() => void handleCreateWorktree()}
              >
                {t("Criar worktree")}
              </Button>
            </Group>

            {error && (
              <Text size="xs" c="red">
                {error}
              </Text>
            )}

            <ScrollArea.Autosize mah={340}>
              <Stack gap="xs">
                {worktrees.map((wt) => (
                  <Paper key={wt.path} withBorder p="xs" radius="md">
                    <Group justify="space-between" wrap="nowrap">
                      <Stack gap={2} style={{ minWidth: 0, flex: 1 }}>
                        <Group gap={6} wrap="nowrap">
                          <Badge size="xs" variant="light" color={wt.isMain ? "blue" : "teal"} leftSection={<IconGitBranch size={11} />}>
                            {wt.branch || "(detached)"}
                          </Badge>
                          {wt.isMain && (
                            <Badge size="xs" variant="outline" color="gray">
                              {t("Principal")}
                            </Badge>
                          )}
                          {wt.head && (
                            <Text size="xs" c="dimmed" ff="monospace">
                              {wt.head}
                            </Text>
                          )}
                        </Group>
                        <Text size="xs" c="dimmed" truncate="end" title={wt.path}>
                          {wt.path}
                        </Text>
                      </Stack>
                      <Group gap={6} wrap="nowrap">
                        {onSelectWorktree && !wt.isMain && (
                          <Button
                            size="compact-xs"
                            variant={activeWorktreePath === wt.path ? "filled" : "default"}
                            color={activeWorktreePath === wt.path ? "teal" : undefined}
                            onClick={() => {
                              onSelectWorktree(activeWorktreePath === wt.path ? null : wt);
                              onClose();
                            }}
                          >
                            {activeWorktreePath === wt.path ? t("Em uso") : t("Usar na thread")}
                          </Button>
                        )}
                        <Button
                          size="compact-xs"
                          variant="light"
                          leftSection={<IconSend2 size={12} />}
                          loading={wtBusy}
                          onClick={() => void handlePrAssist(wt)}
                        >
                          {prQuality.progress ? t("Verificando · {done} de {total}", prQuality.progress) : t("Revisar / PR")}
                        </Button>
                        {!wt.isMain && (
                          <ActionIcon
                            size="sm"
                            variant="subtle"
                            color="red"
                            aria-label={t("Remover worktree")}
                            disabled={wtBusy}
                            onClick={() => void (async () => {
                              await handleRemoveWorktree(wt.path);
                            })()}
                          >
                            <IconTrash size={14} />
                          </ActionIcon>
                        )}
                      </Group>
                    </Group>
                  </Paper>
                ))}
              </Stack>
            </ScrollArea.Autosize>
          </Stack>
        </Tabs.Panel>

        <Tabs.Panel value="devserver">
          <Stack gap="sm">
            <Group justify="space-between">
              <Group gap="xs">
                <Text size="xs" c="dimmed">
                  {t("Servidor local de desenvolvimento com captura de logs para o agente.")}
                </Text>
                <Badge size="xs" variant="light" color={devServer?.running ? "green" : "gray"}>
                  {devServer?.running ? t("Rodando") : t("Parado")}
                </Badge>
              </Group>
            </Group>
            <Group gap="xs" wrap="nowrap">
              <TextInput
                size="xs"
                style={{ flex: 1 }}
                placeholder={t("ex.: npm run dev")}
                value={devServerCmd}
                onChange={(e) => setDevServerCmd(e.currentTarget.value)}
              />
              {devServer?.running ? (
                <Button
                  size="xs"
                  color="red"
                  variant="light"
                  leftSection={<IconPlayerStop size={14} />}
                  loading={devServerBusy}
                  onClick={() => void handleStopDevServer()}
                >
                  {t("Parar")}
                </Button>
              ) : (
                <Button
                  size="xs"
                  leftSection={<IconPlayerPlay size={14} />}
                  loading={devServerBusy}
                  disabled={!devServerCmd.trim()}
                  onClick={() => void handleStartDevServer()}
                >
                  {t("Iniciar")}
                </Button>
              )}
            </Group>
            <Code block mah={260} style={{ overflow: "auto", fontSize: 11 }}>
              {devServer?.logs && devServer.logs.length > 0
                ? devServer.logs.join("\n")
                : t("Nenhum log capturado ainda. Clique em Iniciar para rodar o servidor local.")}
            </Code>
            <Group justify="flex-end">
              <Button
                size="xs"
                variant="light"
                color="orange"
                leftSection={<IconSend2 size={14} />}
                disabled={!devServer?.logs || devServer.logs.length === 0}
                onClick={() => {
                  const tail = (devServer?.logs ?? []).slice(-60).join("\n");
                  onSendFailuresToAgent(
                    `Analise os logs recentes do Dev Server do projeto **${projectName}** e ajude a depurar eventuais erros:\n\n\`\`\`\n${tail}\n\`\`\``,
                  );
                  onClose();
                }}
              >
                {t("Enviar logs para o agente depurar")}
              </Button>
            </Group>
          </Stack>
        </Tabs.Panel>

        <Tabs.Panel value="templates">
          <Stack gap="xs">
            <Text size="xs" c="dimmed">
              {t("Fluxos prontos de engenharia de software para iniciar uma tarefa estruturada no chat.")}
            </Text>
            {DEV_TEMPLATES.map((tpl) => (
              <Paper key={tpl.id} withBorder p="xs" radius="md">
                <Group justify="space-between" wrap="nowrap" align="center">
                  <Stack gap={2} style={{ minWidth: 0, flex: 1 }}>
                    <Text size="sm" fw={600}>
                      {tpl.title}
                    </Text>
                    <Text size="xs" c="dimmed">
                      {tpl.description}
                    </Text>
                  </Stack>
                  <Button
                    size="xs"
                    variant="light"
                    leftSection={<IconSend2 size={13} />}
                    onClick={() => {
                      onSendFailuresToAgent(tpl.prompt);
                      onClose();
                    }}
                  >
                    {t("Usar")}
                  </Button>
                </Group>
              </Paper>
            ))}
          </Stack>
        </Tabs.Panel>
      </Tabs>
    </Modal>
  );
}
