//! Streams (D105).
//!
//! UCRT's `FILE` is opaque, and programs reach the standard streams only
//! through `__acrt_iob_func`, so a `FILE *` here is the address of a slot
//! in [`STREAMS`]. Each stream has a critical section. A stream gets a
//! 4,096-byte buffer on first use. stdout and stderr on a character
//! device are flushed at the end of every call (Microsoft documents
//! "after each library call"); otherwise a stream is flushed when its
//! buffer fills, by `fflush`, and at exit.
//!
//! The calls on the `FILE` passed in have `_o_` twins (D154, D887): the
//! `*_in` methods take the CRT state their errors are reported in, and the
//! plain methods are those with the application's state.

use core::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering};
use guest_common::sync::AtomicPointer;
use nt_types::Ptr;

use guest_common::ptr::{self, GuestPtr};
use guest_common::sync::CriticalSectionStorage;

use crate::errno::{self, EBADF, EINVAL, State};
use crate::imports::{
    CreateFileW, GetLastError, MultiByteToWideChar, RtlEnterCriticalSection, RtlInitializeCriticalSection,
    RtlLeaveCriticalSection,
};
use crate::lowio::{self, FDEV, O_BINARY};
use crate::{heap, invalid};

pub const MAX_STREAMS: usize = 512;
static MAX_OPEN: AtomicU32 = AtomicU32::new(MAX_STREAMS as u32);
const BUFSIZ: u32 = 4096;
pub const EOF: i32 = -1;

// Stream flags.
const IN_USE: u32 = 0x1;
const READ: u32 = 0x2;
const WRITE: u32 = 0x4;
const UPDATE: u32 = 0x8;
const AT_EOF: u32 = 0x10;
const ERROR: u32 = 0x20;
const OWN_BUFFER: u32 = 0x40;
const UNBUFFERED: u32 = 0x80;
const USER_BUFFER: u32 = 0x100;
const SETVBUF: u32 = 0x200;
const WRITING: u32 = 0x400;
const READING: u32 = 0x800;
/// Made by `tmpfile_s`: `_rmtmp` closes it (D893).
const TEMP: u32 = 0x1000;

pub struct Stream {
    /// `CRITICAL_SECTION`.
    lock: CriticalSectionStorage,
    base: AtomicU64,
    /// Next byte to read in the buffer.
    pos: AtomicU64,
    /// Bytes waiting to be written, or left to read.
    cnt: AtomicU32,
    size: AtomicU32,
    flags: AtomicU32,
    fd: AtomicI32,
    /// `ungetc`'s byte when there is no room in the buffer, plus 0x100.
    pushback: AtomicU32,
    /// The lock is initialized (it outlives the slot's uses).
    ready: AtomicU32,
    /// What `_get_stream_buffer_pointers` hands out: a base, a next
    /// pointer and a count that describe an empty buffer (D178).
    public: [AtomicPointer; 2],
    public_cnt: AtomicU32,
    /// The child process of a `_popen` stream, which `_pclose` waits for
    /// (0 for any other stream).
    child: AtomicU64,
}

static STREAMS: [Stream; MAX_STREAMS] = [const {
    Stream {
        lock: CriticalSectionStorage::new(),
        base: AtomicU64::new(0),
        pos: AtomicU64::new(0),
        cnt: AtomicU32::new(0),
        size: AtomicU32::new(0),
        flags: AtomicU32::new(0),
        fd: AtomicI32::new(-1),
        pushback: AtomicU32::new(0),
        ready: AtomicU32::new(0),
        public: [const { AtomicPointer::new(0) }; 2],
        public_cnt: AtomicU32::new(0),
        child: AtomicU64::new(0),
    }
}; MAX_STREAMS];
/// Guards allocating and freeing slots.
static TABLE_LOCK: CriticalSectionStorage = CriticalSectionStorage::new();
/// `_set_printf_count_output`.
pub static COUNT_OUTPUT: AtomicI32 = AtomicI32::new(0);

const R: Ordering = Ordering::Relaxed;

impl Stream {
    fn lock_addr(&self) -> u64 {
        self.lock.addr()
    }
    fn addr(&self) -> u64 {
        self as *const Stream as u64
    }
    fn flags(&self) -> u32 {
        self.flags.load(R)
    }
    fn set(&self, f: u32) {
        self.flags.fetch_or(f, R);
    }
    fn clear(&self, f: u32) {
        self.flags.fetch_and(!f, R);
    }
    pub fn fd(&self) -> i32 {
        self.fd.load(R)
    }
    pub fn failed(&self) -> bool {
        self.flags() & ERROR != 0
    }
    pub fn lock(&self) {
        RtlEnterCriticalSection(self.lock_addr());
    }
    pub fn unlock(&self) {
        RtlLeaveCriticalSection(self.lock_addr());
    }

    fn ensure_buffer_in(&self, st: State) {
        if self.base.load(R) != 0 || self.flags() & UNBUFFERED != 0 {
            return;
        }
        let b = heap::alloc_in(st, u64::from(BUFSIZ), false);
        if b == 0 {
            self.set(UNBUFFERED);
            return;
        }
        self.base.store(b, R);
        self.pos.store(b, R);
        self.cnt.store(0, R);
        self.size.store(BUFSIZ, R);
        self.set(OWN_BUFFER);
    }

    /// Write out what the buffer holds. False after an error.
    pub fn flush(&self) -> bool {
        self.flush_in(State::App)
    }

    /// [`Stream::flush`] with a write error recorded in `st`.
    pub fn flush_in(&self, st: State) -> bool {
        let f = self.flags();
        if f & WRITING != 0 {
            let n = self.cnt.swap(0, R);
            if n > 0 && lowio::write_raw(st, self.fd(), self.base.load(R), u64::from(n)) != i64::from(n) {
                self.set(ERROR);
                return false;
            }
            if f & UPDATE != 0 {
                self.clear(WRITING);
            }
        } else if f & READING != 0 {
            // Unread input is dropped.
            self.cnt.store(0, R);
            self.pos.store(self.base.load(R), R);
            self.pushback.store(0, R);
            if f & UPDATE != 0 {
                self.clear(READING);
            }
        }
        true
    }

    fn start_writing_in(&self, st: State) -> bool {
        let f = self.flags();
        if f & (WRITE | UPDATE) == 0 || (f & READING != 0 && f & UPDATE == 0) {
            self.set(ERROR);
            errno::set_in(st, EBADF);
            return false;
        }
        if f & READING != 0 {
            self.flush_in(st);
            self.clear(AT_EOF);
        }
        self.set(WRITING);
        true
    }

    /// Append `len` bytes at `src`. Returns how many went out.
    pub fn write(&self, src: u64, len: u64) -> u64 {
        self.write_in(State::App, src, len)
    }

    /// [`Stream::write`] with its errors recorded in `st`.
    pub fn write_in(&self, st: State, src: u64, len: u64) -> u64 {
        if len == 0 || !self.start_writing_in(st) {
            return 0;
        }
        self.ensure_buffer_in(st);
        if self.flags() & UNBUFFERED != 0 {
            let w = lowio::write_raw(st, self.fd(), src, len);
            if w != len as i64 {
                self.set(ERROR);
                return w.max(0) as u64;
            }
            return len;
        }
        let base = self.base.load(R);
        let size = u64::from(self.size.load(R));
        let mut done = 0;
        while done < len {
            let cnt = u64::from(self.cnt.load(R));
            let left = len - done;
            if cnt == 0 && left >= size {
                // Large writes bypass the buffer.
                let w = lowio::write_raw(st, self.fd(), src + done, left);
                if w != left as i64 {
                    self.set(ERROR);
                    return done + w.max(0) as u64;
                }
                return len;
            }
            let k = left.min(size - cnt);
            ptr::copy(base + cnt, src + done, k);
            self.cnt.store((cnt + k) as u32, R);
            done += k;
            if cnt + k == size && !self.flush_in(st) {
                return done;
            }
        }
        len
    }

    pub fn write_byte(&self, b: u8) -> bool {
        self.write_byte_in(State::App, b)
    }

    pub fn write_byte_in(&self, st: State, b: u8) -> bool {
        let mut c = b;
        self.write_in(st, ptr::addr_of(&mut c), 1) == 1
    }

    /// End of a library call: device stdout and stderr flush now.
    pub fn end_call(&self) {
        self.end_call_in(State::App);
    }

    fn end_call_in(&self, st: State) {
        let fd = self.fd();
        if (fd == 1 || fd == 2) && self.flags() & SETVBUF == 0 && lowio::flags(fd) & FDEV != 0 {
            self.flush_in(st);
        }
    }

    fn start_reading_in(&self, st: State) -> bool {
        let f = self.flags();
        if f & (READ | UPDATE) == 0 || (f & WRITING != 0 && f & UPDATE == 0) {
            self.set(ERROR);
            errno::set_in(st, EBADF);
            return false;
        }
        if f & WRITING != 0 && !self.flush_in(st) {
            return false;
        }
        self.set(READING);
        true
    }

    /// Refill the empty buffer. False at the end or after an error, which
    /// is recorded in `st`.
    fn fill_in(&self, st: State) -> bool {
        if self.flags() & AT_EOF != 0 {
            return false;
        }
        self.ensure_buffer_in(st);
        let (base, size) = if self.flags() & UNBUFFERED != 0 {
            (self.pushback.as_ptr() as u64, 1)
        } else {
            (self.base.load(R), self.size.load(R))
        };
        let n = lowio::read_raw(st, self.fd(), base, size);
        if n <= 0 {
            self.set(if n == 0 { AT_EOF } else { ERROR });
            return false;
        }
        if self.flags() & UNBUFFERED != 0 {
            // The byte sits in `pushback`'s low byte; mark it pending.
            let b = self.pushback.load(R) & 0xff;
            self.pushback.store(0x100 | b, R);
            return true;
        }
        self.pos.store(base, R);
        self.cnt.store(n as u32, R);
        true
    }

    /// The next byte, or `None` at the end or after an error.
    pub fn read_byte(&self) -> Option<u8> {
        self.read_byte_in(State::App)
    }

    /// [`Stream::read_byte`] with its errors recorded in `st`.
    pub fn read_byte_in(&self, st: State) -> Option<u8> {
        if !self.start_reading_in(st) {
            return None;
        }
        loop {
            let pb = self.pushback.swap(0, R);
            if pb != 0 {
                return Some(pb as u8);
            }
            let cnt = self.cnt.load(R);
            if cnt > 0 {
                let p = self.pos.load(R);
                self.pos.store(p + 1, R);
                self.cnt.store(cnt - 1, R);
                return Some(ptr::read_u8(p));
            }
            if !self.fill_in(st) {
                return None;
            }
        }
    }

    /// Give back byte `b`, the last one [`Stream::read_byte`] returned
    /// (scanf's unconsumed lookahead, D183): the buffer position moves
    /// back over it when it is still there, otherwise it takes the
    /// one-byte pushback slot. False if neither is possible.
    pub fn unread_byte(&self, b: u8) -> bool {
        if self.pushback.load(R) == 0 && self.flags() & UNBUFFERED == 0 {
            let p = self.pos.load(R);
            let base = self.base.load(R);
            if base != 0 && p > base && GuestPtr::<u8>::new(base).add((p - 1 - base) as usize).read() == b {
                self.pos.store(p - 1, R);
                self.cnt.fetch_add(1, R);
                self.clear(AT_EOF);
                return true;
            }
        }
        if self.pushback.load(R) != 0 {
            return false;
        }
        self.pushback.store(0x100 | u32::from(b), R);
        self.clear(AT_EOF);
        true
    }

