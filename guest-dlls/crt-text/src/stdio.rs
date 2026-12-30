//! Streams (D105, D119, D1463): what `fread`, `fputs`, `fseek`, `fopen` and the
//! others do, over the calling runtime's table of streams ([`Streams`]).
//!
//! A `FILE` is the public 48-byte `struct _iobuf` ([`Iobuf`]), as in the headers of
//! msvcrt.dll, whose `getc` macro takes `*_ptr++` while `--_cnt >= 0`; ucrtbase's
//! programs see an opaque one. Its fields are kept so at every return to the program:
//!
//! - reading: `_ptr` is the next byte, `_cnt` the bytes left after it;
//! - writing: `_ptr` is where the next byte goes, `_cnt` the room left (0 after a
//!   flush); the pending bytes are those from `_base` to `_ptr`;
//! - `_base` and `_bufsiz` describe the buffer: 4,096 bytes from the heap on first
//!   use, the program's, or, when unbuffered, the 2-byte `_charbuf`, as on Windows.
//!
//! Text mode is the descriptor's ([`crate::lowio`]): the buffer holds translated
//! bytes, so a position counts each buffered LF as CR LF.
//!
//! A function holds its stream while it works ([`with`]) and looks whether it is open
//! once it holds it, for another thread may have closed it. The order of the locks is
//! the stream's, then the table's or a descriptor's: nobody waits for a stream while
//! holding the table.

use core::ops::Deref;
use core::sync::atomic::AtomicU64;

use crt::abi::Iobuf;
use crt::fileinfo::{S_IREAD, S_IWRITE, oflag, share};
use crt::locale::Locale;
use crt::printf::{self, Out};
use guest_common::field;
use guest_common::handle::Handle;
use guest_common::ptr::{GuestPtr, GuestSlice, keeping, start_of, start_of_mut};
use guest_common::sync::CriticalSectionStorage;
use nt_types::abi::RtlCriticalSection;

use crate::block::Block;
use crate::errno::{self, EBADF, EINVAL, ERANGE};
use crate::files::open_wide;
use crate::imports::*;
use crate::lock::{Held, hold, hold_at, try_hold_at};
use crate::lowio::{self, EMFILE, Files, Flags, Refusal, close_in, commit_in};
use crate::names::{MAX_PATH, NameUnit, wide_result};
use crate::printf::{GuestEnv, VaPtr, to_result};
use crate::scanf::{Read, Source, scan_source};
use crate::unit::{Unit, copy_units};
use crate::{Crt, invalid, locale};

pub const EOF: i32 = -1;
/// `wint_t` is an `unsigned short`.
pub const WEOF: u16 = 0xffff;
const EILSEQ: i32 = 42;

/// The size of a buffer that the program does not give.
const BUFFER: usize = 4096;
/// `BUFSIZ` of the headers: the size of the buffer that a program gives `setbuf`.
const SETBUF_SIZE: usize = 512;
/// What an unbuffered stream reads at a time, into `_charbuf`.
const CHARBUF_SIZE: usize = 2;

/// A `FILE *`.
pub type FilePtr = GuestPtr<Iobuf>;

// ---------------------------------------------------------------- the table

/// `_flag`: what a stream does and how it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(transparent)]
pub struct Marks(u32);

impl Marks {
    pub const READ: Marks = Marks(0x0001);
    pub const WRITE: Marks = Marks(0x0002);
    pub const UNBUFFERED: Marks = Marks(0x0004);
    /// The buffer is the runtime's, from its heap.
    pub const OWN_BUFFER: Marks = Marks(0x0008);
    pub const AT_EOF: Marks = Marks(0x0010);
    pub const FAILED: Marks = Marks(0x0020);
    /// Open for both, and one of [`READ`](Self::READ) and [`WRITE`](Self::WRITE) is
    /// what it does now.
    pub const UPDATE: Marks = Marks(0x0080);
    /// The buffer is the program's.
    pub const USER_BUFFER: Marks = Marks(0x0100);
    /// `setvbuf` gave the buffer.
    pub const SET_BUFFER: Marks = Marks(0x0400);
    /// A flush goes to the disk (`c` in the mode).
    pub const COMMIT: Marks = Marks(0x4000);

    const OPEN: Marks = Marks::READ.with(Marks::WRITE).with(Marks::UPDATE);
    const BUFFERED: Marks = Marks::OWN_BUFFER.with(Marks::USER_BUFFER).with(Marks::UNBUFFERED);

    pub const fn from_bits(bits: u32) -> Marks {
        Marks(bits)
    }

    pub const fn bits(self) -> u32 {
        self.0
    }

    pub const fn any(self, marks: Marks) -> bool {
        self.0 & marks.0 != 0
    }

    pub const fn with(self, marks: Marks) -> Marks {
        Marks(self.0 | marks.0)
    }

    pub const fn without(self, marks: Marks) -> Marks {
        Marks(self.0 & !marks.0)
    }
}

/// Whose a `FILE` is, beyond being open: a word beside each in the runtime's table.
pub struct Owner;

impl Owner {
    /// Nobody's: [`new_stream`] may take it.
    pub const NOBODY: Handle = Handle::NULL;
    /// The program's, open or not. Neither this nor the next is a process's handle.
    pub const PROGRAM: Handle = Handle::from_wide(-2i64 as u64);
    /// The program's from `tmpfile`: `_rmtmp` closes it.
    pub const TEMPORARY: Handle = Handle::from_wide(-3i64 as u64);

    /// The process whose pipe a `_popen` stream is.
    fn child(owner: Handle) -> Option<Handle> {
        (![Owner::NOBODY, Owner::PROGRAM, Owner::TEMPORARY].contains(&owner)).then_some(owner)
    }
}

/// A runtime with a table of streams: the standard three, then the others, whose
/// `FILE`s are never given back to the heap.
pub trait Streams: Files {
    /// The table's `i`th `FILE`; `None` when it does not have that many yet.
    fn file(self, i: usize) -> Option<FilePtr>;
    /// One more `FILE` in the table, zeroed, and [`Owner::NOBODY`]'s; `None` with
    /// `errno` when there is no more room. The table is held.
    fn grow(self) -> Option<FilePtr>;
    /// The section to hold while using `file`; `None` when it is no `FILE` of the
    /// table's.
    fn section(self, file: FilePtr) -> Option<GuestPtr<RtlCriticalSection>>;
    /// The [`Owner`] of a `FILE` of the table's; `None` for a standard one.
    fn owner(self, file: FilePtr) -> Option<GuestPtr<Handle>>;
    /// Held to give a `FILE` out.
    fn table(self) -> &'static CriticalSectionStorage;
    /// The most streams there may be (`_setmaxstdio`).
    fn max_streams(self) -> usize;
    /// `_commode`.
    fn commode(self) -> i32;
}

/// Room for a `FILE` in a runtime's own `static`: zeroed, which is a closed stream.
#[repr(transparent)]
pub struct FileStorage([AtomicU64; size_of::<Iobuf>() / size_of::<AtomicU64>()]);

impl FileStorage {
    pub const fn new() -> FileStorage {
        FileStorage([const { AtomicU64::new(0) }; size_of::<Iobuf>() / size_of::<AtomicU64>()])
    }

    pub fn ptr(&'static self) -> FilePtr {
        GuestPtr::new(self.0.as_ptr() as u64) // raw-address: the static's own
    }

    /// Which of `files` is `file`.
    pub fn index_in(files: &'static [FileStorage], file: FilePtr) -> Option<usize> {
        let i = file.count_from(files.first()?.ptr());
        (files.get(i)?.ptr() == file).then_some(i)
    }
}

impl Default for FileStorage {
    fn default() -> FileStorage {
        FileStorage::new()
    }
}

/// The number of standard streams.
pub const STANDARD: usize = 3;

pub fn stdin(st: impl Streams) -> FilePtr {
    standard(st, 0)
}

pub fn stdout(st: impl Streams) -> FilePtr {
    standard(st, 1)
}

pub fn stderr(st: impl Streams) -> FilePtr {
    standard(st, 2)
}

fn standard(st: impl Streams, i: usize) -> FilePtr {
    st.file(i).unwrap_or(FilePtr::null())
}

/// The streams of the table, open or not.
fn all<S: Streams>(st: S) -> impl Iterator<Item = Stream<S>> {
    (0..).map_while(move |i| st.file(i)).map(move |file| Stream { st, file })
}

/// `file` for a stream over the descriptor `fd`.
fn set_up(file: FilePtr, fd: i32, marks: Marks) {
    file.write(Iobuf { file: fd, ..Iobuf::default() });
    // Last: a thread that flushes every stream looks at the marks first.
    field!(file, Iobuf.flag).cast::<u32>().store(marks.bits());
}

/// The standard streams, at the attach: read for stdin, write for the others. One without
/// a file has the descriptor [`lowio::NO_CONSOLE`] (native run C12).
pub fn init(st: impl Streams) {
    for (i, fd) in (0..).take(STANDARD).enumerate() {
        let no_file = st.peek(fd).is_some_and(|(file, _)| file == lowio::NO_FILE);
        let marks = if i == 0 { Marks::READ } else { Marks::WRITE };
        set_up(standard(st, i), if no_file { lowio::NO_CONSOLE } else { fd }, marks);
    }
}

/// A stream over `fd`, `owner`'s; `None` with `errno` when there is no more.
pub fn new_stream<S: Streams>(st: S, fd: i32, marks: Marks, owner: Handle) -> Option<FilePtr> {
    let _table = hold(st.table());
    let free = |file: &FilePtr| st.owner(*file).is_some_and(|of| of.load() == Owner::NOBODY);
    let room = st.max_streams();
    let file = match (0..).map_while(|i| st.file(i)).take(room).find(free) {
        Some(file) => file,
        None if st.file(room.saturating_sub(1)).is_some() => {
            errno::set_in(st, EMFILE);
            return None;
        }
        None => st.grow()?,
    };
    st.owner(file)?.store(owner);
    set_up(file, fd, marks);
    Some(file)
}

