import { useEffect, useState } from "react";
import {
  Alert,
  Badge,
  Button,
  Group,
  Modal,
  Paper,
  PasswordInput,
  Stack,
  Text,
} from "@mantine/core";
import {
  IconAlertTriangle,
  IconCheck,
  IconDatabaseX,
  IconDownload,
  IconUpload,
  IconLock,
  IconTrash,
} from "@tabler/icons-react";
import {
  exportarBackupConfiguracoes,
  restaurarBackupConfiguracoes,
  limparDadosAgork,
  limparModuloAgork,
  type ClearDataModule,
} from "../api/settings";
import { vaultStatus as fetchVaultStatus, type VaultStatus } from "../api/vault";
import { useTextoDoErro, useT } from "./i18n";
import { useConfirmar } from "./Confirmacao";

interface ModuleItem {
  id: ClearDataModule;
  label: string;
  description: string;
  cascadeWarning: string;
  requiresVaultPassword?: boolean;
}

const MODULES: ModuleItem[] = [
  {
    id: "agents",
    label: "Configuração de agentes",
    description: "Remove todos os agentes cadastrados e suas associações.",
    cascadeWarning: "Threads e workflows que dependem desses agentes não terão mais o agente configurado até que você crie novos agentes.",
  },
  {
    id: "projects",
    label: "Configuração de projetos",
    description: "Limpa a lista de projetos recentes e históricos de chat de projetos em ~/.agork/project-chats/.",
    cascadeWarning: "Os arquivos reais dos seus repositórios no disco não são apagados, mas os históricos de conversas por projeto no Agork serão removidos.",
  },
  {
    id: "roles",
    label: "Configuração de funções",
    description: "Remove todas as funções e a ordem de execução de workflow.",
    cascadeWarning: "Os agentes com essas funções ficam sem função e perdem as skills herdadas dela.",
  },
  {
    id: "providers",
    label: "Configurações de provedores",
    description: "Remove chaves de API de provedores (OpenRouter, Groq, Cerebras, FreeAI, NVIDIA NIM, OpenAI, etc.).",
    cascadeWarning: "Todos os agentes que dependem desses provedores e modelos deixarão de funcionar até que as chaves sejam reconfiguradas.",
  },
  {
    id: "vault",
    label: "Vault (Cofre de segredos)",
    description: "Remove o cofre criptografado e todos os segredos armazenados.",
    cascadeWarning: "Ambientes e agentes que dependem de segredos/variáveis do Vault deixarão de ter acesso a essas credenciais. Ação irreversível.",
    requiresVaultPassword: true,
  },
  {
    id: "mcp",
    label: "MCP Servers",
    description: "Remove todos os servidores MCP cadastrados e seus tokens no cofre do sistema.",
    cascadeWarning: "Agentes deixarão de ter acesso às ferramentas externas fornecidas pelos servidores MCP.",
  },
  {
    id: "skills",
    label: "Skills instaladas",
    description: "Remove todas as skills instaladas em ~/.agork/skills.",
    cascadeWarning: "Funções e agentes que referenciam essas skills não poderão mais carregá-las.",
  },
];

type PendingTarget = { kind: "module"; item: ModuleItem } | { kind: "all" };

