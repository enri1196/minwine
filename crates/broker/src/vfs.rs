//! The virtual file system (plan §4.4).
//!
//! Namespace:
//!
//! | NT path | host | access |
//! |---|---|---|
//! | `\??\C:\Windows\System32\` | `target/guest/system32/` (configurable) | read-only |
//! | `\??\C:\app\` | the directory containing the exe | read-only |
//! | `\??\C:\work\` | the per-run work directory | read-write |
//! | `\??\NUL`, `\Device\Null` | the null device | read-write |
//!
//! There is no console (M4): `\??\CON`, `CONIN$` and `CONOUT$` are
//! `STATUS_INVALID_HANDLE`, as for a Windows process without one. The other
//! DOS devices (`PRN`, `AUX`, `COM1`-`COM9`, `LPT1`-`LPT9`) are not there:
//! `STATUS_OBJECT_NAME_NOT_FOUND`, as are other names directly in `C:\` or
//! `C:\Windows\`. Everything else is `STATUS_OBJECT_PATH_NOT_FOUND`. `\DosDevices\` and `\GLOBAL??\` are
//! accepted as spellings of `\??\`.
//!
//! [`normalize`] turns a guest name into an [`NtPath`] without touching the
//! host, and policy runs on that. [`Vfs::open`] then walks the host
//! directories one component at a time with `sys::fs::open_beneath`
//! (`openat2` with `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS |
//! RESOLVE_NO_MAGICLINKS`, plan §8 invariant 9), matching names
//! case-insensitively. Host paths are never built from strings: each step
//! opens one validated component relative to the previous directory's fd.

use std::fmt;
use std::fs::File;
use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::path::Path;

use nt_types::NtStatus;
use sys::fs::flags::{O_CREAT, O_DIRECTORY, O_EXCL, O_NONBLOCK, O_RDONLY, O_RDWR, O_TRUNC, O_WRONLY};

use crate::handles::{DirEntry, HostName};

/// Most entries a directory listing returns (plan §8, invariant 5).
pub const MAX_LISTING: usize = 1 << 16;

/// Longest path component, in UTF-16 units (as NTFS).
pub const MAX_COMPONENT: usize = 255;

/// A top-level directory of the namespace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Root {
    System32,
    App,
    Work,
}

impl Root {
    pub fn writable(self) -> bool {
        self == Root::Work
    }

    fn prefix(self) -> &'static str {
        match self {
            Root::System32 => r"\??\C:\Windows\System32",
            Root::App => r"\??\C:\app",
            Root::Work => r"\??\C:\work",
        }
    }
}

/// A normalized NT path: what policy sees (plan §4.4).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum NtPath {
    /// A file or directory under one of the roots. `components` are
    /// validated single names, as the guest spelled them.
    File { root: Root, components: Vec<String>, trailing_separator: bool },
    /// `\??\NUL` or `\Device\Null`.
    NullDevice,
}

impl fmt::Display for NtPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NtPath::File { root, components, .. } => {
                f.write_str(root.prefix())?;
                for c in components {
                    write!(f, "\\{c}")?;
                }
                Ok(())
            }
            NtPath::NullDevice => f.write_str(r"\Device\Null"),
        }
    }
}

impl NtPath {
    /// This path with `rel` (a validated relative name) appended.
    fn join(&self, rel: &[String], trailing_separator: bool) -> Result<NtPath, NtStatus> {
        match self {
            NtPath::File { root, components, .. } => {
                let mut c = components.clone();
                c.extend(rel.iter().cloned());
                Ok(NtPath::File { root: *root, components: c, trailing_separator })
            }
            NtPath::NullDevice => Err(NtStatus::OBJECT_TYPE_MISMATCH),
        }
    }
}

/// Is `c` a character NTFS refuses in a name? Control characters,
/// `<>:"/\|?*`. A colon would name an alternate data stream, which is
/// refused too (plan §4.4).
fn bad_char(c: char) -> bool {
    (c as u32) < 0x20 || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
}