/// `file` is the program's again, if nobody has it.
fn claim(st: impl Streams, file: FilePtr) {
    let _table = hold(st.table());
    if let Some(owner) = st.owner(file)
        && owner.load() == Owner::NOBODY
    {
        owner.store(Owner::PROGRAM);
    }
}

/// Nobody has the closed stream `file` any more: the one that had it.
fn release(st: impl Streams, file: FilePtr) -> Handle {
    let Some(owner) = st.owner(file) else { return Owner::PROGRAM };
    let _table = hold(st.table());
    let was = owner.load();
    owner.store(Owner::NOBODY);
    was
}

// ------------------------------------------------------------ using a stream

/// What a function does with a stream it cannot use.
#[derive(Clone, Copy)]
pub struct Usage {
    /// The handler runs before `errno` is set, for what is no stream (native runs C2
    /// and C11).
    late: bool,
    /// The `errno` of a closed stream, if it has one: that is no invalid parameter
    /// (native run r1, 51923981536, section `streams`).
    closed: Option<i32>,
}

impl Usage {
    pub const READ: Usage = Usage { late: false, closed: None };
    pub const WRITE: Usage = Usage { late: true, closed: Some(EBADF) };
    /// `_putw`
    const WRITE_WORD: Usage = Usage { late: false, closed: Some(EBADF) };
    const SEEK: Usage = Usage { late: true, closed: Some(EINVAL) };
    const CLOSE: Usage = Usage { late: true, closed: None };

    fn invalid<T>(self, st: impl Crt, fail: T) -> T {
        if self.late { invalid::fail_late(st, fail) } else { invalid::fail_in(st, fail) }
    }

    /// `s`, if it is open.
    fn open<S: Streams>(self, s: Stream<S>) -> Option<Stream<S>> {
        if s.is_open() {
            return Some(s);
        }
        if let Some(e) = self.closed {
            errno::set_in(s.st, e);
        }
        None
    }
}

/// A stream of `st`'s table.
#[derive(Clone, Copy)]
pub struct Stream<S> {
    st: S,
    file: FilePtr,
}

/// A stream that the calling thread holds until this goes.
#[must_use]
pub struct Locked<S> {
    stream: Stream<S>,
    held: Held,
}

impl<S> Deref for Locked<S> {
    type Target = Stream<S>;

    fn deref(&self) -> &Stream<S> {
        &self.stream
    }
}

impl<S> Locked<S> {
    /// `f`, which reads or writes the program's memory, and then the stream is free, also
    /// when an exception ends `f`.
    fn keeping<R>(self, f: impl FnOnce(&Stream<S>) -> R) -> R {
        let Locked { stream, held } = self;
        keeping(held, |_| f(&stream)).1
    }
}

/// The open stream `file`, held.
fn lock<S: Streams>(st: S, file: FilePtr, usage: Usage) -> Option<Locked<S>> {
    let Some(section) = st.section(file) else { return usage.invalid(st, None) };
    let locked = Locked { held: hold_at(section), stream: Stream { st, file } };
    usage.open(locked.stream)?;
    Some(locked)
}

/// The open stream `file` for a `_nolock` function and for one that looks at a word of
/// it: the lock is the program's.
fn unlocked<S: Streams>(st: S, file: FilePtr, usage: Usage) -> Option<Stream<S>> {
    if st.section(file).is_none() {
        return usage.invalid(st, None);
    }
    usage.open(Stream { st, file })
}

/// Run `f` on the open stream `file` and end the call; `fail` when there is none.
pub fn with<S: Streams, T>(st: S, file: FilePtr, usage: Usage, fail: T, f: impl FnOnce(&Stream<S>) -> T) -> T {
    let Some(s) = lock(st, file, usage) else { return fail };
    s.keeping(|s| {
        let r = f(s);
        s.end_call();
        r
    })
}

/// [`with`] for one character, which `f` has or gives itself: the program's memory
/// is in it only if the stream's buffer is, and only then does it pay for that.
fn with_one<S: Streams, T>(st: S, file: FilePtr, usage: Usage, fail: T, f: impl FnOnce(&Stream<S>) -> T) -> T {
    let Some(s) = lock(st, file, usage) else { return fail };
    let whole = |s: &Stream<S>| {
        let r = f(s);
        s.end_call();
        r
    };
    if s.marks().any(Marks::USER_BUFFER) {
        return s.keeping(whole);
    }
    // A copy by its fields: `st` is one byte, and to copy its padding costs more than
    // the rest of the call.
    let Locked { stream: Stream { st, file }, held: _held } = s;
    whole(&Stream { st, file })
}

/// [`with`] in a `_nolock` function (D894), which neither locks nor ends the call.
fn without<S: Streams, T>(st: S, file: FilePtr, usage: Usage, fail: T, f: impl FnOnce(&Stream<S>) -> T) -> T {
    unlocked(st, file, usage).map_or(fail, |s| f(&s))
}

/// Why [`Stream::read`] stored nothing: the program's buffer is too small.
struct TooSmall;

/// Why [`Stream::put_wide`] and [`Stream::get_wide`] stopped.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WideError {
    /// The end of the file, or an error of the stream.
    End,
    /// A character that has no form in the locale's code page.
    Unmappable,
}

impl<S: Streams> Stream<S> {
    fn marks(&self) -> Marks {
        Marks(field!(self.file, Iobuf.flag).read() as u32)
    }

    fn set_marks(&self, marks: Marks) {
        field!(self.file, Iobuf.flag).write(marks.bits() as i32);
    }

    fn mark(&self, marks: Marks) {
        self.set_marks(self.marks().with(marks));
    }

    fn unmark(&self, marks: Marks) {
        self.set_marks(self.marks().without(marks));
    }

    /// `_ptr`
    fn next(&self) -> GuestPtr<u8> {
        field!(self.file, Iobuf.ptr).cast::<GuestPtr<u8>>().read()
    }

    /// `_base`
    fn base(&self) -> GuestPtr<u8> {
        field!(self.file, Iobuf.base).cast::<GuestPtr<u8>>().read()
    }

    /// `_cnt`, which a caller's macro may have taken below zero.
    fn count(&self) -> usize {
        field!(self.file, Iobuf.cnt).read().max(0) as usize
    }

    fn set_next(&self, next: GuestPtr<u8>, count: usize) {
        field!(self.file, Iobuf.ptr).cast::<GuestPtr<u8>>().write(next);
        field!(self.file, Iobuf.cnt).write(count as i32);
    }

    /// `n` of the bytes left to read are read.
    fn advance(&self, n: usize) {
        self.set_next(self.next().add(n), self.count() - n);
    }

    fn size(&self) -> usize {
        field!(self.file, Iobuf.bufsiz).read() as u32 as usize
    }

    pub fn fd(&self) -> i32 {
        field!(self.file, Iobuf.file).read()
    }

    fn is_open(&self) -> bool {
        self.marks().any(Marks::OPEN)
    }

    pub fn failed(&self) -> bool {
        self.marks().any(Marks::FAILED)
    }

    /// The flags of the descriptor.
    fn descriptor(&self) -> Flags {
        self.st.peek(self.fd()).map_or(Flags::default(), |(_, flags)| flags)
    }

    /// Whether the descriptor is in text mode (D767): in binary mode the wide functions
    /// move a `wchar_t`'s two bytes, unconverted.
    fn text(&self) -> bool {
        self.descriptor().any(Flags::TEXT)
    }

    // ----------------------------------------------------------- its buffer

    fn has_buffer(&self) -> bool {
        self.marks().any(Marks::BUFFERED)
    }

    fn set_buffer(&self, base: GuestPtr<u8>, size: usize) {
        field!(self.file, Iobuf.base).cast::<GuestPtr<u8>>().write(base);
        field!(self.file, Iobuf.bufsiz).write(size as i32);
        self.set_next(base, 0);
    }

    fn unbuffer(&self) {
        self.mark(Marks::UNBUFFERED);
        self.set_buffer(field!(self.file, Iobuf.charbuf).cast(), CHARBUF_SIZE);
    }

    /// Give the stream a buffer, or `_charbuf` if the heap has none.
    fn make_buffer(&self) {
        match Block::<S, u8>::new(self.st, BUFFER) {
            Some(buffer) => {
                self.mark(Marks::OWN_BUFFER);
                self.set_buffer(buffer.into_raw(), BUFFER);
            }
            None => self.unbuffer(),
        }
    }

    /// Free the buffer if it is the runtime's, and forget it.
    fn drop_buffer(&self) {
        let marks = self.marks();
        if marks.any(Marks::OWN_BUFFER) {
            self.st.free(self.base());
        }
        self.set_marks(marks.without(Marks::BUFFERED.with(Marks::SET_BUFFER)));
        self.set_buffer(GuestPtr::null(), 0);
    }

    /// msvcrt's standard output and error on a character device, with no buffer set:
    /// each piece is written at once. ucrtbase's are written at the end of the call
    /// ([`Stream::end_call`]; Learn: "after each library call").
    fn direct(&self) -> bool {
        S::LEGACY_TEXT && !self.has_buffer() && self.is_console()
    }

    fn is_console(&self) -> bool {
        matches!(self.fd(), 1 | 2) && self.descriptor().any(Flags::DEVICE)
    }

    /// The end of a library call.
    fn end_call(&self) {
        if !S::LEGACY_TEXT
            && matches!(self.fd(), 1 | 2)
            && !self.marks().any(Marks::SET_BUFFER)
            && self.pending() > 0
            && self.is_console()
        {
            self.flush();
        }
    }

    // --------------------------------------------------------- its descriptor

