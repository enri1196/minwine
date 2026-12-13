//! The log of one game launch from Steam (D866): the complete standard
//! output and error of `minwine run`, in one file per launch,
//! `<prefix>/logs/minwine-<UTC date-time>.log`, also copied to the
//! launcher's own standard error. The newest [`KEEP`] such files are kept,
//! each at most [`MAX_BYTES`] long.
//!
//! The log never stops or blocks the game: a file that cannot be made
//! leaves the launch with the inherited streams, and a file or stream that
//! fails while the game runs is left alone while the pipe keeps being read.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

/// How many `minwine-*.log` files a prefix's `logs` folder keeps, the new
/// one included.
pub const KEEP: usize = 10;

/// The folder under the prefix, shared with DXVK's and vkd3d-proton's logs.
pub const DIR: &str = "logs";

/// The most bytes of output one launch log holds (D866): a run that writes
/// more is copied to standard error only from there on.
pub const MAX_BYTES: u64 = 64 << 20;

const NAME_START: &str = "minwine-";
const NAME_END: &str = ".log";

/// `secs` since 1970 as a sortable UTC date-time a file name can hold:
/// `2026-12-13T16-58-02Z`.
pub fn stamp(secs: u64) -> String {
    let (y, mo, d) = crate::shared_profile::civil((secs / 86_400) as i64);
    let s = secs % 86_400;
    format!("{y:04}-{mo:02}-{d:02}T{:02}-{:02}-{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

/// The sort key of a launch log's file name: its date-time and the number
/// a second launch in the same second adds (`-2`, `-3`, ...; 1 without
/// one); `None` for any other name.
fn key(name: &str) -> Option<(String, u32)> {
    let mid = name.strip_prefix(NAME_START)?.strip_suffix(NAME_END)?;
    let (when, n) = match mid.rsplit_once("Z-") {
        Some((w, n)) => (format!("{w}Z"), n.parse().ok().filter(|&n| n >= 2)?),
        None => (mid.to_string(), 1),
    };
    when.ends_with('Z').then_some((when, n))
}

/// Remove the oldest launch logs in `dir` until at most `keep` are left.
/// Only regular files named as [`create`] names them are counted or
/// removed. Returns a line for each file that could not be removed.
pub fn rotate(dir: &Path, keep: usize) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut logs: Vec<((String, u32), PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| Some((key(e.file_name().to_str()?)?, e.path())))
        .collect();
    logs.sort();
    let extra = logs.len().saturating_sub(keep);
    logs.drain(..extra)
        .filter_map(|(_, p)| fs::remove_file(&p).err().map(|e| format!("log: {}: {e}", p.display())))
        .collect()
}

/// A new launch log in `dir` (made if missing), named after `secs`; a
/// launch in the same second gets the next free `-<n>`. An existing file
/// is never opened.
pub fn create(dir: &Path, secs: u64) -> io::Result<(PathBuf, File)> {
    fs::create_dir_all(dir)?;
    let base = format!("{NAME_START}{}", stamp(secs));
    for n in 1..=1000u32 {
        let name = if n == 1 { format!("{base}{NAME_END}") } else { format!("{base}-{n}{NAME_END}") };
        let path = dir.join(name);
        match File::options().write(true).create_new(true).open(&path) {
            Ok(f) => return Ok((path, f)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other(format!("{base}: no free name")))
}

/// The launch's log: older ones beyond [`KEEP`] removed, a new one made.
/// `Ok` holds its path, the file, and lines about files that could not be
/// removed.
pub fn open(dir: &Path, secs: u64) -> io::Result<(PathBuf, File, Vec<String>)> {
    fs::create_dir_all(dir)?;
    let lines = rotate(dir, KEEP - 1);
    let (path, file) = create(dir, secs)?;
    Ok((path, file, lines))
}

/// Read `from` until every writer closed it, copying each chunk to `file`
/// (at most `limit` bytes, then one line saying the log was cut) and to
/// `also`. A destination that fails is dropped from then on; the pipe is
/// read to its end in any case, so the writers never block on it. The
/// thread returns the file.
pub fn tee(
    mut from: impl Read + Send + 'static,
    mut file: File,
    mut also: impl Write + Send + 'static,
    limit: u64,
) -> JoinHandle<File> {
    std::thread::spawn(move || {
        let mut buf = vec![0u8; 64 * 1024];
        let (mut to_file, mut to_also, mut written) = (true, true, 0u64);
        loop {
            let n = match from.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            };
            if to_file {
                let room = usize::try_from(limit - written).unwrap_or(usize::MAX).min(n);
                to_file = file.write_all(&buf[..room]).is_ok();
                written += room as u64;
                if to_file && room < n {
                    let _ = writeln!(file, "\nminwine: steam-compat: the log stops at {limit} bytes (D866)");
                    to_file = false;
                }
            }
            if to_also && (also.write_all(&buf[..n]).is_err() || also.flush().is_err()) {
                to_also = false;
            }
        }
        file
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("minwine-game-log-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> =
            fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }

    #[test]
    fn stamps_are_utc_and_sortable() {
        assert_eq!(stamp(0), "1970-01-01T00-00-00Z");
        // 2026-12-13 16:58:02 UTC.
        assert_eq!(stamp(1_797_181_082), "2026-12-13T16-58-02Z");
        assert_eq!(stamp(1_797_181_082 + 86_399 - 61_082), "2026-12-13T23-59-59Z");
    }

    #[test]
    fn a_second_launch_in_the_same_second_gets_a_suffix() {
        let d = tmp("same");
        let (a, _) = create(&d.join(DIR), 1_797_181_082).unwrap();
        let (b, _) = create(&d.join(DIR), 1_797_181_082).unwrap();
        let (c, _) = create(&d.join(DIR), 1_797_181_082).unwrap();
        assert_eq!(a.file_name().unwrap(), "minwine-2026-12-13T16-58-02Z.log");
        assert_eq!(b.file_name().unwrap(), "minwine-2026-12-13T16-58-02Z-2.log");
        assert_eq!(c.file_name().unwrap(), "minwine-2026-12-13T16-58-02Z-3.log");
        assert!(key("minwine-2026-12-13T16-58-02Z.log") < key("minwine-2026-12-13T16-58-02Z-2.log"));
        assert!(key("minwine-2026-12-13T16-58-02Z-9.log") < key("minwine-2026-12-13T16-58-02Z-10.log"));
        assert!(key("minwine-2026-12-13T16-58-02Z-10.log") < key("minwine-2026-12-13T16-58-03Z.log"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn rotation_keeps_the_newest_launch_logs_only() {
        let d = tmp("rotate");
        let logs = d.join(DIR);
        fs::create_dir_all(&logs).unwrap();
        // Other files in the folder: DXVK's, vkd3d-proton's, the user's,
        // and names that only look alike.
        let others = [
            "game_d3d11.log",
            "game_dxgi.log",
            "vkd3d-proton.log",
            "minwine-notes.txt",
            "minwine-.log",
            "minwine-2026-12-13T16-58-02Z-1.log",
            "minwine-2026-12-13T16-58-02Z-x.log",
            "minwine-2026.log",
        ];
        for o in others {
            fs::write(logs.join(o), b"keep").unwrap();
        }
        fs::create_dir_all(logs.join("minwine-2000-01-01T00-00-00Z.log")).unwrap();
        for i in 0..12u64 {
            create(&logs, 1_797_181_082 + i * 60).unwrap();
        }
        create(&logs, 1_797_181_082 + 11 * 60).unwrap();
        // 13 launch logs; a new launch keeps 9 of them and adds its own.
        let (path, _, lines) = open(&logs, 1_797_181_082 + 12 * 60).unwrap();
        assert!(lines.is_empty());
        assert_eq!(path.file_name().unwrap(), "minwine-2026-12-13T17-10-02Z.log");
        let left = names(&logs);
        let mut launches: Vec<&String> = left.iter().filter(|n| key(n).is_some() && logs.join(n).is_file()).collect();
        launches.sort_by_key(|n| key(n));
        assert_eq!(launches.len(), KEEP);
        assert_eq!(launches[0], "minwine-2026-12-13T17-02-02Z.log");
        assert_eq!(launches[KEEP - 3], "minwine-2026-12-13T17-09-02Z.log");
        assert_eq!(launches[KEEP - 2], "minwine-2026-12-13T17-09-02Z-2.log");
        assert_eq!(launches[KEEP - 1], "minwine-2026-12-13T17-10-02Z.log");
        for o in others {
            assert!(left.iter().any(|n| n == o), "{o} was removed");
        }
        assert!(logs.join("minwine-2000-01-01T00-00-00Z.log").is_dir());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_folder_that_cannot_be_made_is_an_error() {
        let d = tmp("unwritable");
        // A file where the folder should be.
        fs::write(d.join(DIR), b"not a folder").unwrap();
        assert!(open(&d.join(DIR), 0).is_err());
        assert!(create(&d.join(DIR), 0).is_err());
        assert!(rotate(&d.join(DIR), 0).is_empty());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn the_tee_copies_everything_and_outlives_a_failing_copy() {
        struct Broken;
        impl Write for Broken {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::Error::from(io::ErrorKind::BrokenPipe))
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let d = tmp("tee");
        let (path, file) = create(&d, 0).unwrap();
        let (r, mut w) = io::pipe().unwrap();
        let w2 = w.try_clone().unwrap();
        let t = tee(r, file, Broken, MAX_BYTES);
        let big = vec![b'x'; 200_000];
        w.write_all(b"out\n").unwrap();
        w.write_all(&big).unwrap();
        drop(w);
        let mut w2 = w2;
        w2.write_all(b"\nerr\n").unwrap();
        drop(w2);
        let mut file = t.join().unwrap();
        file.write_all(b"end\n").unwrap();
        let text = fs::read(&path).unwrap();
        assert_eq!(text.len(), 4 + big.len() + 5 + 4);
        assert!(text.starts_with(b"out\nxxx") && text.ends_with(b"x\nerr\nend\n"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn the_log_stops_at_its_limit_and_the_copy_goes_on() {
        #[derive(Clone, Default)]
        struct Copy(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
        impl Write for Copy {
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let d = tmp("limit");
        let (path, file) = create(&d, 0).unwrap();
        let (r, mut w) = io::pipe().unwrap();
        let copy = Copy::default();
        let t = tee(r, file, copy.clone(), 10);
        w.write_all(b"0123456789abcdef\n").unwrap();
        w.write_all(b"more\n").unwrap();
        drop(w);
        t.join().unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "0123456789\nminwine: steam-compat: the log stops at 10 bytes (D866)\n"
        );
        assert_eq!(copy.0.lock().unwrap().as_slice(), b"0123456789abcdef\nmore\n");
        let _ = fs::remove_dir_all(&d);
    }
}
