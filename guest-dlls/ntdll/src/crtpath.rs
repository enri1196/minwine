//! ntdll's `_splitpath`, `_splitpath_s`, `_wsplitpath_s`, `_makepath_s`
//! and `_wmakepath_s` (M11, D1271), by Learn's error tables (D780, D865) and
//! what native run E2 shows of failures (D1436).

use crt::secure::{EINVAL, ERANGE};
use crt::splitpath;

use crate::crtmem::{ALL, length, nul};
use crate::ptr::{GuestPtr, Text};

/// A caller's buffer for one component, and its size in units; none is NULL.
#[derive(Clone, Copy)]
struct Buffer<C> {
    at: GuestPtr<C>,
    size: usize,
}

impl<C: Text> Buffer<C> {
    /// Store the units `from..to` of `path`; false when they do not fit.
    fn store(&self, path: GuestPtr<C>, (from, to): (usize, usize)) -> bool {
        if self.at.is_null() {
            return true;
        }
        let n = to - from;
        if n >= self.size {
            return false;
        }
        for i in 0..n {
            self.at.add(i).write(path.add(from + i).read());
        }
        self.at.add(n).write(nul());
        true
    }
}

/// The components into their buffers, in the order drive, directory, file name
/// and extension: a NULL path or a buffer given without a size (or the reverse)
/// is `EINVAL`, one that is too small `ERANGE`. After either every buffer
/// is empty, those that were filled before with their text behind the NUL.
fn split<C: Text>(path: GuestPtr<C>, buffers: [Buffer<C>; 4]) -> i32 {
    let given = buffers.map(|b| (!b.at.is_null(), b.size));
    let errno = if path.is_null() || !splitpath::arguments_ok(given) {
        EINVAL
    } else {
        let s = splitpath::split_by(length(path, ALL), |i| path.add(i).read().into());
        let parts = [s.drive, s.dir, s.fname, s.ext];
        if buffers.iter().zip(parts).all(|(b, part)| b.store(path, part)) {
            return 0;
        }
        ERANGE
    };
    for b in buffers.iter().filter(|b| !b.at.is_null() && b.size != 0) {
        b.at.write(nul());
    }
    errno
}

/// `void _splitpath(const char *path, char *drive, char *dir, char *fname,
/// char *ext)`: each buffer may be NULL. A NULL path empties them.
#[unsafe(no_mangle)]
pub extern "C" fn _splitpath(
    path: GuestPtr<u8>,
    drive: GuestPtr<u8>,
    dir: GuestPtr<u8>,
    fname: GuestPtr<u8>,
    ext: GuestPtr<u8>,
) {
    split(path, [drive, dir, fname, ext].map(|at| Buffer { at, size: if at.is_null() { 0 } else { ALL } }));
}

/// `errno_t _splitpath_s(const char *path, char *drive, size_t driveSize,
/// char *dir, size_t dirSize, char *fname, size_t nameSize, char *ext,
/// size_t extSize)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn _splitpath_s(
    path: GuestPtr<u8>,
    drive: GuestPtr<u8>,
    drive_size: usize,
    dir: GuestPtr<u8>,
    dir_size: usize,
    fname: GuestPtr<u8>,
    fname_size: usize,
    ext: GuestPtr<u8>,
    ext_size: usize,
) -> i32 {
    let buffers = [(drive, drive_size), (dir, dir_size), (fname, fname_size), (ext, ext_size)];
    split(path, buffers.map(|(at, size)| Buffer { at, size }))
}

/// `errno_t _wsplitpath_s(...)`: as [`_splitpath_s`], in UTF-16 units.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn _wsplitpath_s(
    path: GuestPtr<u16>,
    drive: GuestPtr<u16>,
    drive_size: usize,
    dir: GuestPtr<u16>,
    dir_size: usize,
    fname: GuestPtr<u16>,
    fname_size: usize,
    ext: GuestPtr<u16>,
    ext_size: usize,
) -> i32 {
    let buffers = [(drive, drive_size), (dir, dir_size), (fname, fname_size), (ext, ext_size)];
    split(path, buffers.map(|(at, size)| Buffer { at, size }))
}

/// The path that `_makepath_s` writes, one unit after the other: `None` from
/// the unit on that leaves no room for the terminator.
struct Path<C> {
    at: GuestPtr<C>,
    size: usize,
    n: usize,
}

impl<C: Text> Path<C> {
    fn put(&mut self, c: C) -> Option<()> {
        if self.n + 1 >= self.size {
            return None;
        }
        self.at.add(self.n).write(c);
        self.n += 1;
        Some(())
    }

    /// The text at `from`; NULL is an empty one. Its last unit, if it has any.
    fn text(&mut self, from: GuestPtr<C>) -> Option<Option<C>> {
        let mut last = None;
        if !from.is_null() {
            let mut at = from;
            loop {
                let c = at.read_once();
                if c == nul() {
                    break;
                }
                self.put(c)?;
                last = Some(c);
                at = at.add(1);
            }
        }
        Some(last)
    }

    /// Learn: the drive gets a colon, the directory a `\` when it ends in
    /// neither `\` nor `/`, the extension a leading `.` when it has none.
    /// Inferred: the drive is its first unit, as a drive letter is one (D865).
    fn compose(&mut self, [drive, dir, fname, ext]: [GuestPtr<C>; 4]) -> Option<()> {
        let ascii = |b: u8| C::from_u32(b.into());
        let first = |text: GuestPtr<C>| Some(text).filter(|t| !t.is_null()).map(GuestPtr::read_once);
        if let Some(letter) = first(drive).filter(|&c| c != nul()) {
            self.put(letter)?;
            self.put(ascii(b':'))?;
        }
        if self.text(dir)?.is_some_and(|c| c != ascii(b'\\') && c != ascii(b'/')) {
            self.put(ascii(b'\\'))?;
        }
        self.text(fname)?;
        if let Some(c) = first(ext).filter(|&c| c != nul()) {
            if c != ascii(b'.') {
                self.put(ascii(b'.'))?;
            }
            self.put(c)?;
            self.text(ext.add(1))?;
        }
        self.at.add(self.n).write(nul());
        Some(())
    }
}

/// A NULL path or a size of 0 is `EINVAL`; a path too long is `ERANGE`, what
/// fits of it behind an empty string (native run E2).
fn make_s<C: Text>(path: GuestPtr<C>, size: usize, parts: [GuestPtr<C>; 4]) -> i32 {
    if path.is_null() || size == 0 {
        return EINVAL;
    }
    if (Path { at: path, size, n: 0 }).compose(parts).is_none() {
        path.write(nul());
        return ERANGE;
    }
    0
}

/// `errno_t _makepath_s(char *path, size_t size, const char *drive, const
/// char *dir, const char *fname, const char *ext)`
#[unsafe(no_mangle)]
pub extern "C" fn _makepath_s(
    path: GuestPtr<u8>,
    size: usize,
    drive: GuestPtr<u8>,
    dir: GuestPtr<u8>,
    fname: GuestPtr<u8>,
    ext: GuestPtr<u8>,
) -> i32 {
    make_s(path, size, [drive, dir, fname, ext])
}

/// `errno_t _wmakepath_s(...)`: as [`_makepath_s`], in UTF-16 units.
#[unsafe(no_mangle)]
pub extern "C" fn _wmakepath_s(
    path: GuestPtr<u16>,
    size: usize,
    drive: GuestPtr<u16>,
    dir: GuestPtr<u16>,
    fname: GuestPtr<u16>,
    ext: GuestPtr<u16>,
) -> i32 {
    make_s(path, size, [drive, dir, fname, ext])
}