    /// The descriptor is in binary mode (no `FTEXT`, D767): the wide
    /// functions move a `wchar_t`'s two bytes, unconverted.
    fn binary(&self) -> bool {
        lowio::flags(self.fd()) & lowio::FTEXT == 0
    }

    /// Give back the wide character `c` of a binary stream (D767): its two
    /// bytes go in front of the next byte to read, so the next `getwc`
    /// returns `c`. They take the room before the buffer's read position
    /// (an empty buffer starts again at its base); with one byte of room
    /// the first byte takes the pushback slot. False when the slot is
    /// already taken (its byte must come first), the stream is unbuffered,
    /// or there is no room. Errors are recorded in `st`.
    pub fn unread_wide_in(&self, st: State, c: u16) -> bool {
        if !self.start_reading_in(st) || self.pushback.load(R) != 0 {
            return false;
        }
        self.ensure_buffer_in(st);
        let base = self.base.load(R);
        if base == 0 || self.flags() & UNBUFFERED != 0 {
            return false;
        }
        let [lo, hi] = c.to_le_bytes();
        let cnt = self.cnt.load(R);
        let room = if cnt == 0 { u64::from(self.size.load(R).min(2)) } else { self.pos.load(R) - base };
        let buf = GuestPtr::<u8>::new(base);
        match room {
            0 => return false,
            1 => {
                buf.write(hi);
                self.pos.store(base, R);
                self.cnt.store(cnt + 1, R);
                self.pushback.store(0x100 | u32::from(lo), R);
            }
            _ => {
                let at = (room - 2) as usize;
                buf.add(at).write(lo);
                buf.add(at + 1).write(hi);
                self.pos.store(base + room - 2, R);
                self.cnt.store(cnt + 2, R);
            }
        }
        self.clear(AT_EOF);
        true
    }

    /// Read up to `len` bytes into `dst`, errors recorded in `st`. Returns
    /// how many were read.
    pub fn read_in(&self, st: State, dst: u64, len: u64) -> u64 {
        if len == 0 || !self.start_reading_in(st) {
            return 0;
        }
        let mut done = 0;
        let pb = self.pushback.swap(0, R);
        if pb != 0 {
            ptr::write_u8(dst, pb as u8);
            done = 1;
        }
        while done < len {
            let cnt = u64::from(self.cnt.load(R));
            if cnt > 0 {
                let k = cnt.min(len - done);
                let p = self.pos.load(R);
                ptr::copy(dst + done, p, k);
                self.pos.store(p + k, R);
                self.cnt.store((cnt - k) as u32, R);
                done += k;
                continue;
            }
            if self.flags() & AT_EOF != 0 {
                break;
            }
            self.ensure_buffer_in(st);
            let size = u64::from(self.size.load(R));
            if self.flags() & UNBUFFERED == 0 && len - done >= size {
                // Large reads bypass the buffer.
                let want = (len - done).min(u64::from(i32::MAX as u32)) as u32;
                let n = lowio::read_raw(st, self.fd(), dst + done, want);
                if n <= 0 {
                    self.set(if n == 0 { AT_EOF } else { ERROR });
                    break;
                }
                done += n as u64;
                continue;
            }
            if !self.fill_in(st) {
                break;
            }
            let pb = self.pushback.swap(0, R);
            if pb != 0 {
                GuestPtr::<u8>::new(dst).add(done as usize).write(pb as u8);
                done += 1;
            }
        }
        done
    }

    /// Release the buffer and the slot; close the descriptor. False if the
    /// final flush or the close failed.
    fn close(&self) -> bool {
        self.close_in(State::App)
    }

    /// [`Stream::close`] with the flush and close errors recorded in `st`.
    fn close_in(&self, st: State) -> bool {
        let mut ok = self.flush_in(st);
        if self.flags() & OWN_BUFFER != 0 {
            heap::release(self.base.load(R));
        }
        self.base.store(0, R);
        self.cnt.store(0, R);
        self.pushback.store(0, R);
        let fd = self.fd.swap(-1, R);
        if fd >= 0 && lowio::flags(fd) & lowio::FOPEN != 0 && lowio::close_in(st, fd) != 0 {
            ok = false;
        }
        self.flags.store(0, Ordering::Release);
        ok
    }
}

/// The stream a `FILE *` names: one of ours, in use.
pub fn stream(file: u64) -> Option<&'static Stream> {
    let base = STREAMS.as_ptr() as u64;
    let size = core::mem::size_of::<Stream>() as u64;
    if file < base || !(file - base).is_multiple_of(size) || (file - base) / size >= MAX_STREAMS as u64 {
        return None;
    }
    let s = &STREAMS[((file - base) / size) as usize];
    (s.flags() & IN_USE != 0).then_some(s)
}

/// The stream for `file`, or an invalid parameter.
pub fn checked(file: u64) -> Option<&'static Stream> {
    checked_in(State::App, file)
}

/// [`checked`] reporting in `st` (D154).
fn checked_in(st: State, file: u64) -> Option<&'static Stream> {
    let s = stream(file);
    if s.is_none() {
        invalid::parameter_for(st);
        errno::set_in(st, EINVAL);
    }
    s
}

/// Run `f` with `file`'s stream locked, then end the call.
pub fn with<T>(file: u64, fail: T, f: impl FnOnce(&Stream) -> T) -> T {
    with_in(State::App, file, fail, f)
}

/// [`with`] with the check and the end of the call reporting in `st`.
pub(crate) fn with_in<T>(st: State, file: u64, fail: T, f: impl FnOnce(&Stream) -> T) -> T {
    let Some(s) = checked_in(st, file) else { return fail };
    s.lock();
    let r = f(s);
    s.end_call_in(st);
    s.unlock();
    r
}

/// [`with_in`] when `locked`, else the `_nolock` form (D894): the stream
/// checked, `f` run without the lock or the end of the call.
fn run_in<T>(st: State, file: u64, fail: T, locked: bool, f: impl FnOnce(&Stream) -> T) -> T {
    if locked {
        return with_in(st, file, fail, f);
    }
    match checked_in(st, file) {
        Some(s) => f(s),
        None => fail,
    }
}

/// Called from `DLL_PROCESS_ATTACH`, after the descriptors.
pub fn init() {
    RtlInitializeCriticalSection(TABLE_LOCK.addr());
    for (i, s) in STREAMS.iter().take(3).enumerate() {
        RtlInitializeCriticalSection(s.lock_addr());
        s.ready.store(1, R);
        s.fd.store(i as i32, R);
        s.flags.store(IN_USE | if i == 0 { READ } else { WRITE }, R);
    }
}

/// Flush every stream that is writing. False if any failed.
pub fn flush_all() -> bool {
    flush_all_in(State::App)
}

/// [`flush_all`] over the one stream table of both CRT states (D888), with
/// write errors recorded in `st`.
pub fn flush_all_in(st: State) -> bool {
    let mut ok = true;
    for s in &STREAMS {
        if s.flags() & IN_USE != 0 && s.flags() & WRITING != 0 {
            s.lock();
            ok &= s.flush_in(st);
            s.unlock();
        }
    }
    ok
}

/// A free slot for descriptor `fd` with `flags`; `None` when the table is
/// full.
fn take_slot(fd: i32, flags: u32) -> Option<&'static Stream> {
    RtlEnterCriticalSection(TABLE_LOCK.addr());
    let mut found = None;
    for s in STREAMS.iter().take(MAX_OPEN.load(R) as usize).skip(3) {
        let f = s.flags.load(Ordering::Acquire);
        if f & IN_USE == 0 {
            if s.ready.swap(1, R) == 0 {
                RtlInitializeCriticalSection(s.lock_addr());
            }
            s.fd.store(fd, R);
            s.base.store(0, R);
            s.cnt.store(0, R);
            s.pushback.store(0, R);
            s.public[0].store(0, R);
            s.public[1].store(0, R);
            s.public_cnt.store(0, R);
            s.child.store(0, R);
            s.flags.store(IN_USE | flags, Ordering::Release);
            found = Some(s);
            break;
        }
    }
    RtlLeaveCriticalSection(TABLE_LOCK.addr());
    found
}

/// A free slot for descriptor `fd` with `flags`; or `None` with `EMFILE` in
/// `st` (D154).
fn allocate_in(st: State, fd: i32, flags: u32) -> Option<&'static Stream> {
    let found = take_slot(fd, flags);
    if found.is_none() {
        errno::set_in(st, errno::EMFILE);
    }
    found
}

/// A stream over `fd` for `_popen` (D679): reading (`write` false) or
/// writing, in the mode `fd` has. 0 when the table is full (no `errno`:
/// the caller sets it in its own state).
pub fn open_child_stream(fd: i32, write: bool) -> u64 {
    take_slot(fd, if write { WRITE } else { READ }).map_or(0, Stream::addr)
}

/// Record `process` as the child `_pclose` waits for on `file`, a stream
/// [`open_child_stream`] gave.
pub fn set_child(file: u64, process: u64) {
    if let Some(s) = stream(file) {
        s.child.store(process, Ordering::Release);
    }
}

/// Close the `_popen` stream `file` (flushed, its descriptor closed) and
/// give its child process, which the caller now owns. `None`, with the
/// stream untouched, when `file` is not an open `_popen` stream.
pub fn close_child_stream(file: u64) -> Option<u64> {
    let s = stream(file)?;
    s.lock();
    let h = s.child.swap(0, Ordering::AcqRel);
    if h == 0 {
        s.unlock();
        return None;
    }
    s.close();
    s.unlock();
    Some(h)
}

// ------------------------------------------------------------- exports

/// `FILE *__acrt_iob_func(unsigned index)`
#[unsafe(no_mangle)]
pub extern "C" fn __acrt_iob_func(index: u32) -> u64 {
    STREAMS[(index as usize).min(MAX_STREAMS - 1)].addr()
}

// The calls on the `FILE` passed in below have `_o_` twins over one core
// each, which report in the OS CRT state (D154, D887).

fn fwrite_in(st: State, buffer: u64, size: u64, count: u64, file: u64) -> u64 {
    if size == 0 || count == 0 {
        return 0;
    }
    let Some(total) = size.checked_mul(count) else { return invalid::fail_in(st, 0) };
    if buffer == 0 {
        return invalid::fail_in(st, 0);
    }
    with_in(st, file, 0, |s| s.write_in(st, buffer, total) / size)
}

twin! {
    /// `size_t fwrite(const void *buffer, size_t size, size_t count, FILE *stream)`
    fwrite, _o_fwrite => fwrite_in(buffer: Ptr, size: Ptr, count: Ptr, file: Ptr) -> u64
}

fn fread_in(st: State, buffer: u64, size: u64, count: u64, file: u64) -> u64 {
    if size == 0 || count == 0 {
        return 0;
    }
    let Some(total) = size.checked_mul(count) else { return invalid::fail_in(st, 0) };
    if buffer == 0 {
        return invalid::fail_in(st, 0);
    }
    with_in(st, file, 0, |s| s.read_in(st, buffer, total) / size)
}

