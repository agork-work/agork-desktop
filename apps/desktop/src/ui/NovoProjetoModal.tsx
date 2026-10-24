import { useState } from "react";
import { ActionIcon, Alert, Button, Group, Modal, SegmentedControl, Stack, Text, TextInput, Tooltip } from "@mantine/core";
import { IconFolderOpen } from "@tabler/icons-react";
import { abrirProjetoPorCaminho, criarProjetoEm, escolherPasta } from "../api/project";
import type { ProjectInfo } from "../api/types";
import { useT, useTextoDoErro } from "./i18n";

interface Props {
  aberto: boolean;
  onFechar: () => void;
  onCriado: (projeto: ProjectInfo) => void;
}

// Modal para criar um projeto novo ou abrir uma pasta existente como projeto.
export function NovoProjetoModal({ aberto, onFechar, onCriado }: Props) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const [modo, setModo] = useState<"criar" | "importar">("criar");
  const [nome, setNome] = useState("");
  const [pastaPai, setPastaPai] = useState<string | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [ocupado, setOcupado] = useState(false);

  const escolher = async () => {
    try {
      const pasta = await escolherPasta();
      if (pasta) setPastaPai(pasta);
    } catch (e) {
      setErro(textoDoErro(e));
    }
  };

  const concluir = async () => {
    if (modo === "criar" && !nome.trim()) return setErro(t("Digite o nome do projeto"));
    if (!pastaPai) return setErro(t(modo === "criar" ? "Escolha a pasta onde o projeto será criado" : "Escolha a pasta do projeto para importar"));
    setOcupado(true);
    setErro(null);
    try {
      const projeto = modo === "criar"
        ? await criarProjetoEm(pastaPai, nome.trim())
        : await abrirProjetoPorCaminho(pastaPai);
      onCriado(projeto);
      setNome("");
      setPastaPai(null);
      setModo("criar");
      onFechar();
    } catch (e) {
      setErro(textoDoErro(e));
    } finally {
      setOcupado(false);
    }
  };

  return (
    <Modal opened={aberto} onClose={onFechar} title={t("Novo projeto")} centered>
      <Stack>
        <SegmentedControl
          value={modo}
          onChange={(value) => { setModo(value as "criar" | "importar"); setPastaPai(null); setErro(null); }}
          data={[
            { label: t("Criar pasta nova"), value: "criar" },
            { label: t("Importar projeto existente"), value: "importar" },
          ]}
        />
        {modo === "criar" ? (
          <TextInput
            label={t("Nome")}
            placeholder={t("meu-projeto")}
            value={nome}
            onChange={(e) => setNome(e.currentTarget.value)}
            data-autofocus
          />
        ) : (
          <Text size="sm" c="dimmed">{t("A pasta será aberta como projeto sem copiar ou alterar os arquivos.")}</Text>
        )}
        <Group justify="space-between" wrap="nowrap">
          <Text size="sm" c="dimmed" truncate>
            {pastaPai ?? t("Nenhuma pasta escolhida")}
          </Text>
          <Tooltip label={t(modo === "criar" ? "Escolher pasta" : "Escolher pasta do projeto")}>
            <ActionIcon variant="default" size="lg" onClick={escolher} aria-label={t(modo === "criar" ? "Escolher pasta" : "Escolher pasta do projeto")}>
              <IconFolderOpen size={18} stroke={1.6} />
            </ActionIcon>
          </Tooltip>
        </Group>
        {erro && (
          <Alert color="red" variant="light">
            {erro}
          </Alert>
        )}
        <Group justify="flex-end">
          <Button variant="subtle" onClick={onFechar}>
            {t("Cancelar")}
          </Button>
          <Button onClick={concluir} loading={ocupado}>
            {t(modo === "criar" ? "Criar projeto" : "Importar projeto")}
          </Button>
        </Group>
      </Stack>
    </Modal>
  );
}