    /// Write the `n` bytes at `from` to the descriptor: how many went out. A descriptor
    /// that is not open is `EBADF`, no invalid parameter: a program without a console
    /// may still write to its standard output.
    fn write_out(&self, from: GuestPtr<u8>, n: usize) -> usize {
        let written = self.on_descriptor(|open| lowio::write_open(self.st, open, from, n)).unwrap_or(0);
        if written != n {
            self.mark(Marks::FAILED);
        }
        written
    }

    /// Read up to `n` bytes from the descriptor to `to`: how many, `None` at the end or
    /// after an error, which is marked.
    fn read_in(&self, to: GuestPtr<u8>, n: usize) -> Option<usize> {
        let n = n.min(i32::MAX as usize) as u32;
        let got = self.on_descriptor(|open| lowio::read_open(self.st, open, to, n));
        match got {
            Some(0) => self.mark(Marks::AT_EOF),
            Some(_) => {}
            None => self.mark(Marks::FAILED),
        }
        got.filter(|&got| got > 0).map(|got| got as usize)
    }

    fn on_descriptor<T>(&self, f: impl FnOnce(&S::Open) -> Option<T>) -> Option<T> {
        keeping(lowio::hold(self.st, self.fd(), Refusal::Before)?, |open| f(open)).1
    }

    // ---------------------------------------------------------------- writing

    /// The bytes that wait to be written.
    pub fn pending(&self) -> usize {
        let marks = self.marks();
        if marks.any(Marks::WRITE) && !marks.any(Marks::READ) && self.has_buffer() {
            self.next().count_from(self.base())
        } else {
            0
        }
    }

    /// Write out the pending bytes of a writing stream; drop the unread bytes of a
    /// reading one (Learn: "fflush clears the contents of the buffer"). False after an
    /// error.
    pub fn flush(&self) -> bool {
        let marks = self.marks();
        let pending = self.pending();
        let mut ok = pending == 0 || self.write_out(self.base(), pending) == pending;
        if marks.any(Marks::WRITE) && marks.any(Marks::UPDATE) {
            self.unmark(Marks::WRITE);
        }
        if marks.any(Marks::WRITE) && marks.any(Marks::COMMIT) && ok && self.st.peek(self.fd()).is_some() {
            ok = commit_in(self.st, self.fd()) == 0;
        }
        self.set_next(self.base(), 0);
        ok
    }

    /// A read or a write that the stream is not open for.
    #[cold]
    #[inline(never)]
    fn refuse(&self) -> bool {
        self.mark(Marks::FAILED);
        false
    }

    fn start_writing(&self) -> bool {
        let marks = self.marks();
        if !marks.any(Marks::WRITE.with(Marks::UPDATE)) {
            errno::set_in(self.st, EBADF);
            return self.refuse();
        }
        if marks.any(Marks::READ) {
            // An update stream turning from reading: its unread bytes go.
            self.set_next(self.base(), 0);
        }
        self.set_marks(marks.without(Marks::READ.with(Marks::AT_EOF)).with(Marks::WRITE));
        if !self.has_buffer() && !self.direct() {
            self.make_buffer();
        }
        true
    }

    /// Append the `n` bytes at `from`: how many were taken.
    pub fn write(&self, from: GuestPtr<u8>, n: usize) -> usize {
        if n == 0 || !self.start_writing() {
            return 0;
        }
        if self.direct() || self.marks().any(Marks::UNBUFFERED) {
            return self.write_out(from, n);
        }
        let (base, size) = (self.base(), self.size());
        let mut done = 0;
        while done < n {
            let (pending, left) = (self.next().count_from(base), n - done);
            if pending == 0 && left >= size {
                // Whole buffers go straight out; the rest is buffered.
                let whole = left - left % size;
                let written = self.write_out(from.add(done), whole);
                done += written;
                if written != whole {
                    break;
                }
                continue;
            }
            let k = left.min(size.saturating_sub(pending));
            copy_units(self.next(), from.add(done), k);
            self.set_next(self.next().add(k), 0);
            done += k;
            if pending + k >= size && !self.flush() {
                return done;
            }
            // A flush of an update stream ends its writing; this write goes on.
            self.mark(Marks::WRITE);
        }
        self.set_next(self.next(), size.saturating_sub(self.next().count_from(base)));
        done
    }

    /// Append `text`: whether all of it was taken.
    pub fn put(&self, text: &[u8]) -> bool {
        self.write(start_of(text), text.len()) == text.len()
    }

    /// The bytes of `c` in the stream: in the code page of the locale on a text one, the
    /// UTF-16 unit on a binary one (Learn, "Unicode stream I/O in text and binary
    /// modes"). `None` with `EILSEQ` when the code page does not have it.
    fn bytes_of(&self, text: bool, c: u16) -> Option<([u8; 4], usize)> {
        if !text {
            let [low, high] = c.to_le_bytes();
            return Some(([low, high, 0, 0], 2));
        }
        let bytes = locale::wide_to_mb_in(self.st, c.into());
        if bytes.is_none() {
            errno::set_in(self.st, EILSEQ);
        }
        bytes
    }

    /// Whether the locale's code page is UTF-8.
    fn utf8(&self) -> bool {
        self.st.locale().get(2) == Locale::Utf8
    }

    /// Append the characters `units`. One that has no [`bytes_of`](Self::bytes_of) ends
    /// it; what came before is written. In UTF-8, where only a surrogate has none, Windows
    /// writes nothing for it and goes on (native run C17).
    pub fn put_wide(&self, units: impl Iterator<Item = u16>) -> Result<(), WideError> {
        let text = self.text();
        let mut buffer = [0u8; 512];
        let mut n = 0;
        let mut end = Ok(());
        for unit in units {
            let Some((bytes, len)) = self.bytes_of(text, unit) else {
                if self.utf8() {
                    continue;
                }
                end = Err(WideError::Unmappable);
                break;
            };
            if n + len > buffer.len() {
                if !self.put(&buffer[..n]) {
                    return Err(WideError::End);
                }
                n = 0;
            }
            buffer[n..n + len].copy_from_slice(&bytes[..len]);
            n += len;
        }
        if self.put(&buffer[..n]) { end } else { Err(WideError::End) }
    }

    // ---------------------------------------------------------------- reading

    fn start_reading(&self) -> bool {
        let marks = self.marks();
        if !marks.any(Marks::READ.with(Marks::UPDATE)) {
            // `errno` stays what it was (native run C11).
            return self.refuse();
        }
        if marks.any(Marks::WRITE) {
            // An update stream turning from writing.
            if !self.flush() {
                return false;
            }
            self.unmark(Marks::WRITE);
        }
        self.mark(Marks::READ);
        if !self.has_buffer() {
            self.make_buffer();
        }
        true
    }

    /// Refill the empty buffer. False at the end or after an error. After an end the file
    /// is asked again, for it may have grown (native run C12).
    fn fill(&self) -> bool {
        if !self.start_reading() {
            return false;
        }
        let got = self.read_in(self.base(), self.size());
        self.set_next(self.base(), got.unwrap_or(0));
        got.is_some()
    }

    /// The next byte.
    pub fn read_byte(&self) -> Option<u8> {
        if !self.start_reading() || (self.count() == 0 && !self.fill()) {
            return None;
        }
        let byte = self.next().read();
        self.advance(1);
        Some(byte)
    }

    /// Read up to `n` bytes to `to`, which has room for `room`: how many.
    fn read(&self, to: GuestPtr<u8>, n: usize, room: usize) -> Result<usize, TooSmall> {
        if n == 0 || !self.start_reading() {
            return Ok(0);
        }
        let mut done = 0;
        while done < n {
            let (have, left) = (self.count(), n - done);
            if have > 0 {
                let k = have.min(left);
                if k > room - done {
                    return Err(TooSmall);
                }
                copy_units(to.add(done), self.next(), k);
                self.advance(k);
                done += k;
                continue;
            }
            let size = self.size();
            if left < size || self.marks().any(Marks::AT_EOF) {
                if !self.fill() {
                    break;
                }
                continue;
            }
            // Whole buffers are read straight to the program's.
            let whole = left - left % size;
            if whole > room - done {
                return Err(TooSmall);
            }
            let Some(got) = self.read_in(to.add(done), whole) else { break };
            done += got;
        }
        Ok(done)
    }

    /// The next character and the bytes it was read from: one of the locale's code page
    /// on a text stream, a UTF-16 unit on a binary one (D764, D767). Bytes that are no
    /// character are `EILSEQ`; one of two UTF-16 units reads as U+FFFD.
    pub fn get_wide(&self) -> Result<Read, WideError> {
        let mut r = Read::default();
        let next = |r: &mut Read| {
            let byte = self.read_byte().ok_or(WideError::End)?;
            r.bytes[usize::from(r.len)] = byte;
            r.len += 1;
            Ok(byte)
        };
        let first = next(&mut r)?;
        if !self.text() {
            r.unit = u16::from_le_bytes([first, next(&mut r)?]).into();
            return Ok(r);
        }
        let need = match first {
            _ if !self.utf8() => 1,
            0xc2..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf4 => 4,
            _ => 1,
        };
        while r.len < need && next(&mut r).is_ok() {}
        match locale::mb_to_wide_in(self.st, &r.bytes[..usize::from(r.len)]) {
            Some((units, count, _)) => {
                r.unit = if count == 1 { units[0].into() } else { 0xfffd };
                Ok(r)
            }
            None => {
                errno::set_in(self.st, EILSEQ);
                Err(WideError::Unmappable)
            }
        }
    }

