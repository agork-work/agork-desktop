//! Aprovação interativa de `sudo` no chat (Linux): pede permissão e senha ao usuário pela UI
//! e mantém a senha apenas em memória por uma sessão curta.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use agork_core::runner::SudoApprover;
use tauri::{AppHandle, Emitter};
use zeroize::Zeroizing;

pub const EVENTO_SUDO: &str = "sudo-request";
const VALIDADE_SESSAO: Duration = Duration::from_secs(5 * 60);
const TEMPO_RESPOSTA: Duration = Duration::from_secs(180);

type Pendentes = Mutex<HashMap<String, Sender<Option<String>>>>;
type Sessao = Mutex<Option<(Zeroizing<String>, Instant)>>;

fn pendentes() -> &'static Pendentes {
    static P: OnceLock<Pendentes> = OnceLock::new();
    P.get_or_init(Default::default)
}

fn sessao() -> &'static Sessao {
    static S: OnceLock<Sessao> = OnceLock::new();
    S.get_or_init(Default::default)
}

fn comando_para_exibicao(command: &str, password: Option<&str>) -> String {
    let mut sanitized = command.to_string();
    if let Some(password) = password.filter(|value| !value.is_empty()) {
        sanitized = sanitized.replace(password, "***");
    }
    agork_adapters::tool_sanitize::redact_common_secrets(&sanitized)
}

fn evento_autorizado(command: &str, password: &str, cached: bool) -> serde_json::Value {
    serde_json::json!({ "command": comando_para_exibicao(command, Some(password)), "cached": cached })
}

/// Resposta do usuário ao pedido (`None` = negado). Chamado pelo comando Tauri.
pub fn responder(request_id: &str, password: Option<String>) -> bool {
    let tx = pendentes()
        .lock()
        .ok()
        .and_then(|mut m| m.remove(request_id));
    match tx {
        Some(tx) => tx.send(password).is_ok(),
        None => false,
    }
}

pub struct TauriSudoApprover {
    pub app: AppHandle,
}

impl std::fmt::Debug for TauriSudoApprover {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TauriSudoApprover")
    }
}

impl SudoApprover for TauriSudoApprover {
    fn request_password(&self, command: &str) -> Option<String> {
        // Sessão curta: reaproveita a senha já aprovada, mas sempre notifica a UI sobre cada comando executado (#103).
        if let Ok(mut s) = sessao().lock() {
            match s.as_ref() {
                Some((pw, t)) if t.elapsed() < VALIDADE_SESSAO => {
                    let _ = self
                        .app
                        .emit("sudo-executed", evento_autorizado(command, pw, true));
                    return Some(pw.to_string());
                }
                _ => *s = None,
            }
        }
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = format!("sudo-{}", SEQ.fetch_add(1, Ordering::Relaxed));
        let (tx, rx) = mpsc::channel();
        pendentes().lock().ok()?.insert(id.clone(), tx);
        let _ = self.app.emit(
            EVENTO_SUDO,
            serde_json::json!({ "requestId": id, "command": comando_para_exibicao(command, None) }),
        );
        let resposta = match rx.recv_timeout(TEMPO_RESPOSTA) {
            Ok(answer) => answer,
            Err(_) => {
                let _ = self.app.emit(
                    "sudo-request-expired",
                    serde_json::json!({ "requestId": id }),
                );
                None
            }
        };
        if let Ok(mut m) = pendentes().lock() {
            m.remove(&id);
        }
        let pw = resposta.filter(|p| !p.is_empty())?;
        if let Ok(mut s) = sessao().lock() {
            *s = Some((Zeroizing::new(pw.clone()), Instant::now()));
        }
        let _ = self
            .app
            .emit("sudo-executed", evento_autorizado(command, &pw, false));
        Some(pw)
    }

    fn invalidate(&self) {
        if let Ok(mut s) = sessao().lock() {
            *s = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eventos_de_sudo_mostram_comando_sem_senha() {
        for cached in [true, false] {
            let event = evento_autorizado("sudo echo senha-sintetica", "senha-sintetica", cached);
            assert_eq!(event["command"], "sudo echo ***");
            assert_eq!(event["cached"], cached);
            assert!(!event.to_string().contains("senha-sintetica"));
        }
        assert_eq!(comando_para_exibicao("sudo echo ok", None), "sudo echo ok");
    }
}
