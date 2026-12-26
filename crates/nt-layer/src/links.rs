//! The names of a file (M11, D1304), for `FindFirstFileNameW`:
//! `fsctl::MINWINE_LINK_NAMES`.
//!
//! The host keeps how many names a file has, not which, so they are looked
//! for: a file of the prefix in the prefix's drive, a file of `Z:` only in the
//! directory it was opened in, since all of the host's files would take too
//! long. The search stops when every name is found, and goes through no host
//! symlink. It runs on the blocking executor, without the NT-layer lock.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirEntryExt, MetadataExt};
use std::path::{Path, PathBuf};

use nt_types::NtStatus;

use crate::files::io_status;
use crate::handles::FileObject;
use crate::vfs::{NtPath, Root, Vfs};

/// Under the lock: where to look for `f`'s names, as [`names`] takes it. The
/// parts have a NUL after each, which no host path has: the directory to look
/// in, what it is called below the volume, `f`'s own name in it, and whether
/// the whole directory is looked through.
pub(crate) fn place(vfs: &Vfs, f: &FileObject) -> Result<Vec<u8>, NtStatus> {
    let path = f.nt_path();
    if !matches!(path, NtPath::File { .. }) || f.pipe.is_some() || f.mailslot.is_some() {
        return Err(NtStatus::INVALID_DEVICE_REQUEST);
    }
    let own = vfs.host_path(&path)?;
    let (dir, below) = vfs.host_base(&path)?;
    let own = own.strip_prefix(dir.as_slice()).unwrap_or(&own);
    let own = own.strip_prefix(b"/").unwrap_or(own);
    let everywhere: &[u8] = if path.root() == Some(Root::C) { b"1" } else { b"" };
    Ok([dir.as_slice(), below.as_bytes(), own, everywhere].map(|p| [p, &[0]].concat()).concat())
}

/// The names of `f`, the one it was opened by first: each from the volume's
/// root (`\work\f`), with a NUL.
pub(crate) fn names(f: &FileObject, place: &[u8]) -> Result<Vec<u8>, NtStatus> {
    let mut parts = place.split(|&c| c == 0);
    let mut part = || parts.next().unwrap_or(&[]);
    let (dir, below, own, everywhere) = (part(), part(), part(), !part().is_empty());
    let meta = f.file.metadata().map_err(|e| io_status(&e))?;
    let dir = Path::new(OsStr::from_bytes(dir));
    let mut s = Search { file: (meta.dev(), meta.ino()), wanted: meta.nlink(), found: Vec::new() };
    if meta.is_dir() {
        // A directory has one name: its links are its folders' `..`.
        s.wanted = 1;
    }
    let own = dir.join(OsStr::from_bytes(own));
    s.meet(&own);
    if let Some(parent) = own.parent().filter(|_| !meta.is_dir()) {
        s.look_in(parent, None);
    }
    if everywhere {
        let mut left = vec![dir.to_path_buf()];
        while let Some(d) = left.pop().filter(|_| !s.done()) {
            s.look_in(&d, Some(&mut left));
        }
    }
    let below = String::from_utf8_lossy(below);
    let mut out = Vec::new();
    for path in &s.found {
        let Some(rest) = path.strip_prefix(dir).ok().and_then(|p| p.to_str()) else { continue };
        let name = format!("{below}\\{}\0", rest.replace('/', "\\"));
        out.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
    }
    Ok(out)
}

struct Search {
    /// The file's device and inode.
    file: (u64, u64),
    wanted: u64,
    found: Vec<PathBuf>,
}

impl Search {
    fn done(&self) -> bool {
        self.found.len() as u64 >= self.wanted
    }

    /// `path` may be a name of the file.
    fn meet(&mut self, path: &Path) {
        let is = std::fs::symlink_metadata(path).is_ok_and(|m| (m.dev(), m.ino()) == self.file);
        if is && !self.done() && !self.found.iter().any(|p| p == path) {
            self.found.push(path.to_path_buf());
        }
    }

    /// Look at the names in `dir`; its directories go to `below`.
    fn look_in(&mut self, dir: &Path, mut below: Option<&mut Vec<PathBuf>>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            if self.done() {
                return;
            }
            if e.ino() == self.file.1 {
                self.meet(&e.path());
            }
            if let Some(below) = below.as_deref_mut()
                && e.file_type().is_ok_and(|t| t.is_dir())
            {
                below.push(e.path());
            }
        }
    }
}

impl Vfs {
    /// The host directory the names of `path` (a [`NtPath::File`]) are looked
    /// up from, and what it is called below the volume (`\work`).
    fn host_base(&self, path: &NtPath) -> Result<(Vec<u8>, String), NtStatus> {
        let NtPath::File { root, components, .. } = path else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
        let (dir, skip) = self.base(*root, components);
        let below = components[..skip].iter().map(|c| format!("\\{c}")).collect();
        Ok((Self::fd_path(dir).ok_or(NtStatus::ACCESS_DENIED)?, below))
    }
}