export function ClearDataSection({ onAllCleared }: { onAllCleared: () => void }) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const confirmar = useConfirmar();
  const [vaultStatus, setVaultStatus] = useState<VaultStatus | null>(null);
  const [pending, setPending] = useState<PendingTarget | null>(null);
  const [vaultPassword, setVaultPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<string | null>(null);
  const [backingUp, setBackingUp] = useState(false);
  const [restoring, setRestoring] = useState(false);
  const [backupAction, setBackupAction] = useState<"export" | "restore" | null>(null);
  const [backupPassword, setBackupPassword] = useState("");
  const [backupPasswordConfirm, setBackupPasswordConfirm] = useState("");
  const [restoreResult, setRestoreResult] = useState<string | null>(null);

  const refreshVaultStatus = async () => {
    try {
      setVaultStatus(await fetchVaultStatus());
    } catch {
      setVaultStatus(null);
    }
  };

  useEffect(() => {
    void refreshVaultStatus();
  }, []);

  const vaultInitialized = vaultStatus !== null && vaultStatus !== "uninitialized";

  const needsVaultPassword = (target: PendingTarget | null): boolean => {
    if (!target || !vaultInitialized) return false;
    return target.kind === "all" || Boolean(target.item.requiresVaultPassword);
  };

  const handleBackup = async (password?: string) => {
    setBackingUp(true);
    setError(null);
    setFeedback(null);
    try {
      const savedPath = await exportarBackupConfiguracoes(password);
      if (savedPath) {
        setFeedback(t("Backup salvo com sucesso em: {savedPath}", { savedPath }));
      }
    } catch (err) {
      setError(textoDoErro(err));
    } finally {
      setBackingUp(false);
    }
  };

  const handleRestore = async (password?: string) => {
    if (!(await confirmar({
      titulo: t("Restaurar backup?"),
      texto: t("Os dados do backup serão mesclados aos atuais. Itens com o mesmo identificador podem ser substituídos. O aplicativo será recarregado após a restauração."),
      acao: t("Restaurar backup"),
    }))) return;
    setRestoring(true);
    setError(null);
    setFeedback(null);
    try {
      const result = await restaurarBackupConfiguracoes(password);
      if (result) setRestoreResult(result);
    } catch (err) {
      setError(textoDoErro(err));
    } finally {
      setRestoring(false);
    }
  };

  const handleConfirmClear = async () => {
    if (!pending) return;
    setBusy(true);
    setError(null);
    setFeedback(null);
    try {
      const pwd = needsVaultPassword(pending) ? vaultPassword : null;
      if (pending.kind === "all") {
        await limparDadosAgork(pwd);
        setPending(null);
        setVaultPassword("");
        onAllCleared();
        return;
      }
      await limparModuloAgork(pending.item.id, pwd);
      setFeedback(t("\"{label}\" limpo com sucesso.", { label: t(pending.item.label) }));
      setPending(null);
      setVaultPassword("");
      if (pending.item.id === "vault") {
        await refreshVaultStatus();
      }
    } catch (err) {
      setError(textoDoErro(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Stack gap="lg" className="settings-section">
      <Modal opened={restoreResult !== null} onClose={() => window.location.reload()}
        title={t("Backup restaurado")} centered closeOnEscape={false} closeOnClickOutside={false}>
        <Stack gap="sm">
          <Text size="sm">{restoreResult}</Text>
          <Button onClick={() => window.location.reload()}>{t("Recarregar aplicativo")}</Button>
        </Stack>
      </Modal>
      <Modal opened={backupAction !== null} onClose={() => { setBackupAction(null); setBackupPassword(""); setBackupPasswordConfirm(""); }}
        title={t(backupAction === "export" ? "Exportar backup" : "Restaurar backup")} centered>
        <Stack gap="sm">
          <Text size="sm">{t(backupAction === "export"
            ? "Para incluir chaves de provedores, informe uma senha para criptografá-las. Sem senha, as chaves não serão incluídas."
            : "Se o backup contém credenciais criptografadas, informe a senha usada na exportação.")}</Text>
          <PasswordInput label={t("Senha do backup")} value={backupPassword}
            onChange={event => setBackupPassword(event.currentTarget.value)} autoComplete="off" />
          {backupAction === "export" && backupPassword && <PasswordInput
            label={t("Confirmar senha do backup")} value={backupPasswordConfirm} autoComplete="off"
            error={backupPasswordConfirm && backupPasswordConfirm !== backupPassword ? t("As senhas não coincidem.") : undefined}
            onChange={event => setBackupPasswordConfirm(event.currentTarget.value)} />}
          <Group justify="flex-end">
            <Button variant="default" onClick={() => { setBackupAction(null); setBackupPassword(""); setBackupPasswordConfirm(""); }}>{t("Cancelar")}</Button>
            <Button disabled={backupAction === "export" && Boolean(backupPassword) && backupPassword !== backupPasswordConfirm} onClick={() => {
              const action = backupAction;
              const password = backupPassword;
              setBackupAction(null);
              setBackupPassword("");
              setBackupPasswordConfirm("");
              if (action === "export") void handleBackup(password);
              if (action === "restore") void handleRestore(password);
            }}>{t("Continuar")}</Button>
          </Group>
        </Stack>
      </Modal>
      {feedback && (
        <Alert color="green" variant="light" icon={<IconCheck size={16} />} withCloseButton onClose={() => setFeedback(null)}>
          {feedback}
        </Alert>
      )}
      {error && !pending && (
        <Alert color="red" variant="light" withCloseButton onClose={() => setError(null)}>
          {error}
        </Alert>
      )}

      <Paper p="md" radius="md" withBorder>
        <Group justify="space-between" align="center" wrap="nowrap" gap="md">
          <Stack gap={2} style={{ minWidth: 0 }}>
            <Text size="sm" fw={600}>{t("Backup das configurações (.zip)")}</Text>
            <Text size="xs" c="dimmed">
              {t("Exporta um arquivo ZIP contendo um JSON para cada módulo (agentes, projetos, funções, provedores, Vault, MCP e skills).")}
            </Text>
          </Stack>
          <Group gap="xs" wrap="wrap" justify="flex-end">
          <Button
            size="xs"
            variant="light"
            style={{ flexShrink: 0 }}
            leftSection={<IconDownload size={14} />}
            loading={backingUp}
            onClick={() => { setBackupPassword(""); setBackupPasswordConfirm(""); setBackupAction("export"); }}
          >
            {t("Exportar backup")}
          </Button>
            <Button size="xs" variant="light" leftSection={<IconUpload size={14} />}
              loading={restoring} disabled={backingUp} onClick={() => { setBackupPassword(""); setBackupPasswordConfirm(""); setBackupAction("restore"); }}>
              {t("Restaurar backup")}
            </Button>
          </Group>
        </Group>
      </Paper>

      <Stack gap="xs">
        <Text size="sm" fw={600}>{t("Limpar por tipo de dado")}</Text>
        <Text size="xs" c="dimmed">
          {t("Escolha o que limpar. O texto em laranja diz o que mais será afetado.")}
        </Text>
        <Stack gap="xs" mt={4}>
          {MODULES.map((item) => (
            <Paper key={item.id} className="settings-item-row" p="sm" radius="md" withBorder>
              <Group justify="space-between" align="flex-start" wrap="nowrap" gap="sm">
                <Stack gap={4} style={{ minWidth: 0 }}>
                  <Group gap="xs">
                    <Text size="sm" fw={550}>{t(item.label)}</Text>
                    {item.requiresVaultPassword && vaultInitialized && (
                      <Badge size="xs" variant="light" color="orange" leftSection={<IconLock size={10} />}>
                        {t("Exige senha do Vault")}
                      </Badge>
                    )}
                  </Group>
                  <Text size="xs" c="dimmed">{t(item.description)}</Text>
                  <Text size="xs" c="orange">{t(item.cascadeWarning)}</Text>
                </Stack>
                <Button
                  size="xs"
                  variant="subtle"
                  color="red"
                  style={{ flexShrink: 0 }}
                  aria-label={t("Limpar: {label}", { label: t(item.label) })}
                  leftSection={<IconTrash size={14} />}
                  onClick={() => {
                    setError(null);
                    setVaultPassword("");
                    setPending({ kind: "module", item });
                  }}
                >
                  {t("Limpar")}
                </Button>
              </Group>
            </Paper>
          ))}
        </Stack>
      </Stack>

      <Paper p="md" radius="md" withBorder style={{ borderColor: "var(--mantine-color-red-outline)" }}>
        <Group justify="space-between" align="center" wrap="nowrap" gap="md">
          <Stack gap={4} style={{ minWidth: 0 }}>
            <Group gap="xs">
              <Text size="sm" fw={600} c="red">{t("Limpar todos os dados")}</Text>
              {vaultInitialized && (
                <Badge size="xs" variant="light" color="red" leftSection={<IconLock size={10} />}>
                  {t("Exige senha do Vault")}
                </Badge>
              )}
            </Group>
            <Text size="xs" c="dimmed">
              {t("Remove permanentemente toda a pasta")} <code>~/.agork</code> ({t("agentes, projetos, funções, provedores, Vault, MCP, skills e históricos) e encerra o aplicativo.")}
            </Text>
          </Stack>
          <Button
            size="xs"
            color="red"
            style={{ flexShrink: 0 }}
            leftSection={<IconDatabaseX size={14} />}
            onClick={() => {
              setError(null);
              setVaultPassword("");
              setPending({ kind: "all" });
            }}
          >
            {t("Limpar tudo")}
          </Button>
        </Group>
      </Paper>

      <Modal
        opened={Boolean(pending)}
        onClose={() => {
          if (!busy) {
            setPending(null);
            setVaultPassword("");
            setError(null);
          }
        }}
        title={pending?.kind === "all" ? t("Confirmar exclusão total") : t("Limpar: {valor}", { valor: t(pending?.item.label ?? "") })}
        centered
      >
        <Stack gap="md">
          <Alert color="orange" variant="light" icon={<IconAlertTriangle size={16} />} title={t("O que mais será afetado")}>
            {pending?.kind === "all"
              ? t("Esta ação apagará permanentemente todas as configurações, agentes, projetos, funções, provedores, Vault, MCP servers e skills em ~/.agork. O aplicativo será encerrado em seguida.")
              : t(pending?.item.cascadeWarning ?? "")}
          </Alert>

          {needsVaultPassword(pending) && (
            <PasswordInput
              label={t("Senha do Vault")}
              description={t("Digite a senha mestre do Vault para autorizar esta exclusão.")}
              placeholder={t("Digite a senha do Vault")}
              value={vaultPassword}
              onChange={(e) => {
                const value = e.currentTarget.value;
                setVaultPassword(value);
              }}
              autoFocus
            />
          )}

          {error && (
            <Alert color="red" variant="light">
              {error}
            </Alert>
          )}

          <Group justify="flex-end">
            <Button
              variant="default"
              disabled={busy}
              onClick={() => {
                setPending(null);
                setVaultPassword("");
                setError(null);
              }}
            >
              {t("Cancelar")}
            </Button>
            <Button
              color="red"
              loading={busy}
              disabled={needsVaultPassword(pending) && !vaultPassword.trim()}
              onClick={() => void handleConfirmClear()}
            >
              {pending?.kind === "all" ? t("Apagar tudo e fechar") : t("Confirmar limpeza")}
            </Button>
          </Group>
        </Stack>
      </Modal>
    </Stack>
  );
}
