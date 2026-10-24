import { useEffect, useState } from "react";
import { ActionIcon, Alert, Group, NavLink, ScrollArea, Stack, Text, Textarea, Tooltip } from "@mantine/core";
import { IconCheck, IconFile } from "@tabler/icons-react";
import { gravarArquivo, lerArquivo, listarDiretorio } from "../api/project";
import { useT, useTextoDoErro } from "./i18n";

interface Props {
  caminho: string | null;
}

// Visualiza e edita um arquivo do projeto. Salvar grava o conteúdo no disco.
export function PainelDocumento({ caminho }: Props) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const [texto, setTexto] = useState("");
  const [original, setOriginal] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [planos, setPlanos] = useState<string[]>([]);

  useEffect(() => {
    if (!caminho) return;
    lerArquivo(caminho)
      .then((conteudo) => {
        setTexto(conteudo);
        setOriginal(conteudo);
        setErro(null);
      })
      .catch((e) => setErro(textoDoErro(e)));
  }, [caminho]);

  useEffect(() => {
    listarDiretorio("plan")
      .then((itens) => setPlanos(itens.filter((item) => !item.isDir).map((item) => item.path)))
      .catch(() => setPlanos([]));
  }, [caminho]);

  if (!caminho) {
    return (
      <Stack gap="xs" p="sm" h="100%">
        <Text size="sm" fw={600}>{t("Planos")}</Text>
        {planos.length ? (
          <ScrollArea flex={1} mih={0}>
            {planos.map((plano) => <NavLink key={plano} label={plano.split("/").at(-1)} leftSection={<IconFile size={16} />} onClick={() => window.dispatchEvent(new CustomEvent("agork:plan-open", { detail: plano }))} />)}
          </ScrollArea>
        ) : <Text size="sm" c="dimmed">{t("Nenhum plano salvo.")}</Text>}
        <Text size="xs" c="dimmed">{t("Abra um arquivo pelo explorador.")}</Text>
      </Stack>
    );
  }

  const alterado = texto !== original;

  const salvar = async () => {
    try {
      await gravarArquivo(caminho, texto);
      setOriginal(texto);
      setErro(null);
    } catch (e) {
      setErro(textoDoErro(e));
    }
  };

  return (
    <Stack gap="xs" p="sm" h="100%">
      <Group justify="space-between" wrap="nowrap">
        <Text size="sm" truncate style={{ minWidth: 0 }}>
          {caminho}
          {alterado ? " •" : ""}
        </Text>
        <Tooltip label={t("Salvar")}>
          <ActionIcon variant="subtle" color="gray" aria-label={t("Salvar")} onClick={salvar} disabled={!alterado}>
            <IconCheck size={16} />
          </ActionIcon>
        </Tooltip>
      </Group>
      {erro && <Alert color="red" variant="light">{erro}</Alert>}
      <Textarea
        value={texto}
        onChange={(e) => setTexto(e.currentTarget.value)}
        styles={{ root: { flex: 1, minHeight: 0 }, wrapper: { height: "100%" }, input: { height: "100%", fontFamily: "Menlo, monospace", fontSize: 13 } }}
        style={{ flex: 1, minHeight: 0, display: "flex", flexDirection: "column" }}
        autosize={false}
      />
    </Stack>
  );
}
