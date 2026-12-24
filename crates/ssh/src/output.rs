//! What the connection writes into the terminal before the shell starts: status lines, and text
//! the server sends for the user to read during login (the SSH banner, and keyboard-interactive
//! instructions that come without any question, such as a single sign-on link).

use std::sync::{Arc, Mutex};

use bytes::Bytes;
use tokio::sync::mpsc;

#[derive(Clone)]
pub(crate) struct Output(pub(crate) mpsc::Sender<Bytes>);

impl Output {
    pub(crate) async fn raw(&self, data: Bytes) -> bool {
        self.0.send(data).await.is_ok()
    }

    /// A status line in the terminal, dimmed unless it carries its own colors.
    pub(crate) async fn status(&self, text: &str) {
        self.line(&format!("\x1b[2m{text}\x1b[0m")).await;
    }

    pub(crate) async fn line(&self, text: &str) {
        let _ = self.0.send(Bytes::from(format!("{text}\r\n"))).await;
    }

    /// Text from the server, shown as plain text: an optional bold title, then the body.
    /// Control characters are removed first, so the server can't move the cursor, change
    /// colors or set the window title. Returns false when there was nothing to show.
    pub(crate) async fn server_text(&self, title: &str, body: &str) -> bool {
        let (title, body) = (clean(title), clean(body));
        if title.is_empty() && body.is_empty() {
            return false;
        }
        let mut text = String::new();
        if !title.is_empty() {
            text.push_str(&format!("\x1b[1m{title}\x1b[0m\r\n"));
        }
        if !body.is_empty() {
            text.push_str(&body);
            text.push_str("\r\n");
        }
        if text.contains("https://") || text.contains("http://") {
            let click = if cfg!(target_os = "macos") {
                "⌘-click"
            } else {
                "Ctrl-click"
            };
            text.push_str(&format!(
                "\x1b[2m{click} a link to open it in your browser.\x1b[0m\r\n"
            ));
        }
        self.raw(Bytes::from(text)).await
    }
}

/// Where the connection's handler writes the server's banner. It's filled only while logging
/// in: a connection can outlive its first pane (split panes and jump hosts share it), and a
/// copy of the pane's output kept for longer would hold that pane's output open.
pub(crate) type LoginOutput = Arc<Mutex<Option<Output>>>;

/// Empties a [`LoginOutput`] when dropped, on every way out of the login.
pub(crate) struct LoginOutputGuard(pub(crate) LoginOutput);

impl Drop for LoginOutputGuard {
    fn drop(&mut self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

/// Server text made safe to print: line breaks become `\r\n`, tabs stay, and every other
/// control character (including escape sequences' ESC, and Unicode bidi overrides) is dropped.
/// Blank lines at the start and end are trimmed, and trailing spaces on each line.
pub(crate) fn clean(text: &str) -> String {
    let kept: String = text
        .chars()
        .filter(|&c| c == '\n' || c == '\t' || !(c.is_control() || is_bidi_control(c)))
        .collect();
    let lines: Vec<&str> = kept.lines().map(str::trim_end).collect();
    let start = lines
        .iter()
        .position(|l| !l.is_empty())
        .unwrap_or(lines.len());
    let end = lines
        .iter()
        .rposition(|l| !l.is_empty())
        .map_or(start, |i| i + 1);
    lines[start..end].join("\r\n")
}

/// Characters that reorder text on screen, so what's shown differs from what's there.
fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_text_and_line_breaks() {
        assert_eq!(
            clean("Open https://sso.example/device\nCode: ABCD\n"),
            "Open https://sso.example/device\r\nCode: ABCD"
        );
        assert_eq!(clean("a\r\nb\tc"), "a\r\nb\tc");
        assert_eq!(
            clean("\n\nhello  \n\n\nworld\n\n"),
            "hello\r\n\r\n\r\nworld"
        );
        assert_eq!(clean("Grüße ✓"), "Grüße ✓");
    }

    #[test]
    fn drops_control_characters() {
        assert_eq!(clean("\x1b[31mred\x1b[0m"), "[31mred[0m");
        assert_eq!(clean("\x1b]0;title\x07bell"), "]0;titlebell");
        assert_eq!(clean("a\rb\x08c\x00d\u{9b}e"), "abcde");
        assert_eq!(clean("evil\u{202E}txt.exe"), "eviltxt.exe");
    }

    #[test]
    fn nothing_to_show() {
        assert_eq!(clean(""), "");
        assert_eq!(clean("\n \x1b\n"), "");
    }
}
