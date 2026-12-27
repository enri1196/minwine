//! Ordinary descriptor-relative host filesystem operations (D97).
//! Host symlinks follow normal Linux semantics.

use std::ffi::CString;
use std::io;
use std::os::fd::{AsRawFd, BorrowedFd, OwnedFd};

use rustix::fs::{AtFlags, Mode, OFlags, RenameFlags};
use rustix::io::Errno;

const EINVAL: i32 = Errno::INVAL.raw_os_error();
const E2BIG: i32 = Errno::TOOBIG.raw_os_error();

/// `open(2)` flags, as `rustix` names them; [`open_at`] takes their union.
pub mod flags {
    use rustix::fs::OFlags;

    pub const O_RDONLY: i32 = OFlags::RDONLY.bits() as i32;
    pub const O_WRONLY: i32 = OFlags::WRONLY.bits() as i32;
    pub const O_RDWR: i32 = OFlags::RDWR.bits() as i32;
    pub const O_CREAT: i32 = OFlags::CREATE.bits() as i32;
    pub const O_EXCL: i32 = OFlags::EXCL.bits() as i32;
    pub const O_NOCTTY: i32 = OFlags::NOCTTY.bits() as i32;
    pub const O_TRUNC: i32 = OFlags::TRUNC.bits() as i32;
    pub const O_NONBLOCK: i32 = OFlags::NONBLOCK.bits() as i32;
    pub const O_DIRECTORY: i32 = OFlags::DIRECTORY.bits() as i32;
    pub const O_CLOEXEC: i32 = OFlags::CLOEXEC.bits() as i32;
    /// A descriptor for metadata only: nothing is opened for I/O, so no
    /// device or FIFO side effect is possible.
    pub const O_PATH: i32 = OFlags::PATH.bits() as i32;
    /// The final component is not followed: with [`O_PATH`], a descriptor
    /// for a symlink itself.
    pub const O_NOFOLLOW: i32 = OFlags::NOFOLLOW.bits() as i32;
}

/// Too many symbolic links.
pub const ELOOP: i32 = Errno::LOOP.raw_os_error();
/// The `errno` of a missing path component.
pub const ENOENT: i32 = Errno::NOENT.raw_os_error();
pub const ENOTDIR: i32 = Errno::NOTDIR.raw_os_error();
pub const EISDIR: i32 = Errno::ISDIR.raw_os_error();
pub const EEXIST: i32 = Errno::EXIST.raw_os_error();
pub const EACCES: i32 = Errno::ACCESS.raw_os_error();
pub const ENOSPC: i32 = Errno::NOSPC.raw_os_error();
pub const EXDEV: i32 = Errno::XDEV.raw_os_error();
pub const ENOTEMPTY: i32 = Errno::NOTEMPTY.raw_os_error();
pub const EBUSY: i32 = Errno::BUSY.raw_os_error();
pub const EPERM: i32 = Errno::PERM.raw_os_error();

/// Most entries [`list_dir`] returns, so a huge host directory cannot
/// exhaust the broker's memory (plan §8, invariant 5).
pub const MAX_DIR_ENTRIES: usize = 1 << 20;

fn cstring(path: &[u8]) -> io::Result<CString> {
    CString::new(path).map_err(|_| io::Error::from_raw_os_error(EINVAL))
}

/// Open `path` relative to `dir`, following ordinary host symlinks.
/// Always add CLOEXEC and, for data descriptors, NOCTTY.
pub fn open_at(dir: BorrowedFd<'_>, path: &[u8], flags: i32, mode: u32) -> io::Result<OwnedFd> {
    let path = cstring(path)?;
    let extra = if flags & flags::O_PATH != 0 { flags::O_CLOEXEC } else { flags::O_CLOEXEC | flags::O_NOCTTY };
    let flags = OFlags::from_bits_retain((flags | extra) as u32);
    Ok(rustix::fs::openat(dir, path.as_c_str(), flags, Mode::from_bits_retain(mode))?)
}

/// Create the directory `name` (one path component, no `/`) in `dir`.
pub fn mkdir_in(dir: BorrowedFd<'_>, name: &[u8], mode: u32) -> io::Result<()> {
    let name = single_component(name)?;
    // mkdirat creates it relative to `dir` and does not follow a symlink there.
    Ok(rustix::fs::mkdirat(dir, name.as_c_str(), Mode::from_bits_retain(mode))?)
}

/// Read at `offset` without waiting (`preadv2` with `RWF_NOWAIT`, Linux
/// 4.14): the bytes the page cache holds now, or `EAGAIN` when the read
/// would have to wait for the device (or `EOPNOTSUPP` where the
/// filesystem cannot say). A short count is the cached prefix or the end
/// of the file (D392).
pub fn pread_nowait(fd: BorrowedFd<'_>, buf: &mut [u8], offset: u64) -> io::Result<usize> {
    let mut iov = [std::io::IoSliceMut::new(buf)];
    rustix::io::preadv2(fd, &mut iov, offset, rustix::io::ReadWriteFlags::NOWAIT).map_err(io::Error::from)
}

/// Validate a single path component for the `*at` calls below.
fn single_component(name: &[u8]) -> io::Result<CString> {
    if name.contains(&b'/') || name == b"." || name == b".." || name.is_empty() {
        return Err(io::Error::from_raw_os_error(EINVAL));
    }
    cstring(name)
}

