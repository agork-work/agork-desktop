//! Notificações nativas do sistema operacional (macOS, Linux e Windows).

use std::process::Command;

use crate::erro::ErroApp;

#[cfg(any(target_os = "macos", test))]
fn escape_applescript(input: &str) -> String {
    input
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\r', '\n'], " ")
}

/// Dispara uma notificação nativa do SO sem bloquear o loop de eventos do Tauri.
#[tauri::command]
pub fn send_os_notification(title: String, body: String) -> Result<(), ErroApp> {
    let clean_title = title.trim();
    let clean_body = body.trim();
    if clean_title.is_empty() && clean_body.is_empty() {
        return Ok(());
    }

    #[cfg(target_os = "macos")]
    {
        let script = format!(
            "display notification \"{}\" with title \"{}\"",
            escape_applescript(clean_body),
            escape_applescript(if clean_title.is_empty() {
                "Agork"
            } else {
                clean_title
            }),
        );
        let _ = Command::new("osascript").arg("-e").arg(script).spawn();
    }

    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("notify-send")
            .arg(if clean_title.is_empty() {
                "Agork"
            } else {
                clean_title
            })
            .arg(clean_body)
            .spawn();
    }

    #[cfg(target_os = "windows")]
    {
        let escaped_title = clean_title.replace('\'', "''");
        let escaped_body = clean_body.replace('\'', "''");
        let ps = format!(
            "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; \
             $t = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02); \
             $n = $t.GetElementsByTagName('text'); $n[0].AppendChild($t.CreateTextNode('{}')) | Out-Null; $n[1].AppendChild($t.CreateTextNode('{}')) | Out-Null; \
             [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Agork').Show([Windows.UI.Notifications.ToastNotification]::new($t))",
            if escaped_title.is_empty() { "Agork" } else { &escaped_title },
            escaped_body
        );
        let _ = Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps])
            .spawn();
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::escape_applescript;

    #[test]
    fn escapes_quotes_and_newlines_for_applescript() {
        assert_eq!(
            escape_applescript("Olá \"mundo\"\nlinha 2"),
            "Olá \\\"mundo\\\" linha 2"
        );
    }
}
