//! Files by descriptor (D105, D1463): what `_read`, `_write`, `_lseek` and the
//! others do, over the calling runtime's table of descriptors ([`Files`]).
//!
//! In text mode writes turn LF into CR LF, and reads turn CR LF into LF and stop at
//! Ctrl+Z, which ends a file (a device passes it on).
//!
//! A function holds its descriptor while it works ([`Files::hold`]), as Windows'
//! does: a text file's line is written whole beside another thread's, a position
//! that is moved is moved back before anyone else reads from it, and a handle is not
//! closed, and its number given to another file, under a function that uses it.
//! Only what asks for the handle or the flags alone ([`Files::peek`]) does not wait:
//! a thread may be blocked in a read of standard input.

use crt::abi::Stat64;
use crt::fileinfo::{self, oflag, stat};
use guest_common::handle::{FileHandle, Handle};
use guest_common::ptr::{GuestPtr, GuestSlice, keeping, start_of};
use nt_types::abi::{ByHandleFileInformation, FileTime, SecurityAttributes};

use crate::errno::{self, EACCES, EBADF, EINVAL};
use crate::imports::*;
use crate::stat::Status;
use crate::unit::copy_units;
use crate::{Crt, invalid};

pub const EMFILE: i32 = 24;
const ENOSPC: i32 = 28;
const EDEADLOCK: i32 = 36;

const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_BROKEN_PIPE: u32 = 109;

/// `GetFileType` of what is no file.
const FILE_TYPE_UNKNOWN: u32 = 0;

// ------------------------------------------------------------- descriptors

/// The flags of a descriptor: its `_osfile` byte.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(transparent)]
pub struct Flags(u8);

impl Flags {
    /// The descriptor has a file. Without it the others mean nothing.
    pub const OPEN: Flags = Flags(0x01);
    /// A Ctrl+Z in a text file was read.
    pub const AT_END: Flags = Flags(0x02);
    pub const PIPE: Flags = Flags(0x08);
    /// Opened `_O_NOINHERIT`: a child does not get it (D674 item 7).
    pub const PRIVATE: Flags = Flags(0x10);
    pub const APPEND: Flags = Flags(0x20);
    pub const DEVICE: Flags = Flags(0x40);
    pub const TEXT: Flags = Flags(0x80);

    pub const fn from_bits(bits: u8) -> Flags {
        Flags(bits)
    }

    pub const fn bits(self) -> u8 {
        self.0
    }

    /// Whether any of `flags` is set.
    pub const fn any(self, flags: Flags) -> bool {
        self.0 & flags.0 != 0
    }

    pub const fn with(self, flags: Flags) -> Flags {
        Flags(self.0 | flags.0)
    }

    pub const fn without(self, flags: Flags) -> Flags {
        Flags(self.0 & !flags.0)
    }

    /// [`with`](Self::with) them when `on`.
    pub const fn with_if(self, on: bool, flags: Flags) -> Flags {
        if on { self.with(flags) } else { self }
    }

    /// The kind of file that `file` is.
    pub fn of_kind(file: FileHandle) -> Flags {
        const FILE_TYPE_CHAR: u32 = 2;
        const FILE_TYPE_PIPE: u32 = 3;
        match GetFileType(file) {
            FILE_TYPE_CHAR => Flags::DEVICE,
            FILE_TYPE_PIPE => Flags::PIPE,
            _ => Flags::default(),
        }
    }

    /// Those of a new descriptor over `file` that was opened with `oflags`
    /// (`_O_*`), of which text and binary come from `_fmode` when they name
    /// neither.
    pub fn of_open(file: FileHandle, oflags: i32, fmode: i32) -> Flags {
        let text = oflags & oflag::BINARY == 0 && (oflags & oflag::TEXT != 0 || fmode & oflag::BINARY == 0);
        Flags::of_kind(file)
            .with_if(oflags & oflag::APPEND != 0, Flags::APPEND)
            .with_if(oflags & oflag::NOINHERIT != 0, Flags::PRIVATE)
            .with_if(text, Flags::TEXT)
    }

    /// Those that a duplicate of the descriptor keeps.
    fn duplicated(self) -> Flags {
        self.without(Flags::OPEN.with(Flags::AT_END).with(Flags::PRIVATE))
    }
}

/// A file that no descriptor has yet, or no longer: closed when this goes.
pub struct OwnedFile(FileHandle);

impl OwnedFile {
    /// `CreateFileW`'s answer: `None` when it failed.
    pub fn new(file: FileHandle) -> Option<OwnedFile> {
        (!file.is_invalid()).then_some(OwnedFile(file))
    }

