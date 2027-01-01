import { useEffect, useState } from "react";
import { Alert, Badge, Button, Group, Paper, Stack, Text } from "@mantine/core";
import { IconTicket } from "@tabler/icons-react";
import { cancelarConexaoJira, conectarJira, desconectarJira, jiraConectado } from "../api/jira";
import { useT, useTextoDoErro } from "./i18n";
import { avisarMudancaNoJira } from "./jira";

export function ModuloJira() {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const [conectado, setConectado] = useState(false);
  const [entrando, setEntrando] = useState(false);
  const [erro, setErro] = useState<string | null>(null);

  useEffect(() => {
    void jiraConectado().then((ligado) => setConectado(ligado === true)).catch(() => setConectado(false));
  }, []);

  const conectar = async () => {
    setEntrando(true);
    setErro(null);
    try {
      await conectarJira();
      setConectado(true);
      avisarMudancaNoJira();
    } catch (falha) {
      setErro(textoDoErro(falha));
    } finally {
      setEntrando(false);
    }
  };

  const desconectar = async () => {
    setErro(null);
    try {
      await desconectarJira();
      setConectado(false);
      avisarMudancaNoJira();
    } catch (falha) {
      setErro(textoDoErro(falha));
    }
  };

  return (
    <Paper withBorder radius="md" p="md" w="100%" maw={560}>
      <Stack gap="sm">
        <Group justify="space-between" wrap="nowrap">
          <Group gap="sm" wrap="nowrap">
            <IconTicket size={22} stroke={1.5} />
            <Text fw={600}>Jira Cloud</Text>
          </Group>
          {conectado && <Badge color="green" variant="light">{t("Conectado")}</Badge>}
        </Group>
        <Text size="sm" c="dimmed">
          {t("Mostra os seus tickets na coluna lateral e deixa os agentes consultarem e atualizarem o Jira com a sua conta.")}
        </Text>
        {erro && <Alert color="red" variant="light">{erro}</Alert>}
        {entrando ? (
          <Group gap="sm">
            <Button loading>{t("Conectar")}</Button>
            <Button variant="default" onClick={() => void cancelarConexaoJira()}>{t("Cancelar")}</Button>
            <Text size="xs" c="dimmed">{t("Conclua o login no navegador.")}</Text>
          </Group>
        ) : conectado ? (
          <Group>
            <Button variant="default" onClick={() => void desconectar()}>{t("Desconectar")}</Button>
          </Group>
        ) : (
          <Group>
            <Button onClick={() => void conectar()}>{t("Conectar")}</Button>
          </Group>
        )}
      </Stack>
    </Paper>
  );
}
