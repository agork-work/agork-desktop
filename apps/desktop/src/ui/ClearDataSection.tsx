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
  IconLock,
  IconTrash,
} from "@tabler/icons-react";
import {
  exportarBackupConfiguracoes,
  limparDadosAgork,
  limparModuloAgork,
  type ClearDataModule,
} from "../api/settings";
import { vaultStatus as fetchVaultStatus, type VaultStatus } from "../api/vault";
import { useTextoDoErro } from "./i18n";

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
    cascadeWarning: "Os arquivos reais dos seus repositórios no disco NÃO são apagados, mas os históricos de conversas por projeto no Agork serão removidos.",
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
    cascadeWarning: "Atenção (cascata): todos os agentes que dependem desses provedores e modelos deixarão de funcionar até que as chaves sejam reconfiguradas.",
  },
  {
    id: "vault",
    label: "Vault (Cofre de segredos)",
    description: "Remove o cofre criptografado e todos os segredos armazenados.",
    cascadeWarning: "Atenção (cascata): ambientes e agentes que dependem de segredos/variáveis do Vault deixarão de ter acesso a essas credenciais. Ação irreversível.",
    requiresVaultPassword: true,
  },
  {
    id: "mcp",
    label: "MCP Servers",
    description: "Remove todos os servidores MCP cadastrados e seus tokens no cofre do sistema.",
    cascadeWarning: "Atenção (cascata): agentes deixarão de ter acesso às ferramentas externas fornecidas pelos servidores MCP.",
  },
  {
    id: "skills",
    label: "Skills instaladas",
    description: "Remove todas as skills instaladas em ~/.agork/skills.",
    cascadeWarning: "Atenção (cascata): papéis e agentes que referenciam essas skills não poderão mais carregá-las.",
  },
];

type PendingTarget = { kind: "module"; item: ModuleItem } | { kind: "all" };

export function ClearDataSection({ onAllCleared }: { onAllCleared: () => void }) {
  const textoDoErro = useTextoDoErro();
  const [vaultStatus, setVaultStatus] = useState<VaultStatus | null>(null);
  const [pending, setPending] = useState<PendingTarget | null>(null);
  const [vaultPassword, setVaultPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<string | null>(null);
  const [backingUp, setBackingUp] = useState(false);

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

  const handleBackup = async () => {
    setBackingUp(true);
    setError(null);
    setFeedback(null);
    try {
      const savedPath = await exportarBackupConfiguracoes();
      if (savedPath) {
        setFeedback(`Backup salvo com sucesso em: ${savedPath}`);
      }
    } catch (err) {
      setError(textoDoErro(err));
    } finally {
      setBackingUp(false);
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
      setFeedback(`"${pending.item.label}" limpo com sucesso.`);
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
            <Text size="sm" fw={600}>Backup das configurações (.zip)</Text>
            <Text size="xs" c="dimmed">
              Exporta um arquivo ZIP contendo um JSON para cada módulo (agentes, projetos, funções, provedores, Vault, MCP e skills).
            </Text>
          </Stack>
          <Button
            size="xs"
            variant="light"
            style={{ flexShrink: 0 }}
            leftSection={<IconDownload size={14} />}
            loading={backingUp}
            onClick={() => void handleBackup()}
          >
            Exportar backup
          </Button>
        </Group>
      </Paper>

      <Stack gap="xs">
        <Text size="sm" fw={600}>Limpar por tipo de dado</Text>
        <Text size="xs" c="dimmed">
          Escolha o que limpar. O texto em laranja diz o que mais será afetado.
        </Text>
        <Stack gap="xs" mt={4}>
          {MODULES.map((item) => (
            <Paper key={item.id} className="settings-item-row" p="sm" radius="md" withBorder>
              <Group justify="space-between" align="flex-start" wrap="nowrap" gap="sm">
                <Stack gap={4} style={{ minWidth: 0 }}>
                  <Group gap="xs">
                    <Text size="sm" fw={550}>{item.label}</Text>
                    {item.requiresVaultPassword && vaultInitialized && (
                      <Badge size="xs" variant="light" color="orange" leftSection={<IconLock size={10} />}>
                        Exige senha do Vault
                      </Badge>
                    )}
                  </Group>
                  <Text size="xs" c="dimmed">{item.description}</Text>
                  <Text size="xs" c="orange">{item.cascadeWarning}</Text>
                </Stack>
                <Button
                  size="xs"
                  variant="subtle"
                  color="red"
                  style={{ flexShrink: 0 }}
                  aria-label={`Limpar: ${item.label}`}
                  leftSection={<IconTrash size={14} />}
                  onClick={() => {
                    setError(null);
                    setVaultPassword("");
                    setPending({ kind: "module", item });
                  }}
                >
                  Limpar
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
              <Text size="sm" fw={600} c="red">Limpar todos os dados</Text>
              {vaultInitialized && (
                <Badge size="xs" variant="light" color="red" leftSection={<IconLock size={10} />}>
                  Exige senha do Vault
                </Badge>
              )}
            </Group>
            <Text size="xs" c="dimmed">
              Remove permanentemente toda a pasta <code>~/.agork</code> (agentes, projetos, funções, provedores, Vault, MCP, skills e históricos) e encerra o aplicativo.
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
            Limpar tudo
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
        title={pending?.kind === "all" ? "Confirmar exclusão total" : `Limpar: ${pending?.item.label ?? ""}`}
        centered
      >
        <Stack gap="md">
          <Alert color="orange" variant="light" icon={<IconAlertTriangle size={16} />} title="O que mais será afetado">
            {pending?.kind === "all"
              ? "Esta ação apagará permanentemente todas as configurações, agentes, projetos, funções, provedores, Vault, MCP servers e skills em ~/.agork. O aplicativo será encerrado em seguida."
              : pending?.item.cascadeWarning}
          </Alert>

          {needsVaultPassword(pending) && (
            <PasswordInput
              label="Senha do Vault"
              description="Digite a senha mestre do Vault para autorizar esta exclusão."
              placeholder="Digite a senha do Vault"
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
              Cancelar
            </Button>
            <Button
              color="red"
              loading={busy}
              disabled={needsVaultPassword(pending) && !vaultPassword.trim()}
              onClick={() => void handleConfirmClear()}
            >
              {pending?.kind === "all" ? "Apagar tudo e fechar" : "Confirmar limpeza"}
            </Button>
          </Group>
        </Stack>
      </Modal>
    </Stack>
  );
}
