//! Guest/runtime diagnostics (D66, D89).
//!
//! Runtime messages (missing DLLs, fail-visible thunks) arrive through
//! `MinwineLog`. Fatal faults and panics use the separate D94 terminal path.
//! Every line is printed as `minwine[guest]: ...`, distinct from the host's
//! `minwine: ...` lines, with control characters and invalid UTF-8
//! escaped, so a message can neither forge a second line nor send a
//! terminal escape sequence. The number of messages is capped.

use std::io::Write;
use std::sync::{Arc, Mutex};

/// The prefix of every guest diagnostic line.
pub const PREFIX: &str = "minwine[guest]: ";

/// Most `MinwineLog` messages printed per process; the next one prints a
/// single "suppressed" line, and the rest are dropped (D67).
pub const MAX_MESSAGES: u32 = 64;

/// `bytes` as one printable line: valid UTF-8 kept, control characters
/// (newlines included) and invalid bytes written as `\xNN`, `\u{..}` or
/// the usual `\n`, `\t`, `\r` escapes. One trailing newline is dropped.
pub fn sanitize(bytes: &[u8]) -> String {
    let bytes = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        for c in chunk.valid().chars() {
            match c {
                '\n' => out.push_str("\\n"),
                '\t' => out.push_str("\\t"),
                '\r' => out.push_str("\\r"),
                '\\' => out.push_str("\\\\"),
                c if c.is_control() || matches!(c, '\u{2028}'..='\u{202E}' | '\u{2066}'..='\u{2069}') => {
                    out.push_str(&format!("\\u{{{:x}}}", c as u32))
                }
                c => out.push(c),
            }
        }
        for b in chunk.invalid() {
            out.push_str(&format!("\\x{b:02x}"));
        }
    }
    out
}

/// Where guest diagnostics go, with the per-process cap.
pub struct Diagnostics {
    out: Arc<Mutex<Box<dyn Write + Send>>>,
    printed: u32,
}

impl std::fmt::Debug for Diagnostics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Diagnostics").field("printed", &self.printed).finish_non_exhaustive()
    }
}

impl Diagnostics {
    pub fn new(out: Box<dyn Write + Send>) -> Self {
        Diagnostics { out: Arc::new(Mutex::new(out)), printed: 0 }
    }

    /// The host process's stderr.
    pub fn stderr() -> Self {
        Self::new(Box::new(std::io::stderr()))
    }

    /// Select and count a message under the NT lock; write it afterwards.
    pub fn prepare(&mut self, bytes: &[u8]) -> Option<DiagnosticWrite> {
        if self.printed > MAX_MESSAGES {
            return None;
        }
        self.printed += 1;
        let line = if self.printed > MAX_MESSAGES {
            format!("{PREFIX}(further guest messages suppressed)\n")
        } else {
            format!("{PREFIX}{}\n", sanitize(bytes))
        };
        Some(DiagnosticWrite { out: self.out.clone(), line })
    }

    /// A line writer for host code that has no NT layer at hand (the
    /// prefix region's lock diagnostic, D537): each call writes one
    /// sanitized line. Not counted against the guest's message limit.
    pub fn line_writer(&self) -> impl Fn(&str) + Send + Sync + 'static {
        let out = self.out.clone();
        move |m: &str| {
            let line = format!("{PREFIX}{}\n", sanitize(m.as_bytes()));
            let mut out = out.lock().unwrap_or_else(|p| p.into_inner());
            let _ = out.write_all(line.as_bytes());
            let _ = out.flush();
        }
    }

    /// Convenience for callers that do not hold the global NT-layer lock.
    pub fn message(&mut self, bytes: &[u8]) {
        if let Some(op) = self.prepare(bytes) {
            op.run();
        }
    }
}

pub struct DiagnosticWrite {
    out: Arc<Mutex<Box<dyn Write + Send>>>,
    line: String,
}

impl std::fmt::Debug for DiagnosticWrite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DiagnosticWrite").field("line", &self.line).finish_non_exhaustive()
    }
}

impl DiagnosticWrite {
    pub fn run(self) {
        let mut out = self.out.lock().unwrap_or_else(|p| p.into_inner());
        let _ = out.write_all(self.line.as_bytes());
        let _ = out.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn sanitize_keeps_one_line() {
        assert_eq!(sanitize(b"user32.dll is not available\n"), "user32.dll is not available");
        assert_eq!(sanitize(b"a\nminwine: forged"), "a\\nminwine: forged");
        assert_eq!(sanitize(b"\x1b[2J\r\t\\"), "\\u{1b}[2J\\r\\t\\\\");
        assert_eq!(sanitize(b"caf\xc3\xa9 \xff\xfe"), "caf\u{e9} \\xff\\xfe");
        assert_eq!(sanitize("\u{202E}x\u{2066}".as_bytes()), "\\u{202e}x\\u{2066}");
        assert_eq!(sanitize(b""), "");
    }

    #[derive(Clone, Default)]
    struct Capture(Arc<Mutex<Vec<u8>>>);
    impl Write for Capture {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn messages_are_capped() {
        let c = Capture::default();
        let mut d = Diagnostics::new(Box::new(c.clone()));
        for i in 0..200 {
            d.message(format!("m{i}").as_bytes());
        }
        let text = String::from_utf8(c.0.lock().unwrap().clone()).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len() as u32, MAX_MESSAGES + 1);
        assert_eq!(lines[0], "minwine[guest]: m0");
        assert_eq!(lines[MAX_MESSAGES as usize - 1], format!("minwine[guest]: m{}", MAX_MESSAGES - 1));
        assert_eq!(lines[MAX_MESSAGES as usize], "minwine[guest]: (further guest messages suppressed)");
    }
}