    pub fn handle(&self) -> FileHandle {
        self.0
    }

    /// The handle for a descriptor, which owns it from here.
    pub fn into_raw(self) -> FileHandle {
        let file = self.0;
        core::mem::forget(self);
        file
    }

    /// Close it now: the OS error when Windows refuses.
    pub fn close(self) -> Result<(), u32> {
        if CloseHandle(self.into_raw().into()) != 0 { Ok(()) } else { Err(GetLastError()) }
    }
}

impl Drop for OwnedFile {
    fn drop(&mut self) {
        CloseHandle(self.0.into());
    }
}

/// An open descriptor that the calling thread holds until this goes.
pub trait Open {
    fn handle(&self) -> FileHandle;
    fn flags(&self) -> Flags;
    fn set_flags(&self, flags: Flags);
    /// The byte that a read of a pipe or a device took after a CR, which it does
    /// not have afterwards.
    fn take_ahead(&self) -> Option<u8>;
    fn keep_ahead(&self, byte: u8);
    /// Another file, whose flags are `flags`, in its place: the one it had.
    fn exchange(&self, file: FileHandle, flags: Flags) -> FileHandle;
    /// Free the descriptor: the file it had.
    fn vacate(self) -> FileHandle;
}

/// A runtime with a table of descriptors.
pub trait Files: Crt {
    type Open: Open;

    /// Hold `fd`, once no other thread does. `None` when it is not open.
    fn hold(self, fd: i32) -> Option<Self::Open>;
    /// `fd`'s handle and flags at this moment, or `None` when it is not open.
    fn peek(self, fd: i32) -> Option<(FileHandle, Flags)>;
    /// Whether `fd` is a number that the table has so far.
    fn in_table(self, fd: i32) -> bool;
    /// The lowest free descriptor, now `file`'s, which it owns; `None` when there is
    /// none.
    fn allocate(self, file: FileHandle, flags: Flags) -> Option<i32>;
    /// Give `file` to the descriptor `fd` if that is free: whether it was.
    fn install(self, fd: i32, file: FileHandle, flags: Flags) -> bool;
    /// Whether `fd` is a number that the table can have.
    fn possible(self, fd: i32) -> bool;
    /// `_fmode`: `_O_TEXT` or `_O_BINARY`.
    fn fmode(self) -> i32;
    /// Whether the program said that it is a console program (`_set_app_type`).
    fn is_console_program(self) -> bool;
}

/// `_NO_CONSOLE_FILENO`: the descriptor of a standard stream that has no file, which is
/// refused without the handler (native run C11).
pub const NO_CONSOLE: i32 = -2;
/// What the descriptors 0 to 2 of a process without standard handles have for a handle:
/// they are taken, and every use fails (native run C12).
pub const NO_FILE: FileHandle = FileHandle::from_wide(-2i64 as u64);

/// The descriptors 0 to 2 and their standard handles.
const STANDARD: [(i32, i32); 3] = [(0, -10), (1, -11), (2, -12)];

/// At the start of the process: 0 to 2 are open, those that the process's creator did
/// not give over the standard handles, or over [`NO_FILE`] where there is none.
pub fn open_standard(st: impl Files) {
    for (fd, which) in STANDARD {
        if st.peek(fd).is_some() {
            continue;
        }
        let file = FileHandle::of(GetStdHandle(which));
        let (file, kind) = if file.is_null() || file.is_invalid() || GetFileType(file) == FILE_TYPE_UNKNOWN {
            (NO_FILE, Flags::DEVICE)
        } else {
            (file, Flags::of_kind(file))
        };
        st.install(fd, file, Flags::TEXT.with(kind));
    }
}

/// `file` is now the descriptor `fd`'s: a console program's standard handle, too, when
/// that is one of 0 to 2 (native run C12).
fn tell_process(st: impl Files, fd: i32, file: Handle) {
    if let Some((_, which)) = STANDARD.iter().find(|(standard, _)| *standard == fd)
        && st.is_console_program()
    {
        SetStdHandle(*which, file);
    }
}

/// How a function tells that it refuses a descriptor or an argument: what the
/// invalid-parameter handler finds, and whether `_doserrno` becomes 0 with `errno`
/// (native run C2).
#[derive(Clone, Copy)]
pub enum Refusal {
    /// `errno` and `_doserrno` 0, then the handler.
    Before,
    /// The handler, then `errno` and `_doserrno` 0.
    After,
    /// `errno` alone, then the handler.
    ErrnoOnly,
}

