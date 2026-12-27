//! The LZ functions (M11, D1304), which expand the files of MS-DOS'
//! `COMPRESS.EXE` (`rtl::szdd`) and take any other file as it is.
//!
//! - An LZ handle of a compressed file is a small odd number, which no file's
//!   handle can be; one of any other file is the file's handle (inferred: Learn
//!   calls the handles usable by these functions only).
//! - At most 16 compressed files are open (Learn). The bound of 16 files that
//!   are not compressed is not kept: nothing is held for those.
//! - No function but `GetExpandedName` changes the last error (Learn).
//!
//! What native run 52106714478 shows is D1416's.

use alloc::vec::Vec;
use guest_common::ptr::{self, GuestPtr, addr_of};
use guest_common::sync::SpinLock;
use nt_types::{Ptr, narrow, wide};
use rtl::szdd::{self, Expander, HEADER, Kind};

use crate::imports::{self, ProcessHeap};
use crate::legacy::{OpenFile, handle};

/// `LZERROR_*` (`lzexpand.h`).
mod lzerror {
    pub const BADINHANDLE: i32 = -1;
    pub const BADOUTHANDLE: i32 = -2;
    pub const READ: i32 = -3;
    pub const WRITE: i32 = -4;
    pub const GLOBALLOC: i32 = -5;
    pub const GLOBLOCK: i32 = -6;
    pub const BADVALUE: i32 = -7;
    pub const UNKNOWNALG: i32 = -8;
}

/// The most compressed files at a time (Learn).
const FILES: usize = 16;
/// The first LZ handle; the others follow by 4.
const FIRST: i32 = 0x401;
const BLOCK: usize = 4096;
const FILE_BEGIN: u32 = 0;
const FILE_END: u32 = 2;
const GENERIC_READ: u32 = 0x8000_0000;
const FILE_SHARE_READ: u32 = 1;
const OPEN_EXISTING: u32 = 3;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_DATA: u32 = 13;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;

type Bytes = Vec<u8, ProcessHeap>;

/// A compressed file.
struct Source {
    /// Its `HFILE`.
    file: i32,
    /// The size it expands to.
    size: u32,
    /// Where the next read begins, and how many bytes `expander` gave.
    at: u32,
    given: u32,
    expander: Expander,
    /// What was read of the file and is not expanded yet, and where in the
    /// file the next read is.
    input: Bytes,
    used: usize,
    next: u64,
}

/// One of the handles. A function takes the file out while it works on it.
enum Slot {
    Free,
    /// Free again: its last handle is told from one that never was.
    Closed,
    Busy,
    Open(Vec<Source, ProcessHeap>),
}

static OPEN: SpinLock<[Slot; FILES]> = SpinLock::new([const { Slot::Free }; FILES]);

/// Keeps the thread's last error.
struct LastError(u32);

impl LastError {
    fn keep() -> LastError {
        LastError(imports::GetLastError())
    }
}

impl Drop for LastError {
    fn drop(&mut self) {
        imports::SetLastError(self.0);
    }
}

fn zeros(n: usize) -> Result<Bytes, i32> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(n).map_err(|_| lzerror::GLOBALLOC)?;
    v.resize(n, 0);
    Ok(v)
}

/// Read at `at` of the file into `to`; how many bytes.
fn read_at(file: i32, at: u64, to: &mut [u8]) -> Result<usize, i32> {
    let mut got = 0u32;
    let ok = imports::SetFilePointerEx(handle(file), at as i64, 0, FILE_BEGIN) != 0
        && imports::ReadFile(handle(file), to.as_mut_ptr() as u64, to.len() as u32, addr_of(&mut got), 0) != 0;
    if ok { Ok(got as usize) } else { Err(lzerror::BADINHANDLE) }
}

/// The kind of the file, from its first bytes.
fn kind_of(file: i32) -> Result<Kind, i32> {
    let mut start = [0u8; HEADER];
    let n = read_at(file, 0, &mut start)?;
    Ok(szdd::kind(&start[..n]))
}

impl Source {
    fn new(file: i32, size: u32) -> Result<Source, i32> {
        let input = zeros(0)?;
        Ok(Source { file, size, at: 0, given: 0, expander: Expander::default(), input, used: 0, next: HEADER as u64 })
    }