twin! {
    /// `size_t fread(void *buffer, size_t size, size_t count, FILE *stream)`
    fread, _o_fread => fread_in(buffer: Ptr, size: Ptr, count: Ptr, file: Ptr) -> u64
}

fn fputs_in(st: State, text: u64, file: u64) -> i32 {
    if text == 0 {
        return invalid::fail_in(st, EOF);
    }
    let n = ptr::strlen(text) as u64;
    with_in(st, file, EOF, |s| if s.write_in(st, text, n) == n { 0 } else { EOF })
}

twin! {
    /// `int fputs(const char *str, FILE *stream)`
    fputs, _o_fputs => fputs_in(text: Ptr, file: Ptr) -> i32
}

// `stdout` and `stdin` below are the one stream table's (D888): the twins
// differ in the state their errors go to.

fn puts_in(st: State, text: u64) -> i32 {
    if text == 0 {
        return invalid::fail_in(st, EOF);
    }
    let n = ptr::strlen(text) as u64;
    with_in(st, __acrt_iob_func(1), EOF, |s| {
        if s.write_in(st, text, n) == n && s.write_byte_in(st, b'\n') { 0 } else { EOF }
    })
}

twin! {
    /// `int puts(const char *str)`
    puts, _o_puts => puts_in(text: Ptr) -> i32
}

fn fputc_in(st: State, c: i32, file: u64) -> i32 {
    with_in(st, file, EOF, |s| if s.write_byte_in(st, c as u8) { i32::from(c as u8) } else { EOF })
}

twin! {
    /// `int fputc(int c, FILE *stream)`
    fputc, _o_fputc => fputc_in(c: i32, file: Ptr) -> i32
}

twin! {
    /// `int putc(int c, FILE *stream)`
    putc, _o_putc => fputc_in(c: i32, file: Ptr) -> i32
}

fn fputc_nolock_in(st: State, c: i32, file: u64) -> i32 {
    match checked_in(st, file) {
        Some(s) if s.write_byte_in(st, c as u8) => i32::from(c as u8),
        _ => EOF,
    }
}

twin! {
    /// `int _fputc_nolock(int c, FILE *stream)`
    _fputc_nolock, _o__fputc_nolock => fputc_nolock_in(c: i32, file: Ptr) -> i32
}

fn putchar_in(st: State, c: i32) -> i32 {
    fputc_in(st, c, __acrt_iob_func(1))
}

twin! {
    /// `int putchar(int c)`
    putchar, _o_putchar => putchar_in(c: i32) -> i32
}

fn fgetc_in(st: State, file: u64) -> i32 {
    with_in(st, file, EOF, |s| s.read_byte_in(st).map_or(EOF, i32::from))
}

twin! {
    /// `int fgetc(FILE *stream)`
    fgetc, _o_fgetc => fgetc_in(file: Ptr) -> i32
}

twin! {
    /// `int getc(FILE *stream)`
    getc, _o_getc => fgetc_in(file: Ptr) -> i32
}

fn fgetc_nolock_in(st: State, file: u64) -> i32 {
    checked_in(st, file).and_then(|s| s.read_byte_in(st)).map_or(EOF, i32::from)
}

twin! {
    /// `int _fgetc_nolock(FILE *stream)`
    _fgetc_nolock, _o__fgetc_nolock => fgetc_nolock_in(file: Ptr) -> i32
}

fn getchar_in(st: State) -> i32 {
    fgetc_in(st, __acrt_iob_func(0))
}

twin! {
    /// `int getchar(void)`
    getchar, _o_getchar => getchar_in() -> i32
}

twin! {
    /// `char *fgets(char *buffer, int n, FILE *stream)`: up to `n - 1` bytes,
    /// through the first newline; NULL if nothing was read.
    fgets, _o_fgets => fgets_in(buffer: Ptr, n: i32, file: Ptr) -> u64
}

fn fgets_in(st: State, buffer: u64, n: i32, file: u64) -> u64 {
    if buffer == 0 || n <= 0 {
        return invalid::fail_in(st, 0);
    }
    let out = GuestPtr::<u8>::new(buffer);
    with_in(st, file, 0, |s| {
        let mut i = 0u64;
        while i + 1 < n as u64 {
            match s.read_byte_in(st) {
                Some(b) => {
                    out.add(i as usize).write(b);
                    i += 1;
                    if b == b'\n' {
                        break;
                    }
                }
                None => break,
            }
        }
        if i == 0 {
            return 0;
        }
        out.add(i as usize).write(0);
        buffer
    })
}

twin! {
    /// `int ungetc(int c, FILE *stream)`
    ungetc, _o_ungetc => ungetc_in(c: i32, file: Ptr) -> i32
}

fn ungetc_in(st: State, c: i32, file: u64) -> i32 {
    ungetc_core(st, c, file, true)
}

fn ungetc_core(st: State, c: i32, file: u64, locked: bool) -> i32 {
    if c == EOF {
        return EOF;
    }
    run_in(st, file, EOF, locked, |s| {
        if !s.start_reading_in(st) || s.pushback.load(R) != 0 {
            return EOF;
        }
        s.pushback.store(0x100 | u32::from(c as u8), R);
        s.clear(AT_EOF);
        i32::from(c as u8)
    })
}

/// `WEOF`: `wint_t` is an `unsigned short`.
const WEOF: u16 = 0xffff;

// The wide stream calls and their OS-mode twins (D888, D890): a stream in
// ANSI text mode converts in the code page of the calling state's locale,
// and the errors go to that state's `errno` and handler. The twins of
// `fputwc`, `putwc`, `getwc`, `fgetwc` and `ungetwc` were aliases.

fn fputwc_in(st: State, c: u16, file: u64) -> u16 {
    with_in(st, file, WEOF, |s| put_wide(st, s, c))
}

twin! {
    /// `wint_t fputwc(wchar_t c, FILE *stream)`. A stream in binary mode takes
    /// the `wchar_t`'s two bytes, little-endian, unconverted (D767, native run
    /// 48496565596). A stream in ANSI text mode (minwine has no Unicode stream
    /// modes, D105) takes the character in the locale's code page, as `wctomb`
    /// converts it; one that does not map is `EILSEQ` and `WEOF` (D764).
    fputwc, _o_fputwc => fputwc_in(c: u16, file: Ptr) -> u16
}

/// `fputwc`'s write of `c` to the locked stream `s` in state `st`: `c`, or
/// `WEOF`.
fn put_wide(st: State, s: &Stream, c: u16) -> u16 {
    if s.binary() {
        let b = c.to_le_bytes();
        return if s.write_in(st, b.as_ptr() as u64, 2) == 2 { c } else { WEOF };
    }
    let Some((b, n)) = crate::locale::wide_to_mb_in(st, u32::from(c)) else {
        errno::set_in(st, crate::errno::EILSEQ);
        return WEOF;
    };
    if s.write_in(st, b.as_ptr() as u64, n as u64) == n as u64 { c } else { WEOF }
}

fn fputws_in(st: State, text: u64, file: u64) -> i32 {
    if text == 0 {
        return invalid::fail_in(st, EOF);
    }
    let p = GuestPtr::<u16>::new(text);
    with_in(st, file, EOF, |s| {
        let mut i = 0usize;
        loop {
            let c = p.add(i).read();
            if c == 0 {
                return 0;
            }
            if put_wide(st, s, c) == WEOF {
                return EOF;
            }
            i += 1;
        }
    })
}

twin! {
    /// `int fputws(const wchar_t *str, FILE *stream)` (D865, Learn "fputs,
    /// fputws"): each unit as `fputwc` writes it, under one lock; 0, or `EOF`
    /// at the first unit that fails. A NULL string or stream is an invalid
    /// parameter (`EINVAL`, `EOF`).
    fputws, _o_fputws => fputws_in(text: Ptr, file: Ptr) -> i32
}

twin! {
    /// `wint_t putwc(wchar_t c, FILE *stream)`: `fputwc`.
    putwc, _o_putwc => fputwc_in(c: u16, file: Ptr) -> u16
}

fn getwc_in(st: State, file: u64) -> u16 {
    with_in(st, file, WEOF, |s| get_wide(st, s))
}

twin! {
    /// `wint_t getwc(FILE *stream)`. A stream in binary mode gives the next two
    /// bytes as one `wchar_t`, little-endian; `WEOF` at the end, a lone last
    /// byte included (D767, native run 48496565596). A stream in ANSI text
    /// mode gives one character of the locale's code page (a UTF-8 locale's
    /// whole sequence), converted as `mbtowc` does; `WEOF` at the end, and a
    /// sequence that does not convert is `EILSEQ` and `WEOF` (D764).
    getwc, _o_getwc => getwc_in(file: Ptr) -> u16
}

/// `getwc`'s read from the locked stream `s` in state `st`: a character, or
/// `WEOF`.
fn get_wide(st: State, s: &Stream) -> u16 {
    if s.binary() {
        let Some(lo) = s.read_byte_in(st) else { return WEOF };
        let Some(hi) = s.read_byte_in(st) else { return WEOF };
        return u16::from_le_bytes([lo, hi]);
    }
    let Some(first) = s.read_byte_in(st) else { return WEOF };
    let mut bytes = [first, 0, 0, 0];
    let need = match first {
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => 1,
    };
    let utf8 = crate::locale::state_in(st).get(2) == crt::locale::Locale::Utf8;
    let mut n = 1;
    while utf8 && n < need {
        match s.read_byte_in(st) {
            Some(b) => bytes[n] = b,
            None => break,
        }
        n += 1;
    }
    match crate::locale::mb_to_wide_in(st, &bytes[..n]) {
        Some((units, count, _)) => {
            if count == 1 {
                units[0]
            } else {
                0xfffd
            }
        }
        None => {
            errno::set_in(st, crate::errno::EILSEQ);
            WEOF
        }
    }
}

fn fgetws_in(st: State, buffer: u64, n: i32, file: u64) -> u64 {
    if buffer == 0 || n <= 0 {
        return invalid::fail_in(st, 0);
    }
    let out = GuestPtr::<u16>::new(buffer);
    with_in(st, file, 0, |s| {
        let mut i = 0u64;
        while i + 1 < n as u64 {
            let c = get_wide(st, s);
            if c == WEOF {
                break;
            }
            out.add(i as usize).write(c);
            i += 1;
            if c == u16::from(b'\n') {
                break;
            }
        }
        if i == 0 {
            return 0;
        }
        out.add(i as usize).write(0);
        buffer
    })
}

twin! {
    /// `wchar_t *fgetws(wchar_t *str, int numChars, FILE *stream)` (D865, Learn
    /// "fgets, fgetws"): up to `numChars - 1` characters as `getwc` reads them,
    /// through the first newline, under one lock; NULL when nothing was read.
    /// A NULL string or stream, or `numChars <= 0`, is an invalid parameter
    /// (`EINVAL`, NULL).
    fgetws, _o_fgetws => fgetws_in(buffer: Ptr, n: i32, file: Ptr) -> u64
}

twin! {
    /// `wint_t fgetwc(FILE *stream)`: `getwc` (mingw's `getwc` is this call).
    fgetwc, _o_fgetwc => getwc_in(file: Ptr) -> u16
}

