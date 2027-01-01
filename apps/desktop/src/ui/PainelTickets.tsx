import { ActionIcon, Alert, Badge, Button, Group, Paper, Stack, Text, Tooltip } from "@mantine/core";
import { IconExternalLink, IconMessagePlus, IconRefresh } from "@tabler/icons-react";
import { invoke } from "@tauri-apps/api/core";
import type { JiraTicket } from "../api/jira";
import { useT, useTextoDoErro } from "./i18n";
import type { EstadoDoJira } from "./jira";

export function PainelTickets({ jira, onComecar }: {
  jira: EstadoDoJira;
  /** Ausente quando não há projeto aberto para receber a conversa. */
  onComecar?: (ticket: JiraTicket) => void;
}) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  return (
    <Stack gap="sm" p="sm" style={{ minHeight: 0, overflow: "auto" }}>
      <Group justify="space-between">
        <Text size="xs" c="dimmed">{t("Abertos e atribuídos a você")}</Text>
        <Tooltip label={t("Atualizar")}>
          <ActionIcon variant="subtle" color="gray" size="sm" loading={jira.carregando} onClick={jira.recarregar} aria-label={t("Atualizar")}>
            <IconRefresh size={15} />
          </ActionIcon>
        </Tooltip>
      </Group>
      {jira.erro != null && <Alert color="red" variant="light">{textoDoErro(jira.erro)}</Alert>}
      {!jira.carregando && jira.erro == null && jira.tickets.length === 0 && (
        <Text size="sm" c="dimmed">{t("Nenhum ticket aberto atribuído a você.")}</Text>
      )}
      {jira.tickets.map((ticket) => (
        <Paper key={ticket.url} withBorder radius="md" p="sm">
          <Stack gap={6}>
            <Group justify="space-between" wrap="nowrap">
              <Text size="xs" fw={600}>{ticket.key}</Text>
              <Badge size="xs" variant="light" color="gray">{ticket.status}</Badge>
            </Group>
            <Text size="sm">{ticket.summary}</Text>
            <Group gap="xs">
              {onComecar && (
                <Button size="compact-xs" variant="light" leftSection={<IconMessagePlus size={13} />} onClick={() => onComecar(ticket)}>
                  {t("Começar conversa")}
                </Button>
              )}
              <Button size="compact-xs" variant="subtle" color="gray" leftSection={<IconExternalLink size={13} />} onClick={() => void invoke("open_external_url", { url: ticket.url })}>
                {t("Abrir no Jira")}
              </Button>
            </Group>
          </Stack>
        </Paper>
      ))}
    </Stack>
  );
}
