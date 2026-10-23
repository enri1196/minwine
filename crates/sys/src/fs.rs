//! Host file access for the broker's virtual FS (plan §4.4).
//!
//! Every open is `openat2(dir, path, ..., RESOLVE_BENEATH |
//! RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS)` (plan §8, invariant 9): the
//! resolve flags are not optional here, so no caller can forget them. The
//! kernel then refuses any path that leaves `dir`, and any symlink on the
//! way, including the last component.
//!
//! Descriptors come back as `OwnedFd`; the broker reads and writes them
//! through `std::fs::File`, which is safe.

use std::ffi::CString;
use std::io;
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd};

const SYS_GETDENTS64: i64 = 217;
const SYS_MKDIRAT: i64 = 258;
const SYS_UNLINKAT: i64 = 263;
const SYS_RENAMEAT2: i64 = 316;
const SYS_OPENAT2: i64 = 437;

const AT_REMOVEDIR: i32 = 0x200;
const RENAME_NOREPLACE: u32 = 1;

const RESOLVE_NO_MAGICLINKS: u64 = 0x02;
const RESOLVE_NO_SYMLINKS: u64 = 0x04;
const RESOLVE_BENEATH: u64 = 0x08;

const EINVAL: i32 = 22;
const E2BIG: i32 = 7;

/// `open(2)` flags (x86-64 values).
pub mod flags {
    pub const O_RDONLY: i32 = 0;
    pub const O_WRONLY: i32 = 0o1;
    pub const O_RDWR: i32 = 0o2;
    pub const O_CREAT: i32 = 0o100;
    pub const O_EXCL: i32 = 0o200;
    pub const O_NOCTTY: i32 = 0o400;
    pub const O_TRUNC: i32 = 0o1000;
    pub const O_NONBLOCK: i32 = 0o4000;
    pub const O_DIRECTORY: i32 = 0o200000;
    pub const O_CLOEXEC: i32 = 0o2000000;
    /// A descriptor for metadata only: nothing is opened for I/O, so no
    /// device or FIFO side effect is possible.
    pub const O_PATH: i32 = 0o10000000;
}

/// The `errno` of `RESOLVE_NO_SYMLINKS` meeting a symlink.
pub const ELOOP: i32 = 40;
/// The `errno` of a missing path component.
pub const ENOENT: i32 = 2;
pub const ENOTDIR: i32 = 20;
pub const EISDIR: i32 = 21;
pub const EEXIST: i32 = 17;
pub const EACCES: i32 = 13;
pub const ENOSPC: i32 = 28;
pub const EXDEV: i32 = 18;
pub const ENOTEMPTY: i32 = 39;
pub const EBUSY: i32 = 16;

/// Most entries [`list_dir`] returns, so a huge host directory cannot
/// exhaust the broker's memory (plan §8, invariant 5).
pub const MAX_DIR_ENTRIES: usize = 1 << 20;

#[repr(C)]
struct OpenHow {
    flags: u64,
    mode: u64,
    resolve: u64,
}

unsafe extern "C" {
    fn syscall(nr: i64, ...) -> i64;
}

fn cstring(path: &[u8]) -> io::Result<CString> {
    CString::new(path).map_err(|_| io::Error::from_raw_os_error(EINVAL))
}