fn ungetwc_in(st: State, c: u16, file: u64) -> u16 {
    ungetwc_core(st, c, file, true)
}

fn ungetwc_core(st: State, c: u16, file: u64, locked: bool) -> u16 {
    if c == WEOF {
        return WEOF;
    }
    if stream(file).is_some_and(Stream::binary) {
        return run_in(st, file, WEOF, locked, |s| if s.unread_wide_in(st, c) { c } else { WEOF });
    }
    let Some((b, 1)) = crate::locale::wide_to_mb_in(st, u32::from(c)) else { return WEOF };
    if ungetc_core(st, i32::from(b[0]), file, locked) == EOF { WEOF } else { c }
}

twin! {
    /// `wint_t ungetwc(wint_t c, FILE *stream)`. On a stream in binary mode
    /// the whole `wchar_t` goes back, so the next `getwc` returns it (D767,
    /// native run 48496565596; [`Stream::unread_wide_in`]). On a stream in
    /// ANSI text mode the character's bytes in the locale's code page go back;
    /// minwine keeps one pushed-back byte there, so a character of more than
    /// one byte is `WEOF` (D764).
    ungetwc, _o_ungetwc => ungetwc_in(c: u16, file: Ptr) -> u16
}

fn fflush_in(st: State, file: u64) -> i32 {
    if file == 0 {
        return if flush_all_in(st) { 0 } else { EOF };
    }
    with_in(st, file, EOF, |s| if s.flush_in(st) { 0 } else { EOF })
}

twin! {
    /// `int fflush(FILE *stream)`: NULL flushes every stream of the one
    /// table (D888).
    fflush, _o_fflush => fflush_in(file: Ptr) -> i32
}

fn flushall_in(st: State) -> i32 {
    flush_all_in(st);
    STREAMS.iter().filter(|s| s.flags() & IN_USE != 0).count() as i32
}

twin! {
    /// `int _flushall(void)`: the number of open streams.
    _flushall, _o__flushall => flushall_in() -> i32
}

const IOFBF: i32 = 0x0000;
const IOLBF: i32 = 0x0040;
const IONBF: i32 = 0x0004;

twin! {
    /// `int setvbuf(FILE *stream, char *buffer, int mode, size_t size)`
    setvbuf, _o_setvbuf => setvbuf_in(file: Ptr, buffer: Ptr, mode: i32, size: Ptr) -> i32
}

fn setvbuf_in(st: State, file: u64, buffer: u64, mode: i32, size: u64) -> i32 {
    if mode != IOFBF && mode != IOLBF && mode != IONBF {
        return invalid::fail_in(st, -1);
    }
    if mode != IONBF && !(2..=i32::MAX as u64).contains(&size) {
        return invalid::fail_in(st, -1);
    }
    with_in(st, file, -1, |s| {
        s.flush_in(st);
        if s.flags() & OWN_BUFFER != 0 {
            heap::release(s.base.load(R));
        }
        s.clear(OWN_BUFFER | USER_BUFFER | UNBUFFERED);
        s.base.store(0, R);
        s.cnt.store(0, R);
        s.set(SETVBUF);
        if mode == IONBF {
            s.set(UNBUFFERED);
            return 0;
        }
        let size = size & !1;
        let (b, own) = if buffer == 0 { (heap::alloc_in(st, size, false), true) } else { (buffer, false) };
        if b == 0 {
            return -1;
        }
        s.base.store(b, R);
        s.pos.store(b, R);
        s.size.store(size.min(u64::from(u32::MAX)) as u32, R);
        s.set(if own { OWN_BUFFER } else { USER_BUFFER });
        0
    })
}

fn setbuf_in(st: State, file: u64, buffer: u64) {
    if buffer == 0 {
        setvbuf_in(st, file, 0, IONBF, 0);
    } else {
        setvbuf_in(st, file, buffer, IOFBF, 512);
    }
}

twin! {
    /// `void setbuf(FILE *stream, char *buffer)`
    setbuf, _o_setbuf => setbuf_in(file: Ptr, buffer: Ptr)
}

fn fclose_in(st: State, file: u64) -> i32 {
    let Some(s) = checked_in(st, file) else { return EOF };
    s.lock();
    let ok = s.close_in(st);
    s.unlock();
    if ok { 0 } else { EOF }
}

twin! {
    /// `int fclose(FILE *stream)`: either state's stream (D888).
    fclose, _o_fclose => fclose_in(file: Ptr) -> i32
}

fn fcloseall_in(st: State) -> i32 {
    let mut n = 0;
    for s in STREAMS.iter().skip(3) {
        if s.flags() & IN_USE != 0 {
            s.lock();
            s.close_in(st);
            s.unlock();
            n += 1;
        }
    }
    n
}

twin! {
    /// `int _fcloseall(void)`: closes every stream of the one table but
    /// the standard ones (D888).
    _fcloseall, _o__fcloseall => fcloseall_in() -> i32
}

fn fileno_in(st: State, file: u64) -> i32 {
    checked_in(st, file).map_or(-1, |s| s.fd())
}

twin! {
    /// `int _fileno(FILE *stream)`
    _fileno, _o__fileno => fileno_in(file: Ptr) -> i32
}

fn feof_in(st: State, file: u64) -> i32 {
    checked_in(st, file)
        .map_or(0, |s| (s.flags() & AT_EOF != 0 && s.cnt.load(R) == 0 && s.pushback.load(R) == 0) as i32)
}

twin! {
    /// `int feof(FILE *stream)`
    feof, _o_feof => feof_in(file: Ptr) -> i32
}

fn ferror_in(st: State, file: u64) -> i32 {
    checked_in(st, file).map_or(0, |s| s.failed() as i32)
}

twin! {
    /// `int ferror(FILE *stream)`
    ferror, _o_ferror => ferror_in(file: Ptr) -> i32
}

fn clearerr_in(st: State, file: u64) {
    if let Some(s) = checked_in(st, file) {
        s.lock();
        s.clear(ERROR | AT_EOF);
        s.unlock();
    }
}

twin! {
    /// `void clearerr(FILE *stream)`
    clearerr, _o_clearerr => clearerr_in(file: Ptr)
}

fn clearerr_s_in(st: State, file: u64) -> i32 {
    let Some(s) = checked_in(st, file) else { return EINVAL };
    s.lock();
    s.clear(ERROR | AT_EOF);
    s.unlock();
    0
}

twin! {
    /// `errno_t clearerr_s(FILE *stream)` (D865, Learn "clearerr_s"):
    /// `clearerr`, 0; a NULL stream is an invalid parameter (`EINVAL`).
    clearerr_s, _o_clearerr_s => clearerr_s_in(file: Ptr) -> i32
}

fn lock_file_in(st: State, file: u64) {
    if let Some(s) = checked_in(st, file) {
        s.lock();
    }
}

twin! {
    /// `void _lock_file(FILE *stream)`
    _lock_file, _o__lock_file => lock_file_in(file: Ptr)
}

fn unlock_file_in(st: State, file: u64) {
    if let Some(s) = checked_in(st, file) {
        s.unlock();
    }
}

twin! {
    /// `void _unlock_file(FILE *stream)`
    _unlock_file, _o__unlock_file => unlock_file_in(file: Ptr)
}

twin! {
    /// `int _fseeki64(FILE *stream, __int64 offset, int origin)`
    _fseeki64, _o__fseeki64 => fseeki64_in(file: Ptr, offset: i64, origin: i32) -> i32
}

fn fseeki64_in(st: State, file: u64, offset: i64, origin: i32) -> i32 {
    fseek_core(st, file, offset, origin, true)
}

fn fseek_core(st: State, file: u64, offset: i64, origin: i32, locked: bool) -> i32 {
    if !(0..=2).contains(&origin) {
        return invalid::fail_in(st, -1);
    }
    run_in(st, file, -1, locked, |s| {
        // A relative seek counts from the position the program sees.
        let mut offset = offset;
        if origin == 1 && s.flags() & READING != 0 {
            offset -= i64::from(s.cnt.load(R)) + i64::from(s.pushback.load(R) != 0);
        }
        if !s.flush_in(st) {
            return -1;
        }
        s.cnt.store(0, R);
        s.pushback.store(0, R);
        s.clear(AT_EOF);
        if s.flags() & UPDATE != 0 {
            s.clear(READING | WRITING);
        }
        if lowio::lseeki64_in(st, s.fd(), offset, origin) < 0 { -1 } else { 0 }
    })
}

fn fseek_in(st: State, file: u64, offset: i32, origin: i32) -> i32 {
    fseeki64_in(st, file, i64::from(offset), origin)
}

twin! {
    /// `int fseek(FILE *stream, long offset, int origin)`
    fseek, _o_fseek => fseek_in(file: Ptr, offset: i32, origin: i32) -> i32
}

twin! {
    /// `__int64 _ftelli64(FILE *stream)`: in text mode the position is the
    /// file's, so a read buffer holding translated line ends is counted in
    /// bytes delivered, not bytes read (partial).
    _ftelli64, _o__ftelli64 => ftelli64_in(file: Ptr) -> i64
}

fn ftelli64_in(st: State, file: u64) -> i64 {
    ftell_core(st, file, true)
}

fn ftell_core(st: State, file: u64, locked: bool) -> i64 {
    run_in(st, file, -1, locked, |s| {
        let pos = lowio::lseeki64_in(st, s.fd(), 0, 1);
        if pos < 0 {
            return -1;
        }
        let f = s.flags();
        if f & WRITING != 0 {
            pos + i64::from(s.cnt.load(R))
        } else if f & READING != 0 {
            pos - i64::from(s.cnt.load(R)) - i64::from(s.pushback.load(R) != 0)
        } else {
            pos
        }
    })
}

fn ftell_in(st: State, file: u64) -> i32 {
    ftell32(st, ftelli64_in(st, file))
}

/// `ftell`'s `long` of the position `p`: -1 with `EINVAL` past `LONG_MAX`.
fn ftell32(st: State, p: i64) -> i32 {
    if p > i64::from(i32::MAX) {
        errno::set_in(st, EINVAL);
        return -1;
    }
    p as i32
}

twin! {
    /// `long ftell(FILE *stream)`
    ftell, _o_ftell => ftell_in(file: Ptr) -> i32
}

fn fgetpos_in(st: State, file: u64, pos: u64) -> i32 {
    if file == 0 || pos == 0 {
        return invalid::fail_in(st, -1);
    }
    let p = ftelli64_in(st, file);
    if p < 0 {
        return -1;
    }
    ptr::write_u64(pos, p as u64);
    0
}

twin! {
    /// `int fgetpos(FILE *stream, fpos_t *pos)`: `fpos_t` is a 64-bit file
    /// position, as `_ftelli64` gives it.
    fgetpos, _o_fgetpos => fgetpos_in(file: Ptr, pos: Ptr) -> i32
}

fn fsetpos_in(st: State, file: u64, pos: u64) -> i32 {
    if file == 0 || pos == 0 {
        return invalid::fail_in(st, -1);
    }
    fseeki64_in(st, file, ptr::read_u64(pos) as i64, 0)
}