    /// Put `bytes` back in front of the buffered ones, where the next read (or the
    /// `getc` macro) finds them. There is room for as many as were just read; more
    /// while there is room before `_ptr`.
    pub fn unread(&self, bytes: &[u8]) -> bool {
        let marks = self.marks();
        if (marks.any(Marks::WRITE) && !marks.any(Marks::UPDATE)) || !self.start_reading() {
            return false;
        }
        let n = bytes.len();
        let mut next = self.next();
        // `_ptr` is the program's to move, so no index from `_base`.
        if next.count_from(self.base()) < n {
            if self.count() > 0 || n > self.size() {
                return false;
            }
            next = self.base().add(n);
        }
        let start = next.sub(n);
        copy_units(start, start_of(bytes), n);
        self.set_next(start, self.count() + n);
        self.unmark(Marks::AT_EOF);
        true
    }

    /// Read up to `room` characters with `next` and store them at `to`, through the
    /// first newline: how many.
    fn read_line<U: Unit>(&self, to: GuestPtr<U>, room: usize, next: impl Fn(&Self) -> Option<U>) -> usize {
        let mut n = 0;
        while n < room {
            let Some(c) = next(self) else { break };
            to.add(n).write(c);
            n += 1;
            if c.code() == u16::from(b'\n') {
                break;
            }
        }
        n
    }

    // ----------------------------------------------------- position and marks

    /// What the `n` buffered bytes at `from` are in the file: one more for each LF of a
    /// text, which was CR LF there.
    fn length_in_file(&self, from: GuestPtr<u8>, n: usize) -> i64 {
        let breaks =
            if n > 0 && self.text() { GuestSlice::new(from, n).iter().filter(|&b| b == b'\n').count() } else { 0 };
        (n + breaks) as i64
    }

    /// The position the program sees. As on Windows it takes each buffered LF for a CR
    /// LF: in a text file that has LF alone it is not where the program is (native run
    /// C11).
    fn tell(&self) -> Option<i64> {
        let marks = self.marks();
        let (pending, left) = (self.pending(), if marks.any(Marks::READ) { self.count() } else { 0 });
        let flags = self.descriptor();
        let at = self.on_descriptor(|open| {
            let appended = pending > 0 && flags.any(Flags::APPEND);
            if appended { lowio::end_of(self.st, open) } else { lowio::position(self.st, open) }
        })?;
        // The Ctrl+Z that ended the text was read, too.
        let end = i64::from(left > 0 && flags.any(Flags::AT_END));
        Some(at + self.length_in_file(self.base(), pending) - self.length_in_file(self.next(), left) - end)
    }

    /// Move to `offset` from `origin` (`SEEK_*`): whether it did.
    fn seek(&self, offset: i64, origin: i32) -> bool {
        let (offset, origin) = if origin == 1 {
            // From the position the program sees, not the file's.
            let Some(here) = self.tell() else { return false };
            let Some(to) = here.checked_add(offset) else {
                errno::set_in(self.st, EINVAL);
                return false;
            };
            (to, 0)
        } else {
            (offset, origin)
        };
        if !self.flush() {
            return false;
        }
        self.unmark(Marks::AT_EOF);
        if self.marks().any(Marks::UPDATE) {
            self.unmark(Marks::READ.with(Marks::WRITE));
        }
        self.on_descriptor(|open| lowio::seek_open(self.st, open, offset, origin as u32)).is_some()
    }

    /// Clear the marks of an error and of the end, the descriptor's too.
    fn clear_error(&self) {
        self.unmark(Marks::FAILED.with(Marks::AT_EOF));
        if let Some(open) = self.st.hold(self.fd()) {
            lowio::forget_end(&open);
        }
    }

    // ------------------------------------------------------------- closing

    /// Flush, free the buffer and close the descriptor. The `FILE` is the caller's
    /// still, and not open. False after an error.
    fn shut(&self) -> bool {
        let written = !self.marks().any(Marks::WRITE) || self.flush();
        self.drop_buffer();
        let fd = self.fd();
        if !S::LEGACY_TEXT {
            field!(self.file, Iobuf.file).write(-1);
        }
        // An invalid parameter when the program closed it itself (native run C13).
        let closed = close_in(self.st, fd) == 0;
        self.set_marks(Marks::default());
        written && closed
    }

    /// [`shut`](Self::shut) it and give the `FILE` up: also the process that it was a
    /// pipe to, which the caller owns.
    fn close(&self) -> (bool, Option<Handle>) {
        let ok = self.shut();
        (ok, Owner::child(release(self.st, self.file)))
    }

    /// [`close`](Self::close) for all but `_pclose`: nobody waits for the process.
    fn finish(&self) -> bool {
        let (ok, child) = self.close();
        if let Some(child) = child {
            CloseHandle(child);
        }
        ok
    }
}

// ------------------------------------------------------------ all of them

/// Flush every stream that is writing. False if any failed.
pub fn flush_all(st: impl Streams) -> bool {
    let mut ok = true;
    for s in all(st) {
        // Without its lock: a thread may be waiting for input in another one.
        if s.marks().any(Marks::WRITE)
            && let Some(s) = lock(st, s.file, Usage::READ)
            && s.marks().any(Marks::WRITE)
        {
            ok &= s.keeping(Stream::flush);
        }
    }
    ok
}

/// Write what the streams still hold, at the end of a process that did not flush them. The
/// other threads are gone: a stream that one of them held is left alone.
pub fn flush_at_detach(st: impl Streams) {
    for s in all(st) {
        if s.pending() > 0
            && let Some(_held) = st.section(s.file).and_then(try_hold_at)
        {
            s.flush();
        }
    }
}

/// `_flushall`: every stream flushed, and how many are open.
pub fn flushall_in(st: impl Streams) -> i32 {
    flush_all(st);
    all(st).filter(Stream::is_open).count() as i32
}

/// Close the streams, but the standard ones, whose owner is one of `which`: how many.
fn close_all(st: impl Streams, which: impl Fn(Handle) -> bool) -> i32 {
    let mut n = 0;
    for s in all(st).skip(STANDARD) {
        let picked = || st.owner(s.file).is_some_and(|owner| which(owner.load()));
        if s.is_open()
            && picked()
            && let Some(s) = lock(st, s.file, Usage::READ)
            && picked()
        {
            s.keeping(Stream::finish);
            n += 1;
        }
    }
    n
}

/// `_fcloseall`
pub fn fcloseall_in(st: impl Streams) -> i32 {
    close_all(st, |owner| owner != Owner::NOBODY)
}

/// `_rmtmp` (D893, Learn "_rmtmp"): the files of `tmpfile`'s streams go as they close.
pub fn rmtmp_in(st: impl Streams) -> i32 {
    close_all(st, |owner| owner == Owner::TEMPORARY)
}

// --------------------------------------------------------- bytes and blocks

/// `fwrite`: how many of the `count` items of `size` bytes were taken.
pub fn fwrite_in(st: impl Streams, buffer: GuestPtr<u8>, size: usize, count: usize, file: FilePtr) -> usize {
    write_items(st, buffer, size, count, |total| with(st, file, Usage::WRITE, 0, |s| s.write(buffer, total) / size))
}

/// `_fwrite_nolock`
pub fn fwrite_nolock_in(st: impl Streams, buffer: GuestPtr<u8>, size: usize, count: usize, file: FilePtr) -> usize {
    write_items(st, buffer, size, count, |total| without(st, file, Usage::WRITE, 0, |s| s.write(buffer, total) / size))
}

/// `write` with the size of `count` items of `size` bytes, unless that is nothing.
fn write_items(
    st: impl Crt,
    buffer: GuestPtr<u8>,
    size: usize,
    count: usize,
    write: impl FnOnce(usize) -> usize,
) -> usize {
    if size == 0 || count == 0 {
        return 0;
    }
    match size.checked_mul(count) {
        Some(total) if !buffer.is_null() => write(total),
        _ => invalid::fail_late(st, 0),
    }
}

/// `fread`: how many whole items of `size` bytes were read.
pub fn fread_in(st: impl Streams, buffer: GuestPtr<u8>, size: usize, count: usize, file: FilePtr) -> usize {
    fread_s_in(st, buffer, usize::MAX, size, count, file)
}

/// `_fread_nolock`
pub fn fread_nolock_in(st: impl Streams, buffer: GuestPtr<u8>, size: usize, count: usize, file: FilePtr) -> usize {
    fread_nolock_s_in(st, buffer, usize::MAX, size, count, file)
}

/// `fread_s` (D894, Learn "fread_s"): a buffer that is too small for what is there to
/// read is zeroed, `ERANGE` through the handler.
pub fn fread_s_in(
    st: impl Streams,
    buffer: GuestPtr<u8>,
    room: usize,
    size: usize,
    count: usize,
    file: FilePtr,
) -> usize {
    read_items(st, buffer, room, size, count, |total| {
        with(st, file, Usage::READ, Ok(0), |s| s.read(buffer, total, room))
    })
}

/// `_fread_nolock_s`
pub fn fread_nolock_s_in(
    st: impl Streams,
    buffer: GuestPtr<u8>,
    room: usize,
    size: usize,
    count: usize,
    file: FilePtr,
) -> usize {
    read_items(st, buffer, room, size, count, |total| {
        without(st, file, Usage::READ, Ok(0), |s| s.read(buffer, total, room))
    })
}

fn read_items(
    st: impl Crt,
    buffer: GuestPtr<u8>,
    room: usize,
    size: usize,
    count: usize,
    read: impl FnOnce(usize) -> Result<usize, TooSmall>,
) -> usize {
    if size == 0 || count == 0 {
        return 0;
    }
    let Some(total) = size.checked_mul(count).filter(|_| !buffer.is_null()) else {
        return invalid::fail_in(st, 0);
    };
    match read(total) {
        Ok(n) => n / size,
        Err(TooSmall) => {
            GuestSlice::new(buffer, room).fill(0);
            invalid::fail_with(st, ERANGE, 0)
        }
    }
}