/// A host file's metadata: the fields the NT layer reads, from one
/// `statx` ([`stat_in`]) or from a `std::fs::Metadata` (an open file's).
/// The accessors are named as `std::fs::Metadata`'s and `MetadataExt`'s,
/// and `dev` is built as std builds it, so both sources agree (D389).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stat {
    dev: u64,
    rdev: u64,
    ino: u64,
    mode: u32,
    nlink: u64,
    size: u64,
    blocks: u64,
    atime: (i64, i64),
    mtime: (i64, i64),
    ctime: (i64, i64),
    /// The birth time, when the host filesystem reports one.
    btime: Option<(i64, u32)>,
    /// The reparse tag of a symlink the NT layer presents as a reparse point
    /// ([`Stat::as_link`]); 0 for any other file.
    reparse: u32,
}

const S_IFMT: u32 = 0o170000;
const S_IFLNK: u32 = 0o120000;
const S_IFDIR: u32 = 0o040000;
const S_IFREG: u32 = 0o100000;
const S_IFCHR: u32 = 0o020000;

impl Stat {
    pub fn dev(&self) -> u64 {
        self.dev
    }
    pub fn ino(&self) -> u64 {
        self.ino
    }
    pub fn mode(&self) -> u32 {
        self.mode
    }
    pub fn nlink(&self) -> u64 {
        self.nlink
    }
    pub fn len(&self) -> u64 {
        self.size
    }
    pub fn is_empty(&self) -> bool {
        self.size == 0
    }
    pub fn blocks(&self) -> u64 {
        self.blocks
    }
    pub fn is_dir(&self) -> bool {
        self.mode & S_IFMT == S_IFDIR
    }
    pub fn is_file(&self) -> bool {
        self.mode & S_IFMT == S_IFREG
    }
    pub fn is_char_device(&self) -> bool {
        self.mode & S_IFMT == S_IFCHR
    }
    /// The device a device file stands for.
    pub fn rdev(&self) -> u64 {
        self.rdev
    }
    /// A symlink's own metadata ([`lstat_in`], or an `O_PATH | O_NOFOLLOW`
    /// descriptor's).
    pub fn is_symlink(&self) -> bool {
        self.mode & S_IFMT == S_IFLNK
    }
    /// Presented as a reparse point ([`Stat::as_link`]).
    pub fn is_reparse(&self) -> bool {
        self.reparse != 0
    }
    /// Its reparse tag, or 0.
    pub fn reparse_tag(&self) -> u32 {
        self.reparse
    }
    /// A symlink's metadata as a reparse point's: a directory or a regular
    /// file (as `directory` says) of size 0, its times and identity the
    /// link's own; `tag` is its reparse tag.
    pub fn as_link(self, directory: bool, tag: u32) -> Stat {
        let kind = if directory { S_IFDIR } else { S_IFREG };
        Stat { mode: kind | (self.mode & 0o7777), size: 0, blocks: 0, reparse: tag, ..self }
    }
    pub fn atime(&self) -> i64 {
        self.atime.0
    }
    pub fn atime_nsec(&self) -> i64 {
        self.atime.1
    }
    pub fn mtime(&self) -> i64 {
        self.mtime.0
    }
    pub fn mtime_nsec(&self) -> i64 {
        self.mtime.1
    }
    pub fn ctime(&self) -> i64 {
        self.ctime.0
    }
    pub fn ctime_nsec(&self) -> i64 {
        self.ctime.1
    }
    /// The birth time as seconds and nanoseconds since the epoch, when the
    /// host reports one (`Metadata::created`).
    pub fn created(&self) -> Option<(i64, u32)> {
        self.btime
    }
}

impl From<&std::fs::Metadata> for Stat {
    fn from(m: &std::fs::Metadata) -> Stat {
        use std::os::unix::fs::MetadataExt;
        let btime = m.created().ok().map(|t| match t.duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => (d.as_secs() as i64, d.subsec_nanos()),
            Err(e) => {
                // Before the epoch: whole seconds below, nanoseconds above.
                let d = e.duration();
                let ns = d.subsec_nanos();
                if ns == 0 { (-(d.as_secs() as i64), 0) } else { (-(d.as_secs() as i64) - 1, 1_000_000_000 - ns) }
            }
        });
        Stat {
            dev: m.dev(),
            rdev: m.rdev(),
            ino: m.ino(),
            mode: m.mode(),
            nlink: m.nlink(),
            size: m.size(),
            blocks: m.blocks(),
            atime: (m.atime(), m.atime_nsec()),
            mtime: (m.mtime(), m.mtime_nsec()),
            ctime: (m.ctime(), m.ctime_nsec()),
            btime,
            reparse: 0,
        }
    }
}

impl From<&rustix::fs::Statx> for Stat {
    fn from(s: &rustix::fs::Statx) -> Stat {
        let t = |t: &rustix::fs::StatxTimestamp| (t.tv_sec, t.tv_nsec as i64);
        let has_btime = s.stx_mask & rustix::fs::StatxFlags::BTIME.bits() != 0;
        Stat {
            dev: rustix::fs::makedev(s.stx_dev_major, s.stx_dev_minor),
            rdev: rustix::fs::makedev(s.stx_rdev_major, s.stx_rdev_minor),
            ino: s.stx_ino,
            mode: s.stx_mode as u32,
            nlink: s.stx_nlink as u64,
            size: s.stx_size,
            blocks: s.stx_blocks,
            atime: t(&s.stx_atime),
            mtime: t(&s.stx_mtime),
            ctime: t(&s.stx_ctime),
            btime: has_btime.then_some((s.stx_btime.tv_sec, s.stx_btime.tv_nsec)),
            reparse: 0,
        }
    }
}

