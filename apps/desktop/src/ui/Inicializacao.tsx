import { useEffect, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Alert, Button, Center, Loader, Stack, Text } from "@mantine/core";

/** Só monta o aplicativo depois de confirmar a disponibilidade do banco. */
export function Inicializacao({ children }: { children: ReactNode }) {
  const [resultado, setResultado] = useState<{ aviso: string | null } | null>(null);
  const [falha, setFalha] = useState(false);
  const [tentativa, setTentativa] = useState(0);
  useEffect(() => {
    let ativo = true;
    void invoke<string | null>("get_store_warning").then(aviso => {
      if (ativo) setResultado({ aviso });
    }).catch(() => { if (ativo) setFalha(true); });
    return () => { ativo = false; };
  }, [tentativa]);

  if (resultado && !resultado.aviso) return children;
  if (!resultado && !falha) return <Center h="100vh"><Loader aria-label="Carregando" /></Center>;
  return <Center mih="100vh" p="lg">
    <Stack maw={540} w="100%">
      <Alert color="red" title="Banco de dados indisponível" role="alert">
        {resultado?.aviso
          ? <><Text size="sm">{resultado.aviso}</Text><Text size="sm" mt="xs">A edição está bloqueada para evitar perda de dados. Corrija o acesso a ~/.agork/agork.db e reinicie o aplicativo.</Text></>
          : <Text size="sm">Não foi possível verificar o banco de dados. A edição permanece bloqueada.</Text>}
      </Alert>
      {falha && <Button onClick={() => { setFalha(false); setTentativa(n => n + 1); }}>Tentar novamente</Button>}
    </Stack>
  </Center>;
}