/// A byte that was read, or `EOF`.
fn byte_or_eof(byte: Option<u8>) -> i32 {
    byte.map_or(EOF, i32::from)
}

/// `fgetc` and `getc`
pub fn fgetc_in(st: impl Streams, file: FilePtr) -> i32 {
    with_one(st, file, Usage::READ, EOF, |s| byte_or_eof(s.read_byte()))
}

/// `_fgetc_nolock` and `_getc_nolock`
pub fn fgetc_nolock_in(st: impl Streams, file: FilePtr) -> i32 {
    without(st, file, Usage::READ, EOF, |s| byte_or_eof(s.read_byte()))
}

/// msvcrt.dll's `_filbuf`: the buffer is filled again, whatever it still holds, and its
/// first byte taken.
pub fn filbuf_in(st: impl Streams, file: FilePtr) -> i32 {
    with(st, file, Usage::READ, EOF, |s| if s.fill() { byte_or_eof(s.read_byte()) } else { EOF })
}

/// `getchar` and `_fgetchar`
pub fn getchar_in(st: impl Streams) -> i32 {
    fgetc_in(st, stdin(st))
}

/// Write `c` as a byte: that, or `EOF`.
fn put_byte<S: Streams>(s: &Stream<S>, c: i32) -> i32 {
    if s.put(&[c as u8]) { i32::from(c as u8) } else { EOF }
}

/// `fputc` and `putc`
pub fn fputc_in(st: impl Streams, c: i32, file: FilePtr) -> i32 {
    with_one(st, file, Usage::WRITE, EOF, |s| put_byte(s, c))
}

/// `_fputc_nolock` and `_putc_nolock`
pub fn fputc_nolock_in(st: impl Streams, c: i32, file: FilePtr) -> i32 {
    without(st, file, Usage::WRITE, EOF, |s| put_byte(s, c))
}

/// `putchar` and `_fputchar`
pub fn putchar_in(st: impl Streams, c: i32) -> i32 {
    fputc_in(st, c, stdout(st))
}

/// `_getw` (D894, Learn "_getw"): the next `int`'s four bytes, unconverted; `EOF` at the
/// end or after an error (`feof` and `ferror` tell them from a stored -1).
pub fn getw_in(st: impl Streams, file: FilePtr) -> i32 {
    with(st, file, Usage::READ, EOF, |s| {
        let mut word = 0i32;
        let n = size_of::<i32>();
        if s.read(GuestPtr::of(&mut word).cast(), n, n).is_ok_and(|got| got == n) { word } else { EOF }
    })
}

/// `_putw` (D894, Learn "_putw"): the value written, or `EOF`.
pub fn putw_in(st: impl Streams, value: i32, file: FilePtr) -> i32 {
    with(st, file, Usage::WRITE_WORD, EOF, |s| if s.put(&value.to_le_bytes()) { value } else { EOF })
}

fn unread_byte<S: Streams>(s: &Stream<S>, c: i32) -> i32 {
    if c != EOF && s.unread(&[c as u8]) { i32::from(c as u8) } else { EOF }
}

/// `ungetc`: `c`, or `EOF`.
pub fn ungetc_in(st: impl Streams, c: i32, file: FilePtr) -> i32 {
    with_one(st, file, Usage::READ, EOF, |s| unread_byte(s, c))
}

/// `_ungetc_nolock`
pub fn ungetc_nolock_in(st: impl Streams, c: i32, file: FilePtr) -> i32 {
    without(st, file, Usage::READ, EOF, |s| unread_byte(s, c))
}

// --------------------------------------------------------- wide characters

fn next_wide<S: Streams>(s: &Stream<S>) -> Option<u16> {
    s.get_wide().ok().map(|r| r.unit as u16)
}

fn put_wide<S: Streams>(s: &Stream<S>, c: u16) -> u16 {
    if s.put_wide([c].into_iter()).is_ok() { c } else { WEOF }
}

/// `fgetwc` and `getwc`: a character, or `WEOF`.
pub fn fgetwc_in(st: impl Streams, file: FilePtr) -> u16 {
    with_one(st, file, Usage::READ, WEOF, |s| next_wide(s).unwrap_or(WEOF))
}

/// `_fgetwc_nolock` and `_getwc_nolock`
pub fn fgetwc_nolock_in(st: impl Streams, file: FilePtr) -> u16 {
    without(st, file, Usage::READ, WEOF, |s| next_wide(s).unwrap_or(WEOF))
}

/// `getwchar` and `_fgetwchar`
pub fn getwchar_in(st: impl Streams) -> u16 {
    fgetwc_in(st, stdin(st))
}

/// `fputwc` and `putwc`: `c`, or `WEOF`.
pub fn fputwc_in(st: impl Streams, c: u16, file: FilePtr) -> u16 {
    with_one(st, file, Usage::WRITE, WEOF, |s| put_wide(s, c))
}

/// `_fputwc_nolock` and `_putwc_nolock`
pub fn fputwc_nolock_in(st: impl Streams, c: u16, file: FilePtr) -> u16 {
    without(st, file, Usage::WRITE, WEOF, |s| put_wide(s, c))
}

/// `putwchar` and `_fputwchar`
pub fn putwchar_in(st: impl Streams, c: u16) -> u16 {
    fputwc_in(st, c, stdout(st))
}

/// A surrogate in UTF-8 is taken and nothing goes back (native run C17).
fn unread_wide<S: Streams>(s: &Stream<S>, c: u16) -> u16 {
    let unread = c != WEOF
        && match s.bytes_of(s.text(), c) {
            Some((bytes, n)) => s.unread(&bytes[..n]),
            None => s.utf8(),
        };
    if unread { c } else { WEOF }
}

/// `ungetwc` (D764, D767, native run 48496565596): `c`, whose bytes the next read finds,
/// or `WEOF`.
pub fn ungetwc_in(st: impl Streams, c: u16, file: FilePtr) -> u16 {
    with_one(st, file, Usage::READ, WEOF, |s| unread_wide(s, c))
}

/// `_ungetwc_nolock`
pub fn ungetwc_nolock_in(st: impl Streams, c: u16, file: FilePtr) -> u16 {
    without(st, file, Usage::READ, WEOF, |s| unread_wide(s, c))
}

// ------------------------------------------------------------------- lines

/// `fgets` and `fgetws`: up to `n - 1` characters, through the first newline; NULL if
/// nothing was read. An `n` of 1 stores an empty string and reads nothing, one of 0 gives
/// NULL without an error, and a negative one is an invalid parameter (native run r1,
/// 51923981536).
fn get_line<S: Streams, U: Unit>(
    st: S,
    buffer: GuestPtr<U>,
    n: i32,
    file: FilePtr,
    next: impl Fn(&Stream<S>) -> Option<U>,
) -> GuestPtr<U> {
    if n == 0 {
        return GuestPtr::null();
    }
    if buffer.is_null() || n < 0 {
        return invalid::fail_in(st, GuestPtr::null());
    }
    let room = n as usize - 1;
    with(st, file, Usage::READ, GuestPtr::null(), |s| {
        let got = s.read_line(buffer, room, next);
        if got == 0 && room > 0 {
            return GuestPtr::null();
        }
        buffer.add(got).write(U::NUL);
        buffer
    })
}

pub fn fgets_in(st: impl Streams, buffer: GuestPtr<u8>, n: i32, file: FilePtr) -> GuestPtr<u8> {
    get_line(st, buffer, n, file, |s| s.read_byte())
}

pub fn fgetws_in(st: impl Streams, buffer: GuestPtr<u16>, n: i32, file: FilePtr) -> GuestPtr<u16> {
    get_line(st, buffer, n, file, |s| next_wide(s))
}

/// `fputs`: 0, or `EOF`.
pub fn fputs_in(st: impl Streams, text: GuestPtr<u8>, file: FilePtr) -> i32 {
    if text.is_null() {
        return invalid::fail_late(st, EOF);
    }
    let n = u8::length(text);
    with(st, file, Usage::WRITE, EOF, |s| if s.write(text, n) == n { 0 } else { EOF })
}

/// `puts`: the string and a newline on standard output.
pub fn puts_in(st: impl Streams, text: GuestPtr<u8>) -> i32 {
    if text.is_null() {
        return invalid::fail_late(st, EOF);
    }
    let n = u8::length(text);
    with(st, stdout(st), Usage::WRITE, EOF, |s| if s.write(text, n) == n && s.put(b"\n") { 0 } else { EOF })
}

/// The units of the string at `text`, before its NUL.
fn units(text: GuestPtr<u16>) -> impl Iterator<Item = u16> {
    (0..).map(move |i| text.add(i).read()).take_while(|&c| c != 0)
}

/// `fputws` (D865, Learn "fputs, fputws"): 0, or `EOF` at the first character that fails.
/// msvcrt has `WEOF` for no string (native run 52106714478, D1418).
pub fn fputws_in<S: Streams>(st: S, text: GuestPtr<u16>, file: FilePtr) -> i32 {
    if text.is_null() {
        return invalid::fail_late(st, if S::LEGACY_TEXT { WEOF.into() } else { EOF });
    }
    with(st, file, Usage::WRITE, EOF, |s| if s.put_wide(units(text)).is_ok() { 0 } else { EOF })
}

/// `_putws` (D894, Learn "puts, _putws"): 0, or `WEOF`.
pub fn putws_in(st: impl Streams, text: GuestPtr<u16>) -> i32 {
    if text.is_null() {
        return invalid::fail_late(st, WEOF.into());
    }
    let line = units(text).chain([b'\n'.into()]);
    with(st, stdout(st), Usage::WRITE, WEOF.into(), |s| if s.put_wide(line).is_ok() { 0 } else { WEOF.into() })
}

