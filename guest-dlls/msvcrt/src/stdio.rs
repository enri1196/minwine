//! Streams over the public 48-byte `FILE` (D105, D119,
//! `docs/m8b-msvcrt-subset.md`, "FILE contract").
//!
//! Programs built against msvcrt read a `FILE`'s fields directly: the
//! legacy `getc` macro takes `*_ptr++` while `--_cnt >= 0` and calls
//! `_filbuf` otherwise, and `feof`/`ferror` test `_flag`. So the buffer
//! state lives in the public fields themselves, kept consistent at every
//! return to the caller:
//!
//! - reading: `_ptr` is the next byte, `_cnt` the bytes left after it;
//! - writing: `_ptr` is where the next byte goes, `_cnt` the room left
//!   (0 after a flush); the pending bytes are `_ptr - _base`;
//! - `_base` and `_bufsiz` describe the buffer: 4,096 bytes from the heap
//!   on first use (`_IOMYBUF`), the caller's (`_IOYOURBUF`), or, when
//!   unbuffered (`_IONBF`), the 2-byte `_charbuf` field, as on Windows.
//!
//! A stream's lock lives beside its `FILE`, never in it: in a static
//! array for the three `_iob` streams, and in a process-heap block
//! `{ state, FILE }` for the streams `fopen`, `_fdopen` and `tmpfile`
//! create, where the caller's `FILE *` is the block's `FILE`. Open heap
//! streams are listed for `fflush(NULL)` and the flush at exit; the list
//! grows on demand, up to `_setmaxstdio`'s limit. `fclose` keeps the block,
//! for a later stream: the `FILE` of a closed stream stays one that is not
//! open, whose lock can be taken, as an entry of Windows' `_iob` does.
//!
//! Text mode is the descriptor's (`lowio`): the buffer holds the
//! translated bytes, so positions count each buffered LF as CR LF.
//! stdout and stderr on a character device are not buffered unless the
//! program sets a buffer: each call's output reaches the console at once.
//! Everything else is flushed when its buffer fills, by `fflush`, and at
//! `exit` and `_cexit` ("exit, _Exit, _exit, quick_exit", Microsoft
//! Learn). The process detach writes what a stream still holds, as a
//! fallback for a process that ended another way, unless `_exit` or
//! `_amsg_exit` ended it: they do not flush.

use core::mem::offset_of;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use nt_types::Ptr;

use crt::abi::Iobuf;
use crt::fileinfo::share;
use crt_text::printf::copy_text;
use crt_text::scanf::{Read, mb_to_wide_in, wide_to_mb_in};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice};
use guest_common::sync::CriticalSectionStorage;
use nt_types::abi::RtlCriticalSection;

use crate::errno::{self, EBADF, EILSEQ, EINVAL, EMFILE, ENOMEM};
use crate::heap;
use crate::imports::{
    DeleteFileW, GetCurrentDirectoryW, GetLastError, GetTempFileNameW, RtlDeleteCriticalSection,
    RtlEnterCriticalSection, RtlInitializeCriticalSection, RtlLeaveCriticalSection, RtlTryEnterCriticalSection,
};
use crate::lowio::{self, FAPPEND, FDEV, FTEXT};
use crate::text::Msvcrt;

pub const EOF: i32 = -1;

// `_flag` bits.
pub const IOREAD: u32 = 0x0001;
pub const IOWRT: u32 = 0x0002;
pub const IONBF: u32 = 0x0004;
pub const IOMYBUF: u32 = 0x0008;
pub const IOEOF: u32 = 0x0010;
pub const IOERR: u32 = 0x0020;
pub const IORW: u32 = 0x0080;
pub const IOYOURBUF: u32 = 0x0100;
pub const IOSETVBUF: u32 = 0x0400;
pub const IOCOMMIT: u32 = 0x4000;

/// msvcrt's own buffer size.
const BUFFER: u32 = 4096;
/// `BUFSIZ` of the headers: the size `setbuf` gives a caller's buffer.
const SETBUF_SIZE: u64 = 512;
/// An unbuffered stream reads into `_charbuf`, with this `_bufsiz`.
const CHARBUF_SIZE: u32 = 2;

/// `_iob` (`FILE[3]`): stdin, stdout and stderr, at storage that never
/// moves; `__iob_func` returns its address. Three [`Iobuf`]s (48 bytes
/// each, the size the SDK's `_iob[i]` strides by), in atomic words so that
/// the program can write them through the pointers handed out.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _iob: [AtomicU64; IOB_WORDS] = [const { AtomicU64::new(0) }; IOB_WORDS];
const IOB_WORDS: usize = 3 * size_of::<Iobuf>() / 8;
const _: () = assert!(size_of::<[AtomicU64; IOB_WORDS]>() == 3 * size_of::<Iobuf>());
const _: () = assert!(align_of::<AtomicU64>() >= align_of::<Iobuf>());

/// `CRITICAL_SECTION` of each `_iob` stream.
static STD_LOCKS: [CriticalSectionStorage; 3] = [const { CriticalSectionStorage::new() }; 3];

nt_types::abi_struct! {
    // Today's offsets (the lock at the block, the `FILE` at the former
    // `STATE` 48; the block `STATE + SIZE`).
    #[layout(size = 96, x86 = 60, no_padding)]
    /// A heap stream's block, minwine's own layout: a zeroed
    /// process-heap block of 96 bytes on x64 (a heap walk or `HeapSize` shows it, D688 rule 3)
    /// holding the stream's lock, then its `FILE`, which is the `FILE *` the
    /// program gets and writes through (`fclose` finds the block from it).
    /// Reached only through `GuestPtr` projections (rule 1); the lock only by
    /// its address, through the `Rtl*CriticalSection` calls.
    #[repr(C)]
    struct HeapStream {
        lock: RtlCriticalSection = 0 | 0,
        /// What closing the stream has to do with (D1328): the process handle
        /// of a `_popen` child, [`TEMPORARY`] for a `tmpfile`, else 0.
        owner: Ptr = 40 | 24,
        file: Iobuf = 48 | 28,
    }
}

/// [`HeapStream::owner`] of a stream `tmpfile` or `tmpfile_s` made, which
/// `_rmtmp` closes.
const TEMPORARY: Ptr = Ptr::MAX;
/// [`HeapStream::owner`] of a stream that `fclose` closed: [`new_stream`] may
/// take it.
const FREE: Ptr = Ptr::MAX - 1;

/// The heap streams, open and closed: a heap array of `FILE` addresses (0 for
/// an entry not used yet) and its capacity, under `LIST_LOCK`.
static LIST: AtomicU64 = AtomicU64::new(0);
static LIST_CAPACITY: AtomicU64 = AtomicU64::new(0);
static LIST_LOCK: CriticalSectionStorage = CriticalSectionStorage::new();

const R: Ordering = Ordering::Relaxed;

fn iob() -> u64 {
    _iob.as_ptr() as u64
}