impl Refusal {
    /// Refuse the descriptor `fd`.
    fn descriptor(self, st: impl Crt, fd: i32) {
        if fd != NO_CONSOLE {
            return self.with(st, EBADF, ());
        }
        errno::set_in(st, EBADF);
        if !matches!(self, Refusal::ErrnoOnly) {
            st.doserrno().write(0);
        }
    }

    pub fn with<T>(self, st: impl Crt, e: i32, ret: T) -> T {
        match self {
            Refusal::Before => invalid::fail_dos(st, 0, e, ret),
            Refusal::After => {
                invalid::parameter_for(st);
                failed(st, e);
                ret
            }
            Refusal::ErrnoOnly => invalid::fail_with(st, e, ret),
        }
    }
}

/// `errno` `e` that is no OS error's: `_doserrno` is 0.
fn failed(st: impl Crt, e: i32) {
    errno::set_in(st, e);
    st.doserrno().write(0);
}

/// Hold `fd`, or refuse it.
pub(crate) fn hold<S: Files>(st: S, fd: i32, refusal: Refusal) -> Option<S::Open> {
    let open = st.hold(fd);
    if open.is_none() {
        refusal.descriptor(st, fd);
    }
    open
}

/// `fd`'s handle and flags, or refuse it.
pub(crate) fn peek(st: impl Files, fd: i32, refusal: Refusal) -> Option<(FileHandle, Flags)> {
    let open = st.peek(fd);
    if open.is_none() {
        refusal.descriptor(st, fd);
    }
    open
}

/// A new descriptor for `file`; `None`, with `file` closed, and `EMFILE` when there
/// is none.
pub fn allocate(st: impl Files, file: OwnedFile, flags: Flags) -> Option<i32> {
    let fd = descriptor_for(st, file.handle(), flags)?;
    file.into_raw();
    Some(fd)
}

/// [`allocate`] for a handle that stays the caller's without a descriptor.
fn descriptor_for(st: impl Files, file: FileHandle, flags: Flags) -> Option<i32> {
    let fd = st.allocate(file, flags);
    match fd {
        Some(fd) => tell_process(st, fd, file.into()),
        None => failed(st, EMFILE),
    }
    fd
}

/// `h` duplicated for this process, which a child inherits; a failure is recorded in
/// `st`.
fn duplicate(st: impl Crt, file: FileHandle) -> Option<OwnedFile> {
    const DUPLICATE_SAME_ACCESS: u32 = 2;
    let me = GetCurrentProcess();
    let mut new = Handle::NULL;
    if DuplicateHandle(me, file.into(), me, GuestPtr::of(&mut new), 0, 1, DUPLICATE_SAME_ACCESS) == 0 {
        st.os_error(GetLastError());
        return None;
    }
    OwnedFile::new(FileHandle::of(new))
}

/// `SECURITY_ATTRIBUTES` that say only whether a child inherits the handle.
pub fn inheritance(inherit: bool) -> SecurityAttributes {
    SecurityAttributes {
        length: size_of::<SecurityAttributes>() as u32,
        inherit_handle: u32::from(inherit),
        ..SecurityAttributes::default()
    }
}

/// `_dup`: a new descriptor for `fd`'s file, or -1.
pub fn dup_in(st: impl Files, fd: i32) -> i32 {
    let Some(open) = hold(st, fd, Refusal::After) else { return -1 };
    let Some(file) = duplicate(st, open.handle()) else { return -1 };
    let flags = open.flags().duplicated();
    drop(open);
    allocate(st, file, flags).unwrap_or(-1)
}

/// `_dup2`: `to` becomes a second descriptor for `from`'s file, and the file it had
/// is closed; 0 or -1.
pub fn dup2_in(st: impl Files, from: i32, to: i32) -> i32 {
    let Some(open) = hold(st, from, Refusal::After) else { return -1 };
    if !st.possible(to) {
        drop(open);
        Refusal::After.descriptor(st, to);
        return -1;
    }
    if from == to {
        return 0;
    }
    let Some(file) = duplicate(st, open.handle()) else { return -1 };
    let file = file.into_raw();
    let flags = open.flags().duplicated();
    drop(open);
    // `to` may be opened or closed meanwhile: then the other way.
    loop {
        if let Some(open) = st.hold(to) {
            let shared = shares(st, to, open.handle());
            let old = open.exchange(file, flags);
            tell_process(st, to, file.into());
            drop(open);
            if !shared {
                CloseHandle(old.into());
            }
            return 0;
        }
        if st.install(to, file, flags) {
            tell_process(st, to, file.into());
            return 0;
        }
    }
}