/// A line of standard input without its newline to `buffer`, at most `room` characters
/// and a NUL: how many, `None` at the end before any or after an error. A longer line is
/// read to its end (inferred) and `room + 1`.
fn input_line<S: Streams, U: Unit>(
    st: S,
    buffer: GuestPtr<U>,
    room: usize,
    next: impl Fn(&Stream<S>) -> Option<U>,
) -> Option<usize> {
    let line = with(st, stdin(st), Usage::READ, None, |s| {
        let mut n = 0;
        loop {
            let Some(c) = next(s) else { return (n > 0).then_some(n) };
            if c.code() == u16::from(b'\n') {
                return Some(n);
            }
            if n < room {
                buffer.add(n).write(c);
            }
            n += 1;
        }
    });
    buffer.add(line.filter(|&n| n <= room).unwrap_or(0)).write(U::NUL);
    line.map(|n| n.min(room.saturating_add(1)))
}

/// `gets` and `_getws` (D894, Learn "gets, _getws"): `buffer`, which has no bound, or NULL
/// with an empty string there.
fn get_input<S: Streams, U: Unit>(st: S, buffer: GuestPtr<U>, next: impl Fn(&Stream<S>) -> Option<U>) -> GuestPtr<U> {
    if buffer.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    input_line(st, buffer, usize::MAX, next).map_or(GuestPtr::null(), |_| buffer)
}

pub fn gets_in(st: impl Streams, buffer: GuestPtr<u8>) -> GuestPtr<u8> {
    get_input(st, buffer, |s| s.read_byte())
}

pub fn getws_in(st: impl Streams, buffer: GuestPtr<u16>) -> GuestPtr<u16> {
    get_input(st, buffer, |s| next_wide(s))
}

/// `gets_s` and `_getws_s` (D894, Learn "gets_s, _getws_s"): a buffer that is NULL or of no
/// size is `EINVAL` (native run C11, where Learn has `ERANGE`), a line that does not fit
/// with its NUL `ERANGE`, both through the handler.
fn get_input_s<S: Streams, U: Unit>(
    st: S,
    buffer: GuestPtr<U>,
    size: usize,
    next: impl Fn(&Stream<S>) -> Option<U>,
) -> GuestPtr<U> {
    if buffer.is_null() || size == 0 {
        return invalid::fail_in(st, GuestPtr::null());
    }
    match input_line(st, buffer, size - 1, next) {
        Some(n) if n < size => buffer,
        Some(_) => invalid::fail_with(st, ERANGE, GuestPtr::null()),
        None => GuestPtr::null(),
    }
}

pub fn gets_s_in(st: impl Streams, buffer: GuestPtr<u8>, size: usize) -> GuestPtr<u8> {
    get_input_s(st, buffer, size, |s| s.read_byte())
}

pub fn getws_s_in(st: impl Streams, buffer: GuestPtr<u16>, size: usize) -> GuestPtr<u16> {
    get_input_s(st, buffer, size, |s| next_wide(s))
}

// --------------------------------------------------------- flush and buffer

/// `fflush`: NULL flushes every stream.
pub fn fflush_in(st: impl Streams, file: FilePtr) -> i32 {
    if file.is_null() {
        return if flush_all(st) { 0 } else { EOF };
    }
    if st.section(file).is_none() {
        return Usage::CLOSE.invalid(st, EOF);
    }
    // A closed stream has nothing to flush, which is no error.
    with(st, file, Usage::CLOSE, 0, |s| if s.flush() { 0 } else { EOF })
}

/// `_fflush_nolock`
pub fn fflush_nolock_in(st: impl Streams, file: FilePtr) -> i32 {
    if st.section(file).is_none() {
        // Inferred: NULL is every stream, as for `fflush`.
        return fflush_in(st, file);
    }
    without(st, file, Usage::CLOSE, 0, |s| if s.flush() { 0 } else { EOF })
}

const IOFBF: i32 = 0x0000;
/// Line buffering is full buffering on Windows, as Learn says.
const IOLBF: i32 = 0x0040;
const IONBF: i32 = 0x0004;

/// `setvbuf`: 0, or -1.
pub fn setvbuf_in<S: Streams>(st: S, file: FilePtr, buffer: GuestPtr<u8>, mode: i32, size: usize) -> i32 {
    let sized = mode == IONBF || (2..=i32::MAX as usize).contains(&size);
    if !matches!(mode, IOFBF | IOLBF | IONBF) || !sized {
        return invalid::fail_late(st, -1);
    }
    with(st, file, Usage::CLOSE, -1, |s| {
        if mode == IONBF {
            s.flush();
            s.drop_buffer();
            s.unbuffer();
            return 0;
        }
        // Down to an even number (native run C11; Learn, "setvbuf").
        let size = size & !1;
        let (new, kind) = if buffer.is_null() {
            // Before the old one goes: without memory the stream stays as it is.
            let Some(new) = Block::<S, u8>::new(st, size) else { return -1 };
            (new.into_raw(), Marks::OWN_BUFFER)
        } else {
            (buffer, Marks::USER_BUFFER)
        };
        s.flush();
        s.drop_buffer();
        s.mark(kind.with(Marks::SET_BUFFER));
        s.set_buffer(new, size);
        0
    })
}

/// `setbuf`
pub fn setbuf_in(st: impl Streams, file: FilePtr, buffer: GuestPtr<u8>) {
    let mode = if buffer.is_null() { IONBF } else { IOFBF };
    setvbuf_in(st, file, buffer, mode, SETBUF_SIZE);
}

// ---------------------------------------------------- closing and the marks

/// `fclose`: 0, or `EOF`.
pub fn fclose_in(st: impl Streams, file: FilePtr) -> i32 {
    with_closing(lock(st, file, Usage::CLOSE).map(|s| s.finish()))
}

/// `_fclose_nolock`
pub fn fclose_nolock_in(st: impl Streams, file: FilePtr) -> i32 {
    with_closing(unlocked(st, file, Usage::CLOSE).map(|s| s.finish()))
}

fn with_closing(ok: Option<bool>) -> i32 {
    if ok == Some(true) { 0 } else { EOF }
}

/// `_fileno`. msvcrt's gives a closed stream's old number (native run r1, 51923981536).
pub fn fileno_in<S: Streams>(st: S, file: FilePtr) -> i32 {
    if S::LEGACY_TEXT && !file.is_null() {
        return field!(file, Iobuf.file).read();
    }
    without(st, file, Usage::READ, -1, |s| s.fd())
}

/// `feof` and `ferror`: whether the stream has the mark; msvcrt's give its bit, as the
/// macros do.
fn has_mark<S: Streams>(st: S, file: FilePtr, mark: Marks) -> i32 {
    without(st, file, Usage::READ, 0, |s| {
        if !s.marks().any(mark) {
            0
        } else if S::LEGACY_TEXT {
            mark.bits() as i32
        } else {
            1
        }
    })
}

pub fn feof_in(st: impl Streams, file: FilePtr) -> i32 {
    has_mark(st, file, Marks::AT_EOF)
}

pub fn ferror_in(st: impl Streams, file: FilePtr) -> i32 {
    has_mark(st, file, Marks::FAILED)
}

/// `clearerr`
pub fn clearerr_in(st: impl Streams, file: FilePtr) {
    with(st, file, Usage::READ, (), |s| s.clear_error());
}

/// `clearerr_s` (D865, Learn "clearerr_s"): 0, or `EINVAL`.
pub fn clearerr_s_in(st: impl Streams, file: FilePtr) -> i32 {
    with(st, file, Usage::READ, EINVAL, |s| {
        s.clear_error();
        0
    })
}

/// `_lock_file`: a closed stream has a lock too.
pub fn lock_file_in(st: impl Streams, file: FilePtr) {
    match st.section(file) {
        // Until `_unlock_file`.
        Some(section) => core::mem::forget(hold_at(section)),
        None => invalid::fail_in(st, ()),
    }
}

/// `_unlock_file`: also after the program closed the stream that it holds.
pub fn unlock_file_in(st: impl Streams, file: FilePtr) {
    match st.section(file) {
        Some(section) => _ = RtlLeaveCriticalSection(section),
        None => invalid::fail_in(st, ()),
    }
}

// ---------------------------------------------------------------- position

/// `long` of a position: -1 with `EINVAL` past `LONG_MAX`.
fn long(st: impl Crt, at: i64) -> i32 {
    i32::try_from(at).unwrap_or_else(|_| {
        errno::set_in(st, EINVAL);
        -1
    })
}

fn seek_with(st: impl Crt, origin: i32, seek: impl FnOnce() -> i32) -> i32 {
    if (0..=2).contains(&origin) { seek() } else { invalid::fail_late(st, -1) }
}

fn moved(done: bool) -> i32 {
    if done { 0 } else { -1 }
}

/// `_fseeki64`: 0, or -1.
pub fn fseeki64_in(st: impl Streams, file: FilePtr, offset: i64, origin: i32) -> i32 {
    seek_with(st, origin, || with(st, file, Usage::SEEK, -1, |s| moved(s.seek(offset, origin))))
}

/// `_fseeki64_nolock`: an origin that is none is the OS's to refuse (native run C12).
pub fn fseeki64_nolock_in(st: impl Streams, file: FilePtr, offset: i64, origin: i32) -> i32 {
    without(st, file, Usage::SEEK, -1, |s| moved(s.seek(offset, origin)))
}

pub fn fseek_in(st: impl Streams, file: FilePtr, offset: i32, origin: i32) -> i32 {
    fseeki64_in(st, file, offset.into(), origin)
}

pub fn fseek_nolock_in(st: impl Streams, file: FilePtr, offset: i32, origin: i32) -> i32 {
    fseeki64_nolock_in(st, file, offset.into(), origin)
}

/// `rewind`: to the beginning, the marks cleared.
pub fn rewind_in(st: impl Streams, file: FilePtr) {
    with(st, file, Usage::SEEK, (), |s| {
        s.seek(0, 0);
        s.clear_error();
    });
}