twin! {
    /// `int fsetpos(FILE *stream, const fpos_t *pos)`
    fsetpos, _o_fsetpos => fsetpos_in(file: Ptr, pos: Ptr) -> i32
}

/// `errno_t _get_stream_buffer_pointers(FILE *stream, char ***base,
/// char ***ptr, int **count)`: the C++ library's `basic_filebuf` reads and
/// writes through these. They name per-stream storage that always
/// describes an empty buffer, so the library falls back to the stream
/// functions, which hold the real buffer (D178). Any of the three outputs
/// may be NULL.
fn stream_buffer_pointers_in(st: State, file: u64, base: u64, next: u64, count: u64) -> i32 {
    let Some(s) = checked_in(st, file) else { return EINVAL };
    if base != 0 {
        ptr::write_ptr(base, s.public[0].addr());
    }
    if next != 0 {
        ptr::write_ptr(next, s.public[1].addr());
    }
    if count != 0 {
        ptr::write_ptr(count, s.public_cnt.as_ptr() as u64);
    }
    0
}

twin! {
    /// `errno_t _get_stream_buffer_pointers(FILE *stream, char ***base,
    /// char ***ptr, int **count)`: see [`stream_buffer_pointers_in`].
    _get_stream_buffer_pointers, _o__get_stream_buffer_pointers =>
        stream_buffer_pointers_in(file: Ptr, base: Ptr, next: Ptr, count: Ptr) -> i32
}

fn rewind_in(st: State, file: u64) {
    if fseeki64_in(st, file, 0, 0) == 0
        && let Some(s) = stream(file)
    {
        s.clear(ERROR);
    }
}

twin! {
    /// `void rewind(FILE *stream)`
    rewind, _o_rewind => rewind_in(file: Ptr)
}

// ------------------------------------------------------ D894: the `_nolock`
// forms, each over its locked function's core without the lock or the end
// of the call (Learn: "identical ... except that they aren't protected from
// interference by other threads"), and the character and word calls.

fn fwrite_nolock_in(st: State, buffer: u64, size: u64, count: u64, file: u64) -> u64 {
    if size == 0 || count == 0 {
        return 0;
    }
    let Some(total) = size.checked_mul(count) else { return invalid::fail_in(st, 0) };
    if buffer == 0 {
        return invalid::fail_in(st, 0);
    }
    run_in(st, file, 0, false, |s| s.write_in(st, buffer, total) / size)
}

twin! {
    /// `size_t _fwrite_nolock(const void *buffer, size_t size, size_t count,
    /// FILE *stream)` (D894)
    _fwrite_nolock, _o__fwrite_nolock => fwrite_nolock_in(buffer: Ptr, size: Ptr, count: Ptr, file: Ptr) -> u64
}

fn fread_nolock_in(st: State, buffer: u64, size: u64, count: u64, file: u64) -> u64 {
    if size == 0 || count == 0 {
        return 0;
    }
    let Some(total) = size.checked_mul(count) else { return invalid::fail_in(st, 0) };
    if buffer == 0 {
        return invalid::fail_in(st, 0);
    }
    run_in(st, file, 0, false, |s| s.read_in(st, buffer, total) / size)
}

twin! {
    /// `size_t _fread_nolock(void *buffer, size_t size, size_t count, FILE
    /// *stream)` (D894)
    _fread_nolock, _o__fread_nolock => fread_nolock_in(buffer: Ptr, size: Ptr, count: Ptr, file: Ptr) -> u64
}

/// `fread_s` and `_fread_nolock_s` (D894, Learn "fread_s"): a size or count
/// of 0 reads nothing (0, the buffer unchanged); a NULL buffer or stream is
/// an invalid parameter (`EINVAL`, 0). Inferred: a request larger than
/// `bufferSize` is `ERANGE` with the handler, the buffer zeroed and nothing
/// read.
fn fread_s_core(st: State, buffer: u64, buffer_size: u64, request: (u64, u64), file: u64, locked: bool) -> u64 {
    let (size, count) = request;
    if size == 0 || count == 0 {
        return 0;
    }
    if buffer == 0 {
        return invalid::fail_in(st, 0);
    }
    if checked_in(st, file).is_none() {
        return 0;
    }
    let Some(total) = size.checked_mul(count).filter(|&t| t <= buffer_size) else {
        ptr::fill(buffer, buffer_size, 0);
        invalid::parameter_for(st);
        errno::set_in(st, errno::ERANGE);
        return 0;
    };
    run_in(st, file, 0, locked, |s| s.read_in(st, buffer, total) / size)
}

fn fread_s_in(st: State, buffer: u64, buffer_size: u64, size: u64, count: u64, file: u64) -> u64 {
    fread_s_core(st, buffer, buffer_size, (size, count), file, true)
}

twin! {
    /// `size_t fread_s(void *buffer, size_t bufferSize, size_t elementSize,
    /// size_t count, FILE *stream)` (D894)
    fread_s, _o_fread_s => fread_s_in(buffer: Ptr, buffer_size: Ptr, size: Ptr, count: Ptr, file: Ptr) -> u64
}

fn fread_nolock_s_in(st: State, buffer: u64, buffer_size: u64, size: u64, count: u64, file: u64) -> u64 {
    fread_s_core(st, buffer, buffer_size, (size, count), file, false)
}

twin! {
    /// `size_t _fread_nolock_s(void *buffer, size_t bufferSize, size_t
    /// elementSize, size_t count, FILE *stream)` (D894)
    _fread_nolock_s, _o__fread_nolock_s =>
        fread_nolock_s_in(buffer: Ptr, buffer_size: Ptr, size: Ptr, count: Ptr, file: Ptr) -> u64
}

fn fclose_nolock_in(st: State, file: u64) -> i32 {
    let Some(s) = checked_in(st, file) else { return EOF };
    if s.close_in(st) { 0 } else { EOF }
}

twin! {
    /// `int _fclose_nolock(FILE *stream)` (D894)
    _fclose_nolock, _o__fclose_nolock => fclose_nolock_in(file: Ptr) -> i32
}

fn fflush_nolock_in(st: State, file: u64) -> i32 {
    if file == 0 {
        // Inferred: NULL flushes every stream, as `fflush(NULL)`.
        return if flush_all_in(st) { 0 } else { EOF };
    }
    run_in(st, file, EOF, false, |s| if s.flush_in(st) { 0 } else { EOF })
}

twin! {
    /// `int _fflush_nolock(FILE *stream)` (D894)
    _fflush_nolock, _o__fflush_nolock => fflush_nolock_in(file: Ptr) -> i32
}

fn fseek_nolock_in(st: State, file: u64, offset: i32, origin: i32) -> i32 {
    fseek_core(st, file, i64::from(offset), origin, false)
}

twin! {
    /// `int _fseek_nolock(FILE *stream, long offset, int origin)` (D894)
    _fseek_nolock, _o__fseek_nolock => fseek_nolock_in(file: Ptr, offset: i32, origin: i32) -> i32
}

fn fseeki64_nolock_in(st: State, file: u64, offset: i64, origin: i32) -> i32 {
    fseek_core(st, file, offset, origin, false)
}

twin! {
    /// `int _fseeki64_nolock(FILE *stream, __int64 offset, int origin)` (D894)
    _fseeki64_nolock, _o__fseeki64_nolock => fseeki64_nolock_in(file: Ptr, offset: i64, origin: i32) -> i32
}

fn ftell_nolock_in(st: State, file: u64) -> i32 {
    ftell32(st, ftell_core(st, file, false))
}

twin! {
    /// `long _ftell_nolock(FILE *stream)` (D894)
    _ftell_nolock, _o__ftell_nolock => ftell_nolock_in(file: Ptr) -> i32
}

fn ftelli64_nolock_in(st: State, file: u64) -> i64 {
    ftell_core(st, file, false)
}

twin! {
    /// `__int64 _ftelli64_nolock(FILE *stream)` (D894)
    _ftelli64_nolock, _o__ftelli64_nolock => ftelli64_nolock_in(file: Ptr) -> i64
}

twin! {
    /// `int _getc_nolock(FILE *stream)` (D894): `_fgetc_nolock`.
    _getc_nolock, _o__getc_nolock => fgetc_nolock_in(file: Ptr) -> i32
}

twin! {
    /// `int _putc_nolock(int c, FILE *stream)` (D894): `_fputc_nolock`.
    _putc_nolock, _o__putc_nolock => fputc_nolock_in(c: i32, file: Ptr) -> i32
}

fn ungetc_nolock_in(st: State, c: i32, file: u64) -> i32 {
    ungetc_core(st, c, file, false)
}

twin! {
    /// `int _ungetc_nolock(int c, FILE *stream)` (D894)
    _ungetc_nolock, _o__ungetc_nolock => ungetc_nolock_in(c: i32, file: Ptr) -> i32
}

fn ungetwc_nolock_in(st: State, c: u16, file: u64) -> u16 {
    ungetwc_core(st, c, file, false)
}

twin! {
    /// `wint_t _ungetwc_nolock(wint_t c, FILE *stream)` (D894)
    _ungetwc_nolock, _o__ungetwc_nolock => ungetwc_nolock_in(c: u16, file: Ptr) -> u16
}

fn getwc_nolock_in(st: State, file: u64) -> u16 {
    run_in(st, file, WEOF, false, |s| get_wide(st, s))
}

twin! {
    /// `wint_t _fgetwc_nolock(FILE *stream)` (D894): `getwc`'s read.
    _fgetwc_nolock, _o__fgetwc_nolock => getwc_nolock_in(file: Ptr) -> u16
}

twin! {
    /// `wint_t _getwc_nolock(FILE *stream)` (D894)
    _getwc_nolock, _o__getwc_nolock => getwc_nolock_in(file: Ptr) -> u16
}

fn putwc_nolock_in(st: State, c: u16, file: u64) -> u16 {
    run_in(st, file, WEOF, false, |s| put_wide(st, s, c))
}

twin! {
    /// `wint_t _fputwc_nolock(wchar_t c, FILE *stream)` (D894): `fputwc`'s
    /// write.
    _fputwc_nolock, _o__fputwc_nolock => putwc_nolock_in(c: u16, file: Ptr) -> u16
}

twin! {
    /// `wint_t _putwc_nolock(wchar_t c, FILE *stream)` (D894)
    _putwc_nolock, _o__putwc_nolock => putwc_nolock_in(c: u16, file: Ptr) -> u16
}

// `stdin` and `stdout` of the one stream table (D888), as `getchar`.

twin! {
    /// `int _fgetchar(void)` (D894): `getchar`.
    _fgetchar, _o__fgetchar => getchar_in() -> i32
}

twin! {
    /// `int _fputchar(int c)` (D894): `putchar`.
    _fputchar, _o__fputchar => putchar_in(c: i32) -> i32
}

fn getwchar_in(st: State) -> u16 {
    getwc_in(st, __acrt_iob_func(0))
}

twin! {
    /// `wint_t getwchar(void)` (D894): `getwc(stdin)`.
    getwchar, _o_getwchar => getwchar_in() -> u16
}

twin! {
    /// `wint_t _fgetwchar(void)` (D894): `getwchar`.
    _fgetwchar, _o__fgetwchar => getwchar_in() -> u16
}

fn putwchar_in(st: State, c: u16) -> u16 {
    fputwc_in(st, c, __acrt_iob_func(1))
}