/// Open `path` beneath `dir` with `openat2` and
/// `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS`.
/// `O_CLOEXEC` and (except with `O_PATH`) `O_NOCTTY` are always added.
pub fn open_beneath(dir: BorrowedFd<'_>, path: &[u8], flags: i32, mode: u32) -> io::Result<OwnedFd> {
    let path = cstring(path)?;
    // openat2 refuses O_NOCTTY together with O_PATH (it is meaningless).
    let extra = if flags & flags::O_PATH != 0 { flags::O_CLOEXEC } else { flags::O_CLOEXEC | flags::O_NOCTTY };
    let how = OpenHow {
        flags: (flags | extra) as u32 as u64,
        mode: mode as u64,
        resolve: RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS,
    };
    let how_ptr: *const OpenHow = &how;
    // SAFETY: `path` is a NUL-terminated string and `how` a valid
    // `struct open_how` of the size passed; both outlive the call. The
    // kernel returns a new descriptor or -1.
    let fd = unsafe { syscall(SYS_OPENAT2, dir.as_raw_fd(), path.as_ptr(), how_ptr, core::mem::size_of::<OpenHow>()) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` is a descriptor the kernel just returned to us; nothing
    // else owns it.
    Ok(unsafe { OwnedFd::from_raw_fd(fd as i32) })
}

/// Create the directory `name` (one path component, no `/`) in `dir`.
pub fn mkdir_in(dir: BorrowedFd<'_>, name: &[u8], mode: u32) -> io::Result<()> {
    let name = single_component(name)?;
    // SAFETY: `name` is a NUL-terminated single path component; mkdirat
    // creates it relative to `dir` and does not follow a symlink there.
    let r = unsafe { syscall(SYS_MKDIRAT, dir.as_raw_fd(), name.as_ptr(), mode) };
    if r < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Validate a single path component for the `*at` calls below.
fn single_component(name: &[u8]) -> io::Result<CString> {
    if name.contains(&b'/') || name == b"." || name == b".." || name.is_empty() {
        return Err(io::Error::from_raw_os_error(EINVAL));
    }
    cstring(name)
}

/// The metadata of `name` (one path component) in `dir`, through an
/// `O_PATH` descriptor from [`open_beneath`], so a symlink is `ELOOP` and
/// nothing is opened for I/O.
pub fn stat_in(dir: BorrowedFd<'_>, name: &[u8]) -> io::Result<std::fs::Metadata> {
    single_component(name)?;
    let fd = open_beneath(dir, name, flags::O_PATH, 0)?;
    std::fs::File::from(fd).metadata()
}

/// Remove `name` (one path component) from `dir`: a file, or with
/// `directory` an empty directory. `unlinkat` never follows a symlink.
pub fn unlink_in(dir: BorrowedFd<'_>, name: &[u8], directory: bool) -> io::Result<()> {
    let name = single_component(name)?;
    let flags = if directory { AT_REMOVEDIR } else { 0 };
    // SAFETY: `name` is a NUL-terminated single path component, removed
    // relative to `dir`.
    let r = unsafe { syscall(SYS_UNLINKAT, dir.as_raw_fd(), name.as_ptr(), flags) };
    if r < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Rename `from` in `from_dir` to `to` in `to_dir` (single components).
/// Without `replace` an existing target fails with `EEXIST`
/// (`RENAME_NOREPLACE`). Neither name is followed if it is a symlink.
pub fn rename_in(
    from_dir: BorrowedFd<'_>,
    from: &[u8],
    to_dir: BorrowedFd<'_>,
    to: &[u8],
    replace: bool,
) -> io::Result<()> {
    let (from, to) = (single_component(from)?, single_component(to)?);
    let flags = if replace { 0 } else { RENAME_NOREPLACE };
    // SAFETY: both names are NUL-terminated single path components,
    // resolved relative to their directory descriptors.
    let r =
        unsafe { syscall(SYS_RENAMEAT2, from_dir.as_raw_fd(), from.as_ptr(), to_dir.as_raw_fd(), to.as_ptr(), flags) };
    if r < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// The names in the directory `dir`, without `.` and `..`. Reads through a
/// fresh descriptor, so `dir`'s own offset is untouched. Fails with `E2BIG`
/// beyond [`MAX_DIR_ENTRIES`].
pub fn list_dir(dir: BorrowedFd<'_>) -> io::Result<Vec<Vec<u8>>> {
    let fd = open_beneath(dir, b".", flags::O_RDONLY | flags::O_DIRECTORY, 0)?;
    let mut names = Vec::new();
    let mut buf = vec![0u8; 32 * 1024];
    loop {
        // SAFETY: `buf` is writable for `buf.len()` bytes; getdents64 writes
        // at most that many and returns the count, 0 at the end, or -1.
        let n = unsafe { syscall(SYS_GETDENTS64, fd.as_raw_fd(), buf.as_mut_ptr(), buf.len()) };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        if n == 0 {
            return Ok(names);
        }
        let mut off = 0usize;
        // struct linux_dirent64 { u64 d_ino; i64 d_off; u16 d_reclen; u8 d_type; char d_name[]; }
        while off + 19 <= n as usize {
            let reclen = u16::from_le_bytes([buf[off + 16], buf[off + 17]]) as usize;
            if reclen < 19 || off + reclen > n as usize {
                return Err(io::Error::from_raw_os_error(EINVAL));
            }
            let raw = &buf[off + 19..off + reclen];
            let name = &raw[..raw.iter().position(|&b| b == 0).unwrap_or(raw.len())];
            if name != b"." && name != b".." {
                if names.len() >= MAX_DIR_ENTRIES {
                    return Err(io::Error::from_raw_os_error(E2BIG));
                }
                names.push(name.to_vec());
            }
            off += reclen;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::AsFd;

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("minwine-sys-fs-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn opens_beneath_and_refuses_escapes_and_symlinks() {
        let d = scratch("beneath");
        std::fs::create_dir(d.join("sub")).unwrap();
        std::fs::write(d.join("sub/f"), b"data").unwrap();
        std::os::unix::fs::symlink("f", d.join("sub/link")).unwrap();
        std::os::unix::fs::symlink("/etc", d.join("abs")).unwrap();
        let root = std::fs::File::open(&d).unwrap();
        let r = root.as_fd();
        let fd = open_beneath(r, b"sub/f", flags::O_RDONLY, 0).unwrap();
        let mut s = String::new();
        std::io::Read::read_to_string(&mut std::fs::File::from(fd), &mut s).unwrap();
        assert_eq!(s, "data");
        let errno = |p: &[u8]| open_beneath(r, p, flags::O_RDONLY, 0).unwrap_err().raw_os_error();
        assert_eq!(errno(b"../x"), Some(EXDEV), "escaping with ..");
        assert_eq!(errno(b"/etc/passwd"), Some(EXDEV), "absolute path");
        assert_eq!(errno(b"sub/link"), Some(ELOOP), "symlink as the last component");
        assert_eq!(errno(b"abs/passwd"), Some(ELOOP), "symlink on the way");
        assert_eq!(errno(b"nope"), Some(ENOENT));
        assert_eq!(errno(b"a\0b"), Some(EINVAL), "embedded NUL");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn stats_unlinks_and_renames_single_components() {
        let d = scratch("unlink");
        std::fs::create_dir(d.join("dir")).unwrap();
        std::fs::write(d.join("dir/f"), b"x").unwrap();
        std::fs::write(d.join("g"), b"yy").unwrap();
        std::os::unix::fs::symlink("g", d.join("link")).unwrap();
        let root = std::fs::File::open(&d).unwrap();
        let r = root.as_fd();
        assert_eq!(stat_in(r, b"g").unwrap().len(), 2);
        assert!(stat_in(r, b"dir").unwrap().is_dir());
        assert_eq!(stat_in(r, b"link").unwrap_err().raw_os_error(), Some(ELOOP));
        assert_eq!(stat_in(r, b"dir/f").unwrap_err().raw_os_error(), Some(EINVAL));
        assert_eq!(unlink_in(r, b"dir", true).unwrap_err().raw_os_error(), Some(ENOTEMPTY));
        assert_eq!(unlink_in(r, b"../x", false).unwrap_err().raw_os_error(), Some(EINVAL));
        rename_in(r, b"g", r, b"h", false).unwrap();
        std::fs::write(d.join("i"), b"").unwrap();
        assert_eq!(rename_in(r, b"h", r, b"i", false).unwrap_err().raw_os_error(), Some(EEXIST));
        rename_in(r, b"h", r, b"i", true).unwrap();
        assert_eq!(std::fs::read(d.join("i")).unwrap(), b"yy");
        unlink_in(r, b"link", false).unwrap();
        assert!(!d.join("g").exists() && !d.join("link").exists(), "the link itself goes");
        let sub = std::fs::File::open(d.join("dir")).unwrap();
        unlink_in(sub.as_fd(), b"f", false).unwrap();
        unlink_in(r, b"dir", true).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn creates_lists_and_makes_directories() {
        let d = scratch("list");
        let root = std::fs::File::open(&d).unwrap();
        let r = root.as_fd();
        open_beneath(r, b"new", flags::O_WRONLY | flags::O_CREAT | flags::O_EXCL, 0o644).unwrap();
        assert_eq!(
            open_beneath(r, b"new", flags::O_WRONLY | flags::O_CREAT | flags::O_EXCL, 0o644)
                .unwrap_err()
                .raw_os_error(),
            Some(EEXIST)
        );
        mkdir_in(r, b"dir", 0o755).unwrap();
        assert_eq!(mkdir_in(r, b"dir", 0o755).unwrap_err().raw_os_error(), Some(EEXIST));
        assert_eq!(mkdir_in(r, b"a/b", 0o755).unwrap_err().raw_os_error(), Some(EINVAL));
        assert_eq!(mkdir_in(r, b"..", 0o755).unwrap_err().raw_os_error(), Some(EINVAL));
        let mut names = list_dir(r).unwrap();
        names.sort();
        assert_eq!(names, vec![b"dir".to_vec(), b"new".to_vec()]);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