/// Whether standard output and error have the one handle `file`, of which `fd` is
/// one: closing it leaves the other's open.
fn shares(st: impl Files, fd: i32, file: FileHandle) -> bool {
    let other = match fd {
        1 => 2,
        2 => 1,
        _ => return false,
    };
    st.peek(other).is_some_and(|(handle, _)| handle == file)
}

/// `_close`: 0 or -1; the descriptor is free either way.
pub fn close_in(st: impl Files, fd: i32) -> i32 {
    let Some(open) = hold(st, fd, Refusal::After) else { return -1 };
    let shared = shares(st, fd, open.handle());
    tell_process(st, fd, Handle::NULL);
    let file = OwnedFile(open.vacate());
    if shared {
        file.into_raw();
        return 0;
    }
    match file.close() {
        Ok(()) => 0,
        Err(e) => {
            st.os_error(e);
            -1
        }
    }
}

/// `_get_osfhandle`: `fd`'s handle, or `INVALID_HANDLE_VALUE`. For msvcrt -1 is no
/// descriptor at all, and `_doserrno` stays (native run C11).
pub fn get_osfhandle_in<S: Files>(st: S, fd: i32) -> FileHandle {
    if S::LEGACY_TEXT && fd == -1 {
        errno::set_in(st, EBADF);
        return FileHandle::INVALID;
    }
    peek(st, fd, Refusal::Before).map_or(FileHandle::INVALID, |(handle, _)| handle)
}

/// `_open_osfhandle`: a descriptor for `file`, which owns it from here, or -1; of `oflags`
/// `_O_APPEND`, `_O_NOINHERIT`, `_O_TEXT` and `_O_BINARY` count. What is no handle of a
/// file has no descriptor (native run C11).
pub fn open_osfhandle_in(st: impl Files, file: FileHandle, oflags: i32) -> i32 {
    if GetFileType(file) == FILE_TYPE_UNKNOWN {
        st.os_error(GetLastError());
        return -1;
    }
    let flags = Flags::of_open(file, oflags, st.fmode());
    descriptor_for(st, file, flags).unwrap_or(-1)
}

/// `_isatty`: the device bit (0x40) of a character device, or 0; only a number the
/// table does not have is refused.
pub fn isatty_in(st: impl Files, fd: i32) -> i32 {
    match st.peek(fd) {
        Some((_, flags)) if flags.any(Flags::DEVICE) => Flags::DEVICE.bits().into(),
        None if !st.in_table(fd) => {
            Refusal::ErrnoOnly.descriptor(st, fd);
            0
        }
        _ => 0,
    }
}

/// `_setmode`: the mode it had, or -1. There are no Unicode text modes (D105).
pub fn setmode_in(st: impl Files, fd: i32, mode: i32) -> i32 {
    let Some(open) = hold(st, fd, Refusal::ErrnoOnly) else { return -1 };
    let flags = open.flags();
    let now = match mode {
        oflag::TEXT => flags.with(Flags::TEXT),
        oflag::BINARY => flags.without(Flags::TEXT),
        oflag::WTEXT | oflag::U16TEXT | oflag::U8TEXT => {
            errno::set_in(st, EINVAL);
            return -1;
        }
        _ => {
            drop(open);
            return Refusal::ErrnoOnly.with(st, EINVAL, -1);
        }
    };
    open.set_flags(now);
    if flags.any(Flags::TEXT) { oflag::TEXT } else { oflag::BINARY }
}

/// `_commit`: `fd`'s data on the disk; 0, or -1 with `EBADF`.
pub fn commit_in(st: impl Files, fd: i32) -> i32 {
    let Some(open) = hold(st, fd, Refusal::ErrnoOnly) else { return -1 };
    if FlushFileBuffers(open.handle()) == 0 {
        st.doserrno().write(GetLastError());
        errno::set_in(st, EBADF);
        return -1;
    }
    0
}

// ----------------------------------------------------------------- writing

/// `WriteFile` of the `n` bytes at `from`: how many went out, or `None` with the OS
/// error in `st`.
fn write_all(st: impl Crt, file: FileHandle, from: GuestPtr<u8>, n: usize) -> Option<usize> {
    let mut done = 0;
    while done < n {
        let mut written = 0u32;
        let piece = (n - done).min(i32::MAX as usize) as u32;
        if WriteFile(file, from.add(done), piece, GuestPtr::of(&mut written), GuestPtr::null()) == 0 {
            if done > 0 {
                break;
            }
            let e = GetLastError();
            st.os_error(e);
            if e == ERROR_ACCESS_DENIED {
                // Not open for writing (Learn, "_write").
                errno::set_in(st, EBADF);
            }
            return None;
        }
        if written == 0 {
            break;
        }
        done += written as usize;
    }
    Some(done)
}

