//! Terminal do usuário: o shell roda num PTY (`portable-pty`). Uma thread lê a saída e a envia
//! ao frontend pelo evento `terminal-data`; a entrada entra pelo `terminal_write`.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::thread;

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use tauri::{AppHandle, Emitter};

use crate::dto::TerminalDataDto;
use crate::erro::ErroApp;
use crate::state::erro_interno;

/// Evento que leva a saída do shell ao frontend.
pub const EVENTO_TERMINAL: &str = "terminal-data";
/// Shell usado quando `$SHELL` não está definido.
const SHELL_PADRAO: &str = "/bin/zsh";
const TAMANHO_DE_LEITURA: usize = 4096;

pub struct TerminalSession {
    mestre: Box<dyn MasterPty + Send>,
    escrita: Box<dyn Write + Send>,
    filho: Box<dyn Child + Send + Sync>,
}

impl TerminalSession {
    /// Abre o shell do usuário no `cwd` informado, com o tamanho pedido.
    pub fn iniciar(
        app: AppHandle,
        id: String,
        cwd: PathBuf,
        cols: u16,
        rows: u16,
    ) -> Result<TerminalSession, ErroApp> {
        let sistema = native_pty_system();
        let par = sistema.openpty(tamanho(cols, rows)).map_err(erro_interno)?;

        let mut comando = CommandBuilder::new(shell());
        comando.cwd(&cwd);
        comando.env("TERM", "xterm-256color");
        for (key, value) in agork_adapters::process::project_git_environment(&cwd) {
            comando.env(key, value);
        }
        let filho = par.slave.spawn_command(comando).map_err(erro_interno)?;
        // O lado escravo fica só com o processo filho; se ficasse aberto aqui, a leitura nunca
        // receberia EOF quando o shell terminasse.
        drop(par.slave);

        let leitor = par.master.try_clone_reader().map_err(erro_interno)?;
        let escrita = par.master.take_writer().map_err(erro_interno)?;

        // ID da sessão filtra a saída no frontend quando há várias abas abertas.
        thread::spawn(move || ler_saida(app, id, leitor));

        Ok(TerminalSession {
            mestre: par.master,
            escrita,
            filho,
        })
    }

    /// Envia bytes digitados pelo usuário ao shell.
    pub fn escrever(&mut self, dados: &[u8]) -> Result<(), ErroApp> {
        self.escrita.write_all(dados).map_err(erro_interno)?;
        self.escrita.flush().map_err(erro_interno)
    }

    pub fn redimensionar(&self, cols: u16, rows: u16) -> Result<(), ErroApp> {
        self.mestre
            .resize(tamanho(cols, rows))
            .map_err(erro_interno)
    }

    /// Encerra o shell. A espera pelo processo acontece numa thread própria, para não travar.
    pub fn encerrar(self) {
        let TerminalSession {
            mut filho,
            mestre,
            escrita,
        } = self;
        let _ = filho.kill();
        drop(escrita);
        drop(mestre);
        thread::spawn(move || {
            let _ = filho.wait();
        });
    }
}

fn tamanho(cols: u16, rows: u16) -> PtySize {
    PtySize {
        rows: rows.max(1),
        cols: cols.max(1),
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// Shell do usuário: `$SHELL`, ou zsh se a variável não existir ou estiver vazia.
fn shell() -> String {
    std::env::var("SHELL")
        .ok()
        .filter(|valor| !valor.trim().is_empty())
        .unwrap_or_else(|| SHELL_PADRAO.to_string())
}

/// Lê a saída do PTY até o fim e a emite em trechos de texto.
fn ler_saida(app: AppHandle, id: String, mut leitor: Box<dyn Read + Send>) {
    let mut buffer = [0u8; TAMANHO_DE_LEITURA];
    let mut pendente: Vec<u8> = Vec::new();
    loop {
        match leitor.read(&mut buffer) {
            Ok(0) => break,
            Ok(lidos) => {
                pendente.extend_from_slice(&buffer[..lidos]);
                let texto = decodificar_trecho(&mut pendente);
                emitir_saida(&app, &id, texto);
            }
            Err(erro) if erro.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    if !pendente.is_empty() {
        emitir_saida(&app, &id, String::from_utf8_lossy(&pendente).into_owned());
    }
}

fn emitir_saida(app: &AppHandle, id: &str, texto: String) {
    if texto.is_empty() {
        return;
    }
    let _ = app.emit(
        EVENTO_TERMINAL,
        TerminalDataDto {
            id: id.to_owned(),
            data: texto,
        },
    );
}

/// Converte bytes em texto UTF-8 sem perder caracteres partidos entre dois trechos.
///
/// Bytes inválidos viram U+FFFD. Uma sequência incompleta no fim fica em `pendente` para o
/// próximo trecho completar.
pub fn decodificar_trecho(pendente: &mut Vec<u8>) -> String {
    let mut saida = String::new();
    loop {
        match std::str::from_utf8(pendente) {
            Ok(texto) => {
                saida.push_str(texto);
                pendente.clear();
                return saida;
            }
            Err(erro) => {
                let valido = erro.valid_up_to();
                saida.push_str(&String::from_utf8_lossy(&pendente[..valido]));
                match erro.error_len() {
                    Some(tamanho) => {
                        saida.push('\u{FFFD}');
                        pendente.drain(..valido + tamanho);
                    }
                    None => {
                        pendente.drain(..valido);
                        return saida;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texto_completo_sai_de_uma_vez() {
        let mut pendente = b"ola mundo".to_vec();
        assert_eq!(decodificar_trecho(&mut pendente), "ola mundo");
        assert!(pendente.is_empty());
    }

    #[test]
    fn caractere_partido_entre_trechos_e_completado() {
        // "é" ocupa dois bytes: 0xC3 0xA9.
        let mut pendente = vec![b'a', 0xC3];
        assert_eq!(decodificar_trecho(&mut pendente), "a");
        assert_eq!(pendente, vec![0xC3]);

        pendente.push(0xA9);
        assert_eq!(decodificar_trecho(&mut pendente), "é");
        assert!(pendente.is_empty());
    }

    #[test]
    fn byte_invalido_vira_substituto() {
        let mut pendente = vec![b'x', 0xFF, b'y'];
        assert_eq!(decodificar_trecho(&mut pendente), "x\u{FFFD}y");
        assert!(pendente.is_empty());
    }

    #[test]
    fn tamanho_nunca_e_zero() {
        let tam = tamanho(0, 0);
        assert_eq!((tam.cols, tam.rows), (1, 1));
    }
}