/// `_iob[i]`.
fn std_stream(i: usize) -> u64 {
    GuestPtr::<Iobuf>::new(iob()).add(i).addr()
}

fn is_std(f: u64) -> bool {
    (iob()..std_stream(3)).contains(&f)
}

/// The heap streams' list, `capacity` entries.
fn list(capacity: u64) -> GuestSlice<u64> {
    GuestSlice::new(GuestPtr::new(LIST.load(R)), capacity as usize)
}

/// A `FILE *`.
#[derive(Clone, Copy)]
pub struct Stream(u64);

/// `c` in `st`'s code page for a text stream, as a UTF-16 unit for a binary
/// one.
fn form(st: Msvcrt, text: bool, c: u16) -> Option<([u8; 4], usize)> {
    if text {
        return wide_to_mb_in(st, c);
    }
    let [a, b] = c.to_le_bytes();
    Some(([a, b, 0, 0], 2))
}

/// Why [`Stream::put_wide`] or [`Stream::get_wide`] stopped.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WideError {
    /// The end of the file, or an error of the stream.
    End,
    /// A character that has no form in the locale's code page.
    Unmappable,
}

impl Stream {
    fn file(self) -> GuestPtr<Iobuf> {
        GuestPtr::new(self.0)
    }
    /// A heap stream's block.
    fn block(self) -> GuestPtr<HeapStream> {
        GuestPtr::new(self.0 - offset_of!(HeapStream, file) as u64)
    }
    fn lock_addr(self) -> u64 {
        if is_std(self.0) {
            STD_LOCKS[((self.0 - iob()) / size_of::<Iobuf>() as u64) as usize].addr()
        } else {
            field!(self.block(), HeapStream.lock).addr()
        }
    }
    pub fn lock(self) {
        RtlEnterCriticalSection(self.lock_addr());
    }
    pub fn unlock(self) {
        RtlLeaveCriticalSection(self.lock_addr());
    }

    fn flag(self) -> u32 {
        field!(self.file(), Iobuf.flag).read() as u32
    }
    fn set_flag(self, v: u32) {
        field!(self.file(), Iobuf.flag).write(v as i32);
    }
    fn or(self, bits: u32) {
        self.set_flag(self.flag() | bits);
    }
    fn clear(self, bits: u32) {
        self.set_flag(self.flag() & !bits);
    }
    fn ptr(self) -> u64 {
        nt_types::wide(field!(self.file(), Iobuf.ptr).read())
    }
    fn set_ptr(self, v: u64) {
        field!(self.file(), Iobuf.ptr).write(nt_types::narrow(v));
    }
    /// `_cnt`, which a caller's macro may have taken below zero.
    fn cnt(self) -> u64 {
        field!(self.file(), Iobuf.cnt).read().max(0) as u64
    }
    fn set_cnt(self, v: u64) {
        field!(self.file(), Iobuf.cnt).write(v as i32);
    }
    fn base(self) -> u64 {
        nt_types::wide(field!(self.file(), Iobuf.base).read())
    }
    fn bufsiz(self) -> u64 {
        u64::from(field!(self.file(), Iobuf.bufsiz).read() as u32)
    }
    /// `_charbuf`'s address, an unbuffered stream's buffer.
    fn charbuf(self) -> u64 {
        field!(self.file(), Iobuf.charbuf).addr()
    }
    pub fn fd(self) -> i32 {
        field!(self.file(), Iobuf.file).read()
    }
    pub fn failed(self) -> bool {
        self.flag() & IOERR != 0
    }
    /// Whether the stream is open: one that is reads, writes or may do both.
    fn is_open(self) -> bool {
        self.flag() & (IOREAD | IOWRT | IORW) != 0
    }
    /// A read or write the stream is not open for.
    #[cold]
    #[inline(never)]
    fn refuse(self) -> bool {
        errno::set(EBADF);
        self.or(IOERR);
        false
    }

    fn set_buffer(self, base: u64, size: u32) {
        let f = self.file();
        field!(f, Iobuf.base).write(nt_types::narrow(base));
        field!(f, Iobuf.ptr).write(nt_types::narrow(base));
        field!(f, Iobuf.bufsiz).write(size as i32);
        field!(f, Iobuf.cnt).write(0);
    }

    fn has_buffer(self) -> bool {
        self.flag() & (IOMYBUF | IOYOURBUF | IONBF) != 0
    }

    fn text(self) -> bool {
        lowio::flags(self.fd()) & FTEXT != 0
    }

    /// stdout or stderr on a character device, with no buffer set: its
    /// output is written at once.
    fn direct(self) -> bool {
        let fd = self.fd();
        (fd == 1 || fd == 2) && !self.has_buffer() && lowio::flags(fd) & FDEV != 0
    }

    /// Give the stream msvcrt's buffer, or `_charbuf` if the heap has none.
    fn get_buffer(self) {
        let b = heap::alloc(u64::from(BUFFER), false);
        if b != 0 {
            self.or(IOMYBUF);
            self.set_buffer(b, BUFFER);
        } else {
            self.or(IONBF);
            self.set_buffer(self.charbuf(), CHARBUF_SIZE);
        }
    }

    /// Free the buffer if it is msvcrt's, and forget it.
    fn drop_buffer(self) {
        if self.flag() & IOMYBUF != 0 {
            heap::release(self.base());
        }
        self.clear(IOMYBUF | IOYOURBUF | IONBF | IOSETVBUF);
        self.set_buffer(0, 0);
    }

    /// The bytes a writing stream holds that are not written yet.
    fn pending(self) -> u64 {
        if self.flag() & (IOREAD | IOWRT) == IOWRT && self.has_buffer() {
            self.ptr().saturating_sub(self.base())
        } else {
            0
        }
    }

    /// Write out the pending bytes of a writing stream; drop the unread
    /// bytes of a reading one (Microsoft: "fflush clears the contents of
    /// the buffer"). False after a write error.
    pub fn flush(self) -> bool {
        let f = self.flag();
        let mut ok = true;
        if f & (IOREAD | IOWRT) == IOWRT && self.has_buffer() {
            let n = self.pending();
            if n > 0 && lowio::write_raw(self.fd(), self.base(), n) != n as i64 {
                self.or(IOERR);
                ok = false;
            }
            if f & IORW != 0 {
                self.clear(IOWRT);
            }
            if ok && f & IOCOMMIT != 0 {
                ok = lowio::commit(self.fd());
            }
        }
        self.set_ptr(self.base());
        self.set_cnt(0);
        ok
    }

    fn start_writing(self) -> bool {
        let f = self.flag();
        if f & (IOWRT | IORW) == 0 {
            return self.refuse();
        }
        if f & IOREAD != 0 {
            // An update stream turning from reading: its unread bytes go.
            self.set_ptr(self.base());
            self.set_cnt(0);
            self.clear(IOREAD);
        }
        self.or(IOWRT);
        self.clear(IOEOF);
        if !self.has_buffer() && !self.direct() {
            self.get_buffer();
        }
        true
    }