twin! {
    /// `wint_t putwchar(wchar_t c)` (D894): `fputwc(c, stdout)`.
    putwchar, _o_putwchar => putwchar_in(c: u16) -> u16
}

twin! {
    /// `wint_t _fputwchar(wchar_t c)` (D894): `putwchar`.
    _fputwchar, _o__fputwchar => putwchar_in(c: u16) -> u16
}

fn getw_in(st: State, file: u64) -> i32 {
    with_in(st, file, EOF, |s| {
        let mut word = 0i32;
        if s.read_in(st, ptr::addr_of(&mut word), 4) == 4 { word } else { EOF }
    })
}

twin! {
    /// `int _getw(FILE *stream)` (D894, Learn "_getw"): the next `int`'s four
    /// bytes, unconverted; `EOF` at the end or after an error (`feof` and
    /// `ferror` tell them from a stored -1).
    _getw, _o__getw => getw_in(file: Ptr) -> i32
}

fn putw_in(st: State, value: i32, file: u64) -> i32 {
    with_in(st, file, EOF, |s| {
        let mut word = value;
        if s.write_in(st, ptr::addr_of(&mut word), 4) == 4 { value } else { EOF }
    })
}

twin! {
    /// `int _putw(int binint, FILE *stream)` (D894, Learn "_putw"): its four
    /// bytes, unconverted; `binint`, or `EOF` after an error.
    _putw, _o__putw => putw_in(value: i32, file: Ptr) -> i32
}

fn putws_in(st: State, text: u64) -> i32 {
    if text == 0 {
        return invalid::fail_in(st, i32::from(WEOF));
    }
    let p = GuestPtr::<u16>::new(text);
    with_in(st, __acrt_iob_func(1), i32::from(WEOF), |s| {
        let mut i = 0usize;
        loop {
            let c = p.add(i).read();
            if c == 0 {
                break;
            }
            if put_wide(st, s, c) == WEOF {
                return i32::from(WEOF);
            }
            i += 1;
        }
        if put_wide(st, s, u16::from(b'\n')) == WEOF { i32::from(WEOF) } else { 0 }
    })
}

twin! {
    /// `int _putws(const wchar_t *str)` (D894, Learn "puts, _putws"): the
    /// string and a newline on `stdout`, each unit as `fputwc` writes it;
    /// 0, or `WEOF` after an error. A NULL string is an invalid parameter
    /// (`EINVAL`, `WEOF`).
    _putws, _o__putws => putws_in(text: Ptr) -> i32
}

/// Read a line of `stdin` into `buffer` (`unit`-byte units, at most `room`
/// before the terminator) under one lock: `Some(n)` with the newline
/// dropped, `None` when the end came before any character; a line longer
/// than `room` is `Some(room + 1)` and the rest of it consumed (inferred).
fn read_line(st: State, buffer: u64, room: u64, unit: u64) -> Option<u64> {
    with_in(st, __acrt_iob_func(0), None, |s| {
        let mut n = 0u64;
        let mut any = false;
        loop {
            let c = if unit == 2 {
                let w = get_wide(st, s);
                if w == WEOF {
                    break;
                }
                w
            } else {
                match s.read_byte_in(st) {
                    Some(b) => u16::from(b),
                    None => break,
                }
            };
            any = true;
            if c == u16::from(b'\n') {
                break;
            }
            if n < room {
                if unit == 2 {
                    GuestPtr::<u16>::new(buffer).add(n as usize).write(c);
                } else {
                    GuestPtr::<u8>::new(buffer).add(n as usize).write(c as u8);
                }
            }
            n += 1;
        }
        if !any || s.failed() && n == 0 {
            return None;
        }
        Some(n.min(room + 1))
    })
}

fn terminate_at(buffer: u64, n: u64, unit: u64) {
    if unit == 2 {
        GuestPtr::<u16>::new(buffer).add(n as usize).write(0);
    } else {
        GuestPtr::<u8>::new(buffer).add(n as usize).write(0);
    }
}

/// `gets` and `_getws` (D894, Learn "gets, _getws"): a line of `stdin`
/// without its newline, the buffer unbounded; NULL at the end before any
/// character (the buffer then holds an empty string, inferred from
/// `gets_s`) or after an error. A NULL buffer is an invalid parameter
/// (`EINVAL`, NULL).
fn gets_core(st: State, buffer: u64, unit: u64) -> u64 {
    if buffer == 0 {
        return invalid::fail_in(st, 0);
    }
    match read_line(st, buffer, u64::MAX - 1, unit) {
        Some(n) => {
            terminate_at(buffer, n, unit);
            buffer
        }
        None => {
            terminate_at(buffer, 0, unit);
            0
        }
    }
}

fn gets_in(st: State, buffer: u64) -> u64 {
    gets_core(st, buffer, 1)
}

twin! {
    /// `char *gets(char *buffer)` (D894)
    gets, _o_gets => gets_in(buffer: Ptr) -> u64
}

fn getws_in(st: State, buffer: u64) -> u64 {
    gets_core(st, buffer, 2)
}

twin! {
    /// `wchar_t *_getws(wchar_t *buffer)` (D894)
    _getws, _o__getws => getws_in(buffer: Ptr) -> u64
}

/// `gets_s` and `_getws_s` (D894, Learn "gets_s, _getws_s"): a NULL buffer,
/// a size of 0 or a line that does not fit with its terminator is an
/// invalid parameter: NULL and `ERANGE`, as Learn says for all three (the
/// buffer emptied when there is one; the rest of a long line consumed,
/// inferred). The end before any character stores an empty string and
/// returns NULL.
fn gets_s_core(st: State, buffer: u64, size: u64, unit: u64) -> u64 {
    if buffer == 0 || size == 0 {
        invalid::parameter_for(st);
        errno::set_in(st, errno::ERANGE);
        return 0;
    }
    match read_line(st, buffer, size - 1, unit) {
        Some(n) if n < size => {
            terminate_at(buffer, n, unit);
            buffer
        }
        Some(_) => {
            terminate_at(buffer, 0, unit);
            invalid::parameter_for(st);
            errno::set_in(st, errno::ERANGE);
            0
        }
        None => {
            terminate_at(buffer, 0, unit);
            0
        }
    }
}

fn gets_s_in(st: State, buffer: u64, size: u64) -> u64 {
    gets_s_core(st, buffer, size, 1)
}

twin! {
    /// `char *gets_s(char *buffer, size_t sizeInCharacters)` (D894)
    gets_s, _o_gets_s => gets_s_in(buffer: Ptr, size: Ptr) -> u64
}

fn getws_s_in(st: State, buffer: u64, size: u64) -> u64 {
    gets_s_core(st, buffer, size, 2)
}

twin! {
    /// `wchar_t *_getws_s(wchar_t *buffer, size_t sizeInCharacters)` (D894)
    _getws_s, _o__getws_s => getws_s_in(buffer: Ptr, size: Ptr) -> u64
}

// ------------------------------------------------------------- opening

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const SHARE_READ_WRITE: u32 = 0x3;
const CREATE_NEW: u32 = 1;
const CREATE_ALWAYS: u32 = 2;
const OPEN_EXISTING: u32 = 3;
const OPEN_ALWAYS: u32 = 4;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;

/// A parsed `fopen` mode.
struct Mode {
    flags: u32,
    access: u32,
    disposition: u32,
    append: bool,
    text: bool,
}

/// Parse a mode string (`r`, `w`, `a`, then `+`, `b`, `t`, `x`, and the
/// accepted hints `c`, `n`, `N`, `S`, `R`, `T`, `D`). Unicode encodings
/// (`ccs=`) come with the Unicode text modes (D105). Neither `b` nor `t`
/// takes `st`'s `_fmode` (D888: the OS state has its own).
fn parse_mode(st: State, get: impl Fn(usize) -> u32) -> Option<Mode> {
    let (mut m, rest) = match get(0) as u8 {
        b'r' => (Mode { flags: READ, access: GENERIC_READ, disposition: OPEN_EXISTING, append: false, text: true }, 1),
        b'w' => {
            (Mode { flags: WRITE, access: GENERIC_WRITE, disposition: CREATE_ALWAYS, append: false, text: true }, 1)
        }
        b'a' => (Mode { flags: WRITE, access: GENERIC_WRITE, disposition: OPEN_ALWAYS, append: true, text: true }, 1),
        _ => return None,
    };
    m.text = crate::startup::fmode_in(st) & O_BINARY == 0;
    let mut i = rest;
    let (mut plus, mut bt, mut x) = (false, false, false);
    loop {
        match get(i) {
            0 => break,
            c if c == u32::from(b'+') && !plus => {
                plus = true;
                m.flags = UPDATE;
                m.access = GENERIC_READ | GENERIC_WRITE;
            }
            c if (c == u32::from(b'b') || c == u32::from(b't')) && !bt => {
                bt = true;
                m.text = c == u32::from(b't');
            }
            c if c == u32::from(b'x') && !x && m.disposition == CREATE_ALWAYS => {
                x = true;
                m.disposition = CREATE_NEW;
            }
            c if c == u32::from(b' ') => {}
            c if b"cnNSRTD".iter().any(|&h| u32::from(h) == c) => {}
            _ => return None,
        }
        i += 1;
    }
    Some(m)
}

/// Open the wide path `path` with `mode` and the sharing `share`: a new
/// descriptor, or -1 with the OS error recorded in `st`.
fn open_fd(st: State, path: u64, mode: &Mode, share: u32) -> i32 {
    let h = CreateFileW(path, mode.access, share, 0, mode.disposition, FILE_ATTRIBUTE_NORMAL, 0);
    if h == u64::MAX {
        lowio::set_os_error_in(st, GetLastError());
        return -1;
    }
    let mut f = 0;
    if mode.append {
        f |= lowio::FAPPEND;
    }
    if mode.text {
        f |= lowio::FTEXT;
    }
    let fd = lowio::allocate_in(st, h, f);
    if fd < 0 {
        crate::imports::CloseHandle(h);
    }
    fd
}

/// Open the wide path `path` with `mode`; the stream or 0, the errors in
/// `st`.
fn open(st: State, path: u64, mode: Mode) -> u64 {
    open_shared(st, path, mode, SHARE_READ_WRITE)
}

fn open_shared(st: State, path: u64, mode: Mode, share: u32) -> u64 {
    let fd = open_fd(st, path, &mode, share);
    if fd < 0 {
        return 0;
    }
    match allocate_in(st, fd, mode.flags) {
        Some(s) => s.addr(),
        None => {
            lowio::close_in(st, fd);
            0
        }
    }
}

/// A narrow path converted to UTF-16 with ACP or the selected UTF-8 locale, in a heap
/// block the caller frees.
pub fn widen(path: u64) -> u64 {
    widen_in(State::App, path)
}

/// [`widen`] in CRT state `st`: the file code page of `st`'s locale, a
/// failure recorded in `st` (D888, D890).
pub fn widen_in(st: State, path: u64) -> u64 {
    let cp = crate::locale::file_codepage_in(st);
    let n = MultiByteToWideChar(cp, 0, path, -1, 0, 0);
    if n <= 0 {
        lowio::set_os_error_in(st, GetLastError());
        return 0;
    }
    let w = heap::alloc_in(st, 2 * n as u64, false);
    if w != 0 {
        MultiByteToWideChar(cp, 0, path, -1, w, n);
    }
    w
}

