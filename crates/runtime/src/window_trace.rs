//! The window trace (D824): `MINWINE_TRACE_WINDOWS=<file>` in minwine's
//! host environment writes one line per top-level window event to
//! `<file>.<pid>`: native creation, every `SetWindowPos` that commits
//! (`ShowWindow`, `MoveWindow` and the compositor's own answers run as
//! one), `ChangeDisplaySettings`, the compositor's reports, and the
//! fullscreen and decoration requests sent to SDL.
//!
//! It exists to see what a program does with its windows (styles,
//! rectangles, show states) against what the compositor answers, on a
//! desktop where nobody can watch the screen. Off, each hook costs one
//! `OnceLock` load; window events are rare, so on it costs one lock and
//! one write per event. Lines carry the time since the trace opened, in
//! milliseconds.

use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// The host variable naming the trace's file.
pub const VAR: &str = "MINWINE_TRACE_WINDOWS";

#[derive(Debug)]
pub struct WindowTrace {
    opened_ns: u64,
    file: Mutex<std::fs::File>,
}

static TRACE: OnceLock<Option<WindowTrace>> = OnceLock::new();

/// The trace, when `MINWINE_TRACE_WINDOWS` names a file that could be made.
pub fn get() -> Option<&'static WindowTrace> {
    TRACE
        .get_or_init(|| {
            let p = std::env::var_os(VAR).filter(|p| !p.is_empty())?;
            let path = std::path::absolute(Path::new(&p)).unwrap_or_else(|_| PathBuf::from(&p));
            let path = PathBuf::from(format!("{}.{}", path.display(), std::process::id()));
            let file = std::fs::File::create(path).ok()?;
            Some(WindowTrace { opened_ns: sys::timer::monotonic_ns(), file: Mutex::new(file) })
        })
        .as_ref()
}

impl WindowTrace {
    /// One line, prefixed with the milliseconds since the trace opened.
    pub fn line(&self, args: fmt::Arguments<'_>) {
        let ms = sys::timer::monotonic_ns().saturating_sub(self.opened_ns) as f64 / 1e6;
        let mut f = self.file.lock().unwrap_or_else(|e| e.into_inner());
        let _ = writeln!(f, "{ms:10.1} {args}");
    }
}

/// Write a trace line when the trace is on; the arguments are only
/// formatted then.
macro_rules! trace_window {
    ($($arg:tt)*) => {
        if let Some(t) = $crate::window_trace::get() {
            t.line(format_args!($($arg)*));
        }
    };
}
pub(crate) use trace_window;