/// The metadata of `name` (one path component) in `dir`, following
/// symlinks: one `statx` relative to `dir` (D389). Before it this opened
/// an `O_PATH` descriptor, read its metadata and closed it, three calls per
/// name; directory listings stat every entry. A host whose `statx` is
/// missing or refused (`ENOSYS`, `EPERM` from a seccomp filter) gets that
/// path.
pub fn stat_in(dir: BorrowedFd<'_>, name: &[u8]) -> io::Result<Stat> {
    use rustix::fs::{AtFlags, StatxFlags};
    let cname = single_component(name)?;
    match rustix::fs::statx(dir, cname.as_c_str(), AtFlags::empty(), StatxFlags::BASIC_STATS | StatxFlags::BTIME) {
        Ok(s) => Ok(Stat::from(&s)),
        Err(e) if e == rustix::io::Errno::NOSYS || e == rustix::io::Errno::PERM => {
            let fd = open_at(dir, name, flags::O_PATH, 0)?;
            Ok(Stat::from(&std::fs::File::from(fd).metadata()?))
        }
        Err(e) => Err(e.into()),
    }
}

/// The metadata of `name` (one path component) in `dir` itself: a symlink
/// is not followed (`AT_SYMLINK_NOFOLLOW`).
pub fn lstat_in(dir: BorrowedFd<'_>, name: &[u8]) -> io::Result<Stat> {
    use rustix::fs::{AtFlags, StatxFlags};
    let cname = single_component(name)?;
    let flags = StatxFlags::BASIC_STATS | StatxFlags::BTIME;
    match rustix::fs::statx(dir, cname.as_c_str(), AtFlags::SYMLINK_NOFOLLOW, flags) {
        Ok(s) => Ok(Stat::from(&s)),
        Err(e) if e == rustix::io::Errno::NOSYS || e == rustix::io::Errno::PERM => {
            let fd = open_at(dir, name, flags::O_PATH | flags::O_NOFOLLOW, 0)?;
            Ok(Stat::from(&std::fs::File::from(fd).metadata()?))
        }
        Err(e) => Err(e.into()),
    }
}

/// The text of the symlink `name` (one path component) in `dir`.
pub fn readlink_in(dir: BorrowedFd<'_>, name: &[u8]) -> io::Result<Vec<u8>> {
    let name = single_component(name)?;
    Ok(rustix::fs::readlinkat(dir, name.as_c_str(), Vec::new())?.into_bytes())
}

/// The text of the symlink an `O_PATH | O_NOFOLLOW` descriptor names
/// (`readlinkat` with an empty path); `ENOENT` when `fd` is not a symlink.
pub fn readlink_fd(fd: BorrowedFd<'_>) -> io::Result<Vec<u8>> {
    Ok(rustix::fs::readlinkat(fd, c"", Vec::new())?.into_bytes())
}

/// Make `name` (one path component) in `dir` a symlink holding `target`.
pub fn symlink_in(target: &[u8], dir: BorrowedFd<'_>, name: &[u8]) -> io::Result<()> {
    let (target, name) = (cstring(target)?, single_component(name)?);
    Ok(rustix::fs::symlinkat(target.as_c_str(), dir, name.as_c_str())?)
}

/// Remove `name` (one path component) from `dir`: a file, or with
/// `directory` an empty directory. `unlinkat` never follows a symlink.
pub fn unlink_in(dir: BorrowedFd<'_>, name: &[u8], directory: bool) -> io::Result<()> {
    let name = single_component(name)?;
    let flags = if directory { AtFlags::REMOVEDIR } else { AtFlags::empty() };
    Ok(rustix::fs::unlinkat(dir, name.as_c_str(), flags)?)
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
    let flags = if replace { RenameFlags::empty() } else { RenameFlags::NOREPLACE };
    Ok(rustix::fs::renameat_with(from_dir, from.as_c_str(), to_dir, to.as_c_str(), flags)?)
}

/// Give the file `from` in `from_dir` the further name `to` in `to_dir`
/// (single components): a hard link (`linkat`). A symlink `from` is linked
/// itself, not followed; an existing `to` fails with `EEXIST`.
pub fn link_in(from_dir: BorrowedFd<'_>, from: &[u8], to_dir: BorrowedFd<'_>, to: &[u8]) -> io::Result<()> {
    let (from, to) = (single_component(from)?, single_component(to)?);
    Ok(rustix::fs::linkat(from_dir, from.as_c_str(), to_dir, to.as_c_str(), AtFlags::empty())?)
}

/// The names in the directory `dir`, without `.` and `..`. Reads through a
/// fresh descriptor, so `dir`'s own offset is untouched. Fails with `E2BIG`
/// beyond [`MAX_DIR_ENTRIES`].
pub fn list_dir(dir: BorrowedFd<'_>) -> io::Result<Vec<Vec<u8>>> {
    let fd = open_at(dir, b".", flags::O_RDONLY | flags::O_DIRECTORY, 0)?;
    let mut names = Vec::new();
    let mut buf = vec![std::mem::MaybeUninit::<u8>::uninit(); 32 * 1024];
    // getdents64 through `buf`, refilled as the entries are consumed.
    let mut entries = rustix::fs::RawDir::new(&fd, &mut buf);
    while let Some(entry) = entries.next() {
        let entry = entry?;
        let name = entry.file_name().to_bytes();
        if name != b"." && name != b".." {
            if names.len() >= MAX_DIR_ENTRIES {
                return Err(io::Error::from_raw_os_error(E2BIG));
            }
            names.push(name.to_vec());
        }
    }
    Ok(names)
}