    /// Append `len` bytes at `src`. Returns how many were taken.
    pub fn write(self, src: u64, len: u64) -> u64 {
        if len == 0 || !self.start_writing() {
            return 0;
        }
        if self.direct() || self.flag() & IONBF != 0 {
            let w = lowio::write_raw(self.fd(), src, len);
            if w != len as i64 {
                self.or(IOERR);
                return w.max(0) as u64;
            }
            return len;
        }
        let base = self.base();
        let size = self.bufsiz();
        let mut done = 0;
        while done < len {
            let pending = self.ptr() - base;
            let left = len - done;
            if pending == 0 && left >= size {
                // Whole buffers go straight out; the rest is buffered.
                let n = left - left % size;
                let w = lowio::write_raw(self.fd(), src + done, n);
                if w != n as i64 {
                    self.or(IOERR);
                    self.set_cnt(size);
                    return done + w.max(0) as u64;
                }
                done += n;
                continue;
            }
            let k = left.min(size - pending);
            copy_text(GuestPtr::<u8>::new(self.ptr()), ptr::bytes(src + done, k as usize));
            self.set_ptr(self.ptr() + k);
            done += k;
            if pending + k == size && !self.flush() {
                return done;
            }
            if self.flag() & IORW != 0 {
                // A flush of an update stream ends its writing; this
                // write goes on.
                self.or(IOWRT);
            }
        }
        self.set_cnt(size - (self.ptr() - base));
        len
    }

    /// Append the characters `units`: their bytes in `st`'s code page on a text
    /// stream, the UTF-16 units on a binary one (Learn, "Unicode stream I/O
    /// in text and binary modes"). A character without bytes there ends it
    /// with `EILSEQ`; what came before stays written.
    pub fn put_wide(self, st: Msvcrt, units: impl Iterator<Item = u16>) -> Result<(), WideError> {
        let text = self.text();
        let mut buf = [0u8; 512];
        let mut n = 0;
        let mut r = Ok(());
        for u in units {
            let Some((bytes, len)) = form(st, text, u) else {
                errno::set(EILSEQ);
                r = Err(WideError::Unmappable);
                break;
            };
            if n + len > buf.len() {
                if self.write(buf.as_ptr() as u64, n as u64) != n as u64 {
                    return Err(WideError::End);
                }
                n = 0;
            }
            buf[n..n + len].copy_from_slice(&bytes[..len]);
            n += len;
        }
        if self.write(buf.as_ptr() as u64, n as u64) != n as u64 {
            return Err(WideError::End);
        }
        r
    }

    /// The bytes [`Stream::put_wide`] writes for `c`.
    pub fn bytes_of(self, st: Msvcrt, c: u16) -> Option<([u8; 4], usize)> {
        form(st, self.text(), c)
    }

    /// Clear the error and end-of-file marks.
    pub fn clear_marks(self) {
        self.clear(IOERR | IOEOF);
    }

    /// The next character ([`Stream::put_wide`]'s rules) and the bytes it was
    /// read from. Bytes that are no character are `EILSEQ`.
    pub fn get_wide(self, st: Msvcrt) -> Result<Read, WideError> {
        let mut r = Read::default();
        let text = self.text();
        loop {
            let Some(b) = self.read_byte() else {
                return Err(WideError::End);
            };
            r.bytes[usize::from(r.len)] = b;
            r.len += 1;
            if !text {
                if r.len == 2 {
                    r.unit = u32::from(u16::from_le_bytes([r.bytes[0], r.bytes[1]]));
                    return Ok(r);
                }
            } else if let Some((u, used)) = mb_to_wide_in(st, &r.bytes[..usize::from(r.len)])
                && used == usize::from(r.len)
            {
                r.unit = u32::from(u);
                return Ok(r);
            } else if r.len == 4 {
                errno::set(EILSEQ);
                return Err(WideError::Unmappable);
            }
        }
    }

    /// Put `bytes` back in front of the buffered ones, where the next read (or
    /// the `getc` macro) finds them. There is always room for as many as were
    /// just read; more while there is room before `_ptr`.
    pub fn unread(self, bytes: &[u8]) -> bool {
        if (self.flag() & IOWRT != 0 && self.flag() & IORW == 0) || !self.start_reading() {
            return false;
        }
        let n = bytes.len() as u64;
        let mut p = self.ptr();
        // `_ptr` is the program's to move, so no index from `_base`.
        if p.saturating_sub(self.base()) < n {
            if self.cnt() > 0 || n > self.bufsiz() {
                return false;
            }
            p = self.base() + n;
        }
        ptr::write_bytes(GuestPtr::<u8>::new(p - n), bytes);
        self.set_ptr(p - n);
        self.set_cnt(self.cnt() + n);
        self.clear(IOEOF);
        true
    }

    pub fn write_byte(self, b: u8) -> bool {
        let mut c = b;
        self.write(ptr::addr_of(&mut c), 1) == 1
    }

    fn start_reading(self) -> bool {
        let f = self.flag();
        if f & (IOREAD | IORW) == 0 {
            // Reading a closed stream is no error of its own (native run r1,
            // 51923981536, section `streams`: `fgetc`).
            return self.is_open() && self.refuse();
        }
        if f & IOWRT != 0 {
            // An update stream turning from writing: write out first.
            if !self.flush() {
                return false;
            }
            self.clear(IOWRT);
        }
        self.or(IOREAD);
        if !self.has_buffer() {
            self.get_buffer();
        }
        true
    }

    /// Refill the empty buffer (`_filbuf` without taking a byte). False
    /// at the end or after an error, with `_IOEOF` or `_IOERR` set.
    fn fill(self) -> bool {
        if !self.start_reading() {
            return false;
        }
        let base = self.base();
        let n = lowio::read_raw(self.fd(), base, self.bufsiz() as u32);
        self.set_ptr(base);
        if n <= 0 {
            self.set_cnt(0);
            self.or(if n == 0 { IOEOF } else { IOERR });
            return false;
        }
        self.set_cnt(n as u64);
        true
    }

    /// Take the next buffered byte, refilling if needed.
    pub fn read_byte(self) -> Option<u8> {
        if !self.start_reading() {
            return None;
        }
        if self.cnt() == 0 && !self.fill() {
            return None;
        }
        let p = self.ptr();
        self.set_ptr(p + 1);
        self.set_cnt(self.cnt() - 1);
        Some(ptr::read_u8(p))
    }

    /// Read up to `len` bytes into `dst`. Returns how many were read.
    pub fn read(self, dst: u64, len: u64) -> u64 {
        if len == 0 || !self.start_reading() {
            return 0;
        }
        let mut done = 0;
        while done < len {
            let cnt = self.cnt();
            if cnt > 0 {
                let k = cnt.min(len - done);
                let p = self.ptr();
                ptr::copy(dst + done, p, k);
                self.set_ptr(p + k);
                self.set_cnt(cnt - k);
                done += k;
                continue;
            }
            let size = self.bufsiz();
            let left = len - done;
            if left >= size {
                // Whole buffers are read straight into the caller's.
                let want = (left - left % size).min(i32::MAX as u64) as u32;
                let n = lowio::read_raw(self.fd(), dst + done, want);
                if n <= 0 {
                    self.or(if n == 0 { IOEOF } else { IOERR });
                    break;
                }
                done += n as u64;
                continue;
            }
            if !self.fill() {
                break;
            }
        }
        done
    }