/// Validate one path component.
fn component(c: &str) -> Result<String, NtStatus> {
    if c.is_empty() || c == "." || c == ".." || c.encode_utf16().count() > MAX_COMPONENT || c.chars().any(bad_char) {
        return Err(NtStatus::OBJECT_NAME_INVALID);
    }
    Ok(c.to_string())
}

/// Split a relative name into validated components. A single trailing
/// separator is allowed (it requires a directory); any other empty
/// component is invalid.
fn components(rel: &str) -> Result<(Vec<String>, bool), NtStatus> {
    if rel.is_empty() {
        return Ok((Vec::new(), false));
    }
    let (rel, trailing) = match rel.strip_suffix('\\') {
        Some(r) => (r, true),
        None => (rel, false),
    };
    let parts = rel.split('\\').map(component).collect::<Result<Vec<_>, _>>()?;
    Ok((parts, trailing))
}

fn eq_fold(a: &str, b: &str) -> bool {
    a.chars().map(fold).eq(b.chars().map(fold))
}

/// Case folding for name comparison: the simple uppercase mapping, or the
/// character itself when the mapping is not a single character.
pub fn fold(c: char) -> char {
    let mut up = c.to_uppercase();
    match (up.next(), up.next()) {
        (Some(u), None) => u,
        _ => c,
    }
}

/// Normalize an absolute guest name (`\??\C:\work\a.txt`).
pub fn normalize_absolute(name: &str) -> Result<NtPath, NtStatus> {
    if !name.starts_with('\\') {
        return Err(NtStatus::OBJECT_PATH_SYNTAX_BAD);
    }
    let lower = name.to_ascii_lowercase();
    if lower == r"\device\null" {
        return Ok(NtPath::NullDevice);
    }
    let dos = [r"\??\", r"\dosdevices\", r"\global??\"]
        .iter()
        .find(|p| lower.starts_with(*p))
        .map(|p| &name[p.len()..])
        .ok_or(NtStatus::OBJECT_PATH_NOT_FOUND)?;
    let (device, rest) = match dos.split_once('\\') {
        Some((d, r)) => (d, Some(r)),
        None => (dos, None),
    };
    let upper = device.to_ascii_uppercase();
    let numbered = |p: &str| upper.len() == 4 && upper.starts_with(p) && (b'1'..=b'9').contains(&upper.as_bytes()[3]);
    match upper.as_str() {
        "NUL" if rest.is_none() => return Ok(NtPath::NullDevice),
        // No console object (plan §4.4, D57): as for a Windows process
        // without a console.
        "CON" | "CONIN$" | "CONOUT$" if rest.is_none() => return Err(NtStatus::INVALID_HANDLE),
        "PRN" | "AUX" if rest.is_none() => return Err(NtStatus::OBJECT_NAME_NOT_FOUND),
        _ if rest.is_none() && (numbered("COM") || numbered("LPT")) => return Err(NtStatus::OBJECT_NAME_NOT_FOUND),
        "C:" => {}
        _ => return Err(NtStatus::OBJECT_PATH_NOT_FOUND),
    }
    let (parts, trailing) = components(rest.unwrap_or(""))?;
    let (root, skip) = match parts.as_slice() {
        [w, s, ..] if eq_fold(w, "Windows") && eq_fold(s, "System32") => (Root::System32, 2),
        [a, ..] if eq_fold(a, "app") => (Root::App, 1),
        [w, ..] if eq_fold(w, "work") => (Root::Work, 1),
        // A missing name in C:\ or C:\Windows, which exist, is a missing
        // name; anything deeper is a missing path.
        [w] if eq_fold(w, "Windows") => return Err(NtStatus::OBJECT_PATH_NOT_FOUND),
        [_] => return Err(NtStatus::OBJECT_NAME_NOT_FOUND),
        [w, _] if eq_fold(w, "Windows") => return Err(NtStatus::OBJECT_NAME_NOT_FOUND),
        _ => return Err(NtStatus::OBJECT_PATH_NOT_FOUND),
    };
    Ok(NtPath::File { root, components: parts[skip..].to_vec(), trailing_separator: trailing })
}

/// Normalize a name relative to the directory at `base`.
pub fn normalize_relative(base: &NtPath, name: &str) -> Result<NtPath, NtStatus> {
    if name.starts_with('\\') {
        return Err(NtStatus::OBJECT_NAME_INVALID);
    }
    let (parts, trailing) = components(name)?;
    base.join(&parts, trailing)
}

/// Decode a UTF-16 guest name. Unpaired surrogates cannot name a host file.
pub fn utf16_name(name: &[u16]) -> Result<String, NtStatus> {
    String::from_utf16(name).map_err(|_| NtStatus::OBJECT_NAME_INVALID)
}

/// How to open: derived from the disposition and options by the broker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenMode {
    pub disposition: u32,
    /// `FILE_DIRECTORY_FILE`, or a trailing separator.
    pub directory: bool,
    /// `FILE_NON_DIRECTORY_FILE`.
    pub non_directory: bool,
    /// The host descriptor must be readable / writable.
    pub read: bool,
    pub write: bool,
    /// Keep the parent directory and host name (for delete and rename).
    pub keep_name: bool,
}