// ---------------------------------------------------------- M9 Task 17 (D302)
//
// Sparse files and range copies. Every call here is a safe `rustix` call or
// `std` positioned I/O: no new `unsafe`.

/// The user xattr that holds a file's sparse flag (D302).
pub const SPARSE_XATTR: &str = "user.minwine.sparse";

/// The most data extents [`data_extents`] reports; past it the rest of the
/// range counts as one extent (plan §8, invariant 5).
pub const MAX_EXTENTS: usize = 1 << 16;

static ZEROS: [u8; 64 * 1024] = [0; 64 * 1024];

/// Is the open file's sparse flag set?
pub fn is_sparse(fd: BorrowedFd<'_>) -> bool {
    let mut b = [0u8; 4];
    rustix::fs::fgetxattr(fd, SPARSE_XATTR, &mut b[..]).is_ok()
}

/// `getxattrat` (Linux 6.13, `<asm/unistd_64.h>`). Neither `rustix` 1.1.6
/// nor `libc` 0.2.191 has a wrapper or a number for it on x86-64, so this
/// one call stays a raw `libc::syscall` (D724).
const SYS_GETXATTRAT: libc::c_long = 464;
const SPARSE_XATTR_C: &std::ffi::CStr = c"user.minwine.sparse";

/// Set once `getxattrat` turned out to be missing (`ENOSYS`).
static NO_GETXATTRAT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Does `name` in `dir` (following a symlink) have the attribute `attr`?
/// `None` when the kernel has no `getxattrat`.
fn getxattrat(dir: BorrowedFd<'_>, name: &std::ffi::CStr, attr: &std::ffi::CStr) -> Option<bool> {
    use std::sync::atomic::Ordering;
    if NO_GETXATTRAT.load(Ordering::Relaxed) {
        return None;
    }
    // struct xattr_args { __aligned_u64 value; __u32 size; __u32 flags; }
    // (`<linux/xattr.h>`; no crate names it either).
    #[repr(C, align(8))]
    struct XattrArgs {
        value: u64,
        size: u32,
        flags: u32,
    }
    let mut value = [0u8; 4];
    let mut args = XattrArgs { value: value.as_mut_ptr() as u64, size: value.len() as u32, flags: 0 };
    // SAFETY: `name` and `attr` are NUL-terminated; `args` names `value`,
    // writable for `size` bytes, and is passed with its own size; flags 0
    // follow a symlink as `getxattr` does.
    let r = unsafe {
        libc::syscall(
            SYS_GETXATTRAT,
            dir.as_raw_fd(),
            name.as_ptr(),
            0u32,
            attr.as_ptr(),
            &raw mut args,
            std::mem::size_of::<XattrArgs>(),
        )
    };
    if r >= 0 {
        return Some(true);
    }
    if Errno::from_io_error(&io::Error::last_os_error()) == Some(Errno::NOSYS) {
        NO_GETXATTRAT.store(true, Ordering::Relaxed);
        return None;
    }
    Some(false)
}

/// Is the sparse flag of `name` (one component) in `dir` set? Follows a
/// symlink, as [`stat_in`] does; false if anything fails.
pub fn is_sparse_in(dir: BorrowedFd<'_>, name: &[u8]) -> bool {
    let Ok(cname) = single_component(name) else { return false };
    // `getxattrat` (Linux 6.13) reads it relative to `dir`, one lookup; a
    // name through `/proc/self/fd` costs a procfs walk on top. Directory
    // listings read it for every file (D302).
    if let Some(set) = getxattrat(dir, &cname, SPARSE_XATTR_C) {
        return set;
    }
    is_sparse_in_proc(dir, name)
}

/// [`is_sparse_in`] without `getxattrat`: the name through `/proc/self/fd`.
fn is_sparse_in_proc(dir: BorrowedFd<'_>, name: &[u8]) -> bool {
    let mut path = format!("/proc/self/fd/{}/", dir.as_raw_fd()).into_bytes();
    path.extend_from_slice(name);
    let Ok(path) = CString::new(path) else { return false };
    let mut b = [0u8; 4];
    rustix::fs::getxattr(path.as_c_str(), SPARSE_XATTR, &mut b[..]).is_ok()
}

/// Is the sparse flag of the host file at `path` set? False if anything
/// fails.
pub fn is_sparse_at(path: &std::path::Path) -> bool {
    let mut b = [0u8; 4];
    rustix::fs::getxattr(path, SPARSE_XATTR, &mut b[..]).is_ok()
}

/// Set or clear the sparse flag. A filesystem without user xattrs fails
/// with `EOPNOTSUPP`; clearing a flag that is not set succeeds.
pub fn set_sparse(fd: BorrowedFd<'_>, on: bool) -> io::Result<()> {
    if on {
        return Ok(rustix::fs::fsetxattr(fd, SPARSE_XATTR, b"1", rustix::fs::XattrFlags::empty())?);
    }
    match rustix::fs::fremovexattr(fd, SPARSE_XATTR) {
        Err(rustix::io::Errno::NODATA) => Ok(()),
        r => Ok(r?),
    }
}