    /// The bytes the buffered bytes `from..from + n` stand for in the
    /// file: one more for each LF in text mode, which was CR LF there.
    fn raw_len(self, from: u64, n: u64) -> u64 {
        if n == 0 || !self.text() {
            return n;
        }
        n + ptr::bytes(from, n as usize).iter().filter(|&&b| b == b'\n').count() as u64
    }

    /// The position the program sees, or -1.
    pub fn tell(self) -> i64 {
        // Inferred from `seek`'s.
        if !self.is_open() {
            errno::set(EINVAL);
            return -1;
        }
        let fd = self.fd();
        let mut pos = lowio::_lseeki64(fd, 0, 1);
        if pos < 0 {
            return -1;
        }
        let f = self.flag();
        if f & IOWRT != 0 && self.has_buffer() {
            if lowio::flags(fd) & FAPPEND != 0 {
                pos = lowio::_lseeki64(fd, 0, 2);
            }
            let pending = self.ptr().saturating_sub(self.base());
            pos + self.raw_len(self.base(), pending) as i64
        } else if f & IOREAD != 0 {
            pos - self.raw_len(self.ptr(), self.cnt()) as i64
        } else {
            pos
        }
    }

    /// `fseek` under the lock: 0 or -1, with `EINVAL` for a closed stream
    /// (r1).
    pub fn seek(self, offset: i64, origin: i32) -> i32 {
        if !(0..=2).contains(&origin) || !self.is_open() {
            errno::set(EINVAL);
            return -1;
        }
        let (mut offset, mut origin) = (offset, origin);
        if origin == 1 {
            // Relative to the position the program sees, not the file's.
            let here = self.tell();
            if here < 0 {
                return -1;
            }
            offset += here;
            origin = 0;
        }
        self.flush();
        self.clear(IOEOF);
        if self.flag() & IORW != 0 {
            self.clear(IOREAD | IOWRT);
        }
        if lowio::_lseeki64(self.fd(), offset, origin) < 0 { -1 } else { 0 }
    }

    /// Flush, free the buffer and close the descriptor; the stream is
    /// then unused (`_flag` 0), its `_file` as it was. False if it was not
    /// open, which leaves `errno` alone (r1), or the flush or the close
    /// failed.
    fn close(self) -> bool {
        if !self.is_open() {
            return false;
        }
        let mut ok = self.flag() & IOWRT == 0 || self.flush();
        self.drop_buffer();
        if lowio::_close(self.fd()) != 0 {
            ok = false;
        }
        self.set_flag(0);
        ok
    }

    /// The stream's fields for a newly opened descriptor.
    fn open_as(self, fd: i32, flags: u32) {
        ptr::fill(self.0, size_of::<Iobuf>() as u64, 0);
        field!(self.file(), Iobuf.file).write(fd);
        self.set_flag(flags);
    }
}

/// Run `f` with `file`'s stream locked; `fail` with `EINVAL` for NULL.
pub fn with<T>(file: u64, fail: T, f: impl FnOnce(Stream) -> T) -> T {
    if file == 0 {
        errno::set(EINVAL);
        return fail;
    }
    let s = Stream(file);
    s.lock();
    let r = f(s);
    s.unlock();
    r
}

/// Called from `DLL_PROCESS_ATTACH`, after the descriptors: the stream
/// locks and the standard streams (read for stdin, write for stdout and
/// stderr, no buffer yet).
pub fn init() {
    RtlInitializeCriticalSection(LIST_LOCK.addr());
    for (i, lock) in STD_LOCKS.iter().enumerate() {
        RtlInitializeCriticalSection(lock.addr());
        Stream(std_stream(i)).open_as(i as i32, if i == 0 { IOREAD } else { IOWRT });
    }
}

/// Undo [`init`] when a later part of the attach fails.
pub fn rollback() {
    RtlDeleteCriticalSection(LIST_LOCK.addr());
    for lock in &STD_LOCKS {
        RtlDeleteCriticalSection(lock.addr());
    }
}

fn list_lock() {
    RtlEnterCriticalSection(LIST_LOCK.addr());
}

fn list_unlock() {
    RtlLeaveCriticalSection(LIST_LOCK.addr());
}

/// `_setmaxstdio`'s limit: 512 streams, the three standard ones included
/// (Learn, "_setmaxstdio").
pub static MAX_STREAMS: AtomicU32 = AtomicU32::new(512);

/// The open streams, the standard ones included; the caller holds the list's
/// lock. A stream that a failed `freopen` closed stays in the list, because the
/// program may still name it, and is not open.
fn open_streams() -> u32 {
    let std = (0..3).filter(|&i| Stream(std_stream(i)).is_open()).count();
    (std + list(LIST_CAPACITY.load(R)).iter().filter(|&f| f != 0 && Stream(f).is_open()).count()) as u32
}

/// Add `file` to the list of heap streams; false, with `errno` set, if it
/// cannot grow. The caller holds the list's lock.
fn register(file: u64) -> bool {
    let cap = LIST_CAPACITY.load(R);
    let free = list(cap).iter().position(|f| f == 0);
    let slot = match free {
        Some(i) => Some(i),
        None => {
            let new_cap = (cap * 2).max(16);
            let grown = heap::alloc(size_of::<u64>() as u64 * new_cap, true);
            if grown != 0 {
                let old = LIST.load(R);
                if old != 0 {
                    ptr::copy(grown, old, size_of::<u64>() as u64 * cap);
                    heap::release(old);
                }
                LIST.store(grown, R);
                LIST_CAPACITY.store(new_cap, R);
                Some(cap as usize)
            } else {
                None
            }
        }
    };
    match slot {
        Some(i) => list(LIST_CAPACITY.load(R)).set(i, file),
        None => errno::set(ENOMEM),
    }
    slot.is_some()
}

/// Flush every open stream that is writing; false if any failed. At
/// process detach (`detaching`) only a stream that still holds bytes is
/// written, so after `exit` or `_cexit` the detach writes nothing, and a
/// stream, or the list, whose lock is held is skipped: its owner was
/// ended with the process.
fn flush_streams(detaching: bool) -> bool {
    let mut ok = true;
    let mut one = |file: u64| {
        let s = Stream(file);
        if detaching {
            if RtlTryEnterCriticalSection(s.lock_addr()) == 0 {
                return;
            }
        } else {
            s.lock();
        }
        if s.flag() & IOWRT != 0 && (!detaching || s.pending() > 0) {
            ok &= s.flush();
        }
        s.unlock();
    };
    (0..3).for_each(|i| one(std_stream(i)));
    if detaching {
        if RtlTryEnterCriticalSection(LIST_LOCK.addr()) == 0 {
            return ok;
        }
    } else {
        list_lock();
    }
    for file in list(LIST_CAPACITY.load(R)).iter() {
        if file != 0 {
            one(file);
        }
    }
    list_unlock();
    ok
}

