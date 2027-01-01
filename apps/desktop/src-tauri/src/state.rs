//! Estado compartilhado entre os comandos: banco, projeto aberto, execução e terminal.
//!
//! Cada parte fica atrás do seu próprio `Mutex`, para que um comando de terminal não espere
//! por uma execução de workflow, e vice-versa.

use std::fmt::Display;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use agork_core::Project;
use agork_store::{LocalVault, Store};

use crate::erro::ErroApp;
use crate::run::RunSession;
use crate::terminal::TerminalSession;

/// Pasta do agork na pasta pessoal do usuário.
const PASTA_DO_AGORK: &str = ".agork";
const ARQUIVO_DO_BANCO: &str = "agork.db";
const ARQUIVO_DO_VAULT: &str = "vault.enc";

pub struct AppState {
    pub store: Mutex<Store>,
    pub vault: Mutex<LocalVault>,
    pub project_vaults: Mutex<std::collections::HashMap<PathBuf, LocalVault>>,
    pub project: Mutex<Option<Project>>,
    pub runs: Mutex<std::collections::HashMap<String, RunSession>>,
    pub terminals: Mutex<std::collections::HashMap<String, TerminalSession>>,
    /// Motivo pelo qual o banco em disco não pôde ser usado. `Some` = banco em memória.
    pub aviso_banco: Option<String>,
}

impl AppState {
    /// Abre `~/.agork/agork.db`. Se não for possível, usa um banco em memória e guarda o aviso
    /// para a interface mostrar: nesse caso nada do que for salvo sobrevive ao fechamento.
    pub fn new() -> Result<AppState, String> {
        let (mut store, aviso_banco) = abrir_banco()?;
        if aviso_banco.is_none() {
            if let Err(error) =
                store.cancel_interrupted_quality_gates(chrono::Utc::now().timestamp_millis())
            {
                eprintln!("agork: não foi possível finalizar verificações interrompidas: {error}");
            }
            if let Err(erro) = migrar_arquivos_de_chat() {
                eprintln!("agork: não foi possível migrar anexos temporários: {erro}");
            }
        }
        if let Some(aviso) = &aviso_banco {
            eprintln!("agork: {aviso}");
        }
        let vault_path = pasta_do_agork()
            .map(|p| p.join(ARQUIVO_DO_VAULT))
            .unwrap_or_else(|| PathBuf::from(ARQUIVO_DO_VAULT));
        Ok(AppState {
            store: Mutex::new(store),
            vault: Mutex::new(LocalVault::open(vault_path)),
            project_vaults: Mutex::new(std::collections::HashMap::new()),
            project: Mutex::new(None),
            runs: Mutex::new(std::collections::HashMap::new()),
            terminals: Mutex::new(std::collections::HashMap::new()),
            aviso_banco,
        })
    }

    /// Bloqueia operações de escrita quando o banco caiu para memória.
    pub fn ensure_writable_store(&self) -> Result<(), ErroApp> {
        if let Some(aviso) = &self.aviso_banco {
            return Err(ErroApp::new(
                "store.read_only",
                format!("Edição bloqueada: {aviso}"),
            ));
        }
        Ok(())
    }
}

/// Retorna o aviso caso o banco em disco não tenha aberto e o app esteja usando banco em memória.
#[tauri::command]
pub fn get_store_warning(state: tauri::State<'_, AppState>) -> Option<String> {
    state.aviso_banco.clone()
}

/// Abre o banco em disco; em caso de falha, cai para um banco em memória e devolve o motivo.
fn abrir_banco() -> Result<(Store, Option<String>), String> {
    let Some(pasta) = pasta_do_agork() else {
        return banco_em_memoria("a variável HOME não está definida".into());
    };
    abrir_banco_em(&pasta)
}

fn abrir_banco_em(pasta: &Path) -> Result<(Store, Option<String>), String> {
    if let Err(erro) = fs::create_dir_all(pasta) {
        return banco_em_memoria(format!(
            "não foi possível criar {}: {erro}",
            pasta.display()
        ));
    }
    match Store::open(pasta.join(ARQUIVO_DO_BANCO)) {
        Ok(store) => Ok((store, None)),
        Err(erro) => banco_em_memoria(format!("falha ao abrir o banco: {erro}")),
    }
}