    /// The next expanded byte. A file that ends before its size is no valid
    /// one (inferred).
    fn byte(&mut self) -> Result<u8, i32> {
        let Source { file, input, used, next, .. } = self;
        let mut failed = lzerror::READ;
        let c = self.expander.next(|| {
            if *used == input.len() {
                let mut block = zeros(BLOCK).map_err(|e| failed = e).ok()?;
                let n = read_at(*file, *next, &mut block).map_err(|e| failed = e).ok()?;
                block.truncate(n);
                *next += n as u64;
                (*input, *used) = (block, 0);
            }
            let c = *input.get(*used)?;
            *used += 1;
            Some(c)
        });
        self.given += u32::from(c.is_some());
        c.ok_or(failed)
    }

    /// Up to `n` expanded bytes from where the last read ended, each given to
    /// `put`.
    fn read(&mut self, n: u32, mut put: impl FnMut(u32, u8)) -> Result<u32, i32> {
        let n = n.min(self.size.saturating_sub(self.at));
        if n == 0 {
            return Ok(0);
        }
        if self.given > self.at {
            *self = Source { at: self.at, ..Source::new(self.file, self.size)? };
        }
        while self.given < self.at {
            self.byte()?;
        }
        for i in 0..n {
            put(i, self.byte()?);
        }
        self.at += n;
        Ok(n)
    }
}

/// The slot an LZ handle of a compressed file stands for.
fn slot(h: i32) -> Option<usize> {
    let n = h.checked_sub(FIRST)?;
    (n >= 0 && n % 4 == 0 && n / 4 < FILES as i32).then_some((n / 4) as usize)
}

/// Run `f` on the compressed file of the slot `n`.
fn with<R>(n: usize, f: impl FnOnce(&mut Source) -> Result<R, i32>) -> Result<R, i32> {
    let taken = OPEN.with(|s| match core::mem::replace(&mut s[n], Slot::Busy) {
        Slot::Open(v) => Ok(v),
        Slot::Busy => Err(lzerror::GLOBLOCK),
        Slot::Free => {
            s[n] = Slot::Free;
            Err(lzerror::BADINHANDLE)
        }
        Slot::Closed => {
            s[n] = Slot::Closed;
            Err(lzerror::GLOBLOCK)
        }
    });
    let mut source = taken?;
    let r = f(&mut source[0]);
    OPEN.with(|s| s[n] = Slot::Open(source));
    r
}

fn init(file: i32) -> Result<i32, i32> {
    if slot(file).is_some() {
        return Err(lzerror::BADINHANDLE);
    }
    let size = match kind_of(file)? {
        Kind::Plain => {
            imports::SetFilePointerEx(handle(file), 0, 0, FILE_BEGIN);
            return Ok(file);
        }
        Kind::UnknownMode => return Err(lzerror::UNKNOWNALG),
        Kind::Compressed { size, .. } => size,
    };
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(1).map_err(|_| lzerror::GLOBALLOC)?;
    v.push(Source::new(file, size)?);
    let mut v = Some(v);
    let n = OPEN.with(|s| {
        let n = s.iter().position(|s| matches!(s, Slot::Free | Slot::Closed))?;
        s[n] = Slot::Open(v.take()?);
        Some(n)
    });
    n.map(|n| FIRST + 4 * n as i32).ok_or(lzerror::GLOBALLOC)
}

fn value(r: Result<i32, i32>) -> i32 {
    r.unwrap_or_else(|e| e)
}

/// `INT LZStart(VOID)`: nothing to do for 32-bit programs and later; `TRUE`
/// (the SDK's prototype; the value is inferred).
#[unsafe(no_mangle)]
pub extern "system" fn LZStart() -> i32 {
    1
}

/// `VOID LZDone(VOID)`: the end of [`LZStart`].
#[unsafe(no_mangle)]
pub extern "system" fn LZDone() {}

/// `INT LZInit(INT hfSource)`: an LZ handle for the file, which is read from
/// its start.
#[unsafe(no_mangle)]
pub extern "system" fn LZInit(file: i32) -> i32 {
    let _kept = LastError::keep();
    value(init(file))
}