/// Close every open stream but the standard ones that `which` picks by its
/// [`HeapStream::owner`]: how many were closed.
fn close_streams(which: impl Fn(Ptr) -> bool) -> i32 {
    let mut n = 0;
    loop {
        list_lock();
        let next = list(LIST_CAPACITY.load(R))
            .iter()
            .find(|&f| f != 0 && Stream(f).is_open() && which(field!(Stream(f).block(), HeapStream.owner).read()));
        list_unlock();
        // Closed outside the list's lock, which `fclose` takes after the
        // stream's own.
        let Some(file) = next else { return n };
        fclose(nt_types::narrow(file));
        n += 1;
    }
}

/// `_fcloseall`.
pub fn close_all() -> i32 {
    close_streams(|_| true)
}

/// `_rmtmp`.
pub fn close_temporary() -> i32 {
    close_streams(|owner| owner == TEMPORARY)
}

/// `_flushall`: every stream flushed, and how many are open.
pub fn flush_and_count() -> i32 {
    flush_all();
    list_lock();
    let n = open_streams();
    list_unlock();
    n as i32
}

/// The `_popen` child `file` is a pipe to, and make it none; 0 if there is
/// none.
pub fn take_child(file: u64) -> u64 {
    if is_std(file) {
        return 0;
    }
    let owner = field!(Stream(file).block(), HeapStream.owner);
    match owner.read() {
        TEMPORARY | FREE => 0,
        child => {
            owner.write(0);
            nt_types::wide(child)
        }
    }
}

/// Make `child`, a process handle, [`take_child`]'s for the heap stream
/// `file`.
pub fn set_child(file: u64, child: u64) {
    field!(Stream(file).block(), HeapStream.owner).write(nt_types::narrow(child));
}

/// `fflush(NULL)`, `exit` and `_cexit`.
pub fn flush_all() -> bool {
    flush_streams(false)
}

/// The flush at process detach, a fallback for a process that ended
/// without `exit` or `_cexit` (with `ExitProcess`, say): the bytes a
/// stream still holds are written; a stream already flushed is left alone.
pub fn flush_at_detach() {
    flush_streams(true);
}

/// A heap stream over `fd` with `_flag` `flags`, one that `fclose` closed or a
/// new one; or 0 with `ENOMEM`, or `EMFILE` when [`MAX_STREAMS`] are open.
pub fn new_stream(fd: i32, flags: u32) -> u64 {
    list_lock();
    let file = if open_streams() < MAX_STREAMS.load(R) {
        let free = list(LIST_CAPACITY.load(R)).iter().find(|&f| f != 0 && claim(f));
        let file = free.unwrap_or_else(make_stream);
        if file != 0 {
            Stream(file).open_as(fd, flags);
        }
        file
    } else {
        errno::set(EMFILE);
        0
    };
    list_unlock();
    file
}

/// Take the heap stream `file` if `fclose` has given it up. The caller holds
/// the list's lock.
fn claim(file: u64) -> bool {
    let owner = field!(Stream(file).block(), HeapStream.owner);
    let free = owner.read() == FREE;
    if free {
        owner.write(0);
    }
    free
}

/// A new heap stream that is not open, listed and with its lock made; or 0
/// with `ENOMEM`. The caller holds the list's lock.
fn make_stream() -> u64 {
    let block = GuestPtr::<HeapStream>::new(heap::alloc(size_of::<HeapStream>() as u64, true));
    if block.is_null() {
        errno::set(ENOMEM);
        return 0;
    }
    RtlInitializeCriticalSection(field!(block, HeapStream.lock).addr());
    let file = field!(block, HeapStream.file).addr();
    if !register(file) {
        RtlDeleteCriticalSection(field!(block, HeapStream.lock).addr());
        heap::release(block.addr());
        return 0;
    }
    file
}

// ------------------------------------------------------------- exports

/// `FILE *__iob_func(void)`: `_iob`.
#[unsafe(no_mangle)]
pub extern "C" fn __iob_func() -> u64 {
    iob()
}

pub fn stdin() -> u64 {
    iob()
}

pub fn stdout() -> u64 {
    std_stream(1)
}

/// `stderr`, `&_iob[2]`.
pub fn stderr() -> u64 {
    std_stream(2)
}

/// `size_t fwrite(const void *buffer, size_t size, size_t count, FILE *stream)`
#[unsafe(no_mangle)]
pub extern "C" fn fwrite(buffer: Ptr, size: Ptr, count: Ptr, file: Ptr) -> u64 {
    let buffer = nt_types::wide(buffer);
    let size = nt_types::wide(size);
    let count = nt_types::wide(count);
    let file = nt_types::wide(file);
    if size == 0 || count == 0 {
        return 0;
    }
    let Some(total) = size.checked_mul(count).filter(|_| buffer != 0) else {
        errno::set(EINVAL);
        return 0;
    };
    with(file, 0, |s| s.write(buffer, total) / size)
}

/// `size_t fread(void *buffer, size_t size, size_t count, FILE *stream)`
#[unsafe(no_mangle)]
pub extern "C" fn fread(buffer: Ptr, size: Ptr, count: Ptr, file: Ptr) -> u64 {
    let buffer = nt_types::wide(buffer);
    let size = nt_types::wide(size);
    let count = nt_types::wide(count);
    let file = nt_types::wide(file);
    if size == 0 || count == 0 {
        return 0;
    }
    let Some(total) = size.checked_mul(count).filter(|_| buffer != 0) else {
        errno::set(EINVAL);
        return 0;
    };
    with(file, 0, |s| s.read(buffer, total) / size)
}

/// `int fputs(const char *str, FILE *stream)`: 0, or `EOF`.
#[unsafe(no_mangle)]
pub extern "C" fn fputs(text: Ptr, file: Ptr) -> i32 {
    let text = nt_types::wide(text);
    let file = nt_types::wide(file);
    if text == 0 {
        errno::set(EINVAL);
        return EOF;
    }
    let n = ptr::strlen(text) as u64;
    with(file, EOF, |s| if s.write(text, n) == n { 0 } else { EOF })
}

/// `int fputc(int c, FILE *stream)`
#[unsafe(no_mangle)]
pub extern "C" fn fputc(c: i32, file: Ptr) -> i32 {
    let file = nt_types::wide(file);
    with(file, EOF, |s| if s.write_byte(c as u8) { i32::from(c as u8) } else { EOF })
}

/// `int putc(int c, FILE *stream)`
#[unsafe(no_mangle)]
pub extern "C" fn putc(c: i32, file: Ptr) -> i32 {
    let file = nt_types::wide(file);
    fputc(c, nt_types::narrow(file))
}