// ---------------------------------------------------------- M11 (D844)
//
// A file's or directory's own security descriptor, kept in a user xattr as
// the sparse flag is. Safe `rustix` calls through the path, so a descriptor
// opened `O_PATH` reaches its inode too.

/// The user xattr that holds a file's self-relative security descriptor
/// (D844).
pub const SECURITY_XATTR: &str = "user.minwine.sd";

/// The most bytes a stored descriptor may have: a descriptor's parts are at
/// most an ACL of 64 KiB each and two SIDs.
pub const MAX_SECURITY_XATTR: usize = 4 * 65536;

/// The descriptor stored for `path`, `None` when it has none or the
/// filesystem keeps no user xattrs.
pub fn security_xattr_at(path: &std::path::Path) -> Option<Vec<u8>> {
    // Most descriptors fit a page; a larger one is read again in full.
    let mut b = vec![0u8; 4096];
    let got = match rustix::fs::getxattr(path, SECURITY_XATTR, &mut b[..]) {
        Err(rustix::io::Errno::RANGE) => {
            b = vec![0u8; MAX_SECURITY_XATTR];
            rustix::fs::getxattr(path, SECURITY_XATTR, &mut b[..]).ok()?
        }
        r => r.ok()?,
    };
    b.truncate(got);
    (got != 0).then_some(b)
}

/// The descriptor stored for the open file `fd`.
pub fn security_xattr(fd: BorrowedFd<'_>) -> Option<Vec<u8>> {
    security_xattr_at(std::path::Path::new(&format!("/proc/self/fd/{}", fd.as_raw_fd())))
}

/// Store `sd` for the open file `fd`. A filesystem without user xattrs
/// fails with `EOPNOTSUPP`.
pub fn set_security_xattr(fd: BorrowedFd<'_>, sd: &[u8]) -> io::Result<()> {
    let path = format!("/proc/self/fd/{}", fd.as_raw_fd());
    Ok(rustix::fs::setxattr(path.as_str(), SECURITY_XATTR, sd, rustix::fs::XattrFlags::empty())?)
}

/// The user xattr that holds a file's extended attributes (D1301).
pub const EA_XATTR: &str = "user.minwine.ea";

/// The most bytes stored in [`EA_XATTR`]: what a Linux xattr can have.
pub const MAX_EA_XATTR: usize = 65536;

/// The extended attributes stored for the open file `fd`, `None` when it has
/// none or the filesystem keeps no user xattrs.
pub fn ea_xattr(fd: BorrowedFd<'_>) -> Option<Vec<u8>> {
    let path = format!("/proc/self/fd/{}", fd.as_raw_fd());
    // Most lists fit a page; a larger one is read again in full.
    let mut b = vec![0u8; 4096];
    let got = match rustix::fs::getxattr(path.as_str(), EA_XATTR, &mut b[..]) {
        Err(rustix::io::Errno::RANGE) => {
            b = vec![0u8; MAX_EA_XATTR];
            rustix::fs::getxattr(path.as_str(), EA_XATTR, &mut b[..]).ok()?
        }
        r => r.ok()?,
    };
    b.truncate(got);
    (got != 0).then_some(b)
}

/// Store `ea` for the open file `fd`; empty removes what is stored. A
/// filesystem without user xattrs fails with `EOPNOTSUPP`.
pub fn set_ea_xattr(fd: BorrowedFd<'_>, ea: &[u8]) -> io::Result<()> {
    let path = format!("/proc/self/fd/{}", fd.as_raw_fd());
    if !ea.is_empty() {
        return Ok(rustix::fs::setxattr(path.as_str(), EA_XATTR, ea, rustix::fs::XattrFlags::empty())?);
    }
    match rustix::fs::removexattr(path.as_str(), EA_XATTR) {
        Err(rustix::io::Errno::NODATA) => Ok(()),
        r => Ok(r?),
    }
}

/// The data extents of `file` within `[from, to)`, as `(start, end)` cut to
/// the range, through `SEEK_DATA`/`SEEK_HOLE` on a second open file
/// description, so no handle's file offset moves. A filesystem that cannot
/// answer reports the whole range as data.
pub fn data_extents(file: &std::fs::File, from: u64, to: u64) -> io::Result<Vec<(u64, u64)>> {
    use rustix::fs::SeekFrom;
    if from >= to {
        return Ok(Vec::new());
    }
    let whole = Ok(vec![(from, to)]);
    let proc = format!("/proc/self/fd/{}", file.as_raw_fd());
    let Ok(own) = rustix::fs::open(proc.as_str(), rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::CLOEXEC, 0.into())
    else {
        return whole;
    };
    let mut out = Vec::new();
    let mut at = from;
    while at < to {
        let start = match rustix::fs::seek(&own, SeekFrom::Data(at)) {
            Ok(s) => s,
            // No data from `at` to the end of the file.
            Err(rustix::io::Errno::NXIO) => break,
            Err(_) if out.is_empty() => return whole,
            Err(e) => return Err(e.into()),
        };
        if start >= to {
            break;
        }
        let end = match rustix::fs::seek(&own, SeekFrom::Hole(start)) {
            Ok(e) => e.min(to),
            Err(_) => to,
        };
        if out.len() + 1 >= MAX_EXTENTS {
            out.push((start, to));
            break;
        }
        out.push((start, end));
        at = end;
    }
    Ok(out)
}

