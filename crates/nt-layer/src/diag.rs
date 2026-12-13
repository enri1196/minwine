//! Guest/runtime diagnostics (D66, D89).
//!
//! Runtime messages (missing DLLs, fail-visible thunks) arrive through
//! `MinwineLog`. Fatal faults and panics use the separate D94 terminal path.
//! Every line is printed as `minwine[guest]: ...`, distinct from the host's
//! `minwine: ...` lines, with control characters and invalid UTF-8
//! escaped, so a message can neither forge a second line nor send a
//! terminal escape sequence. A message identical to one already printed is
//! dropped, and the number of messages is capped (D851).

use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::sync::{Arc, Mutex};

/// The prefix of every guest diagnostic line.
pub const PREFIX: &str = "minwine[guest]: ";

/// Most `MinwineLog` messages printed per process by default; the next one
/// prints a single "suppressed" line, and the rest are dropped (D851).
pub const DEFAULT_LIMIT: u32 = 4096;

/// The host environment variable that sets the limit: a number of lines,
/// `0` for none (D851). The runtime reads it; this crate only parses it.
pub const LIMIT_VAR: &str = "MINWINE_GUEST_LOG_LIMIT";

/// Most distinct messages remembered for dropping repeats: the memory
/// bound when there is no limit (8 bytes a message, D851).
pub const MAX_REMEMBERED: usize = 65_536;

/// The limit a value of [`LIMIT_VAR`] sets: unset or empty is
/// [`DEFAULT_LIMIT`], `0` is no limit (`None`), any other decimal number is
/// that many lines. Anything else is an error naming the value; the caller
/// keeps the default.
pub fn parse_limit(value: Option<&std::ffi::OsStr>) -> Result<Option<u32>, String> {
    let Some(v) = value.filter(|v| !v.is_empty()) else { return Ok(Some(DEFAULT_LIMIT)) };
    match v.to_str().map(str::trim).and_then(|s| s.parse::<u32>().ok()) {
        Some(0) => Ok(None),
        Some(n) => Ok(Some(n)),
        None => Err(format!(
            "{LIMIT_VAR}={}: not a number of lines; the default of {DEFAULT_LIMIT} applies (D851)",
            sanitize(v.as_encoded_bytes())
        )),
    }
}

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

/// Where guest diagnostics go, with the per-process limit and the record
/// of the messages printed, for dropping repeats.
pub struct Diagnostics {
    out: Arc<Mutex<Box<dyn Write + Send>>>,
    printed: u32,
    /// The most messages printed; `None` for no limit.
    limit: Option<u32>,
    /// The suppression line was printed: nothing more is.
    closed: bool,
    /// Hashes of the printed messages, at most [`MAX_REMEMBERED`].
    seen: HashSet<u64>,
    /// Repeats dropped so far.
    repeats: u64,
}

impl std::fmt::Debug for Diagnostics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Diagnostics")
            .field("printed", &self.printed)
            .field("limit", &self.limit)
            .field("repeats", &self.repeats)
            .finish_non_exhaustive()
    }
}

/// A message's text, hashed with fixed keys (`DefaultHasher::new`): the
/// same for every message of the process.
fn text_hash(text: &str) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

impl Diagnostics {
    pub fn new(out: Box<dyn Write + Send>) -> Self {
        Diagnostics {
            out: Arc::new(Mutex::new(out)),
            printed: 0,
            limit: Some(DEFAULT_LIMIT),
            closed: false,
            seen: HashSet::new(),
            repeats: 0,
        }
    }

    /// The host process's stderr.
    pub fn stderr() -> Self {
        Self::new(Box::new(std::io::stderr()))
    }

    /// The same, printing at most `limit` messages (`None`: no limit).
    pub fn with_limit(mut self, limit: Option<u32>) -> Self {
        self.limit = limit;
        self
    }