/// `int putchar(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn putchar(c: i32) -> i32 {
    fputc(c, nt_types::narrow(stdout()))
}

/// `int fgetc(FILE *stream)`
#[unsafe(no_mangle)]
pub extern "C" fn fgetc(file: Ptr) -> i32 {
    let file = nt_types::wide(file);
    with(file, EOF, |s| s.read_byte().map_or(EOF, i32::from))
}

/// `int getc(FILE *stream)`
#[unsafe(no_mangle)]
pub extern "C" fn getc(file: Ptr) -> i32 {
    let file = nt_types::wide(file);
    fgetc(nt_types::narrow(file))
}

/// `int getchar(void)`
#[unsafe(no_mangle)]
pub extern "C" fn getchar() -> i32 {
    fgetc(nt_types::narrow(stdin()))
}

/// `int _flsbuf(int c, FILE *stream)`: what the `putc` macro calls when
/// `_cnt`, which it has taken below zero, runs out: write `c` out with what
/// the full buffer holds; `c` as an `unsigned char`, or `EOF`.
#[unsafe(no_mangle)]
pub extern "C" fn _flsbuf(c: i32, file: Ptr) -> i32 {
    with(nt_types::wide(file), EOF, |s| {
        s.set_cnt(s.cnt());
        if s.write_byte(c as u8) { i32::from(c as u8) } else { EOF }
    })
}

/// `int _filbuf(FILE *stream)`: what the `getc` macro calls when `_cnt`
/// runs out: refill the buffer and take its first byte, or `EOF`.
#[unsafe(no_mangle)]
pub extern "C" fn _filbuf(file: Ptr) -> i32 {
    let file = nt_types::wide(file);
    with(file, EOF, |s| {
        if !s.fill() {
            return EOF;
        }
        let p = s.ptr();
        s.set_ptr(p + 1);
        s.set_cnt(s.cnt() - 1);
        i32::from(ptr::read_u8(p))
    })
}

/// `char *fgets(char *buffer, int n, FILE *stream)`: up to `n - 1` bytes,
/// through the first newline; NULL if the stream had nothing. An `n` of 0 is
/// NULL without an error, one of 1 an empty string (native run r1,
/// 51923981536).
#[unsafe(no_mangle)]
pub extern "C" fn fgets(buffer: Ptr, n: i32, file: Ptr) -> u64 {
    let buffer = nt_types::wide(buffer);
    let file = nt_types::wide(file);
    if n == 0 {
        return 0;
    }
    if buffer == 0 || n < 0 {
        errno::set(EINVAL);
        return 0;
    }
    let room = n as u64 - 1;
    with(file, 0, |s| {
        let mut i = 0u64;
        if room > 0 && !s.start_reading() {
            return 0;
        }
        while i < room && (s.cnt() > 0 || s.fill()) {
            let (from, have) = (s.ptr(), s.cnt().min(room - i));
            let line = ptr::bytes(from, have as usize).iter().position(|&b| b == b'\n');
            let k = line.map_or(have, |at| at as u64 + 1);
            ptr::copy(buffer + i, from, k);
            s.set_ptr(from + k);
            s.set_cnt(s.cnt() - k);
            i += k;
            if line.is_some() {
                break;
            }
        }
        if i == 0 && room > 0 {
            return 0;
        }
        GuestPtr::<u8>::new(buffer).add(i as usize).write(0);
        buffer
    })
}

/// `int ungetc(int c, FILE *stream)`: `c` goes back in front of the
/// buffered bytes, where the next read (or the `getc` macro) finds it.
/// One byte is always possible; more while there is room before `_ptr`.
#[unsafe(no_mangle)]
pub extern "C" fn ungetc(c: i32, file: Ptr) -> i32 {
    let file = nt_types::wide(file);
    if c == EOF {
        return EOF;
    }
    with(file, EOF, |s| if s.unread(&[c as u8]) { i32::from(c as u8) } else { EOF })
}

/// `int fflush(FILE *stream)`: NULL flushes every stream.
#[unsafe(no_mangle)]
pub extern "C" fn fflush(file: Ptr) -> i32 {
    let file = nt_types::wide(file);
    if file == 0 {
        return if flush_all() { 0 } else { EOF };
    }
    with(file, EOF, |s| if s.flush() { 0 } else { EOF })
}

const IOFBF: i32 = 0x0000;
/// Line buffering is full buffering on Windows, as Microsoft documents.
const IOLBF: i32 = 0x0040;
const IONBF_MODE: i32 = 0x0004;

/// `int setvbuf(FILE *stream, char *buffer, int mode, size_t size)`
#[unsafe(no_mangle)]
pub extern "C" fn setvbuf(file: Ptr, buffer: Ptr, mode: i32, size: Ptr) -> i32 {
    let file = nt_types::wide(file);
    let buffer = nt_types::wide(buffer);
    let size = nt_types::wide(size);
    if mode != IOFBF && mode != IOLBF && mode != IONBF_MODE {
        errno::set(EINVAL);
        return -1;
    }
    if mode != IONBF_MODE && !(2..=i32::MAX as u64).contains(&size) {
        errno::set(EINVAL);
        return -1;
    }
    with(file, -1, |s| {
        s.flush();
        s.drop_buffer();
        if mode == IONBF_MODE {
            s.or(IONBF);
            s.set_buffer(s.charbuf(), CHARBUF_SIZE);
            return 0;
        }
        let (b, kind) = if buffer == 0 { (heap::alloc(size, false), IOMYBUF) } else { (buffer, IOYOURBUF) };
        if b == 0 {
            errno::set(ENOMEM);
            return -1;
        }
        s.or(kind | IOSETVBUF);
        s.set_buffer(b, size as u32);
        0
    })
}

/// `void setbuf(FILE *stream, char *buffer)`
#[unsafe(no_mangle)]
pub extern "C" fn setbuf(file: Ptr, buffer: Ptr) {
    let file = nt_types::wide(file);
    let buffer = nt_types::wide(buffer);
    if buffer == 0 {
        setvbuf(nt_types::narrow(file), 0, IONBF_MODE, 0);
    } else {
        setvbuf(nt_types::narrow(file), nt_types::narrow(buffer), IOFBF, nt_types::narrow(SETBUF_SIZE));
    }
}

/// `int fclose(FILE *stream)`: a heap stream's block is kept for the next
/// stream.
#[unsafe(no_mangle)]
pub extern "C" fn fclose(file: Ptr) -> i32 {
    let file = nt_types::wide(file);
    let ok = with(file, false, |s| s.close());
    if file != 0 && !is_std(file) {
        // `_pclose` has taken the child before it comes here.
        let child = take_child(file);
        if child != 0 {
            crate::imports::CloseHandle(child);
        }
        list_lock();
        // Not if `new_stream` took the block of a stream closed before.
        if !Stream(file).is_open() {
            field!(Stream(file).block(), HeapStream.owner).write(FREE);
        }
        list_unlock();
    }
    if ok { 0 } else { EOF }
}