/// Write zeros over `[off, off + len)`, which allocates it.
pub fn write_zeros(file: &std::fs::File, off: u64, len: u64) -> io::Result<()> {
    use std::os::unix::fs::FileExt;
    let mut done = 0u64;
    while done < len {
        let n = (len - done).min(ZEROS.len() as u64) as usize;
        file.write_all_at(&ZEROS[..n], off + done)?;
        done += n as u64;
    }
    Ok(())
}

/// Free `[off, off + len)` (`FALLOC_FL_PUNCH_HOLE | FALLOC_FL_KEEP_SIZE`):
/// it reads as zeros and has no blocks.
pub fn punch_hole(file: &std::fs::File, off: u64, len: u64) -> io::Result<()> {
    use rustix::fs::FallocateFlags as F;
    Ok(rustix::fs::fallocate(file, F::PUNCH_HOLE | F::KEEP_SIZE, off, len)?)
}

/// Write zeros into every hole of `[off, off + len)`, so the whole range is
/// data. Not `fallocate`: reserved (unwritten or preallocated) extents
/// still count as holes to `SEEK_DATA` on ext4, btrfs and tmpfs.
pub fn fill_holes(file: &std::fs::File, off: u64, len: u64) -> io::Result<()> {
    let mut at = off;
    for (s, e) in data_extents(file, off, off + len)? {
        write_zeros(file, at, s - at)?;
        at = e;
    }
    write_zeros(file, at, off + len - at)
}