/// `_ftelli64`: the position, or -1.
pub fn ftelli64_in(st: impl Streams, file: FilePtr) -> i64 {
    with(st, file, Usage::SEEK, -1, |s| s.tell().unwrap_or(-1))
}

/// `_ftelli64_nolock`
pub fn ftelli64_nolock_in(st: impl Streams, file: FilePtr) -> i64 {
    without(st, file, Usage::SEEK, -1, |s| s.tell().unwrap_or(-1))
}

pub fn ftell_in(st: impl Streams, file: FilePtr) -> i32 {
    long(st, ftelli64_in(st, file))
}

pub fn ftell_nolock_in(st: impl Streams, file: FilePtr) -> i32 {
    long(st, ftelli64_nolock_in(st, file))
}

/// `fgetpos`: 0 with the position, an `fpos_t`, at `pos`; or -1.
pub fn fgetpos_in(st: impl Streams, file: FilePtr, pos: GuestPtr<i64>) -> i32 {
    if file.is_null() || pos.is_null() {
        return invalid::fail_in(st, -1);
    }
    let at = ftelli64_in(st, file);
    if at < 0 {
        return -1;
    }
    pos.write(at);
    0
}

/// `fsetpos`
pub fn fsetpos_in(st: impl Streams, file: FilePtr, pos: GuestPtr<i64>) -> i32 {
    if file.is_null() || pos.is_null() {
        return invalid::fail_in(st, -1);
    }
    fseeki64_in(st, file, pos.read(), 0)
}

// ----------------------------------------------------------------- opening

/// A parsed `fopen` mode: `_open`'s flags and the stream's marks.
#[derive(Clone, Copy)]
struct Mode {
    oflags: i32,
    marks: Marks,
}

/// `_commode`'s bit for a flush that goes to the disk.
const IOCOMMIT: i32 = 0x4000;

/// Parse the mode at `mode`, for `_fdopen` when `over` is set: `r`, `w` or `a`, behind
/// spaces that do not count, then at most one of each: `+`; `b` or `t`; `c` or `n`; `S` or
/// `R`; `T`; `D`; `N`; and in ucrtbase `x` after `w`.
///
/// Anything else is no mode (native run C12). msvcrt lets the last character name one of
/// them again and has a `w` that does nothing (`rwb`, `aw`: native run C15), and its `_fdopen` has only the first three. A Unicode
/// stream (`ccs=`) is no mode in either, for there is none here (D105, D1328).
fn parse_mode<S: Streams, U: Unit>(st: S, mode: GuestPtr<U>, over: bool) -> Option<Mode> {
    // A wide character that is no byte is no mode character.
    let at = |i: usize| u8::try_from(mode.add(i).read().code()).unwrap_or(0xff);
    let first = (0..).find(|&i| at(i) != b' ')?;
    let (mut oflags, does) = match at(first) {
        b'r' => (oflag::RDONLY, Marks::READ),
        b'w' => (oflag::WRONLY | oflag::CREAT | oflag::TRUNC, Marks::WRITE),
        b'a' => (oflag::WRONLY | oflag::CREAT | oflag::APPEND, Marks::WRITE),
        _ => return None,
    };
    let mut update = false;
    let mut commit = st.commode() & IOCOMMIT != 0;
    let mut seen = 0u128;
    for i in first + 1.. {
        let c = at(i);
        // Those of which a mode has one, but for `N` (native run C13).
        let group = match c {
            0 => break,
            b' ' => continue,
            b'+' | b'c' | b'b' => c,
            b't' => b'b',
            b'n' => b'c',
            _ if S::LEGACY_TEXT && over => return None,
            b'R' => b'S',
            b'S' | b'D' | b'T' | b'N' => c,
            b'x' if !S::LEGACY_TEXT && oflags & oflag::TRUNC != 0 => c,
            b'w' | b'a' if S::LEGACY_TEXT => c,
            _ => return None,
        };
        if seen >> group & 1 != 0 && c != b'N' {
            if S::LEGACY_TEXT && at(i + 1) == 0 {
                break;
            }
            return None;
        }
        seen |= 1 << group;
        match c {
            b'+' => {
                update = true;
                oflags = (oflags & !oflag::WRONLY) | oflag::RDWR;
            }
            b't' => oflags |= oflag::TEXT,
            b'b' => oflags |= oflag::BINARY,
            b'c' => commit = true,
            b'n' => commit = false,
            b'S' => oflags |= oflag::SEQUENTIAL,
            b'R' => oflags |= oflag::RANDOM,
            b'D' => oflags |= oflag::TEMPORARY,
            b'T' => oflags |= oflag::SHORT_LIVED,
            b'N' => oflags |= oflag::NOINHERIT,
            b'x' => oflags |= oflag::EXCL,
            _ => {}
        }
    }
    let marks = if update { Marks::UPDATE } else { does };
    Some(Mode { oflags, marks: if commit { marks.with(Marks::COMMIT) } else { marks } })
}

/// Open the file `path` with `mode`: its descriptor.
fn open_file<U: NameUnit>(st: impl Streams, path: GuestPtr<U>, mode: Mode, shflag: i32) -> Option<i32> {
    U::with_wide(st, path, |path| open_wide(st, path, mode.oflags, shflag, S_IREAD | S_IWRITE)).flatten()
}

/// A stream over the new descriptor `fd`, which is closed when there is no more.
fn stream_over(st: impl Streams, fd: i32, marks: Marks, owner: Handle) -> FilePtr {
    let file = new_stream(st, fd, marks, owner);
    if file.is_none() {
        close_in(st, fd);
    }
    file.unwrap_or(FilePtr::null())
}

/// `path` names no file at all: `EINVAL`, without the handler in ucrtbase (native run
/// C11).
fn is_empty<U: Unit>(st: impl Crt, path: GuestPtr<U>) -> bool {
    let empty = path.read() == U::NUL;
    if empty {
        errno::set_in(st, EINVAL);
    }
    empty
}

/// `fopen`, `_fsopen` and their wide forms (D182, D772, D888, D890): the stream, or NULL.
/// Others may use the file as `shflag` (`_SH_*`) says.
pub fn fsopen_in<U: NameUnit>(st: impl Streams, path: GuestPtr<U>, mode: GuestPtr<U>, shflag: i32) -> FilePtr {
    if path.is_null() || mode.is_null() {
        return invalid::fail_in(st, FilePtr::null());
    }
    let Some(mode) = parse_mode(st, mode, false) else { return invalid::fail_in(st, FilePtr::null()) };
    if is_empty(st, path) {
        return FilePtr::null();
    }
    match open_file(st, path, mode, shflag) {
        Some(fd) => stream_over(st, fd, mode.marks, Owner::PROGRAM),
        None => FilePtr::null(),
    }
}

/// `fopen` and `_wfopen`
pub fn fopen_in<U: NameUnit>(st: impl Streams, path: GuestPtr<U>, mode: GuestPtr<U>) -> FilePtr {
    fsopen_in(st, path, mode, share::DENYNO)
}

/// The `errno_t` of an `_s` form: 0 with the stream that `open` gives at `out`, or the
/// error with NULL there.
fn stored(st: impl Crt, out: GuestPtr<FilePtr>, open: impl FnOnce() -> FilePtr) -> i32 {
    if out.is_null() {
        return invalid::fail_in(st, EINVAL);
    }
    out.write(FilePtr::null());
    let file = open();
    out.write(file);
    if file.is_null() { errno::get_in(st) } else { 0 }
}

/// `fopen_s` and `_wfopen_s`: the file is not shared (Learn, "fopen_s": "aren't
/// sharable"), but one that is only read may be read by others.
pub fn fopen_s_in<U: NameUnit>(st: impl Streams, out: GuestPtr<FilePtr>, path: GuestPtr<U>, mode: GuestPtr<U>) -> i32 {
    stored(st, out, || fsopen_in(st, path, mode, share::SECURE))
}

/// `freopen`, `freopen_s` and their wide forms (D182, D204, D796, D893): `file`, which is
/// closed, its errors ignored, and opened again on `path`; NULL leaves it closed. A NULL
/// path is `EBADF` without the handler (run 42213276670), in msvcrt `EINVAL` (native run
/// C11), and leaves the stream alone, as a bad mode does.
fn reopen<U: NameUnit, S: Streams>(st: S, path: GuestPtr<U>, mode: GuestPtr<U>, file: FilePtr) -> FilePtr {
    let nothing = FilePtr::null();
    let section = st.section(file);
    let (Some(section), false) = (section, mode.is_null()) else { return invalid::fail_in(st, nothing) };
    if path.is_null() {
        errno::set_in(st, if S::LEGACY_TEXT { EINVAL } else { EBADF });
        return nothing;
    }
    if is_empty(st, path) {
        return nothing;
    }
    let Some(mode) = parse_mode(st, mode, false) else { return invalid::fail_in(st, nothing) };
    // Nothing of the program's is read with the lock held.
    let name = U::wide_copy(st, path);
    let _held = hold_at(section);
    // One that `fclose` closed is the program's again, and no other thread gets it
    // while it has no file.
    claim(st, file);
    let s = Stream { st, file };
    if s.is_open() {
        s.shut();
    }
    let fd = name.and_then(|name| open_wide(st, name.ptr(), mode.oflags, share::DENYNO, S_IREAD | S_IWRITE));
    match fd {
        Some(fd) => {
            if let Some(owner) = st.owner(file)
                && owner.load() == Owner::TEMPORARY
            {
                owner.store(Owner::PROGRAM);
            }
            set_up(file, fd, mode.marks);
            file
        }
        None => {
            if let Some(child) = Owner::child(release(st, file)) {
                CloseHandle(child);
            }
            nothing
        }
    }
}