    /// Select and count a message under the NT lock; write it afterwards.
    /// A message whose text was already printed is dropped and not counted.
    pub fn prepare(&mut self, bytes: &[u8]) -> Option<DiagnosticWrite> {
        if self.closed {
            return None;
        }
        let text = sanitize(bytes);
        let hash = text_hash(&text);
        if self.seen.contains(&hash) {
            self.repeats += 1;
            return None;
        }
        let line = if self.limit.is_some_and(|l| self.printed >= l) {
            self.closed = true;
            format!(
                "{PREFIX}(further guest messages suppressed after {} lines and {} repeats; \
                 {LIMIT_VAR} raises the limit, 0 removes it)\n",
                self.printed, self.repeats
            )
        } else {
            self.printed += 1;
            if self.seen.len() < MAX_REMEMBERED {
                self.seen.insert(hash);
            }
            format!("{PREFIX}{text}\n")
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

    fn lines_of(c: &Capture) -> Vec<String> {
        String::from_utf8(c.0.lock().unwrap().clone()).unwrap().lines().map(String::from).collect()
    }

    #[test]
    fn messages_are_capped() {
        let c = Capture::default();
        let mut d = Diagnostics::new(Box::new(c.clone()));
        for i in 0..DEFAULT_LIMIT + 200 {
            d.message(format!("m{i}").as_bytes());
        }
        let lines = lines_of(&c);
        assert_eq!(lines.len() as u32, DEFAULT_LIMIT + 1);
        assert_eq!(lines[0], "minwine[guest]: m0");
        assert_eq!(lines[DEFAULT_LIMIT as usize - 1], format!("minwine[guest]: m{}", DEFAULT_LIMIT - 1));
        assert_eq!(
            lines[DEFAULT_LIMIT as usize],
            "minwine[guest]: (further guest messages suppressed after 4096 lines and 0 repeats; \
             MINWINE_GUEST_LOG_LIMIT raises the limit, 0 removes it)"
        );
    }

    #[test]
    fn a_set_limit_caps_and_none_removes_the_cap() {
        let c = Capture::default();
        let mut d = Diagnostics::new(Box::new(c.clone())).with_limit(Some(3));
        for i in 0..10 {
            d.message(format!("m{i}").as_bytes());
        }
        let lines = lines_of(&c);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[2], "minwine[guest]: m2");
        assert!(lines[3].starts_with("minwine[guest]: (further guest messages suppressed after 3 lines"));

        let c = Capture::default();
        let mut d = Diagnostics::new(Box::new(c.clone())).with_limit(None);
        let n = DEFAULT_LIMIT as usize + 1000;
        for i in 0..n {
            d.message(format!("m{i}").as_bytes());
        }
        let lines = lines_of(&c);
        assert_eq!(lines.len(), n, "no suppression line");
        assert_eq!(lines[n - 1], format!("minwine[guest]: m{}", n - 1));
    }

    #[test]
    fn the_limit_variable_parses() {
        use std::ffi::OsStr;
        assert_eq!(parse_limit(None), Ok(Some(DEFAULT_LIMIT)));
        assert_eq!(parse_limit(Some(OsStr::new(""))), Ok(Some(DEFAULT_LIMIT)));
        assert_eq!(parse_limit(Some(OsStr::new("0"))), Ok(None), "0 removes the limit");
        assert_eq!(parse_limit(Some(OsStr::new("100000"))), Ok(Some(100_000)));
        assert_eq!(parse_limit(Some(OsStr::new(" 12 "))), Ok(Some(12)));
        for bad in ["-1", "many", "4294967296", "1e3"] {
            let e = parse_limit(Some(OsStr::new(bad))).unwrap_err();
            assert!(e.starts_with(&format!("MINWINE_GUEST_LOG_LIMIT={bad}: ")), "{e}");
        }
        let e = parse_limit(Some(OsStr::new("a\nminwine: forged"))).unwrap_err();
        assert!(!e.contains('\n'), "{e}");
    }

    #[test]
    fn repeats_are_dropped_and_not_counted() {
        let c = Capture::default();
        let mut d = Diagnostics::new(Box::new(c.clone())).with_limit(Some(3));
        for m in ["a", "b", "a", "a\n", "b", "c", "a", "d", "a"] {
            d.message(m.as_bytes());
        }
        assert_eq!(
            lines_of(&c),
            [
                "minwine[guest]: a",
                "minwine[guest]: b",
                "minwine[guest]: c",
                "minwine[guest]: (further guest messages suppressed after 3 lines and 4 repeats; \
                 MINWINE_GUEST_LOG_LIMIT raises the limit, 0 removes it)",
            ]
        );
    }

    #[test]
    fn the_record_of_printed_messages_is_bounded() {
        let mut d = Diagnostics::new(Box::new(std::io::sink())).with_limit(None);
        for i in 0..MAX_REMEMBERED + 10 {
            d.message(format!("m{i}").as_bytes());
        }
        assert_eq!(d.seen.len(), MAX_REMEMBERED);
        // A message past the bound is not remembered: it prints again.
        let last = format!("m{}", MAX_REMEMBERED + 9);
        assert!(d.prepare(last.as_bytes()).is_some());
        assert!(d.prepare(b"m0").is_none());
    }
}
