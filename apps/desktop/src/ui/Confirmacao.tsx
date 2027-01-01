import { createContext, useCallback, useContext, useRef, useState, type ReactNode } from "react";
import { Button, Group, Modal, ScrollArea, Stack, Text } from "@mantine/core";
import { useT } from "./i18n";

export interface PedidoConfirmacao {
  titulo: string;
  texto: string;
  /** Verbo do botão, ex.: "Excluir". */
  acao: string;
}

type Confirmar = (pedido: PedidoConfirmacao) => Promise<boolean>;

const ConfirmacaoContext = createContext<Confirmar>(async () => false);

/** Uma única janela de confirmação para ações que apagam ou desligam algo. */
export function ConfirmacaoProvider({ children }: { children: ReactNode }) {
  const t = useT();
  const [pedido, setPedido] = useState<PedidoConfirmacao | null>(null);
  const [aberto, setAberto] = useState(false);
  const resolver = useRef<((ok: boolean) => void) | null>(null);

  const confirmar = useCallback<Confirmar>((novo) => {
    resolver.current?.(false);
    setPedido(novo);
    setAberto(true);
    return new Promise((resolve) => { resolver.current = resolve; });
  }, []);

  const responder = (ok: boolean) => {
    resolver.current?.(ok);
    resolver.current = null;
    setAberto(false);
  };

  return (
    <ConfirmacaoContext.Provider value={confirmar}>
      {children}
      <Modal opened={aberto} onClose={() => responder(false)} title={pedido?.titulo} centered size="sm" zIndex={400}>
        <Stack gap="md">
          <ScrollArea.Autosize mah={320} type="auto">
            <Text size="sm" style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>{pedido?.texto}</Text>
          </ScrollArea.Autosize>
          <Group justify="flex-end" gap="xs">
            <Button variant="default" onClick={() => responder(false)} data-autofocus>{t("Cancel")}</Button>
            <Button color="red" onClick={() => responder(true)}>{pedido?.acao}</Button>
          </Group>
        </Stack>
      </Modal>
    </ConfirmacaoContext.Provider>
  );
}

/** `await confirmar({...})` devolve `true` só se a pessoa confirmar. */
export function useConfirmar() {
  return useContext(ConfirmacaoContext);
}