/// Copy up to `len` bytes from `src` at `src_off` to `dst` at `dst_off`;
/// returns how many (fewer at the source's end). `copy_file_range` (which
/// shares extents where the filesystem can), else a read/write loop
/// through one buffer of at most `len` bytes. Neither file offset moves.
pub fn copy_range(
    src: &std::fs::File,
    src_off: u64,
    dst: &std::fs::File,
    dst_off: u64,
    len: usize,
) -> io::Result<usize> {
    let mut done = 0usize;
    while done < len {
        let (mut i, mut o) = (src_off + done as u64, dst_off + done as u64);
        match rustix::fs::copy_file_range(src, Some(&mut i), dst, Some(&mut o), len - done) {
            Ok(0) => return Ok(done),
            Ok(n) => done += n,
            Err(
                rustix::io::Errno::XDEV
                | rustix::io::Errno::INVAL
                | rustix::io::Errno::OPNOTSUPP
                | rustix::io::Errno::NOSYS
                | rustix::io::Errno::BADF,
            ) => {
                return copy_by_reading(src, src_off + done as u64, dst, dst_off + done as u64, len - done)
                    .map(|n| done + n);
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(done)
}

fn copy_by_reading(
    src: &std::fs::File,
    src_off: u64,
    dst: &std::fs::File,
    dst_off: u64,
    len: usize,
) -> io::Result<usize> {
    use std::os::unix::fs::FileExt;
    let mut buf = vec![0u8; len];
    let mut got = 0usize;
    while got < len {
        match src.read_at(&mut buf[got..], src_off + got as u64) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    dst.write_all_at(&buf[..got], dst_off)?;
    Ok(got)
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
    fn opens_relative_and_follows_host_symlinks() {
        let d = scratch("open-at");
        std::fs::create_dir(d.join("sub")).unwrap();
        std::fs::write(d.join("f"), b"data").unwrap();
        std::os::unix::fs::symlink("../f", d.join("sub/link")).unwrap();
        std::os::unix::fs::symlink(&d, d.join("abs")).unwrap();
        let root = std::fs::File::open(&d).unwrap();
        for path in [b"sub/link".as_slice(), b"abs/f", b"sub/../f"] {
            let fd = open_at(root.as_fd(), path, flags::O_RDONLY, 0).unwrap();
            let mut s = String::new();
            std::io::Read::read_to_string(&mut std::fs::File::from(fd), &mut s).unwrap();
            assert_eq!(s, "data");
        }
        assert_eq!(open_at(root.as_fd(), b"a\0b", 0, 0).unwrap_err().raw_os_error(), Some(EINVAL));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn stat_in_agrees_with_std_metadata() {
        let d = scratch("statx");
        std::fs::create_dir(d.join("dir")).unwrap();
        std::fs::write(d.join("f"), b"hello").unwrap();
        std::os::unix::fs::symlink("f", d.join("link")).unwrap();
        let root = std::fs::File::open(&d).unwrap();
        for (name, path) in [(b"f".as_slice(), "f"), (b"dir", "dir"), (b"link", "f")] {
            let ours = stat_in(root.as_fd(), name).unwrap();
            // std::fs::metadata follows the link, as stat_in does.
            let theirs = Stat::from(&std::fs::metadata(d.join(path)).unwrap());
            assert_eq!(ours, theirs, "{path}");
        }
        let f = stat_in(root.as_fd(), b"f").unwrap();
        assert!(f.is_file() && !f.is_dir() && f.len() == 5);
        assert!(stat_in(root.as_fd(), b"dir").unwrap().is_dir());
        assert_eq!(stat_in(root.as_fd(), b"missing").unwrap_err().raw_os_error(), Some(ENOENT));
        std::fs::remove_dir_all(d).unwrap();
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
        assert_eq!(stat_in(r, b"link").unwrap().len(), 2);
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
    fn hard_links_are_further_names_of_one_file() {
        let d = scratch("hardlink");
        std::fs::write(d.join("f"), b"one").unwrap();
        std::fs::write(d.join("taken"), b"").unwrap();
        std::os::unix::fs::symlink("f", d.join("sym")).unwrap();
        let root = std::fs::File::open(&d).unwrap();
        let r = root.as_fd();
        link_in(r, b"f", r, b"g").unwrap();
        std::fs::write(d.join("g"), b"two").unwrap();
        assert_eq!(std::fs::read(d.join("f")).unwrap(), b"two", "one file, two names");
        assert_eq!(stat_in(r, b"f").unwrap().nlink, 2);
        assert_eq!(link_in(r, b"f", r, b"taken").unwrap_err().raw_os_error(), Some(EEXIST));
        assert_eq!(link_in(r, b"f", r, b"a/b").unwrap_err().raw_os_error(), Some(EINVAL));
        assert_eq!(link_in(r, b"missing", r, b"h").unwrap_err().raw_os_error(), Some(ENOENT));
        // The symlink itself gets the name.
        link_in(r, b"sym", r, b"sym2").unwrap();
        assert_eq!(std::fs::read_link(d.join("sym2")).unwrap(), std::path::Path::new("f"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn symlinks_are_made_read_and_stat_without_following() {
        let d = scratch("symlink");
        std::fs::write(d.join("f"), b"hello").unwrap();
        let root = std::fs::File::open(&d).unwrap();
        let r = root.as_fd();
        symlink_in(b"/./././x/f", r, b"abs").unwrap();
        symlink_in(b"f", r, b"rel").unwrap();
        assert_eq!(symlink_in(b"f", r, b"rel").unwrap_err().raw_os_error(), Some(EEXIST));
        assert_eq!(symlink_in(b"f", r, b"a/b").unwrap_err().raw_os_error(), Some(EINVAL));
        assert_eq!(symlink_in(b"a\0b", r, b"nul").unwrap_err().raw_os_error(), Some(EINVAL));
        assert_eq!(readlink_in(r, b"abs").unwrap(), b"/./././x/f");
        assert_eq!(readlink_in(r, b"rel").unwrap(), b"f");
        assert_eq!(readlink_in(r, b"f").unwrap_err().raw_os_error(), Some(EINVAL), "not a link");
        assert_eq!(readlink_in(r, b"missing").unwrap_err().raw_os_error(), Some(ENOENT));
        // The link's own metadata, and through an O_PATH descriptor.
        let own = lstat_in(r, b"rel").unwrap();
        assert!(own.is_symlink() && !own.is_file() && !own.is_reparse());
        assert!(stat_in(r, b"rel").unwrap().is_file(), "stat_in follows");
        assert!(lstat_in(r, b"f").unwrap().is_file());
        let fd = open_at(r, b"rel", flags::O_PATH | flags::O_NOFOLLOW, 0).unwrap();
        assert_eq!(readlink_fd(fd.as_fd()).unwrap(), b"f");
        let plain = open_at(r, b"f", flags::O_PATH | flags::O_NOFOLLOW, 0).unwrap();
        assert_eq!(readlink_fd(plain.as_fd()).unwrap_err().raw_os_error(), Some(ENOENT));
        // As a reparse point: a directory or a file of size 0.
        let dir = own.as_link(true, 0xA000_000C);
        assert!(dir.is_dir() && dir.is_reparse() && dir.is_empty());
        let file = own.as_link(false, 0xA000_000C);
        assert!(file.is_file() && file.is_reparse() && file.is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn creates_lists_and_makes_directories() {
        let d = scratch("list");
        let root = std::fs::File::open(&d).unwrap();
        let r = root.as_fd();
        open_at(r, b"new", flags::O_WRONLY | flags::O_CREAT | flags::O_EXCL, 0o644).unwrap();
        assert_eq!(
            open_at(r, b"new", flags::O_WRONLY | flags::O_CREAT | flags::O_EXCL, 0o644).unwrap_err().raw_os_error(),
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

    fn pattern(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 131 + (i >> 13)) as u8 ^ 0x5a).collect()
    }

    #[test]
    fn the_sparse_flag_is_an_xattr_that_follows_the_inode() {
        let d = scratch("sparse-flag");
        let f = std::fs::File::create(d.join("a")).unwrap();
        assert!(!is_sparse(f.as_fd()));
        match set_sparse(f.as_fd(), true) {
            Err(e) if e.raw_os_error() == Some(95) => return, // no user xattrs here
            r => r.unwrap(),
        }
        assert!(is_sparse(f.as_fd()));
        let dir = std::fs::File::open(&d).unwrap();
        assert!(is_sparse_in(dir.as_fd(), b"a"));
        assert!(is_sparse_at(&d.join("a")));
        std::fs::rename(d.join("a"), d.join("b")).unwrap();
        assert!(is_sparse_in(dir.as_fd(), b"b"), "a rename keeps it");
        assert!(!is_sparse_in(dir.as_fd(), b"a"));
        // The procfs fallback of kernels without getxattrat agrees.
        assert!(is_sparse_in_proc(dir.as_fd(), b"b"));
        assert!(!is_sparse_in_proc(dir.as_fd(), b"a"));
        assert!(!is_sparse_in(dir.as_fd(), b"missing"));
        assert!(!is_sparse_in(dir.as_fd(), b"../b"), "one component only");
        set_sparse(f.as_fd(), false).unwrap();
        assert!(!is_sparse(f.as_fd()));
        set_sparse(f.as_fd(), false).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_security_descriptor_is_an_xattr_up_to_the_filesystems_room() {
        let d = scratch("security-xattr");
        let dir = std::fs::File::open(&d).unwrap();
        assert_eq!(security_xattr(dir.as_fd()), None);
        match set_security_xattr(dir.as_fd(), b"small") {
            Err(e) if e.raw_os_error() == Some(95) => return, // no user xattrs here
            r => r.unwrap(),
        }
        assert_eq!(security_xattr(dir.as_fd()).as_deref(), Some(&b"small"[..]));
        // Past a page: kept and read back in full where the filesystem has
        // room (btrfs, XFS), refused as too large where it has not (ext4's
        // one block). The NT layer stores a refused one elsewhere (D937).
        let big: Vec<u8> = (0..5000u32).map(|i| i as u8).collect();
        match set_security_xattr(dir.as_fd(), &big) {
            Ok(()) => assert_eq!(security_xattr_at(&d), Some(big), "past a page, by path"),
            Err(e) => {
                assert!(matches!(e.raw_os_error(), Some(ENOSPC | 7)), "ENOSPC or E2BIG: {e}");
                assert_eq!(security_xattr(dir.as_fd()).as_deref(), Some(&b"small"[..]), "unchanged");
            }
        }
        // Over the kernel's 64 KiB cap, every filesystem refuses it.
        let huge = vec![0u8; 65537];
        assert_eq!(set_security_xattr(dir.as_fd(), &huge).unwrap_err().raw_os_error(), Some(7), "E2BIG");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn holes_are_punched_found_and_filled_without_moving_the_offset() {
        use std::io::{Seek, SeekFrom, Write};
        let d = scratch("holes");
        let mut f =
            std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(d.join("h")).unwrap();
        let data = pattern(1 << 20);
        f.write_all(&data).unwrap();
        f.sync_all().unwrap();
        f.seek(SeekFrom::Start(12345)).unwrap();
        assert_eq!(data_extents(&f, 0, 1 << 20).unwrap(), vec![(0, 1 << 20)]);
        assert_eq!(data_extents(&f, 100, 200).unwrap(), vec![(100, 200)]);
        assert_eq!(data_extents(&f, 5, 5).unwrap(), vec![]);
        if punch_hole(&f, 1 << 18, 1 << 18).is_err() {
            return; // no punch-hole support here
        }
        let ext = data_extents(&f, 0, 1 << 20).unwrap();
        assert_eq!(ext, vec![(0, 1 << 18), (1 << 19, 1 << 20)], "one hole");
        let mut back = vec![0u8; 1 << 20];
        use std::os::unix::fs::FileExt;
        f.read_exact_at(&mut back, 0).unwrap();
        assert!(back[1 << 18..1 << 19].iter().all(|&b| b == 0));
        assert_eq!(back[..1 << 18], data[..1 << 18]);
        assert_eq!(back[1 << 19..], data[1 << 19..]);
        use std::os::unix::fs::MetadataExt;
        assert!(f.metadata().unwrap().blocks() * 512 < 1 << 20);
        fill_holes(&f, 0, 1 << 20).unwrap();
        assert_eq!(data_extents(&f, 0, 1 << 20).unwrap(), vec![(0, 1 << 20)], "filled: all data");
        assert!(f.metadata().unwrap().blocks() * 512 >= 1 << 20);
        f.read_exact_at(&mut back, 0).unwrap();
        assert!(back[1 << 18..1 << 19].iter().all(|&b| b == 0) && back[..1 << 18] == data[..1 << 18]);
        write_zeros(&f, 1000, 70_000).unwrap();
        f.read_exact_at(&mut back, 0).unwrap();
        assert!(back[1000..71_000].iter().all(|&b| b == 0) && back[71_000..1 << 18] == data[71_000..1 << 18]);
        assert_eq!(f.stream_position().unwrap(), 12345, "no handle's offset moved");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn ranges_copy_exactly_and_stop_at_the_source_end() {
        use std::os::unix::fs::FileExt;
        let d = scratch("copy");
        let data = pattern(3 << 20);
        std::fs::write(d.join("s"), &data).unwrap();
        let s = std::fs::File::open(d.join("s")).unwrap();
        let t =
            std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(d.join("t")).unwrap();
        assert_eq!(copy_range(&s, 0, &t, 0, 1 << 20).unwrap(), 1 << 20);
        assert_eq!(copy_range(&s, 1 << 20, &t, 1 << 20, 1 << 20).unwrap(), 1 << 20);
        assert_eq!(copy_range(&s, 2 << 20, &t, 2 << 20, 1 << 20).unwrap(), 1 << 20);
        assert_eq!(copy_range(&s, 3 << 20, &t, 3 << 20, 1 << 20).unwrap(), 0, "at the end");
        assert_eq!(std::fs::read(d.join("t")).unwrap(), data);
        assert_eq!(copy_range(&s, (3 << 20) - 5, &t, 7, 100).unwrap(), 5, "short at the end");
        let mut b = [0u8; 5];
        t.read_exact_at(&mut b, 7).unwrap();
        assert_eq!(b, data[(3 << 20) - 5..]);
        // The fallback path gives the same bytes.
        let u =
            std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(d.join("u")).unwrap();
        assert_eq!(copy_by_reading(&s, 0, &u, 0, 3 << 20).unwrap(), 3 << 20);
        assert_eq!(std::fs::read(d.join("u")).unwrap(), data);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