/// The wide mode string at `mode`, parsed with `st`'s `_fmode`.
fn wide_mode(st: State, mode: u64) -> Option<Mode> {
    parse_mode(st, |i| u32::from(GuestPtr::<u16>::new(mode).add(i).read()))
}

/// The narrow mode string at `mode`, parsed with `st`'s `_fmode`.
fn narrow_mode(st: State, mode: u64) -> Option<Mode> {
    parse_mode(st, |i| u32::from(GuestPtr::<u8>::new(mode).add(i).read()))
}

fn wfopen_in(st: State, path: u64, mode: u64) -> u64 {
    if path == 0 || mode == 0 {
        return invalid::fail_in(st, 0);
    }
    let Some(m) = wide_mode(st, mode) else { return invalid::fail_in(st, 0) };
    open(st, path, m)
}

twin! {
    /// `FILE *_wfopen(const wchar_t *path, const wchar_t *mode)`: the twin
    /// opens in the OS state's `_fmode` (D888) into the one stream table.
    _wfopen, _o__wfopen => wfopen_in(path: Ptr, mode: Ptr) -> u64
}

// The narrow-name opens and their OS-mode twins (D888, D890): the twin
// widens the name with the file code page of the OS locale, takes the OS
// state's `_fmode` and reports in the OS state, into the one stream table.

fn fopen_in(st: State, path: u64, mode: u64) -> u64 {
    if path == 0 || mode == 0 {
        return invalid::fail_in(st, 0);
    }
    let Some(m) = narrow_mode(st, mode) else { return invalid::fail_in(st, 0) };
    let w = widen_in(st, path);
    if w == 0 {
        return 0;
    }
    let r = open(st, w, m);
    heap::release(w);
    r
}

twin! {
    /// `FILE *fopen(const char *path, const char *mode)`
    fopen, _o_fopen => fopen_in(path: Ptr, mode: Ptr) -> u64
}

fn fopen_s_in(st: State, result: u64, path: u64, mode: u64) -> i32 {
    if result == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let f = fopen_in(st, path, mode);
    ptr::write_ptr(result, f);
    if f == 0 { errno::get_in(st) } else { 0 }
}

twin! {
    /// `errno_t fopen_s(FILE **result, const char *path, const char *mode)`
    fopen_s, _o_fopen_s => fopen_s_in(result: Ptr, path: Ptr, mode: Ptr) -> i32
}

fn wfopen_s_in(st: State, result: u64, path: u64, mode: u64) -> i32 {
    if result == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let f = wfopen_in(st, path, mode);
    ptr::write_ptr(result, f);
    if f == 0 { errno::get_in(st) } else { 0 }
}

twin! {
    /// `errno_t _wfopen_s(FILE **result, const wchar_t *path, const wchar_t
    /// *mode)` (D764): `_wfopen`, the stream in `*result`. The twin was an
    /// alias; it is `_o__wfopen`'s now (D888).
    _wfopen_s, _o__wfopen_s => wfopen_s_in(result: Ptr, path: Ptr, mode: Ptr) -> i32
}

/// The `CreateFileW` sharing for a `_fsopen` share flag (`_SH_DENYRW`,
/// `_SH_DENYWR`, `_SH_DENYRD`, `_SH_DENYNO`), or `None`.
fn share_of(shflag: i32) -> Option<u32> {
    match shflag {
        0x10 => Some(0),
        0x20 => Some(1),
        0x30 => Some(2),
        0x40 => Some(SHARE_READ_WRITE),
        _ => None,
    }
}

fn fsopen_in(st: State, path: u64, mode: u64, shflag: i32) -> u64 {
    if path == 0 || mode == 0 || ptr::read_u8(mode) == 0 {
        return invalid::fail_in(st, 0);
    }
    let Some(m) = narrow_mode(st, mode) else { return invalid::fail_in(st, 0) };
    let Some(share) = share_of(shflag) else { return invalid::fail_in(st, 0) };
    let w = widen_in(st, path);
    if w == 0 {
        return 0;
    }
    let r = open_shared(st, w, m, share);
    heap::release(w);
    r
}

twin! {
    /// `FILE *_fsopen(const char *path, const char *mode, int shflag)`: `fopen`
    /// with the sharing `shflag` asks for (D182).
    _fsopen, _o__fsopen => fsopen_in(path: Ptr, mode: Ptr, shflag: i32) -> u64
}

fn wfsopen_in(st: State, path: u64, mode: u64, shflag: i32) -> u64 {
    if path == 0 || mode == 0 || GuestPtr::<u16>::new(mode).read() == 0 {
        return invalid::fail_in(st, 0);
    }
    let Some(m) = wide_mode(st, mode) else { return invalid::fail_in(st, 0) };
    let Some(share) = share_of(shflag) else { return invalid::fail_in(st, 0) };
    open_shared(st, path, m, share)
}

twin! {
    /// `FILE *_wfsopen(const wchar_t *filename, const wchar_t *mode, int
    /// shflag)` (D772): `_fsopen` with a wide name and mode. The twin was an
    /// alias; it opens in the OS state's `_fmode` now (D888).
    _wfsopen, _o__wfsopen => wfsopen_in(path: Ptr, mode: Ptr, shflag: i32) -> u64
}

/// `errno_t freopen_s(FILE **result, const char *path, const char *mode,
/// FILE *stream)`: closes `stream` (its errors are ignored), then opens
/// `path` into the same `FILE` (D182). On failure `*result` is NULL and the
/// stream stays closed. D204 / run 42213276670: NULL path returns EBADF
/// without the invalid-parameter handler (stream lifetime remains unverified).
fn freopen_s_in(st: State, result: u64, path: u64, mode: u64, file: u64) -> i32 {
    if result == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    ptr::write_ptr(result, 0);
    let e = reopen(st, path, mode, file, false);
    if e == 0 {
        ptr::write_ptr(result, file);
    }
    e
}

twin! {
    /// `errno_t freopen_s(FILE **result, const char *path, const char *mode,
    /// FILE *stream)`: see [`freopen_s_in`].
    freopen_s, _o_freopen_s => freopen_s_in(result: Ptr, path: Ptr, mode: Ptr, file: Ptr) -> i32
}

/// `freopen_s` after `result`: 0 or the error in `st`, with a narrow or
/// wide (`wide`) path and mode. A narrow name widens with the file code page
/// of `st`'s locale (D888, D890).
fn reopen(st: State, path: u64, mode: u64, file: u64, wide: bool) -> i32 {
    if mode == 0 || file == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    if path == 0 {
        errno::set_in(st, crate::errno::EBADF);
        return crate::errno::EBADF;
    }
    let parsed = if wide { wide_mode(st, mode) } else { narrow_mode(st, mode) };
    let Some(m) = parsed else {
        return invalid::fail_in(st, EINVAL);
    };
    let Some(s) = checked_in(st, file) else { return EINVAL };
    let w = if wide { path } else { widen_in(st, path) };
    if w == 0 {
        return errno::get_in(st);
    }
    RtlEnterCriticalSection(TABLE_LOCK.addr());
    s.lock();
    s.close();
    let fd = open_fd(st, w, &m, SHARE_READ_WRITE);
    if fd >= 0 {
        s.fd.store(fd, R);
        s.base.store(0, R);
        s.cnt.store(0, R);
        s.pushback.store(0, R);
        s.public[0].store(0, R);
        s.public[1].store(0, R);
        s.public_cnt.store(0, R);
        s.flags.store(IN_USE | m.flags, Ordering::Release);
    }
    s.unlock();
    RtlLeaveCriticalSection(TABLE_LOCK.addr());
    if !wide {
        heap::release(w);
    }
    if fd < 0 {
        return errno::get_in(st);
    }
    0
}

/// `freopen` and `_wfreopen` (D796), Learn "freopen, _wfreopen": the
/// stream, or NULL with the original file closed. A NULL mode or stream
/// and an empty name are invalid parameters (`EINVAL`); a NULL path is
/// `EBADF` without the handler, as D204's run showed for `freopen_s`
/// (inferred to share its path; Learn's freopen page names `EINVAL`).
fn freopen_common(st: State, path: u64, mode: u64, file: u64, wide: bool) -> u64 {
    let empty =
        path != 0 && if wide { GuestPtr::<u16>::new(path).read() == 0 } else { GuestPtr::<u8>::new(path).read() == 0 };
    if empty {
        return invalid::fail_in(st, 0);
    }
    if reopen(st, path, mode, file, wide) == 0 { file } else { 0 }
}

fn freopen_in(st: State, path: u64, mode: u64, file: u64) -> u64 {
    freopen_common(st, path, mode, file, false)
}

twin! {
    /// `FILE *freopen(const char *path, const char *mode, FILE *stream)`: the
    /// twin reopens in the OS state's `_fmode` and file code page (D888, D890).
    freopen, _o_freopen => freopen_in(path: Ptr, mode: Ptr, file: Ptr) -> u64
}

fn wfreopen_in(st: State, path: u64, mode: u64, file: u64) -> u64 {
    freopen_common(st, path, mode, file, true)
}

twin! {
    /// `FILE *_wfreopen(const wchar_t *path, const wchar_t *mode, FILE
    /// *stream)`: the twin reopens in the OS state's `_fmode` (D888).
    _wfreopen, _o__wfreopen => wfreopen_in(path: Ptr, mode: Ptr, file: Ptr) -> u64
}

fn fdopen_in(st: State, fd: i32, mode: u64) -> u64 {
    if mode == 0 {
        return invalid::fail_in(st, 0);
    }
    if lowio::check_in(st, fd).is_none() {
        return 0;
    }
    let Some(m) = narrow_mode(st, mode) else { return invalid::fail_in(st, 0) };
    allocate_in(st, fd, m.flags).map_or(0, Stream::addr)
}

twin! {
    /// `FILE *_fdopen(int fd, const char *mode)`: a stream over `fd`, in the
    /// one stream table (D888); the twin reports in the OS state.
    _fdopen, _o__fdopen => fdopen_in(fd: i32, mode: Ptr) -> u64
}

/// `_wfdopen` (D893, Learn "_fdopen, _wfdopen"): `_fdopen` with a wide
/// mode string.
fn wfdopen_in(st: State, fd: i32, mode: u64) -> u64 {
    if mode == 0 {
        return invalid::fail_in(st, 0);
    }
    if lowio::check_in(st, fd).is_none() {
        return 0;
    }
    let Some(m) = wide_mode(st, mode) else { return invalid::fail_in(st, 0) };
    allocate_in(st, fd, m.flags).map_or(0, Stream::addr)
}

twin! {
    /// `FILE *_wfdopen(int fd, const wchar_t *mode)`: see [`wfdopen_in`]; the
    /// twin parses the mode with the OS state's `_fmode` (D888).
    _wfdopen, _o__wfdopen => wfdopen_in(fd: i32, mode: Ptr) -> u64
}

/// `_wfreopen_s` (D893): `freopen_s` with a wide name and mode.
fn wfreopen_s_in(st: State, result: u64, path: u64, mode: u64, file: u64) -> i32 {
    if result == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    ptr::write_ptr(result, 0);
    let e = reopen(st, path, mode, file, true);
    if e == 0 {
        ptr::write_ptr(result, file);
    }
    e
}