/// Up to `n` expanded bytes of the slot's file to `out`. They go through a
/// block of our own: the program's buffer may raise an exception, and the slot
/// must be back by then.
fn read_slot(slot: usize, out: u64, n: u32) -> Result<i32, i32> {
    let mut block = zeros(BLOCK.min(n as usize))?;
    let mut done = 0;
    loop {
        let part = (n - done).min(block.len() as u32);
        let got = with(slot, |s| s.read(part, |i, c| block[i as usize] = c))?;
        ptr::write_bytes(GuestPtr::new(out + u64::from(done)), &block[..got as usize]);
        done += got;
        if got == 0 || done == n {
            return Ok(done as i32);
        }
    }
}

/// `INT LZRead(INT hFile, CHAR *lpBuffer, INT cbRead)`.
#[unsafe(no_mangle)]
pub extern "system" fn LZRead(h: i32, buffer: Ptr, n: i32) -> i32 {
    let _kept = LastError::keep();
    let Ok(n) = u32::try_from(n) else { return lzerror::BADVALUE };
    let out = wide(buffer);
    let Some(slot) = slot(h) else {
        let mut got = 0u32;
        let ok = imports::ReadFile(handle(h), out, n, addr_of(&mut got), 0) != 0;
        return if ok { got as i32 } else { lzerror::BADINHANDLE };
    };
    value(read_slot(slot, out, n))
}

/// `LONG LZSeek(INT hFile, LONG lOffset, INT iOrigin)`: the new position, in
/// the expanded file. One before the start is LZERROR_BADVALUE; one past the
/// end is taken, and nothing is read there (inferred for a compressed file).
#[unsafe(no_mangle)]
pub extern "system" fn LZSeek(h: i32, offset: i32, origin: i32) -> i32 {
    let _kept = LastError::keep();
    if !(0..=2).contains(&origin) {
        return lzerror::BADVALUE;
    }
    let Some(slot) = slot(h) else {
        let mut at = 0u64;
        if imports::SetFilePointerEx(handle(h), offset.into(), addr_of(&mut at), origin as u32) != 0 {
            return at as i32;
        }
        let bad = imports::GetLastError() == ERROR_INVALID_HANDLE;
        return if bad { lzerror::BADINHANDLE } else { lzerror::BADVALUE };
    };
    value(with(slot, |s| {
        let from = [0, s.at, s.size][origin as usize];
        let at = i64::from(from) + i64::from(offset);
        let at = i32::try_from(at).ok().filter(|at| *at >= 0).ok_or(lzerror::BADVALUE)?;
        s.at = at as u32;
        Ok(at)
    }))
}

/// Write to the end of the destination.
fn write(file: i32, data: &mut [u8]) -> Result<(), i32> {
    let mut put = 0u32;
    if imports::WriteFile(handle(file), data.as_mut_ptr() as u64, data.len() as u32, addr_of(&mut put), 0) == 0 {
        let bad = imports::GetLastError() == ERROR_INVALID_HANDLE;
        return Err(if bad { lzerror::BADOUTHANDLE } else { lzerror::WRITE });
    }
    if put as usize == data.len() { Ok(()) } else { Err(lzerror::WRITE) }
}

/// Copy what `more` gives, a block at a time, until it gives nothing.
fn copy(to: i32, mut more: impl FnMut(&mut [u8]) -> Result<usize, i32>) -> Result<i32, i32> {
    let (mut block, mut size) = (zeros(BLOCK)?, 0i32);
    loop {
        let n = more(&mut block)?;
        if n == 0 {
            return Ok(size);
        }
        write(to, &mut block[..n])?;
        size = size.wrapping_add(n as i32);
    }
}

