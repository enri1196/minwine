//! Small helpers shared by the xtask commands.

use std::path::{Path, PathBuf};
use std::process::Command;

pub type Result<T> = std::result::Result<T, String>;

/// Repository root (the parent of `xtask/`).
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("xtask has a parent").to_path_buf()
}

pub fn read(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn write(path: &Path, contents: &str) -> Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    std::fs::write(path, contents).map_err(|e| format!("{}: {e}", path.display()))
}

/// Put a new file at `dst`: `make` writes it beside `dst`, and a rename puts
/// it in place. A running minwine maps the System32 files it loaded (D1064):
/// the file it has must not change under it.
pub fn replace_file(dst: &Path, make: impl FnOnce(&Path) -> std::io::Result<()>) -> Result<()> {
    let mut name = std::ffi::OsString::from(".");
    name.push(dst.file_name().ok_or_else(|| format!("{}: no file name", dst.display()))?);
    name.push(".new");
    let new = dst.with_file_name(name);
    make(&new).and_then(|()| std::fs::rename(&new, dst)).map_err(|e| {
        let _ = std::fs::remove_file(&new);
        format!("{}: {e}", dst.display())
    })
}

/// Copy `src` to `dst` as a new file ([`replace_file`]).
pub fn copy_new(src: &Path, dst: &Path) -> Result<()> {
    replace_file(dst, |new| std::fs::copy(src, new).map(|_| ())).map_err(|e| format!("{}: {e}", src.display()))
}

/// Run a command, inheriting stdio; fail on a non-zero exit.
pub fn run(cmd: &mut Command) -> Result<()> {
    let desc = format!("{cmd:?}");
    let st = cmd.status().map_err(|e| format!("{desc}: {e}"))?;
    if st.success() { Ok(()) } else { Err(format!("{desc}: {st}")) }
}

/// Run a command and capture stdout.
pub fn output(cmd: &mut Command) -> Result<String> {
    let desc = format!("{cmd:?}");
    let out = cmd.output().map_err(|e| format!("{desc}: {e}"))?;
    if !out.status.success() {
        return Err(format!("{desc}: {}\n{}", out.status, String::from_utf8_lossy(&out.stderr)));
    }
    String::from_utf8(out.stdout).map_err(|e| format!("{desc}: {e}"))
}

/// Case-insensitive glob with `*`, `?` and top-level `|` alternation
/// (`Nt*File|Zw*File`).
pub fn glob(pattern: &str, s: &str) -> bool {
    pattern.split('|').any(|p| glob1(p, s))
}

fn glob1(pattern: &str, s: &str) -> bool {
    fn go(p: &[u8], s: &[u8]) -> bool {
        match (p.first(), s.first()) {
            (None, None) => true,
            (Some(b'*'), _) => go(&p[1..], s) || (!s.is_empty() && go(p, &s[1..])),
            (Some(b'?'), Some(_)) => go(&p[1..], &s[1..]),
            (Some(a), Some(b)) if a.eq_ignore_ascii_case(b) => go(&p[1..], &s[1..]),
            _ => false,
        }
    }
    go(pattern.as_bytes(), s.as_bytes())
}

/// Lines of a data file with `#` comments and blank lines removed.
/// Returns (1-based line number, trimmed content).
pub fn data_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines().enumerate().filter_map(|(i, l)| {
        let l = match l.find('#') {
            Some(p) => &l[..p],
            None => l,
        }
        .trim();
        (!l.is_empty()).then_some((i + 1, l))
    })
}

/// Recursively list files under `dir` (sorted), skipping `target` dirs.
pub fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n != "target" && n != ".git") {
                    stack.push(p);
                }
            } else {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_matching() {
        assert!(glob("Nt*File", "NtWriteFile"));
        assert!(glob("nt*file", "NtWriteFile"));
        assert!(glob("*", ""));
        assert!(glob("api-ms-win-crt-*", "api-ms-win-crt-stdio-l1-1-0.dll"));
        assert!(!glob("Nt*File", "NtWriteFileGather"));
        assert!(glob("Rtl?nicode*", "RtlUnicodeStringToAnsiString"));
        assert!(glob("NtClose|ZwClose", "ZwClose"));
        assert!(!glob("NtClose|ZwClose", "NtCloseObjectAuditAlarm"));
    }

    #[test]
    fn a_replaced_file_is_a_new_file() {
        use std::io::Read as _;
        use std::os::unix::fs::MetadataExt as _;
        let dir = std::env::temp_dir().join(format!("minwine-xtask-replace-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (src, dst) = (dir.join("src"), dir.join("a.dll"));
        std::fs::write(&src, "new").unwrap();
        std::fs::write(&dst, "old").unwrap();
        let mut held = std::fs::File::open(&dst).unwrap();
        copy_new(&src, &dst).unwrap();
        assert_ne!(held.metadata().unwrap().ino(), std::fs::metadata(&dst).unwrap().ino());
        let mut old = String::new();
        held.read_to_string(&mut old).unwrap();
        assert_eq!((old.as_str(), read(&dst).unwrap().as_str()), ("old", "new"));
        assert!(copy_new(&dir.join("none"), &dst).is_err());
        let left = std::fs::read_dir(&dir).unwrap().count();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(left, 2, "no temporary file stays");
    }

    #[test]
    fn data_lines_strip_comments() {
        let v: Vec<_> = data_lines("# c\n\n a b # x\nc\n").collect();
        assert_eq!(v, vec![(3, "a b"), (4, "c")]);
    }
}