/// `int _fileno(FILE *stream)`
#[unsafe(no_mangle)]
pub extern "C" fn _fileno(file: Ptr) -> i32 {
    let file = nt_types::wide(file);
    if file == 0 {
        errno::set(EINVAL);
        return -1;
    }
    Stream(file).fd()
}

/// `int feof(FILE *stream)`: `_IOEOF` of `_flag`, as the macro reads it.
#[unsafe(no_mangle)]
pub extern "C" fn feof(file: Ptr) -> i32 {
    let file = nt_types::wide(file);
    if file == 0 {
        errno::set(EINVAL);
        return 0;
    }
    (Stream(file).flag() & IOEOF) as i32
}

/// `int ferror(FILE *stream)`: `_IOERR` of `_flag`.
#[unsafe(no_mangle)]
pub extern "C" fn ferror(file: Ptr) -> i32 {
    let file = nt_types::wide(file);
    if file == 0 {
        errno::set(EINVAL);
        return 0;
    }
    (Stream(file).flag() & IOERR) as i32
}

/// `void clearerr(FILE *stream)`: also the descriptor's end of file.
#[unsafe(no_mangle)]
pub extern "C" fn clearerr(file: Ptr) {
    let file = nt_types::wide(file);
    with(file, (), |s| {
        s.clear(IOERR | IOEOF);
        lowio::clear_eof(s.fd());
    });
}

/// `int fseek(FILE *stream, long offset, int origin)`
#[unsafe(no_mangle)]
pub extern "C" fn fseek(file: Ptr, offset: i32, origin: i32) -> i32 {
    let file = nt_types::wide(file);
    with(file, -1, |s| s.seek(i64::from(offset), origin))
}

/// `long ftell(FILE *stream)`: -1 with `EINVAL` past `LONG_MAX`.
#[unsafe(no_mangle)]
pub extern "C" fn ftell(file: Ptr) -> i32 {
    let file = nt_types::wide(file);
    let p = with(file, -1, |s| s.tell());
    if p > i64::from(i32::MAX) {
        errno::set(EINVAL);
        return -1;
    }
    p as i32
}

/// `int fgetpos(FILE *stream, fpos_t *pos)`: `fpos_t` is a 64-bit offset.
#[unsafe(no_mangle)]
pub extern "C" fn fgetpos(file: Ptr, pos: Ptr) -> i32 {
    let file = nt_types::wide(file);
    let pos = nt_types::wide(pos);
    if pos == 0 {
        errno::set(EINVAL);
        return -1;
    }
    let p = with(file, -1, |s| s.tell());
    if p < 0 {
        return -1;
    }
    ptr::write_u64(pos, p as u64);
    0
}

/// `int fsetpos(FILE *stream, const fpos_t *pos)`
#[unsafe(no_mangle)]
pub extern "C" fn fsetpos(file: Ptr, pos: Ptr) -> i32 {
    let file = nt_types::wide(file);
    let pos = nt_types::wide(pos);
    if pos == 0 {
        errno::set(EINVAL);
        return -1;
    }
    with(file, -1, |s| s.seek(ptr::read_u64(pos) as i64, 0))
}

// ------------------------------------------------------------- opening

/// A parsed `fopen` mode: `_open` flags and the stream's `_flag`.
struct Mode {
    oflag: i32,
    flags: u32,
}

/// Parse a mode: `r`, `w` or `a`, then any of `+`, `b` or `t`, `c` or
/// `n`, `S` or `R`, `T`, `D` and `N`. As in msvcrt, the first character
/// that is none of these, or repeats one already given, ends the mode;
/// the rest is ignored, unless it asks for a Unicode stream (`ccs=`), which
/// msvcrt.dll does not have here: `None` (D1328).
fn parse_mode(mode: &Text) -> Option<Mode> {
    use lowio::*;
    // A wide character that is no byte is no mode character.
    let at = |i: usize| u8::try_from(mode.at(i)).unwrap_or(0xFF);
    let mut m = match at(0) {
        b'r' => Mode { oflag: O_RDONLY, flags: IOREAD },
        b'w' => Mode { oflag: O_WRONLY | O_CREAT | O_TRUNC, flags: IOWRT },
        b'a' => Mode { oflag: O_WRONLY | O_CREAT | O_APPEND, flags: IOWRT },
        _ => return None,
    };
    if crate::startup::_commode.load(R) as u32 & IOCOMMIT != 0 {
        m.flags |= IOCOMMIT;
    }
    let (mut plus, mut kind, mut commit, mut access, mut temp, mut short, mut inherit) =
        (false, false, false, false, false, false, false);
    let mut i = 1;
    loop {
        let c = at(i);
        let seen = match c {
            b'+' => core::mem::replace(&mut plus, true),
            b't' | b'b' => core::mem::replace(&mut kind, true),
            b'c' | b'n' => core::mem::replace(&mut commit, true),
            b'S' | b'R' => core::mem::replace(&mut access, true),
            b'D' => core::mem::replace(&mut temp, true),
            b'T' => core::mem::replace(&mut short, true),
            b'N' => core::mem::replace(&mut inherit, true),
            _ => true,
        };
        if seen {
            let mut rest = i;
            while matches!(at(rest), b' ' | b',') {
                rest += 1;
            }
            // Stops at the first difference, so never past the NUL.
            if b"ccs".iter().enumerate().all(|(k, &want)| at(rest + k) == want) {
                return None;
            }
            break;
        }
        match c {
            b'+' => {
                m.oflag = (m.oflag & !3) | O_RDWR;
                m.flags = (m.flags & IOCOMMIT) | IORW;
            }
            b't' => m.oflag |= O_TEXT,
            b'b' => m.oflag |= O_BINARY,
            b'c' => m.flags |= IOCOMMIT,
            b'n' => m.flags &= !IOCOMMIT,
            b'S' => m.oflag |= O_SEQUENTIAL,
            b'R' => m.oflag |= O_RANDOM,
            b'D' => m.oflag |= O_TEMPORARY,
            b'T' => m.oflag |= O_SHORT_LIVED,
            b'N' => m.oflag |= O_NOINHERIT,
            _ => {}
        }
        i += 1;
    }
    Some(m)
}

/// `S_IREAD | S_IWRITE`: what `fopen` creates files with.
const CREATE_PERMISSIONS: i32 = 0x180;

/// A name or a mode, narrow or wide.
#[derive(Clone, Copy)]
pub struct Text {
    pub addr: u64,
    pub wide: bool,
}

impl Text {
    pub fn narrow(addr: u64) -> Text {
        Text { addr, wide: false }
    }
    pub fn wide(addr: u64) -> Text {
        Text { addr, wide: true }
    }
    fn at(&self, i: usize) -> u32 {
        if self.wide {
            u32::from(GuestPtr::<u16>::new(self.addr).add(i).read())
        } else {
            u32::from(GuestPtr::<u8>::new(self.addr).add(i).read())
        }
    }
}

