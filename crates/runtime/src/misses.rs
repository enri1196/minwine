//! The lookup-miss log (D745): every failed procedure lookup, named
//! `dll!symbol`, in the file the host variable [`VAR`] names. Unset or
//! empty: nothing is written. Each distinct miss is written once per
//! process, as `pid <host pid>: <what>`, in one append-mode write; after
//! [`MAX_MISSES`] distinct misses one closing line ends this process's
//! part. The program's answer (NULL and the last error) is not touched.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use nt_layer::diag::sanitize;

/// The host environment variable naming the log's file.
pub const VAR: &str = "MINWINE_LOOKUP_MISSES";

/// Distinct misses written per process.
pub const MAX_MISSES: usize = 4096;

/// A process's lookup-miss log.
#[derive(Debug)]
pub(crate) struct MissLog {
    pid: u32,
    state: Mutex<State>,
}

#[derive(Debug)]
struct State {
    file: std::fs::File,
    seen: HashSet<String>,
    closed: bool,
}

/// What opening the log gave.
#[derive(Debug)]
pub(crate) enum Opened {
    /// [`VAR`] is unset or empty.
    Off,
    On(MissLog),
    /// The file could not be opened: the message to report once.
    Failed(String),
}

impl MissLog {
    /// The log [`VAR`] names, opened now (a relative path from the
    /// working directory).
    pub(crate) fn from_env() -> Opened {
        match std::env::var_os(VAR) {
            Some(p) if !p.is_empty() => Self::open(Path::new(&p), std::process::id()),
            _ => Opened::Off,
        }
    }

    /// The log at `path`, created if missing, appended to.
    pub(crate) fn open(path: &Path, pid: u32) -> Opened {
        let path: PathBuf = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        match std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            Ok(file) => {
                Opened::On(MissLog { pid, state: Mutex::new(State { file, seen: HashSet::new(), closed: false }) })
            }
            Err(e) => Opened::Failed(format!("{VAR}: {}: {e}; lookup misses are not logged (D745)", path.display())),
        }
    }

    /// Note one miss: written the first time it is seen.
    pub(crate) fn note(&self, what: &str) {
        let mut s = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if s.closed || s.seen.contains(what) {
            return;
        }
        let line = if s.seen.len() >= MAX_MISSES {
            s.closed = true;
            format!("pid {}: further lookup misses not logged\n", self.pid)
        } else {
            s.seen.insert(what.to_string());
            format!("pid {}: {}\n", self.pid, sanitize(what.as_bytes()))
        };
        // One write of the whole line: append mode keeps lines of several
        // processes whole.
        let _ = s.file.write_all(line.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("minwine-misses-{}-{name}", std::process::id()));
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn each_miss_is_written_once_in_order_and_sanitized() {
        let p = temp("once");
        let Opened::On(log) = MissLog::open(&p, 42) else { panic!() };
        log.note("gdiplus.dll!GdipCreatePen1");
        log.note("kernel32.dll!#65000");
        log.note("gdiplus.dll!GdipCreatePen1");
        log.note("winspool.drv!OpenPrinterW (absent DLL, D735)");
        log.note("x.dll!a\nforged");
        let text = std::fs::read_to_string(&p).unwrap();
        assert_eq!(
            text,
            "pid 42: gdiplus.dll!GdipCreatePen1\npid 42: kernel32.dll!#65000\n\
             pid 42: winspool.drv!OpenPrinterW (absent DLL, D735)\npid 42: x.dll!a\\nforged\n"
        );
        // A second process appends to the same file.
        let Opened::On(other) = MissLog::open(&p, 43) else { panic!() };
        other.note("gdiplus.dll!GdipCreatePen1");
        assert!(
            std::fs::read_to_string(&p)
                .unwrap()
                .ends_with("pid 42: x.dll!a\\nforged\npid 43: gdiplus.dll!GdipCreatePen1\n")
        );
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn the_cap_ends_with_one_line() {
        let p = temp("cap");
        let Opened::On(log) = MissLog::open(&p, 7) else { panic!() };
        for i in 0..MAX_MISSES + 10 {
            log.note(&format!("a.dll!f{i}"));
        }
        let text = std::fs::read_to_string(&p).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), MAX_MISSES + 1);
        assert_eq!(lines[MAX_MISSES], "pid 7: further lookup misses not logged");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn a_file_that_cannot_be_opened_is_reported() {
        let dir = temp("dir");
        std::fs::create_dir_all(&dir).unwrap();
        match MissLog::open(&dir, 1) {
            Opened::Failed(m) => assert!(m.starts_with("MINWINE_LOOKUP_MISSES: "), "{m}"),
            o => panic!("{o:?}"),
        }
        let _ = std::fs::remove_dir(&dir);
    }
}
