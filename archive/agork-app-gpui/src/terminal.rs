//! Terminal interno (Plano 1, passo 1.6): shell do usuário num PTY, com estado mantido pelo
//! `alacritty_terminal` e renderização linha a linha no GPUI.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::tty;

/// Tamanho de célula aproximado para a fonte monoespaçada da interface (em pixels).
pub const CELL_WIDTH: f32 = 7.8;
pub const CELL_HEIGHT: f32 = 17.0;

#[derive(Clone)]
pub struct Proxy;

impl EventListener for Proxy {
    fn send_event(&self, _event: Event) {}
}

/// Dimensões do terminal em linhas e colunas, usadas pelo `Term` e pelo PTY.
#[derive(Clone, Copy)]
pub struct TermSize {
    pub lines: usize,
    pub columns: usize,
}

impl Dimensions for TermSize {
    fn total_lines(&self) -> usize {
        self.lines
    }

    fn screen_lines(&self) -> usize {
        self.lines
    }

    fn columns(&self) -> usize {
        self.columns
    }
}

/// Conteúdo visível do terminal: linhas de texto e posição do cursor (linha, coluna) na tela.
pub struct Snapshot {
    pub lines: Vec<String>,
    pub cursor: Option<(usize, usize)>,
}

pub struct TerminalSession {
    term: Arc<FairMutex<Term<Proxy>>>,
    sender: EventLoopSender,
    size: TermSize,
}

impl TerminalSession {
    /// Abre o shell do usuário. Se `working_directory` for dado, o shell começa nele.
    pub fn spawn(size: TermSize, working_directory: Option<PathBuf>) -> std::io::Result<Self> {
        let window_size = WindowSize {
            num_lines: size.lines as u16,
            num_cols: size.columns as u16,
            cell_width: CELL_WIDTH as u16,
            cell_height: CELL_HEIGHT as u16,
        };
        let options = tty::Options {
            working_directory,
            ..tty::Options::default()
        };
        let pty = tty::new(&options, window_size, 0)?;

        let term = Term::new(Config::default(), &size, Proxy);
        let term = Arc::new(FairMutex::new(term));

        let event_loop = EventLoop::new(term.clone(), Proxy, pty, false, false)?;
        let sender = event_loop.channel();
        let _io_thread = event_loop.spawn();

        Ok(Self { term, sender, size })
    }

    /// Envia bytes para a entrada do shell.
    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let _ = self.sender.send(Msg::Input(bytes.into()));
    }

    /// Ajusta o terminal a um novo tamanho: a grade interna e o PTY (para o shell reformatar).
    pub fn resize(&mut self, size: TermSize) {
        if size.lines == self.size.lines && size.columns == self.size.columns {
            return;
        }
        self.term.lock().resize(size);
        let _ = self.sender.send(Msg::Resize(WindowSize {
            num_lines: size.lines as u16,
            num_cols: size.columns as u16,
            cell_width: CELL_WIDTH as u16,
            cell_height: CELL_HEIGHT as u16,
        }));
        self.size = size;
    }

    /// Linhas visíveis como texto, na ordem de exibição, com a posição do cursor.
    pub fn snapshot(&self) -> Snapshot {
        let term = self.term.lock();
        let content = term.renderable_content();
        let offset = content.display_offset as i32;
        let mut lines = vec![String::with_capacity(self.size.columns); self.size.lines];
        for indexed in content.display_iter {
            let row = (indexed.point.line.0 + offset) as usize;
            if let Some(line) = lines.get_mut(row) {
                let c = indexed.cell.c;
                line.push(if c == '\0' { ' ' } else { c });
            }
        }
        let cursor_point = content.cursor.point;
        let cursor_row = cursor_point.line.0 + offset;
        let cursor = (cursor_row >= 0 && (cursor_row as usize) < self.size.lines)
            .then_some((cursor_row as usize, cursor_point.column.0));
        Snapshot { lines, cursor }
    }
}

/// Converte uma tecla do GPUI na sequência de bytes que o shell espera.
pub fn keystroke_bytes(key: &str, key_char: Option<&str>, control: bool) -> Option<Vec<u8>> {
    let bytes: Vec<u8> = match key {
        "enter" => b"\r".to_vec(),
        "backspace" => vec![0x7f],
        "tab" => b"\t".to_vec(),
        "escape" => vec![0x1b],
        "up" => b"\x1b[A".to_vec(),
        "down" => b"\x1b[B".to_vec(),
        "right" => b"\x1b[C".to_vec(),
        "left" => b"\x1b[D".to_vec(),
        "home" => b"\x1b[H".to_vec(),
        "end" => b"\x1b[F".to_vec(),
        "delete" => b"\x1b[3~".to_vec(),
        _ if control && key.len() == 1 => {
            let c = key.as_bytes()[0].to_ascii_lowercase();
            if c.is_ascii_lowercase() {
                vec![c - b'a' + 1]
            } else {
                return None;
            }
        }
        _ => match key_char {
            Some(text) if !text.is_empty() => text.as_bytes().to_vec(),
            _ => return None,
        },
    };
    Some(bytes)
}

/// Intervalo de atualização da tela enquanto o shell produz saída.
pub const REFRESH_INTERVAL: Duration = Duration::from_millis(33);

impl Drop for TerminalSession {
    fn drop(&mut self) {
        let _ = self.sender.send(Msg::Shutdown);
    }
}

#[cfg(test)]
mod tests {
    use super::keystroke_bytes;

    #[test]
    fn texto_comum_vai_como_utf8() {
        assert_eq!(keystroke_bytes("a", Some("a"), false), Some(b"a".to_vec()));
        assert_eq!(
            keystroke_bytes("ç", Some("ç"), false),
            Some("ç".as_bytes().to_vec())
        );
    }

    #[test]
    fn teclas_de_controle_viram_bytes_do_shell() {
        assert_eq!(keystroke_bytes("enter", None, false), Some(b"\r".to_vec()));
        assert_eq!(keystroke_bytes("backspace", None, false), Some(vec![0x7f]));
        assert_eq!(keystroke_bytes("up", None, false), Some(b"\x1b[A".to_vec()));
        assert_eq!(keystroke_bytes("c", Some("c"), true), Some(vec![0x03]));
    }

    #[test]
    fn tecla_sem_texto_nao_gera_entrada() {
        assert_eq!(keystroke_bytes("shift", None, false), None);
    }
}