fn copy_file(from: i32, to: i32) -> Result<i32, i32> {
    let expanded = |mut s: Source| {
        copy(to, |b| {
            let n = b.len() as u32;
            s.read(n, |i, c| b[i as usize] = c).map(|n| n as usize)
        })
    };
    if let Some(slot) = slot(from) {
        return with(slot, |s| {
            // What the handle's own reads had read ahead stays valid: they
            // say where they read.
            expanded(Source::new(s.file, s.size)?)
        });
    }
    match kind_of(from)? {
        Kind::UnknownMode => Err(lzerror::UNKNOWNALG),
        Kind::Compressed { size, .. } => expanded(Source::new(from, size)?),
        Kind::Plain => {
            // As much as there is now: the destination may be the same file.
            let (mut at, mut size) = (0u64, 0u64);
            if imports::SetFilePointerEx(handle(from), 0, addr_of(&mut size), FILE_END) == 0 {
                return Err(lzerror::BADINHANDLE);
            }
            copy(to, |b| {
                let room = (b.len() as u64).min(size.saturating_sub(at)) as usize;
                let n = read_at(from, at, &mut b[..room])?;
                at += n as u64;
                Ok(n)
            })
        }
    }
}

/// `LONG LZCopy(INT hfSource, INT hfDest)`: the whole source, expanded if it
/// is compressed, written at the destination's position; its size. A file's
/// own handle that never went through [`LZInit`] is taken too, and the
/// source's position is not used (both inferred).
#[unsafe(no_mangle)]
pub extern "system" fn LZCopy(from: i32, to: i32) -> i32 {
    let _kept = LastError::keep();
    let to = slot(to).map_or(Ok(to), |n| with(n, |s| Ok(s.file)));
    value(to.map_err(|_| lzerror::BADOUTHANDLE).and_then(|to| copy_file(from, to)))
}

/// `LONG CopyLZFile(INT hfSource, INT hfDest)`: [`LZCopy`] for a program that
/// called [`LZStart`] (the SDK's prototype).
#[unsafe(no_mangle)]
pub extern "system" fn CopyLZFile(from: i32, to: i32) -> i32 {
    LZCopy(from, to)
}

/// `VOID LZClose(INT hFile)`: closes the file too.
#[unsafe(no_mangle)]
pub extern "system" fn LZClose(h: i32) {
    let _kept = LastError::keep();
    let file = match slot(h) {
        None => h,
        Some(n) => {
            let closed = OPEN.with(|s| match core::mem::replace(&mut s[n], Slot::Closed) {
                Slot::Open(v) => Some(v),
                other => {
                    s[n] = other;
                    None
                }
            });
            let Some(source) = closed else { return };
            source[0].file
        }
    };
    imports::CloseHandle(handle(file));
}

/// Is `style` a plain open to read, whatever it shares (Learn)?
fn reads(style: u32) -> bool {
    style & 0xFFFF & !0x70 == 0
}

fn open(name: u64, buffer: Ptr, style: u32) -> i32 {
    let file = OpenFile(narrow(name), buffer, style);
    if file < 0 {
        return lzerror::BADINHANDLE;
    }
    if !reads(style) {
        return file;
    }
    let r = init(file);
    if r.is_err() {
        imports::CloseHandle(handle(file));
    }
    value(r)
}

/// `INT LZOpenFileA(LPSTR lpFileName, LPOFSTRUCT lpReOpenBuf, WORD wStyle)`:
/// as `OpenFile`, with an LZ handle for a file opened to read. If there is no
/// file of the name to read, the name with `_` for its last character is tried
/// ("on some versions of Windows", Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LZOpenFileA(name: Ptr, buffer: Ptr, style: u32) -> i32 {
    let _kept = LastError::keep();
    let (address, style) = (wide(name), style & 0xFFFF);
    let r = open(address, buffer, style);
    if r != lzerror::BADINHANDLE || !reads(style) || address == 0 {
        return r;
    }
    let n = ptr::strlen(address);
    let Ok(mut other) = zeros(n + 1) else { return lzerror::GLOBALLOC };
    other[..n].copy_from_slice(ptr::bytes(address, n));
    match other[..n].last_mut() {
        Some(c) if !matches!(*c, b'_' | b'\\' | b'/' | b':' | b'.') => *c = b'_',
        _ => return r,
    }
    open(other.as_mut_ptr() as u64, buffer, style)
}