const CTRL_Z: u8 = 0x1a;
/// The bytes of a text that are written at a time, before each LF becomes two.
const LINE_WINDOW: usize = 1024;

/// Write the `n` bytes at `from` to `open`: how many of them went out, or `None`
/// with the error in `st`.
pub fn write_open(st: impl Crt, open: &impl Open, from: GuestPtr<u8>, n: usize) -> Option<usize> {
    if n == 0 {
        return Some(0);
    }
    let (file, flags) = (open.handle(), open.flags());
    if flags.any(Flags::APPEND) {
        SetFilePointerEx(file, 0, GuestPtr::null(), FILE_END);
    }
    if !flags.any(Flags::TEXT) {
        let written = write_all(st, file, from, n)?;
        // Nothing written and no error: a full disk, unless a device swallowed a
        // Ctrl+Z.
        if written == 0 && !(flags.any(Flags::DEVICE) && from.read() == CTRL_Z) {
            failed(st, ENOSPC);
            return None;
        }
        return Some(written);
    }
    let mut lines = [0u8; LINE_WINDOW];
    let mut out = [0u8; 2 * LINE_WINDOW];
    let mut done = 0;
    while done < n {
        let lines = &mut lines[..LINE_WINDOW.min(n - done)];
        GuestSlice::new(from.add(done), lines.len()).read_into(lines);
        let mut k = 0;
        for &c in &*lines {
            if c == b'\n' {
                out[k] = b'\r';
                k += 1;
            }
            out[k] = c;
            k += 1;
        }
        if write_all(st, file, start_of(&out), k) != Some(k) {
            // A short write counts what went out before it.
            return (done > 0).then_some(done);
        }
        done += lines.len();
    }
    Some(n)
}

/// `_write`: the bytes of the program's that went out, or -1.
pub fn write_in(st: impl Files, fd: i32, buffer: GuestPtr<u8>, count: u32) -> i32 {
    let Some(open) = hold(st, fd, Refusal::After) else { return -1 };
    if count > 0 && buffer.is_null() {
        drop(open);
        return Refusal::After.with(st, EINVAL, -1);
    }
    keeping(open, |open| write_open(st, open, buffer, count as usize)).1.map_or(-1, |n| n as i32)
}

// ----------------------------------------------------------------- reading

/// `ReadFile` of up to `n` bytes to `to`; `Some(0)` at the end, which is where a
/// broken pipe is too. `None` with the error in `st`.
fn read_some(st: impl Crt, file: FileHandle, to: GuestPtr<u8>, n: u32) -> Option<u32> {
    let mut got = 0u32;
    if ReadFile(file, to, n, GuestPtr::of(&mut got), GuestPtr::null()) != 0 {
        return Some(got);
    }
    let e = GetLastError();
    if e == ERROR_BROKEN_PIPE {
        return Some(0);
    }
    st.os_error(e);
    if e == ERROR_ACCESS_DENIED {
        // Not open for reading.
        errno::set_in(st, EBADF);
    }
    None
}

/// The bytes that a text read translates at a time, on the stack.
const TEXT_WINDOW: usize = 4096;

/// Read up to `n` bytes from `open` to `to`: how many, 0 at the end, or `None` with
/// the error in `st`.
pub fn read_open(st: impl Crt, open: &impl Open, to: GuestPtr<u8>, n: u32) -> Option<u32> {
    let flags = open.flags();
    if n == 0 || flags.any(Flags::AT_END) {
        return Some(0);
    }
    let mut have = 0;
    if let Some(byte) = open.take_ahead() {
        to.write(byte);
        have = 1;
    }
    if have < n {
        have += read_some(st, open.handle(), to.add(have as usize), n - have)?;
    }
    if !flags.any(Flags::TEXT) || have == 0 { Some(have) } else { Some(translate(st, open, to, have as usize) as u32) }
}