/// What [`Vfs::open`] opened.
#[derive(Debug)]
pub struct Opened {
    pub file: File,
    pub is_dir: bool,
    /// `IO_STATUS_BLOCK.Information`: `FILE_OPENED`, `FILE_CREATED`, ...
    pub information: u64,
    /// With [`OpenMode::keep_name`], unless it is a root.
    pub host: Option<HostName>,
}

/// NTFS's order: by the upcased UTF-16 units.
pub fn ntfs_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().map(rtl::case::upcase).cmp(b.encode_utf16().map(rtl::case::upcase))
}

/// Can a host name be a Windows name? Valid UTF-8, a valid component.
fn windows_name(raw: &[u8]) -> Option<String> {
    let s = std::str::from_utf8(raw).ok()?;
    component(s).ok()
}

/// The host side of the namespace: one directory descriptor per root.
#[derive(Debug)]
pub struct Vfs {
    system32: File,
    app: File,
    work: File,
}

/// Where the roots are on the host. Trusted configuration from the CLI,
/// never from the guest.
#[derive(Clone, Debug)]
pub struct Roots<'a> {
    pub system32: &'a Path,
    pub app: &'a Path,
    pub work: &'a Path,
}

fn host_status(e: &io::Error, missing: NtStatus) -> NtStatus {
    match e.raw_os_error() {
        Some(sys::fs::ENOENT) | Some(sys::fs::ENOTDIR) => missing,
        // A host symlink, or anything that would leave the root.
        Some(sys::fs::ELOOP) | Some(sys::fs::EXDEV) | Some(sys::fs::EACCES) => NtStatus::ACCESS_DENIED,
        Some(sys::fs::EEXIST) => NtStatus::OBJECT_NAME_COLLISION,
        Some(sys::fs::ENOTEMPTY) => NtStatus::DIRECTORY_NOT_EMPTY,
        Some(sys::fs::EISDIR) => NtStatus::FILE_IS_A_DIRECTORY,
        Some(sys::fs::ENOSPC) => NtStatus::DISK_FULL,
        // FIFOs, sockets and devices (ENXIO and friends) are not files.
        _ => NtStatus::ACCESS_DENIED,
    }
}

const DISPOSITIONS: std::ops::RangeInclusive<u32> = 0..=5;

impl Vfs {
    pub fn new(roots: &Roots<'_>) -> io::Result<Vfs> {
        let dir = |p: &Path| -> io::Result<File> {
            let f = File::open(p).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", p.display())))?;
            if !f.metadata()?.is_dir() {
                return Err(io::Error::other(format!("{} is not a directory", p.display())));
            }
            Ok(f)
        };
        Ok(Vfs { system32: dir(roots.system32)?, app: dir(roots.app)?, work: dir(roots.work)? })
    }

    fn root(&self, r: Root) -> &File {
        match r {
            Root::System32 => &self.system32,
            Root::App => &self.app,
            Root::Work => &self.work,
        }
    }