/// `INT LZOpenFileW(LPWSTR lpFileName, LPOFSTRUCT lpReOpenBuf, WORD wStyle)`:
/// as [`LZOpenFileA`]. The structure holds the name in 8-bit characters, so a
/// name the ANSI code page does not have is LZERROR_BADINHANDLE (a limit).
#[unsafe(no_mangle)]
pub extern "system" fn LZOpenFileW(name: Ptr, buffer: Ptr, style: u32) -> i32 {
    let _kept = LastError::keep();
    if wide(name) == 0 {
        return LZOpenFileA(name, buffer, style);
    }
    let n = imports::WideCharToMultiByte(0, 0, wide(name), -1, 0, 0, 0, 0).max(1);
    let Ok(mut ansi) = zeros(n as usize) else { return lzerror::GLOBALLOC };
    let mut lost = 0u32;
    imports::WideCharToMultiByte(0, 0, wide(name), -1, ansi.as_mut_ptr() as u64, n, 0, addr_of(&mut lost));
    if lost != 0 {
        return lzerror::BADINHANDLE;
    }
    LZOpenFileA(narrow(ansi.as_mut_ptr() as u64), buffer, style)
}

/// The character the compressor took from the end of the name of the file
/// opened as `h`, by the wide or narrow `name` (its first character): `None` if
/// it told none or the file is not compressed. The last error is 0, or says why
/// the file was not opened (D1416).
fn last_character(first: u16, h: impl FnOnce() -> u64) -> Result<Option<u8>, i32> {
    if first == 0 {
        imports::SetLastError(ERROR_INVALID_DATA);
        return Err(lzerror::BADVALUE);
    }
    let h = h();
    if h == INVALID_HANDLE_VALUE {
        return Err(lzerror::BADVALUE);
    }
    let kind = kind_of(h as i32);
    imports::CloseHandle(h);
    if kind.is_ok() {
        imports::SetLastError(0);
    }
    match kind {
        Ok(Kind::Compressed { last, .. }) if last != 0 => Ok(Some(last)),
        Ok(_) => Ok(None),
        Err(_) => Err(lzerror::BADVALUE),
    }
}

/// `INT GetExpandedNameA(LPSTR lpszSource, LPSTR lpszBuffer)`: the name before
/// `COMPRESS /R` put `_` for its last character, or the name as it is if the
/// file does not say (Learn). That only a name that ends so is changed is
/// inferred.
#[unsafe(no_mangle)]
pub extern "system" fn GetExpandedNameA(name: Ptr, buffer: Ptr) -> i32 {
    if wide(name) == 0 || wide(buffer) == 0 {
        return lzerror::BADVALUE;
    }
    let from = GuestPtr::<u8>::new(wide(name));
    let open = || imports::CreateFileA(from.addr(), GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    match last_character(from.read().into(), open) {
        Err(e) => e,
        Ok(last) => {
            let n = ptr::strlen(from.addr());
            ptr::copy(wide(buffer), from.addr(), n as u64 + 1);
            if let Some(c) = last
                && n != 0
                && from.add(n - 1).read() == b'_'
            {
                GuestPtr::<u8>::new(wide(buffer)).add(n - 1).write(c);
            }
            1
        }
    }
}

/// `INT GetExpandedNameW(LPWSTR lpszSource, LPWSTR lpszBuffer)`: as
/// [`GetExpandedNameA`], but always 0, against Learn; the last error alone says
/// whether it worked (D1416). What Windows leaves in the buffer when it did not
/// is no name, and ours is left alone.
#[unsafe(no_mangle)]
pub extern "system" fn GetExpandedNameW(name: Ptr, buffer: Ptr) -> i32 {
    if wide(name) == 0 || wide(buffer) == 0 {
        return 0;
    }
    let from = GuestPtr::<u16>::new(wide(name));
    let open = || imports::CreateFileW(from.addr(), GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if let Ok(last) = last_character(from.read(), open) {
        let n = ptr::wcslen(from.addr());
        ptr::copy(wide(buffer), from.addr(), 2 * n as u64 + 2);
        if let Some(mut c) = last
            && n != 0
            && from.add(n - 1).read() == u16::from(b'_')
        {
            let mut unit = u16::from(c);
            imports::MultiByteToWideChar(0, 0, addr_of(&mut c), 1, addr_of(&mut unit), 1);
            GuestPtr::<u16>::new(wide(buffer)).add(n - 1).write(unit);
        }
    }
    0
}