/// Turn the `have` bytes at `data`, just read from the text file `open`, into text
/// in place: how many it is.
///
/// They are translated a window at a time (D688 rule 7): copied in, compacted in the
/// copy, and copied back to where the output has reached, which is never past the
/// next byte to read; a CR LF across two windows is seen by reading the next
/// window's first byte.
fn translate(st: impl Crt, open: &impl Open, data: GuestPtr<u8>, have: usize) -> usize {
    let flags = open.flags();
    let mut window = [0u8; TEXT_WINDOW];
    let (mut r, mut w) = (0usize, 0usize);
    while r < have {
        let len = (have - r).min(TEXT_WINDOW);
        let win = &mut window[..len];
        GuestSlice::new(data.add(r), len).read_into(win);
        // `i` reads and `k` writes in the window (`k <= i`); `i` passes its
        // end when a CR LF takes the next window's first byte.
        let (mut i, mut k) = (0usize, 0usize);
        let mut end = false;
        while i < len {
            let c = win[i];
            if c == CTRL_Z {
                if flags.any(Flags::DEVICE) {
                    win[k] = c;
                    k += 1;
                } else {
                    open.set_flags(flags.with(Flags::AT_END));
                }
                end = true;
                break;
            }
            if c != b'\r' {
                win[k] = c;
                k += 1;
                i += 1;
                continue;
            }
            if r + i + 1 < have {
                let next = if i + 1 < len { win[i + 1] } else { data.add(r + i + 1).read() };
                if next == b'\n' {
                    win[k] = b'\n';
                    i += 2;
                } else {
                    win[k] = b'\r';
                    i += 1;
                }
                k += 1;
                continue;
            }
            // A CR at the end of the data: look at the next byte. Before the LF of a
            // file the read ends without either, unless it would then give nothing
            // (native run C11); the next read finds the LF.
            i += 1;
            let mut next = 0u8;
            let found = read_some(st, open.handle(), GuestPtr::of(&mut next), 1) == Some(1);
            let lf = found && next == b'\n';
            let streamed = flags.any(Flags::DEVICE.with(Flags::PIPE));
            let alone = w + k == 0;
            if found && streamed && !lf {
                open.keep_ahead(next);
            } else if found && !streamed && !(lf && alone) {
                SetFilePointerEx(open.handle(), -1, GuestPtr::null(), FILE_CURRENT);
            }
            if !lf || streamed || alone {
                win[k] = if lf { b'\n' } else { b'\r' };
                k += 1;
            }
        }
        copy_units(data.add(w), start_of(&win[..k]), k);
        w += k;
        r += i;
        if end {
            break;
        }
    }
    w
}

/// `_read`: the bytes stored, 0 at the end, or -1.
pub fn read_in(st: impl Files, fd: i32, buffer: GuestPtr<u8>, count: u32) -> i32 {
    let Some(open) = hold(st, fd, Refusal::Before) else { return -1 };
    if count > i32::MAX as u32 || (count > 0 && buffer.is_null()) {
        drop(open);
        return Refusal::Before.with(st, EINVAL, -1);
    }
    keeping(open, |open| read_open(st, open, buffer, count)).1.map_or(-1, |n| n as i32)
}

// ---------------------------------------------------- position and length

const FILE_BEGIN: u32 = 0;
const FILE_CURRENT: u32 = 1;
const FILE_END: u32 = 2;

/// `file`'s position moved by `offset` from `origin`, or `None` with the error in
/// `st`.
fn seek(st: impl Crt, file: FileHandle, offset: i64, origin: u32) -> Option<i64> {
    let mut at = 0i64;
    if SetFilePointerEx(file, offset, GuestPtr::of(&mut at), origin) == 0 {
        st.os_error(GetLastError());
        return None;
    }
    Some(at)
}

/// [`seek`] in a descriptor, which is then not at its end and has read no byte
/// ahead.
pub fn seek_open(st: impl Crt, open: &impl Open, offset: i64, origin: u32) -> Option<i64> {
    let at = seek(st, open.handle(), offset, origin)?;
    open.set_flags(open.flags().without(Flags::AT_END));
    open.take_ahead();
    Some(at)
}

/// Where `open` is, which stays as it is.
pub fn position(st: impl Crt, open: &impl Open) -> Option<i64> {
    seek(st, open.handle(), 0, FILE_CURRENT)
}

/// Where the file of `open` ends, and where it is from here.
pub fn end_of(st: impl Crt, open: &impl Open) -> Option<i64> {
    seek(st, open.handle(), 0, FILE_END)
}

/// The end of the text that was read is forgotten (`clearerr`).
pub fn forget_end(open: &impl Open) {
    open.set_flags(open.flags().without(Flags::AT_END));
}