impl crt::spawn::Text for Text {
    fn len(&self) -> usize {
        if self.wide { ptr::wcslen(self.addr) } else { ptr::strlen(self.addr) }
    }
    fn unit(&self, i: usize) -> u16 {
        self.at(i) as u16
    }
}

/// Open `path` into the stream `into`, or into a new heap stream when `into`
/// is 0, sharing it with others as `shflag` (`_SH_*`) says. Returns the
/// stream or 0.
pub fn open_into(path: Text, mode: Text, shflag: i32, into: u64) -> u64 {
    if path.addr == 0 || mode.addr == 0 {
        errno::set(EINVAL);
        return 0;
    }
    let Some(m) = parse_mode(&mode) else {
        errno::set(EINVAL);
        return 0;
    };
    let fd = if path.wide {
        lowio::open_shared(path.addr, m.oflag, shflag, CREATE_PERMISSIONS)
    } else {
        let Some(w) = crate::files::widen(path.addr) else { return 0 };
        let fd = lowio::open_shared(w, m.oflag, shflag, CREATE_PERMISSIONS);
        heap::release(w);
        fd
    };
    if fd < 0 {
        return 0;
    }
    if into != 0 {
        Stream(into).open_as(fd, m.flags);
        return into;
    }
    let file = new_stream(fd, m.flags);
    if file == 0 {
        lowio::_close(fd);
    }
    file
}

/// `FILE *fopen(const char *path, const char *mode)`
#[unsafe(no_mangle)]
pub extern "C" fn fopen(path: Ptr, mode: Ptr) -> u64 {
    let path = nt_types::wide(path);
    let mode = nt_types::wide(mode);
    open_into(Text::narrow(path), Text::narrow(mode), share::DENYNO, 0)
}

/// `FILE *freopen(const char *path, const char *mode, FILE *stream)`:
/// `stream` is closed (errors ignored) and opened again on `path`; NULL
/// leaves it closed.
#[unsafe(no_mangle)]
pub extern "C" fn freopen(path: Ptr, mode: Ptr, file: Ptr) -> u64 {
    let path = nt_types::wide(path);
    let mode = nt_types::wide(mode);
    let file = nt_types::wide(file);
    reopen(Text::narrow(path), Text::narrow(mode), share::DENYNO, file)
}

/// [`freopen`] with a share flag.
pub fn reopen(path: Text, mode: Text, shflag: i32, file: u64) -> u64 {
    if file != 0 && !is_std(file) {
        // One that `fclose` closed is the caller's again.
        list_lock();
        claim(file);
        list_unlock();
    }
    with(file, 0, |s| {
        if s.is_open() {
            s.close();
        }
        if !is_std(file) {
            // No longer `tmpfile`'s; a `_popen` child stays `_pclose`'s.
            let owner = field!(s.block(), HeapStream.owner);
            if owner.read() == TEMPORARY {
                owner.write(0);
            }
        }
        open_into(path, mode, shflag, file)
    })
}

/// `FILE *_fdopen(int fd, const char *mode)`: a stream over an open
/// descriptor, whose translation mode stays as it is.
#[unsafe(no_mangle)]
pub extern "C" fn _fdopen(fd: i32, mode: Ptr) -> u64 {
    open_descriptor(fd, Text::narrow(nt_types::wide(mode)))
}

/// [`_fdopen`] with a narrow or wide mode.
pub fn open_descriptor(fd: i32, mode: Text) -> u64 {
    if mode.addr == 0 {
        errno::set(EINVAL);
        return 0;
    }
    let Some(m) = parse_mode(&mode) else {
        errno::set(EINVAL);
        return 0;
    };
    if lowio::check(fd).is_none() {
        return 0;
    }
    new_stream(fd, m.flags)
}

/// The length of the root at the start of the wide path `path` (`n`
/// units): `X:` for a drive letter, `\\server\share` for a UNC path.
fn root_len(path: u64, n: u64) -> Option<u64> {
    let at = |i: u64| GuestPtr::<u16>::new(path).add(i as usize).read();
    let sep = u16::from(b'\\');
    if n >= 2 && at(1) == u16::from(b':') {
        return Some(2);
    }
    if n < 2 || at(0) != sep || at(1) != sep {
        return None;
    }
    // Up to the separator after the share name, or the whole path.
    let mut seps = 0;
    Some(
        (2..n)
            .find(|&i| {
                seps += u32::from(at(i) == sep);
                seps == 2
            })
            .unwrap_or(n),
    )
}

/// The root directory of the current drive, `X:\` or `\\server\share\`, as
/// a new wide string the caller releases; 0 with errno set if the current
/// directory cannot be read or has neither form.
fn current_root() -> u64 {
    let Some(cwd) = crate::files::wide_result(GetCurrentDirectoryW) else { return 0 };
    let root = match root_len(cwd, ptr::wcslen(cwd) as u64) {
        None => {
            errno::set(EINVAL);
            0
        }
        Some(len) => {
            let root = heap::alloc(2 * (len + 2), false);
            if root == 0 {
                errno::set(ENOMEM);
            } else {
                ptr::copy(root, cwd, 2 * len);
                let units = GuestPtr::<u16>::new(root);
                units.add(len as usize).write(u16::from(b'\\'));
                units.add(len as usize + 1).write(0);
            }
            root
        }
    };
    heap::release(cwd);
    root
}

/// `FILE *tmpfile(void)`: a new file, with a unique name, in the root
/// directory of the current drive, as Microsoft documents ("tmpfile",
/// Microsoft Learn); opened `w+b` and deleted when the stream is closed
/// (or the process ends). NULL with errno set when the file cannot be
/// made there, for example when the user may not write the root.
#[unsafe(no_mangle)]
pub extern "C" fn tmpfile() -> u64 {
    const MAX_PATH: u64 = 260;
    let root = current_root();
    if root == 0 {
        return 0;
    }
    let name = heap::alloc(2 * MAX_PATH, false);
    if name == 0 {
        heap::release(root);
        errno::set(ENOMEM);
        return 0;
    }
    let prefix: [u16; 2] = [u16::from(b't'), 0];
    // GetTempFileNameW makes the file, so the name is ours; the open below
    // makes the handle delete it on close.
    let fd = if GetTempFileNameW(root, prefix.as_ptr() as u64, 0, name) != 0 {
        use lowio::*;
        let fd = open_wide(name, O_CREAT | O_TRUNC | O_RDWR | O_BINARY | O_TEMPORARY, CREATE_PERMISSIONS);
        if fd < 0 {
            DeleteFileW(name);
        }
        fd
    } else {
        errno::set_os_error(GetLastError());
        -1
    };
    heap::release(name);
    heap::release(root);
    if fd < 0 {
        return 0;
    }
    let file = new_stream(fd, IORW);
    if file == 0 {
        lowio::_close(fd);
        return 0;
    }
    field!(Stream(file).block(), HeapStream.owner).write(TEMPORARY);
    file
}