twin! {
    /// `errno_t _wfreopen_s(FILE **result, const wchar_t *path, const wchar_t
    /// *mode, FILE *stream)`: see [`wfreopen_s_in`]; the twin reopens in the
    /// OS state's `_fmode` (D888).
    _wfreopen_s, _o__wfreopen_s => wfreopen_s_in(result: Ptr, path: Ptr, mode: Ptr, file: Ptr) -> i32
}

/// The length of the root of the wide path `p`: `X:` or `\\server\share`
/// (without the separator after it), or `None`.
fn root_len(p: u64) -> Option<usize> {
    let u = |i: usize| GuestPtr::<u16>::new(p).add(i).read();
    let sep = |c: u16| c == u16::from(b'\\') || c == u16::from(b'/');
    if u(0) != 0 && u(1) == u16::from(b':') {
        return Some(2);
    }
    if !(sep(u(0)) && sep(u(1))) {
        return None;
    }
    let mut seps = 2;
    let mut i = 2;
    loop {
        match u(i) {
            0 => return (seps == 3).then_some(i),
            c if sep(c) => {
                seps += 1;
                if seps == 4 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
}

/// `FILE_ATTRIBUTE_TEMPORARY`.
const FILE_ATTRIBUTE_TEMPORARY: u32 = 0x100;
/// `FILE_FLAG_DELETE_ON_CLOSE`.
const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;

/// A new temporary file in the root directory of the current drive (Learn
/// "tmpfile_s": `w+b`, deleted when the stream is closed or the program
/// ends), as a `TEMP` stream; or 0 with the error in `st`. The file is made
/// by `GetTempFileNameW` and opened to be deleted on close.
fn open_temp(st: State) -> u64 {
    let Some(cwd) = crate::files::wide_result(st, crate::imports::GetCurrentDirectoryW) else { return 0 };
    let Some(len) = root_len(cwd) else {
        heap::release(cwd);
        errno::set_in(st, EINVAL);
        return 0;
    };
    let mut root = [0u16; 272];
    let mut name = [0u16; 272];
    let len = len.min(root.len() - 2);
    for (i, r) in root.iter_mut().enumerate().take(len) {
        *r = GuestPtr::<u16>::new(cwd).add(i).read();
    }
    heap::release(cwd);
    root[len] = u16::from(b'\\');
    let prefix = [u16::from(b't'), 0];
    if crate::imports::GetTempFileNameW(ptr::addr_of(&mut root), prefix.as_ptr() as u64, 0, ptr::addr_of(&mut name))
        == 0
    {
        lowio::set_os_error_in(st, GetLastError());
        return 0;
    }
    let flags = FILE_FLAG_DELETE_ON_CLOSE | FILE_ATTRIBUTE_TEMPORARY;
    // `FILE_SHARE_DELETE` with read and write, as a delete-on-close handle
    // needs for any other opener.
    let h = CreateFileW(
        ptr::addr_of(&mut name),
        GENERIC_READ | GENERIC_WRITE,
        SHARE_READ_WRITE | 4,
        0,
        CREATE_ALWAYS,
        flags,
        0,
    );
    if h == u64::MAX {
        lowio::set_os_error_in(st, GetLastError());
        crate::imports::DeleteFileW(ptr::addr_of(&mut name));
        return 0;
    }
    let fd = lowio::allocate_in(st, h, 0);
    if fd < 0 {
        crate::imports::CloseHandle(h);
        return 0;
    }
    match allocate_in(st, fd, UPDATE | TEMP) {
        Some(s) => s.addr(),
        None => {
            lowio::close_in(st, fd);
            0
        }
    }
}

/// `tmpfile_s` (D893, Learn "tmpfile_s"): 0 with the stream in `*pFilePtr`,
/// or the error with NULL there; a NULL `pFilePtr` is an invalid parameter
/// (`EINVAL`).
fn tmpfile_s_in(st: State, out: u64) -> i32 {
    if out == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let f = open_temp(st);
    ptr::write_ptr(out, f);
    if f == 0 { errno::get_in(st) } else { 0 }
}

twin! {
    /// `errno_t tmpfile_s(FILE **pFilePtr)`: see [`tmpfile_s_in`]; the twin's
    /// stream is in the one stream table (D888), its errors in the OS state.
    tmpfile_s, _o_tmpfile_s => tmpfile_s_in(out: Ptr) -> i32
}

/// `FILE *tmpfile(void)` (D913, Learn "tmpfile"): `tmpfile_s`'s stream, or
/// NULL with `errno` set.
#[unsafe(no_mangle)]
pub extern "C" fn tmpfile() -> u64 {
    open_temp(State::App)
}

/// `_rmtmp` (D893, Learn "_rmtmp"): close every stream `tmpfile_s` made
/// (closing deletes its file) and return how many. The stream table is one
/// for both states (D888), so the twin closes the same streams, its errors
/// in the OS state.
fn rmtmp_in(st: State) -> i32 {
    let mut n = 0;
    for s in STREAMS.iter().skip(3) {
        if s.flags() & (IN_USE | TEMP) != IN_USE | TEMP {
            continue;
        }
        s.lock();
        if s.flags() & (IN_USE | TEMP) == IN_USE | TEMP {
            s.close_in(st);
            n += 1;
        }
        s.unlock();
    }
    n
}

twin! {
    /// `int _rmtmp(void)`: see [`rmtmp_in`].
    _rmtmp, _o__rmtmp => rmtmp_in() -> i32
}

/// `tmpnam_s`'s and `_wtmpnam_s`'s counters, the next suffix each tries:
/// one per width, each shared by the plain function and its twin (D897,
/// r3 `tmpnam-*-twin-after-plain continues`, `-plain-after-twin
/// after-twin`, `tmpnam-wide-first-counter-minus-narrow-last -4`).
static TMPNAM: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

/// `n` in base 32, digits `0`-`9` and `a`-`v`, into `out` from `at`;
/// returns the end.
fn base32(mut n: u32, out: &mut [u16], at: usize) -> usize {
    let mut d = [0u16; 7];
    let mut k = 0;
    loop {
        let v = (n % 32) as u8;
        d[k] = u16::from(if v < 10 { b'0' + v } else { b'a' + v - 10 });
        k += 1;
        n /= 32;
        if n == 0 {
            break;
        }
    }
    for i in 0..k {
        out[at + i] = d[k - 1 - i];
    }
    at + k
}

/// The next name `tmpnam_s` (`wide` false) or `_wtmpnam_s` gives, in `out`
/// (NUL-terminated), its length; `None` when the temporary directory cannot
/// be read. The name is the directory `GetTempPathW` gives (Learn
/// "tmpnam_s": "unique in the designated Windows temporary directory
/// returned by GetTempPathW"), then [`crt::fileinfo::tmpnam_stem`]'s four
/// characters, a dot and the width's counter in base 32 from 0 (D897, r3
/// `form=class:a9aa.9`, `counter=0` first); names that exist are skipped.
fn next_tmpnam(out: &mut [u16; 300], wide: bool) -> Option<usize> {
    let n = crate::imports::GetTempPathW(260, ptr::addr_of(out)) as usize;
    if n == 0 || n >= 260 {
        return None;
    }
    let stem = crt::fileinfo::tmpnam_stem(crate::imports::GetCurrentProcessId(), wide);
    for (i, &c) in stem.iter().enumerate() {
        out[n + i] = u16::from(c);
    }
    let dot = n + stem.len();
    out[dot] = u16::from(b'.');
    loop {
        let end = base32(TMPNAM[usize::from(wide)].fetch_add(1, R), out, dot + 1);
        out[end] = 0;
        if crate::imports::GetFileAttributesW(ptr::addr_of(out)) == u32::MAX {
            return Some(end);
        }
    }
}

/// `tmpnam_s` and `_wtmpnam_s` (D893, Learn "tmpnam_s, _wtmpnam_s") in CRT
/// state `st`: a NULL `str` is an invalid parameter (`EINVAL`); a buffer
/// too small for the name is `ERANGE`, the buffer unchanged and no handler
/// (Learn's table names no handler for it; inferred). The narrow name is
/// in the file code page of `st`'s locale. The twins share the plain
/// functions' counters (D897).
pub(crate) fn tmpnam_s_at(st: State, str: u64, size: u64, wide: bool) -> i32 {
    if str == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let mut name = [0u16; 300];
    let Some(len) = next_tmpnam(&mut name, wide) else {
        lowio::set_os_error_in(st, GetLastError());
        return errno::get_in(st);
    };
    if wide {
        if len as u64 + 1 > size {
            errno::set_in(st, errno::ERANGE);
            return errno::ERANGE;
        }
        ptr::copy(str, ptr::addr_of(&mut name), 2 * (len as u64 + 1));
        return 0;
    }
    let cp = crate::locale::file_codepage_in(st);
    let need = crate::imports::WideCharToMultiByte(cp, 0, ptr::addr_of(&mut name), -1, 0, 0, 0, 0);
    if need <= 0 || need as u64 > size {
        errno::set_in(st, errno::ERANGE);
        return errno::ERANGE;
    }
    crate::imports::WideCharToMultiByte(cp, 0, ptr::addr_of(&mut name), -1, str, need, 0, 0);
    0
}

fn tmpnam_s_in(st: State, str: u64, size: u64) -> i32 {
    tmpnam_s_at(st, str, size, false)
}

fn wtmpnam_s_in(st: State, str: u64, size: u64) -> i32 {
    tmpnam_s_at(st, str, size, true)
}

twin! {
    /// `errno_t tmpnam_s(char *str, size_t sizeInChars)`: see
    /// [`tmpnam_s_at`].
    tmpnam_s, _o_tmpnam_s => tmpnam_s_in(str: Ptr, size: Ptr) -> i32
}

twin! {
    /// `errno_t _wtmpnam_s(wchar_t *str, size_t sizeInChars)`: see
    /// [`tmpnam_s_at`].
    _wtmpnam_s, _o__wtmpnam_s => wtmpnam_s_in(str: Ptr, size: Ptr) -> i32
}

/// `int _set_printf_count_output(int enable)`: returns the old setting.
#[unsafe(no_mangle)]
pub extern "C" fn _set_printf_count_output(enable: i32) -> i32 {
    COUNT_OUTPUT.swap((enable != 0) as i32, R)
}

/// `int _get_printf_count_output(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _get_printf_count_output() -> i32 {
    COUNT_OUTPUT.load(R)
}

#[unsafe(no_mangle)]
pub extern "C" fn _getmaxstdio() -> i32 {
    MAX_OPEN.load(R) as i32
}
#[unsafe(no_mangle)]
pub extern "C" fn _setmaxstdio(n: i32) -> i32 {
    if !(20..=8192).contains(&n) {
        invalid::parameter();
        errno::set(EINVAL);
        return -1;
    }
    if n > MAX_STREAMS as i32 {
        errno::set(errno::ENOMEM);
        return -1;
    }
    RtlEnterCriticalSection(TABLE_LOCK.addr());
    MAX_OPEN.store(n as u32, R);
    RtlLeaveCriticalSection(TABLE_LOCK.addr());
    n
}