/// `_lseeki64`: the new position, or -1. A bad `origin` is the OS's to refuse (native
/// run C2).
pub fn lseeki64_in(st: impl Files, fd: i32, offset: i64, origin: i32) -> i64 {
    let Some(open) = hold(st, fd, Refusal::After) else { return -1 };
    seek_open(st, &open, offset, origin as u32).unwrap_or(-1)
}

/// `_telli64` (Learn "_tell, _telli64"): the position, or -1.
pub fn telli64_in(st: impl Files, fd: i32) -> i64 {
    lseeki64_in(st, fd, 0, FILE_CURRENT as i32)
}

/// A position or a length as the `long` of the older functions: in ucrtbase -1 with
/// `EINVAL` when it does not fit, in msvcrt its low half (native run 52106714478,
/// D1418).
fn long<S: Crt>(st: S, at: i64) -> i32 {
    if !S::LEGACY_TEXT && at > i64::from(i32::MAX) {
        errno::set_in(st, EINVAL);
        return -1;
    }
    at as i32
}

/// `_lseek`
pub fn lseek_in(st: impl Files, fd: i32, offset: i32, origin: i32) -> i32 {
    long(st, lseeki64_in(st, fd, offset.into(), origin))
}

/// `_tell`
pub fn tell_in(st: impl Files, fd: i32) -> i32 {
    long(st, telli64_in(st, fd))
}

/// A Ctrl+Z that ends the text file `file`, just opened for reading and writing, goes, so
/// that what is written next is read again (Learn, "fopen"); `None` with the error in `st`
/// when it cannot. An empty file leaves the error of the look at its last byte (native run
/// C12).
pub(crate) fn cut_end_mark(st: impl Crt, file: FileHandle) -> Option<()> {
    const ERROR_NEGATIVE_SEEK: u32 = 131;
    let Some(last) = seek(st, file, -1, FILE_END) else {
        return (st.doserrno().read() == ERROR_NEGATIVE_SEEK).then_some(());
    };
    let mut byte = 0u8;
    if read_some(st, file, GuestPtr::of(&mut byte), 1)? == 1 && byte == CTRL_Z {
        seek(st, file, last, FILE_BEGIN)?;
        if SetEndOfFile(file) == 0 {
            st.os_error(GetLastError());
            return None;
        }
    }
    seek(st, file, 0, FILE_BEGIN).map(|_| ())
}

/// `_filelengthi64` (Learn "_filelength, _filelengthi64"): where the file ends, or
/// -1; the position stays.
pub fn filelengthi64_in(st: impl Files, fd: i32) -> i64 {
    let Some(open) = hold(st, fd, Refusal::Before) else { return -1 };
    let length = || {
        let here = seek_open(st, &open, 0, FILE_CURRENT)?;
        let end = seek(st, open.handle(), 0, FILE_END)?;
        if end != here {
            seek(st, open.handle(), here, FILE_BEGIN)?;
        }
        Some(end)
    };
    length().unwrap_or(-1)
}

/// `_filelength`
pub fn filelength_in(st: impl Files, fd: i32) -> i32 {
    long(st, filelengthi64_in(st, fd))
}

/// `_eof` (Learn "_eof"): 1 at the end of the file, 0 before it, or -1. Neither the
/// position nor the flags change.
pub fn eof_in(st: impl Files, fd: i32) -> i32 {
    let Some(open) = hold(st, fd, Refusal::Before) else { return -1 };
    let file = open.handle();
    let at_end = || {
        let here = seek(st, file, 0, FILE_CURRENT)?;
        let end = seek(st, file, 0, FILE_END)?;
        seek(st, file, here, FILE_BEGIN)?;
        Some(here == end)
    };
    at_end().map_or(-1, i32::from)
}

/// `_chsize_s`: the file is cut or grows, with zeros, to `size`; the position stays.
/// 0, or the error.
pub fn chsize_s_in(st: impl Files, fd: i32, size: i64) -> i32 {
    let Some(open) = hold(st, fd, Refusal::After) else { return errno::get_in(st) };
    if size < 0 {
        drop(open);
        return Refusal::After.with(st, EINVAL, EINVAL);
    }
    let file = open.handle();
    let set = || {
        let here = seek(st, file, 0, FILE_CURRENT)?;
        seek(st, file, size, FILE_BEGIN)?;
        let done = SetEndOfFile(file) != 0;
        let e = GetLastError();
        seek(st, file, here, FILE_BEGIN)?;
        if !done {
            st.os_error(e);
        }
        done.then_some(())
    };
    if set().is_some() { 0 } else { errno::get_in(st) }
}

