//! Estado compartilhado entre os comandos: banco, projeto aberto, execução e terminal.
//!
//! Cada parte fica atrás do seu próprio `Mutex`, para que um comando de terminal não espere
//! por uma execução de workflow, e vice-versa.

use std::fmt::Display;
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use agork_core::Project;
use agork_store::Store;

use crate::erro::ErroApp;
use crate::run::RunSession;
use crate::terminal::TerminalSession;

/// Pasta do agork na pasta pessoal do usuário.
const PASTA_DO_AGORK: &str = ".agork";
const ARQUIVO_DO_BANCO: &str = "agork.db";

pub struct AppState {
    pub store: Mutex<Store>,
    pub project: Mutex<Option<Project>>,
    pub run: Mutex<Option<RunSession>>,
    pub terminal: Mutex<Option<TerminalSession>>,
    /// Motivo pelo qual o banco em disco não pôde ser usado. `Some` = banco em memória.
    pub aviso_banco: Option<String>,
}

impl AppState {
    /// Abre `~/.agork/agork.db`. Se não for possível, usa um banco em memória e guarda o aviso
    /// para a interface mostrar: nesse caso nada do que for salvo sobrevive ao fechamento.
    pub fn new() -> Result<AppState, String> {
        let (store, aviso_banco) = abrir_banco()?;
        if let Some(aviso) = &aviso_banco {
            eprintln!("agork: {aviso}");
        }
        Ok(AppState {
            store: Mutex::new(store),
            project: Mutex::new(None),
            run: Mutex::new(None),
            terminal: Mutex::new(None),
            aviso_banco,
        })
    }
}

/// Abre o banco em disco; em caso de falha, cai para um banco em memória e devolve o motivo.
fn abrir_banco() -> Result<(Store, Option<String>), String> {
    let Some(pasta) = pasta_do_agork() else {
        return banco_em_memoria("a variável HOME não está definida".into());
    };
    if let Err(erro) = fs::create_dir_all(&pasta) {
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