fn banco_em_memoria(motivo: String) -> Result<(Store, Option<String>), String> {
    let store = Store::open_in_memory().map_err(|erro| erro.to_string())?;
    let aviso = format!("{motivo}; usando banco em memória, nada será salvo");
    Ok((store, Some(aviso)))
}

/// `~/.agork`, a partir da variável `HOME`.
pub fn pasta_do_agork() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(PASTA_DO_AGORK))
}

/// Diretório permanente dos anexos e resultados de imagem das conversas.
pub fn pasta_de_arquivos_de_chat() -> Option<PathBuf> {
    pasta_do_agork().map(|pasta| pasta.join("chat-assets"))
}

/// Arquivo durável com o histórico das conversas independentes de projeto.
pub fn arquivo_de_historico_de_chat() -> Option<PathBuf> {
    pasta_do_agork().map(|pasta| pasta.join("chat-history.json"))
}

/// Copia os dados da antiga pasta temporária sem sobrescrever os que já foram migrados.
fn migrar_arquivos_de_chat() -> Result<(), String> {
    let origem = std::env::temp_dir().join("agork-chat");
    let Ok(tipo_origem) = fs::symlink_metadata(&origem).map(|metadata| metadata.file_type()) else {
        return Ok(());
    };
    if !tipo_origem.is_dir() || tipo_origem.is_symlink() {
        return Ok(());
    }
    let Some(destino) = pasta_de_arquivos_de_chat() else {
        return Ok(());
    };
    copiar_arquivos_sem_sobrescrever(&origem, &destino)
}

fn copiar_arquivos_sem_sobrescrever(origem: &Path, destino: &Path) -> Result<(), String> {
    fs::create_dir_all(destino).map_err(|erro| erro.to_string())?;
    for entrada in fs::read_dir(origem).map_err(|erro| erro.to_string())? {
        let entrada = entrada.map_err(|erro| erro.to_string())?;
        let tipo = entrada.file_type().map_err(|erro| erro.to_string())?;
        let destino_item = destino.join(entrada.file_name());
        if tipo.is_dir() {
            copiar_arquivos_sem_sobrescrever(&entrada.path(), &destino_item)?;
        } else if tipo.is_file() && !destino_item.exists() {
            fs::copy(entrada.path(), destino_item).map_err(|erro| erro.to_string())?;
        }
    }
    Ok(())
}

/// Trava um `Mutex` do estado. Um `Mutex` envenenado (pânico em outra thread) vira erro.
pub fn bloquear<T>(trava: &Mutex<T>) -> Result<MutexGuard<'_, T>, ErroApp> {
    trava.lock().map_err(|_| {
        ErroApp::new(
            "state.unavailable",
            "estado interno indisponível; reinicie o agork",
        )
    })
}

/// Falha técnica (banco, disco, terminal) para o frontend, com o detalhe como está.
pub fn erro_interno(erro: impl Display) -> ErroApp {
    ErroApp::interno(erro)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banco_inacessivel_retorna_aviso_e_bloqueia_edicao() {
        let temp = tempfile::tempdir().unwrap();
        let arquivo = temp.path().join("arquivo");
        fs::write(&arquivo, "conteúdo preservado").unwrap();
        let (store, aviso_banco) = abrir_banco_em(&arquivo).unwrap();
        assert!(aviso_banco.is_some());
        let state = AppState {
            store: Mutex::new(store),
            vault: Mutex::new(LocalVault::open(temp.path().join("vault.enc"))),
            project_vaults: Mutex::new(std::collections::HashMap::new()),
            project: Mutex::new(None),
            runs: Mutex::default(),
            terminals: Mutex::default(),
            aviso_banco,
        };
        assert_eq!(
            state.ensure_writable_store().unwrap_err().code,
            "store.read_only"
        );
        assert_eq!(fs::read_to_string(arquivo).unwrap(), "conteúdo preservado");
    }

    #[test]
    fn banco_em_disco_disponivel_permite_edicao() {
        let temp = tempfile::tempdir().unwrap();
        let (_, aviso) = abrir_banco_em(temp.path()).unwrap();
        assert!(aviso.is_none());
        assert!(temp.path().join(ARQUIVO_DO_BANCO).is_file());
    }
}