/// `_chsize` (Learn "_chsize"): [`chsize_s_in`] with a `long`; 0 or -1.
pub fn chsize_in(st: impl Files, fd: i32, size: i32) -> i32 {
    if chsize_s_in(st, fd, size.into()) == 0 { 0 } else { -1 }
}

// `_locking`'s modes (`sys/locking.h`).
const LK_UNLCK: i32 = 0;
const LK_LOCK: i32 = 1;
const LK_RLCK: i32 = 3;

/// `_locking`: the `nbytes` bytes from the position locked or unlocked. `LK_LOCK` and
/// `LK_RLCK` try ten times, a second apart, then fail with `EDEADLOCK`; the others
/// fail at once with `EACCES`, and so does a mode that is none (native runs
/// 52106714478 and C11). Read locks are exclusive, as Learn says they are treated.
/// msvcrt gives a count below 0 to `LockFile` as it is (D1418).
pub fn locking_in<S: Files>(st: S, fd: i32, mode: i32, nbytes: i32) -> i32 {
    let Some(open) = hold(st, fd, Refusal::Before) else { return -1 };
    if !S::LEGACY_TEXT && nbytes < 0 {
        drop(open);
        return Refusal::Before.with(st, EINVAL, -1);
    }
    let file = open.handle();
    let Some(at) = seek(st, file, 0, FILE_CURRENT) else { return -1 };
    let (low, high, n) = (at as u32, (at >> 32) as u32, nbytes as u32);
    let (tries, error) = if matches!(mode, LK_LOCK | LK_RLCK) { (10, EDEADLOCK) } else { (1, EACCES) };
    for i in 1..=tries {
        let done = if mode == LK_UNLCK { UnlockFile(file, low, high, n, 0) } else { LockFile(file, low, high, n, 0) };
        if done != 0 {
            return 0;
        }
        if i < tries {
            Sleep(1000);
        }
    }
    st.os_error(GetLastError());
    errno::set_in(st, error);
    -1
}

// -------------------------------------------------------------- its status

/// A size that kernelbase gives as two halves.
pub fn file_size(high: u32, low: u32) -> i64 {
    (u64::from(low) | (u64::from(high) << 32)) as i64
}

/// A `FILETIME` as `time_t`.
pub fn unix(t: FileTime) -> i64 {
    fileinfo::unix_time(t.ticks())
}

/// What `_fstat64` says of `fd`: a device or a pipe has the descriptor as `st_dev`
/// and `st_rdev`, a disk file 0.
fn status(st: impl Crt, fd: i32, open: &impl Open) -> Option<Stat64> {
    let flags = open.flags();
    if flags.any(Flags::DEVICE.with(Flags::PIPE)) {
        let kind = if flags.any(Flags::DEVICE) { stat::S_IFCHR } else { stat::S_IFIFO };
        let owner = stat::S_IREAD | stat::S_IWRITE;
        return Some(Stat64 {
            mode: kind | owner | (owner >> 3) | (owner >> 6),
            nlink: 1,
            dev: fd as u32,
            rdev: fd as u32,
            ..Stat64::default()
        });
    }
    let mut info = ByHandleFileInformation::default();
    if GetFileInformationByHandle(open.handle(), GuestPtr::of(&mut info)) == 0 {
        st.os_error(GetLastError());
        return None;
    }
    Some(Stat64 {
        mode: fileinfo::mode(info.file_attributes, b""),
        nlink: info.number_of_links as i16,
        size: file_size(info.file_size_high, info.file_size_low),
        ctime: unix(info.creation_time),
        atime: unix(info.last_access_time),
        mtime: unix(info.last_write_time),
        ..Stat64::default()
    })
}

/// `_fstat64` and the forms with older structures: 0, or -1 with the buffer zeroed.
pub fn fstat_in<T: Status>(st: impl Files, fd: i32, buffer: GuestPtr<T>) -> i32 {
    if buffer.is_null() {
        return Refusal::Before.with(st, EINVAL, -1);
    }
    buffer.write(T::default());
    let status = hold(st, fd, Refusal::Before).and_then(|open| status(st, fd, &open));
    status.map_or(-1, |s| T::store(st, &s, buffer))
}

/// Set the access and write times of `fd`'s file; false when Windows refuses.
pub fn set_times(open: &impl Open, access: FileTime, write: FileTime) -> bool {
    let (mut access, mut write) = (access, write);
    SetFileTime(open.handle(), GuestPtr::null(), GuestPtr::of(&mut access), GuestPtr::of(&mut write)) != 0
}