    /// The host name of `want` in `dir`: the exact name if it exists,
    /// otherwise the smallest case-insensitive match, otherwise `None`.
    fn find(dir: &File, want: &str) -> Result<Option<Vec<u8>>, NtStatus> {
        match sys::fs::open_beneath(dir.as_fd(), want.as_bytes(), O_RDONLY | O_NONBLOCK, 0) {
            Ok(_) => return Ok(Some(want.as_bytes().to_vec())),
            Err(e) if e.raw_os_error() == Some(sys::fs::ENOENT) => {}
            // It exists but cannot be opened read-only (a symlink, or no
            // permission): let the real open report it.
            Err(_) => return Ok(Some(want.as_bytes().to_vec())),
        }
        let names = sys::fs::list_dir(dir.as_fd()).map_err(|e| host_status(&e, NtStatus::OBJECT_PATH_NOT_FOUND))?;
        Ok(names.into_iter().filter(|n| std::str::from_utf8(n).is_ok_and(|n| eq_fold(n, want))).min())
    }

    /// Open the directory at `components` under `root`.
    fn walk(&self, root: Root, components: &[String]) -> Result<File, NtStatus> {
        let mut dir = self.root(root).try_clone().map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
        for c in components {
            let name = Self::find(&dir, c)?.ok_or(NtStatus::OBJECT_PATH_NOT_FOUND)?;
            let fd = sys::fs::open_beneath(dir.as_fd(), &name, O_RDONLY | O_DIRECTORY, 0)
                .map_err(|e| host_status(&e, NtStatus::OBJECT_PATH_NOT_FOUND))?;
            dir = File::from(fd);
        }
        Ok(dir)
    }