/// `freopen` and `_wfreopen`
pub fn freopen_in<U: NameUnit>(st: impl Streams, path: GuestPtr<U>, mode: GuestPtr<U>, file: FilePtr) -> FilePtr {
    reopen(st, path, mode, file)
}

/// `freopen_s` and `_wfreopen_s`
pub fn freopen_s_in<U: NameUnit>(
    st: impl Streams,
    out: GuestPtr<FilePtr>,
    path: GuestPtr<U>,
    mode: GuestPtr<U>,
    file: FilePtr,
) -> i32 {
    stored(st, out, || reopen(st, path, mode, file))
}

/// `_fdopen` and `_wfdopen` (D893, Learn "_fdopen, _wfdopen"): a stream over an open
/// descriptor, whose translation mode stays as it is.
pub fn fdopen_in<U: Unit>(st: impl Streams, fd: i32, mode: GuestPtr<U>) -> FilePtr {
    let nothing = FilePtr::null();
    if mode.is_null() {
        return invalid::fail_in(st, nothing);
    }
    if lowio::peek(st, fd, Refusal::ErrnoOnly).is_none() {
        return nothing;
    }
    let Some(mode) = parse_mode(st, mode, true) else { return invalid::fail_in(st, nothing) };
    new_stream(st, fd, mode.marks, Owner::PROGRAM).unwrap_or(nothing)
}

// --------------------------------------------------------- temporary files

/// The length of the root of the wide path `path`: `X:` or `\\server\share`, without the
/// separator after it.
fn root_length(path: GuestPtr<u16>) -> Option<usize> {
    let n = u16::length(path);
    let is_separator = |i: usize| matches!(path.add(i).read(), 0x5c | 0x2f);
    if n >= 2 && path.add(1).read() == u16::from(b':') {
        return Some(2);
    }
    if n < 2 || !is_separator(0) || !is_separator(1) {
        return None;
    }
    let share = (2..n).find(|&i| is_separator(i))? + 1;
    Some((share..n).find(|&i| is_separator(i)).unwrap_or(n))
}

/// The root directory of the current drive, or `None` with the error in `st`.
fn current_root<S: Crt>(st: S) -> Option<Block<S, u16>> {
    let path = wide_result(st, GetCurrentDirectoryW)?;
    let Some(n) = root_length(path.ptr()) else {
        errno::set_in(st, EINVAL);
        return None;
    };
    let root = Block::new(st, n + 2)?;
    copy_units(root.ptr(), path.ptr(), n);
    root.ptr().add(n).write(b'\\'.into());
    root.ptr().add(n + 1).write(0);
    Some(root)
}

/// `tmpfile` (Learn "tmpfile"): a new file, with a name of its own, in the root directory
/// of the current drive, `w+b`, and deleted when the stream is closed or the process ends.
/// NULL when it cannot be made there, for example when the user may not write there.
pub fn tmpfile_in(st: impl Streams) -> FilePtr {
    let nothing = FilePtr::null();
    let Some(root) = current_root(st) else { return nothing };
    let mut name = [0u16; MAX_PATH];
    let name = start_of_mut(&mut name);
    // Windows makes the file, so the name is ours; the handle deletes it on close.
    if GetTempFileNameW(root.ptr(), start_of(&[u16::from(b't'), 0]), 0, name) == 0 {
        st.os_error(GetLastError());
        return nothing;
    }
    let oflags = oflag::CREAT | oflag::TRUNC | oflag::RDWR | oflag::BINARY | oflag::TEMPORARY | oflag::SHORT_LIVED;
    match open_wide(st, name, oflags, share::DENYNO, S_IREAD | S_IWRITE) {
        Some(fd) => stream_over(st, fd, Marks::UPDATE, Owner::TEMPORARY),
        None => {
            DeleteFileW(name);
            nothing
        }
    }
}

/// `tmpfile_s` (D893, Learn "tmpfile_s")
pub fn tmpfile_s_in(st: impl Streams, out: GuestPtr<FilePtr>) -> i32 {
    stored(st, out, || tmpfile_in(st))
}

// ------------------------------------------------------------------- pipes

/// A stream over `fd` for `_popen` (D679), in the mode `fd` has.
pub fn open_child_stream(st: impl Streams, fd: i32, write: bool) -> Option<FilePtr> {
    new_stream(st, fd, if write { Marks::WRITE } else { Marks::READ }, Owner::PROGRAM)
}

/// `child` is the process that `_pclose` waits for on `file`, a stream that
/// [`open_child_stream`] gave; closed here if the stream is no longer open.
pub fn set_child(st: impl Streams, file: FilePtr, child: Handle) {
    let s = lock(st, file, Usage::CLOSE);
    match (s, st.owner(file)) {
        (Some(_held), Some(owner)) => owner.store(child),
        _ => _ = CloseHandle(child),
    }
}

/// Close the `_popen` stream `file`: its process, which the caller now owns. `None`, with
/// the stream untouched, when it is none.
pub fn close_child_stream(st: impl Streams, file: FilePtr) -> Option<Handle> {
    let s = lock(st, file, Usage::CLOSE)?;
    Owner::child(st.owner(file)?.load())?;
    s.close().1
}

// ------------------------------------------------------- formatted text (D106)

/// A unit of formatted text: `char` or `wchar_t`.
pub trait TextUnit: Unit {
    /// Append `text`: whether the stream took it.
    fn put<S: Streams>(s: &Stream<S>, text: &[Self]) -> bool;
    /// What is written to `s` for `c`, a unit of an argument, if anything.
    fn converted<S: Streams>(_s: &Stream<S>, c: Self) -> Option<Self> {
        Some(c)
    }
}

impl TextUnit for u8 {
    fn put<S: Streams>(s: &Stream<S>, text: &[u8]) -> bool {
        s.put(text)
    }
}

impl TextUnit for u16 {
    /// A character that has no bytes in the locale sets `EILSEQ`. In ucrtbase it ends the
    /// output, in msvcrt it alone is missing (native runs 52106714478, D1418, and C12).
    fn put<S: Streams>(s: &Stream<S>, text: &[u16]) -> bool {
        let mut rest = text;
        loop {
            match s.put_wide(rest.iter().copied()) {
                Ok(()) => return true,
                Err(WideError::Unmappable) if S::LEGACY_TEXT => {
                    let first = rest.iter().position(|&c| s.bytes_of(true, c).is_none());
                    rest = first.and_then(|i| rest.get(i + 1..)).unwrap_or(&[]);
                }
                Err(_) => return false,
            }
        }
    }

    /// ucrtbase writes `?` for a character that a text stream's locale has not, and
    /// `errno` stays (native run C16): only one of the format ends the output. In UTF-8
    /// nothing is written for a surrogate (native run C17).
    fn converted<S: Streams>(s: &Stream<S>, c: u16) -> Option<u16> {
        if S::LEGACY_TEXT || c < 0x80 || !s.text() || locale::has_character(s.st, c) {
            Some(c)
        } else {
            (!s.utf8()).then_some(b'?'.into())
        }
    }
}

/// Output to a stream that the thread holds.
struct StreamOut<'a, S> {
    s: &'a Stream<S>,
    /// Something was not written; nothing more is.
    failed: bool,
}

impl<S: Streams, U: TextUnit> Out<U> for StreamOut<'_, S> {
    fn put(&mut self, text: &[U]) {
        self.failed = self.failed || !U::put(self.s, text);
    }
    fn converted(&mut self, c: U) -> Option<U> {
        U::converted(self.s, c)
    }
    /// Into the stream's buffer (native run E5). Without one it stays one write.
    fn at_once(&self) -> bool {
        !self.s.marks().any(Marks::UNBUFFERED) && !self.s.direct()
    }
}

/// `vfprintf` and its forms: the number of units, or -1. The stream is held for the whole
/// call.
pub fn vfprintf_in<S: Streams, U: TextUnit>(
    st: S,
    cfg: &printf::Config,
    file: FilePtr,
    format: GuestPtr<U>,
    va: VaPtr,
) -> i32 {
    if format.is_null() {
        return invalid::fail_late(st, -1);
    }
    with(st, file, Usage::WRITE, -1, |s| {
        let mut out = StreamOut { s, failed: false };
        let r = printf::format::<U, _, _>(format.addr(), &mut GuestEnv::new_in(st, va), &mut out, cfg);
        let n = to_result(st, r);
        if out.failed { -1 } else { n }
    })
}

/// A stream that the thread holds as the scanner's input: a byte, or for a wide format a
/// character ([`Stream::get_wide`]).
struct StreamInput<'a, S> {
    s: &'a Stream<S>,
    wide: bool,
}

impl<S: Streams> Source for StreamInput<'_, S> {
    fn next(&self) -> Option<Read> {
        if self.wide {
            return self.s.get_wide().ok();
        }
        let byte = self.s.read_byte()?;
        Some(Read { unit: byte.into(), bytes: [byte, 0, 0, 0], len: 1 })
    }

    /// The last character first. C guarantees one; our buffer usually takes more.
    fn give_back(&self, reads: &mut dyn DoubleEndedIterator<Item = Read>) {
        for r in reads.rev() {
            if !self.s.unread(&r.bytes[..usize::from(r.len)]) {
                break;
            }
        }
    }
}

/// `vfscanf` and its forms (D183): the number of fields, or `EOF`. The characters that were
/// read and not consumed go back.
pub fn vfscanf_in<S: Streams, U: Unit>(
    st: S,
    cfg: crt::scanf::Config,
    file: FilePtr,
    format: GuestPtr<U>,
    va: VaPtr,
) -> i32 {
    if format.is_null() {
        return invalid::fail_in(st, EOF);
    }
    with(st, file, Usage::READ, EOF, |s| scan_source(st, cfg, &StreamInput { s, wide: cfg.wide }, format, va))
}