    /// Open or create `path` (a [`NtPath::File`]).
    pub fn open(&self, path: &NtPath, mode: &OpenMode) -> Result<Opened, NtStatus> {
        let NtPath::File { root, components, trailing_separator } = path else {
            return Err(NtStatus::OBJECT_TYPE_MISMATCH);
        };
        if !DISPOSITIONS.contains(&mode.disposition) {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let directory = mode.directory || *trailing_separator;
        use nt_types::file::created::*;
        use nt_types::file::disposition::*;
        let truncates = matches!(mode.disposition, FILE_SUPERSEDE | FILE_OVERWRITE | FILE_OVERWRITE_IF);
        if directory && truncates {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let creates = matches!(mode.disposition, FILE_SUPERSEDE | FILE_CREATE | FILE_OPEN_IF | FILE_OVERWRITE_IF);

        let Some((last, parents)) = components.split_last() else {
            // The root directory itself.
            if mode.non_directory {
                return Err(NtStatus::FILE_IS_A_DIRECTORY);
            }
            match mode.disposition {
                FILE_OPEN | FILE_OPEN_IF => {}
                FILE_CREATE => return Err(NtStatus::OBJECT_NAME_COLLISION),
                _ => return Err(NtStatus::FILE_IS_A_DIRECTORY),
            }
            let file = self.walk(*root, &[])?;
            return Ok(Opened { file, is_dir: true, information: FILE_OPENED, host: None });
        };
        let parent = self.walk(*root, parents)?;
        let existing = Self::find(&parent, last)?;
        let keep = |parent: &File, name: &[u8]| -> Option<HostName> {
            mode.keep_name
                .then(|| parent.try_clone().ok().map(|p| HostName { parent: p, name: name.to_vec() }))
                .flatten()
        };
        let Some(host_name) = existing else {
            if !creates {
                return Err(NtStatus::OBJECT_NAME_NOT_FOUND);
            }
            if !root.writable() {
                return Err(NtStatus::ACCESS_DENIED);
            }
            let name = last.as_bytes();
            if directory {
                sys::fs::mkdir_in(parent.as_fd(), name, 0o777)
                    .map_err(|e| host_status(&e, NtStatus::OBJECT_PATH_NOT_FOUND))?;
                let fd = sys::fs::open_beneath(parent.as_fd(), name, O_RDONLY | O_DIRECTORY, 0)
                    .map_err(|e| host_status(&e, NtStatus::OBJECT_NAME_NOT_FOUND))?;
                let host = keep(&parent, name);
                return Ok(Opened { file: File::from(fd), is_dir: true, information: FILE_CREATED, host });
            }
            let flags = O_CREAT | O_EXCL | O_NONBLOCK | if mode.read { O_RDWR } else { O_WRONLY };
            let fd = sys::fs::open_beneath(parent.as_fd(), name, flags, 0o666)
                .map_err(|e| host_status(&e, NtStatus::OBJECT_NAME_NOT_FOUND))?;
            let host = keep(&parent, name);
            return Ok(Opened { file: File::from(fd), is_dir: false, information: FILE_CREATED, host });
        };

        if mode.disposition == FILE_CREATE {
            return Err(NtStatus::OBJECT_NAME_COLLISION);
        }
        // Open read-only first to learn what it is, without blocking on a
        // FIFO and without truncating a directory.
        let probe = sys::fs::open_beneath(parent.as_fd(), &host_name, O_RDONLY | O_NONBLOCK, 0)
            .map_err(|e| host_status(&e, NtStatus::OBJECT_NAME_NOT_FOUND))?;
        let kind = File::from(probe).metadata().map_err(|_| NtStatus::ACCESS_DENIED)?.file_type();
        if kind.is_dir() {
            if mode.non_directory {
                return Err(NtStatus::FILE_IS_A_DIRECTORY);
            }
            if truncates {
                return Err(NtStatus::FILE_IS_A_DIRECTORY);
            }
            let fd = sys::fs::open_beneath(parent.as_fd(), &host_name, O_RDONLY | O_DIRECTORY, 0)
                .map_err(|e| host_status(&e, NtStatus::OBJECT_NAME_NOT_FOUND))?;
            let host = keep(&parent, &host_name);
            return Ok(Opened { file: File::from(fd), is_dir: true, information: FILE_OPENED, host });
        }
        if !kind.is_file() {
            return Err(NtStatus::ACCESS_DENIED);
        }
        if directory {
            return Err(if *trailing_separator { NtStatus::OBJECT_NAME_INVALID } else { NtStatus::NOT_A_DIRECTORY });
        }
        if (mode.write || truncates) && !root.writable() {
            return Err(NtStatus::ACCESS_DENIED);
        }
        let access = match (mode.read, mode.write || truncates) {
            (_, false) => O_RDONLY,
            (false, true) => O_WRONLY,
            (true, true) => O_RDWR,
        };
        let flags = access | O_NONBLOCK | if truncates { O_TRUNC } else { 0 };
        let fd: OwnedFd = sys::fs::open_beneath(parent.as_fd(), &host_name, flags, 0)
            .map_err(|e| host_status(&e, NtStatus::OBJECT_NAME_NOT_FOUND))?;
        let file = File::from(fd);
        // The name may have been replaced by something else in between.
        if !file.metadata().map_err(|_| NtStatus::ACCESS_DENIED)?.is_file() {
            return Err(NtStatus::ACCESS_DENIED);
        }
        let information = match mode.disposition {
            FILE_SUPERSEDE => FILE_SUPERSEDED,
            FILE_OVERWRITE | FILE_OVERWRITE_IF => FILE_OVERWRITTEN,
            _ => FILE_OPENED,
        };
        let host = keep(&parent, &host_name);
        Ok(Opened { file, is_dir: false, information, host })
    }

    /// The metadata of `path` (a [`NtPath::File`]) without opening it for
    /// I/O.
    pub fn stat(&self, path: &NtPath) -> Result<std::fs::Metadata, NtStatus> {
        let NtPath::File { root, components, trailing_separator } = path else {
            return Err(NtStatus::OBJECT_TYPE_MISMATCH);
        };
        let Some((last, parents)) = components.split_last() else {
            return self.walk(*root, &[])?.metadata().map_err(|_| NtStatus::ACCESS_DENIED);
        };
        let parent = self.walk(*root, parents)?;
        let name = Self::find(&parent, last)?.ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)?;
        let m =
            sys::fs::stat_in(parent.as_fd(), &name).map_err(|e| host_status(&e, NtStatus::OBJECT_NAME_NOT_FOUND))?;
        if !(m.is_file() || m.is_dir()) {
            return Err(NtStatus::ACCESS_DENIED);
        }
        if *trailing_separator && !m.is_dir() {
            return Err(NtStatus::OBJECT_NAME_INVALID);
        }
        Ok(m)
    }

    /// The entries of an open directory that can be Windows names, regular
    /// files and directories only, in NTFS order. Symlinks and other host
    /// objects are left out: they could not be opened either.
    pub fn list(dir: &File) -> Result<Vec<DirEntry>, NtStatus> {
        let names = sys::fs::list_dir(dir.as_fd()).map_err(|e| host_status(&e, NtStatus::OBJECT_PATH_NOT_FOUND))?;
        if names.len() > MAX_LISTING {
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        let mut out = Vec::new();
        for raw in names {
            let Some(name) = windows_name(&raw) else { continue };
            let Ok(meta) = sys::fs::stat_in(dir.as_fd(), &raw) else { continue };
            if meta.is_file() || meta.is_dir() {
                out.push(DirEntry { name, meta });
            }
        }
        out.sort_by(|a, b| ntfs_cmp(&a.name, &b.name));
        Ok(out)
    }

    /// Rename the host file `from` to `to` (a [`NtPath::File`] under a
    /// writable root). Returns the new host name.
    pub fn rename(&self, from: &HostName, to: &NtPath, replace: bool) -> Result<HostName, NtStatus> {
        let NtPath::File { root, components, .. } = to else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
        if !root.writable() {
            return Err(NtStatus::ACCESS_DENIED);
        }
        let Some((last, parents)) = components.split_last() else { return Err(NtStatus::ACCESS_DENIED) };
        let parent = self.walk(*root, parents)?;
        // An existing target keeps the spelling it has on the host.
        let name = Self::find(&parent, last)?.unwrap_or_else(|| last.as_bytes().to_vec());
        sys::fs::rename_in(from.parent.as_fd(), &from.name, parent.as_fd(), &name, replace).map_err(|e| {
            match e.raw_os_error() {
                Some(sys::fs::EEXIST) => NtStatus::OBJECT_NAME_COLLISION,
                Some(sys::fs::EISDIR) | Some(sys::fs::ENOTDIR) => NtStatus::ACCESS_DENIED,
                Some(sys::fs::ENOTEMPTY) => NtStatus::ACCESS_DENIED,
                _ => host_status(&e, NtStatus::OBJECT_PATH_NOT_FOUND),
            }
        })?;
        Ok(HostName { parent, name })
    }

    /// Is the directory open as `dir` empty?
    pub fn is_empty_dir(dir: &File) -> Result<bool, NtStatus> {
        Ok(sys::fs::list_dir(dir.as_fd()).map_err(|e| host_status(&e, NtStatus::OBJECT_PATH_NOT_FOUND))?.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn abs(s: &str) -> Result<NtPath, NtStatus> {
        normalize_absolute(s)
    }

    fn file(root: Root, c: &[&str]) -> NtPath {
        NtPath::File { root, components: c.iter().map(|s| s.to_string()).collect(), trailing_separator: false }
    }

    #[test]
    fn namespace_roots() {
        assert_eq!(abs(r"\??\C:\work\a.txt"), Ok(file(Root::Work, &["a.txt"])));
        assert_eq!(abs(r"\??\c:\WORK\Sub\a.txt"), Ok(file(Root::Work, &["Sub", "a.txt"])));
        assert_eq!(abs(r"\DosDevices\C:\app\x.exe"), Ok(file(Root::App, &["x.exe"])));
        assert_eq!(abs(r"\GLOBAL??\C:\windows\SYSTEM32\ntdll.dll"), Ok(file(Root::System32, &["ntdll.dll"])));
        assert_eq!(abs(r"\??\C:\work"), Ok(file(Root::Work, &[])));
        assert_eq!(
            abs(r"\??\C:\work\"),
            Ok(NtPath::File { root: Root::Work, components: vec![], trailing_separator: true })
        );
        assert_eq!(abs(r"\??\NUL"), Ok(NtPath::NullDevice));
        assert_eq!(abs(r"\??\nul"), Ok(NtPath::NullDevice));
        assert_eq!(abs(r"\Device\Null"), Ok(NtPath::NullDevice));
        assert_eq!(abs(r"\??\CON"), Err(NtStatus::INVALID_HANDLE), "no console");
        assert_eq!(abs(r"\??\conout$"), Err(NtStatus::INVALID_HANDLE));
        assert_eq!(abs(r"\??\PRN"), Err(NtStatus::OBJECT_NAME_NOT_FOUND));
        assert_eq!(abs(r"\??\com1"), Err(NtStatus::OBJECT_NAME_NOT_FOUND));
        assert_eq!(abs(r"\??\COM10"), Err(NtStatus::OBJECT_PATH_NOT_FOUND));
    }

    #[test]
    fn outside_the_roots_is_not_found() {
        for p in [
            r"\??\C:\",
            r"\??\C:",
            r"\??\C:\Windows",
            r"\??\C:\Windows\SysWOW64\x",
            r"\??\C:\users\x",
            r"\??\D:\work\a",
            r"\??\UNC\server\share",
            r"\??\NUL\x",
            r"\Device\HarddiskVolume1\work",
            r"\",
            r"\etc\passwd",
            r"\??\",
        ] {
            assert_eq!(abs(p), Err(NtStatus::OBJECT_PATH_NOT_FOUND), "{p}");
        }
        // A missing name in a directory that exists on Windows.
        for p in [r"\??\C:\Windows\win.ini", r"\??\C:\x.txt", r"\??\C:\users"] {
            assert_eq!(abs(p), Err(NtStatus::OBJECT_NAME_NOT_FOUND), "{p}");
        }
    }

    #[test]
    fn traversal_and_bad_names_are_invalid() {
        for p in [
            r"\??\C:\work\..\..\etc\passwd",
            r"\??\C:\work\.\a",
            r"\??\C:\work\a\..",
            r"\??\C:\work\a\\b",
            r"\??\C:\work\a:stream",
            r"\??\C:\work\a/b",
            r"\??\C:\work\a*",
            r"\??\C:\work\a?",
            "\\??\\C:\\work\\a\u{1}",
            r"\??\C:\work\a\\",
        ] {
            assert_eq!(abs(p), Err(NtStatus::OBJECT_NAME_INVALID), "{p}");
        }
        let long = format!(r"\??\C:\work\{}", "x".repeat(256));
        assert_eq!(abs(&long), Err(NtStatus::OBJECT_NAME_INVALID));
        let ok = format!(r"\??\C:\work\{}", "x".repeat(255));
        assert!(abs(&ok).is_ok());
        assert_eq!(abs("relative"), Err(NtStatus::OBJECT_PATH_SYNTAX_BAD));
        assert_eq!(utf16_name(&[0xD800]), Err(NtStatus::OBJECT_NAME_INVALID));
    }

    #[test]
    fn relative_names() {
        let work = file(Root::Work, &["sub"]);
        assert_eq!(normalize_relative(&work, "a.txt"), Ok(file(Root::Work, &["sub", "a.txt"])));
        assert_eq!(normalize_relative(&work, ""), Ok(file(Root::Work, &["sub"])));
        assert_eq!(normalize_relative(&work, r"\a"), Err(NtStatus::OBJECT_NAME_INVALID));
        assert_eq!(normalize_relative(&work, r"..\x"), Err(NtStatus::OBJECT_NAME_INVALID));
        assert_eq!(normalize_relative(&NtPath::NullDevice, "x"), Err(NtStatus::OBJECT_TYPE_MISMATCH));
        assert_eq!(file(Root::Work, &["sub", "a"]).to_string(), r"\??\C:\work\sub\a");
    }

    #[test]
    fn folding() {
        assert!(eq_fold("ntdll.DLL", "NTDLL.dll"));
        assert!(eq_fold("straße", "STRAßE"), "multi-character mappings keep the character");
        assert!(eq_fold("ÉCOLE", "école"));
        assert!(!eq_fold("a", "b"));
    }
}
