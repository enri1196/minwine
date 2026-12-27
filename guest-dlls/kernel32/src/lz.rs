//! The LZ functions (M11, D1304), which expand the files of MS-DOS'
//! `COMPRESS.EXE` (`rtl::szdd`) and take any other file as it is.
//!
//! - An LZ handle of a compressed file is a small odd number, which no file's
//!   handle can be; one of any other file is the file's handle (inferred: Learn
//!   calls the handles usable by these functions only).
//! - At most 16 compressed files are open (Learn). The bound of 16 files that
//!   are not compressed is not kept: nothing is held for those.
//! - No function but `GetExpandedName` changes the last error (Learn).
//! - A file that is closed while a call works with it is closed when that call
//!   is done, which fails (D1443).
//!
//! What native run 52106714478 shows is D1416's.

use nt_types::abi::OfStruct;
use rtl::szdd::{self, Expander, HEADER, Kind};

use crate::error::*;
use crate::handle::{FileHandle, Handle};
use crate::imports;
use crate::legacy::{HFile, OpenFile};
use crate::owned::{File, GENERIC_READ, OPEN_EXISTING, SHARE_READ};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::slots::{Gone, Slots};
use crate::text::{ACP, Bytes, Char, copy_in, empty, put, touch_room, zeroed};
use crate::touch;

/// `LZERROR_*` (`lzexpand.h`), which these functions answer in place of a handle
/// or a count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LzError(i32);

impl LzError {
    const BADINHANDLE: LzError = LzError(-1);
    const BADOUTHANDLE: LzError = LzError(-2);
    const READ: LzError = LzError(-3);
    const WRITE: LzError = LzError(-4);
    const GLOBALLOC: LzError = LzError(-5);
    const GLOBLOCK: LzError = LzError(-6);
    const BADVALUE: LzError = LzError(-7);
    const UNKNOWNALG: LzError = LzError(-8);
}

impl From<Gone> for LzError {
    fn from(_: Gone) -> LzError {
        LzError::GLOBLOCK
    }
}

type Lz<T> = Result<T, LzError>;

fn value(r: Lz<i32>) -> i32 {
    r.unwrap_or_else(|e| e.0)
}

/// The most compressed files at a time (Learn).
const FILES: usize = 16;
/// The first LZ handle; the others follow by 4.
const FIRST: i32 = 0x401;
const BLOCK: usize = 4096;
const FILE_BEGIN: u32 = 0;
const FILE_END: u32 = 2;

/// An LZ handle: of a compressed file, or the `HFILE` of another.
#[derive(Clone, Copy, Debug)]
#[repr(transparent)]
pub struct LzHandle(i32);

impl LzHandle {
    /// The place in [`OPEN`] that one of a compressed file stands for.
    fn place(self) -> Option<usize> {
        let n = self.0.checked_sub(FIRST)?;
        (n >= 0 && n % 4 == 0 && n / 4 < FILES as i32).then_some((n / 4) as usize)
    }

    /// The compressed file in the place `place`; one of a place that never had a
    /// file is `LZERROR_BADINHANDLE`.
    fn compressed(place: usize) -> Lz<Compressed> {
        OPEN.in_place(place).ok_or(LzError::BADINHANDLE)
    }

    fn file(self) -> HFile {
        HFile::new(self.0)
    }
}

guest_common::handle_types! {
    /// A compressed file in [`OPEN`]; the program has the number of its place.
    Compressed;
}

static OPEN: Slots<Opened, Compressed> = Slots::new(FILES);

/// A compressed file that `LZInit` was given: it is closed with its LZ handle,
/// unless it is `HFILE_ERROR`.
struct Opened(Source);

impl Drop for Opened {
    fn drop(&mut self) {
        if self.0.file != HFile::ERROR {
            close(self.0.file);
        }
    }
}

fn close(file: HFile) {
    imports::CloseHandle(file.file().into());
}

/// A compressed file and where its expansion stands.
struct Source {
    file: HFile,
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

/// Keeps the thread's last error.
struct LastError(Win32);

impl LastError {
    fn keep() -> LastError {
        LastError(last())
    }
}

impl Drop for LastError {
    fn drop(&mut self) {
        imports::SetLastError(self.0);
    }
}

fn zeros(n: usize) -> Lz<Bytes> {
    zeroed(n).map_err(|_| LzError::GLOBALLOC)
}

/// Read at `at` of the file into `to`; how many bytes.
fn read_at(file: HFile, at: u64, to: &mut [u8]) -> Lz<usize> {
    let mut got = 0;
    let to = GuestSlice::new(ptr::start_of_mut(to), to.len());
    let (null, n) = (GuestPtr::null(), GuestPtr::of(&mut got));
    let read = imports::SetFilePointerEx(file.file(), at as i64, null.cast(), FILE_BEGIN) != 0
        && imports::ReadFile(file.file(), to.ptr(), to.len() as u32, n, null) != 0;
    if read { Ok(got as usize) } else { Err(LzError::BADINHANDLE) }
}

/// The kind of the file, from its first bytes.
fn kind_of(file: HFile) -> Lz<Kind> {
    let mut start = [0u8; HEADER];
    let n = read_at(file, 0, &mut start)?;
    Ok(szdd::kind(&start[..n]))
}

impl Source {
    fn new(file: HFile, size: u32) -> Source {
        let (expander, input) = (Expander::default(), empty());
        Source { file, size, at: 0, given: 0, expander, input, used: 0, next: HEADER as u64 }
    }

    /// The next expanded byte. A file that ends before its size is no valid
    /// one (inferred).
    fn byte(&mut self) -> Lz<u8> {
        let Source { file, input, used, next, .. } = self;
        let mut failed = LzError::READ;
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
        // Half a step may be lost with a failure: the next read begins anew.
        self.given = if c.is_some() { self.given + 1 } else { u32::MAX };
        c.ok_or(failed)
    }

    /// Fill `to` with expanded bytes from where the last read ended; how many
    /// there were. A failure is told once there are none before it: Windows
    /// hands those over too, and stands behind them (native run 52184860305;
    /// its last kilobyte at most is missing there).
    fn read(&mut self, to: &mut [u8]) -> Lz<usize> {
        let n = (self.size.saturating_sub(self.at) as usize).min(to.len());
        if n == 0 {
            return Ok(0);
        }
        if self.given > self.at {
            *self = Source { at: self.at, ..Source::new(self.file, self.size) };
        }
        while self.given < self.at {
            self.byte()?;
        }
        let mut got = 0;
        for to in &mut to[..n] {
            match self.byte() {
                Ok(c) => *to = c,
                Err(e) if got == 0 => return Err(e),
                Err(_) => break,
            }
            got += 1;
        }
        self.at += got as u32;
        Ok(got)
    }
}

fn init(file: HFile) -> Lz<LzHandle> {
    if LzHandle(file.number()).place().is_some() {
        return Err(LzError::BADINHANDLE);
    }
    let size = match kind_of(file)? {
        Kind::Plain => {
            imports::SetFilePointerEx(file.file(), 0, GuestPtr::null(), FILE_BEGIN);
            return Ok(LzHandle(file.number()));
        }
        Kind::UnknownMode => return Err(LzError::UNKNOWNALG),
        Kind::Compressed { size, .. } => size,
    };
    match OPEN.insert(Opened(Source::new(file, size))) {
        Ok(h) => Ok(LzHandle(FIRST + 4 * Slots::<Opened, Compressed>::place_of(h) as i32)),
        Err(mut opened) => {
            // The file stays the program's.
            opened.0.file = HFile::ERROR;
            Err(LzError::GLOBALLOC)
        }
    }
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
pub extern "system" fn LZInit(file: HFile) -> LzHandle {
    let _kept = LastError::keep();
    init(file).unwrap_or_else(|e| LzHandle(e.0))
}

/// Expanded bytes of `file` to `out`. They go through a block of our own: the
/// program's buffer may raise an exception, and the file must be back by then.
/// The file is the one that the handle named when the call began.
fn read_compressed(file: Compressed, out: GuestSlice<u8>) -> Lz<i32> {
    let mut block = [0u8; 2048];
    let mut done = 0;
    loop {
        let part = block.len().min(out.len() - done);
        let got = {
            let mut opened = OPEN.lend(file)?;
            opened.0.read(&mut block[..part])?
        };
        put(out.ptr().add(done), &block[..got]);
        done += got;
        if got == 0 || done == out.len() {
            return Ok(done as i32);
        }
    }
}

/// `INT LZRead(INT hFile, CHAR *lpBuffer, INT cbRead)`.
#[unsafe(no_mangle)]
pub extern "system" fn LZRead(h: LzHandle, buffer: GuestPtr<u8>, n: i32) -> i32 {
    let _kept = LastError::keep();
    let Ok(n) = u32::try_from(n) else { return LzError::BADVALUE.0 };
    value(match h.place() {
        Some(place) => {
            LzHandle::compressed(place).and_then(|file| read_compressed(file, GuestSlice::new(buffer, n as usize)))
        }
        None => {
            let mut got = 0;
            let read = imports::ReadFile(h.file().file(), buffer, n, GuestPtr::of(&mut got), GuestPtr::null());
            if read != 0 { Ok(got as i32) } else { Err(LzError::BADINHANDLE) }
        }
    })
}

/// `bad` when the last error says that the handle is no file's, else `other`.
fn told(bad: LzError, other: LzError) -> LzError {
    if last() == Win32::INVALID_HANDLE { bad } else { other }
}

/// `LONG LZSeek(INT hFile, LONG lOffset, INT iOrigin)`: the new position, in
/// the expanded file. One before the start is LZERROR_BADVALUE; one past the
/// end is taken, and nothing is read there (inferred for a compressed file).
#[unsafe(no_mangle)]
pub extern "system" fn LZSeek(h: LzHandle, offset: i32, origin: i32) -> i32 {
    let _kept = LastError::keep();
    if !(0..=2).contains(&origin) {
        return LzError::BADVALUE.0;
    }
    let Some(place) = h.place() else {
        let mut at = 0u64;
        let to = GuestPtr::of(&mut at);
        if imports::SetFilePointerEx(h.file().file(), offset.into(), to, origin as u32) != 0 {
            return at as i32;
        }
        return told(LzError::BADINHANDLE, LzError::BADVALUE).0;
    };
    let seek = |file| {
        OPEN.with(file, |Opened(source)| {
            let from = [0, source.at, source.size][origin as usize];
            let at = i32::try_from(i64::from(from) + i64::from(offset)).ok().filter(|at| *at >= 0);
            source.at = at.map_or(source.at, |at| at as u32);
            at.ok_or(LzError::BADVALUE)
        })
    };
    value(LzHandle::compressed(place).and_then(|file| seek(file)?))
}

/// Write to the end of the destination.
fn write(file: HFile, data: &[u8]) -> Lz<()> {
    let mut put = 0;
    let (at, n) = (ptr::start_of(data), data.len() as u32);
    if imports::WriteFile(file.file(), at, n, GuestPtr::of(&mut put), GuestPtr::null()) == 0 {
        return Err(told(LzError::BADOUTHANDLE, LzError::WRITE));
    }
    if put == n { Ok(()) } else { Err(LzError::WRITE) }
}

/// Copy what `more` gives, a block at a time, until it gives nothing.
fn copy(to: HFile, mut more: impl FnMut(&mut [u8]) -> Lz<usize>) -> Lz<i32> {
    let (mut block, mut size) = (zeros(BLOCK)?, 0i32);
    loop {
        let n = more(&mut block)?;
        if n == 0 {
            return Ok(size);
        }
        write(to, &block[..n])?;
        size = size.wrapping_add(n as i32);
    }
}

/// The whole of the compressed file in the place `place`. What the handle's own
/// reads had read ahead stays valid: they say where they read.
fn copy_compressed(place: usize, to: HFile) -> Lz<i32> {
    let opened = OPEN.lend(LzHandle::compressed(place)?)?;
    let mut source = Source::new(opened.0.file, opened.0.size);
    copy(to, |block| if opened.is_closed() { Err(LzError::BADINHANDLE) } else { source.read(block) })
}

fn copy_file(from: LzHandle, to: HFile) -> Lz<i32> {
    if let Some(place) = from.place() {
        return copy_compressed(place, to);
    }
    let from = from.file();
    match kind_of(from)? {
        Kind::UnknownMode => Err(LzError::UNKNOWNALG),
        Kind::Compressed { size, .. } => {
            let mut source = Source::new(from, size);
            copy(to, |block| source.read(block))
        }
        Kind::Plain => {
            // As much as there is now: the destination may be the same file.
            let (mut at, mut size) = (0u64, 0u64);
            if imports::SetFilePointerEx(from.file(), 0, GuestPtr::of(&mut size), FILE_END) == 0 {
                return Err(LzError::BADINHANDLE);
            }
            copy(to, |block| {
                let room = (block.len() as u64).min(size.saturating_sub(at)) as usize;
                let n = read_at(from, at, &mut block[..room])?;
                at += n as u64;
                Ok(n)
            })
        }
    }
}

/// `LONG LZCopy(INT hfSource, INT hfDest)`: the whole source, expanded if it
/// is compressed, written at the destination's position; its size. A file's
/// own handle that never went through [`LZInit`] is taken too, and the
/// source's position is not used (both inferred). A source that is closed
/// meanwhile is LZERROR_BADINHANDLE (native run 52178071060).
#[unsafe(no_mangle)]
pub extern "system" fn LZCopy(from: LzHandle, to: LzHandle) -> i32 {
    let _kept = LastError::keep();
    let to = match to.place() {
        None => Ok(to.file()),
        Some(place) => LzHandle::compressed(place).and_then(|to| Ok(OPEN.with(to, |to| to.0.file)?)),
    };
    value(to.map_err(|_| LzError::BADOUTHANDLE).and_then(|to| copy_file(from, to)))
}

/// `LONG CopyLZFile(INT hfSource, INT hfDest)`: [`LZCopy`] for a program that
/// called [`LZStart`] (the SDK's prototype).
#[unsafe(no_mangle)]
pub extern "system" fn CopyLZFile(from: LzHandle, to: LzHandle) -> i32 {
    LZCopy(from, to)
}

/// `VOID LZClose(INT hFile)`: closes the file too.
#[unsafe(no_mangle)]
pub extern "system" fn LZClose(h: LzHandle) {
    let _kept = LastError::keep();
    match h.place() {
        None => close(h.file()),
        Some(place) => drop(OPEN.in_place(place).map(|file| OPEN.close(file))),
    }
}

/// Is `style` a plain open to read, whatever it shares (Learn)?
fn reads(style: u32) -> bool {
    style & 0xFFFF & !0x70 == 0
}

fn open(name: GuestPtr<u8>, buffer: GuestPtr<OfStruct>, style: u32) -> Lz<LzHandle> {
    let file = OpenFile(name, buffer, style);
    if file.number() < 0 {
        return Err(LzError::BADINHANDLE);
    }
    if !reads(style) {
        return Ok(LzHandle(file.number()));
    }
    init(file).inspect_err(|_| close(file))
}

/// `LZOpenFile` with the NUL-terminated `name`, a copy.
fn open_either(mut name: Bytes, buffer: GuestPtr<OfStruct>, style: u32) -> Lz<LzHandle> {
    let first = open(ptr::start_of(&name), buffer, style);
    if first.as_ref().err() != Some(&LzError::BADINHANDLE) || !reads(style) {
        return first;
    }
    let n = name.len() - 1;
    match name[..n].last_mut() {
        Some(c) if !matches!(*c, b'_' | b'\\' | b'/' | b':' | b'.') => *c = b'_',
        _ => return first,
    }
    open(ptr::start_of(&name), buffer, style)
}

/// `LZOpenFile`, in either character: `narrow` makes the name one of bytes.
fn open_file<T: Char>(
    name: GuestPtr<T>,
    buffer: GuestPtr<OfStruct>,
    style: u32,
    narrow: impl FnOnce(&[T]) -> Lz<Bytes>,
) -> LzHandle {
    let _kept = LastError::keep();
    let style = style & 0xFFFF;
    let opened = if name.is_null() {
        open(GuestPtr::null(), buffer, style)
    } else {
        touch!(name);
        touch_room(GuestSlice::new(buffer, 1));
        let name = copy_in(GuestSlice::new(name, T::length(name)), 1).map_err(|_| LzError::GLOBALLOC);
        name.and_then(|name| narrow(&name)).and_then(|name| open_either(name, buffer, style))
    };
    opened.unwrap_or_else(|e| LzHandle(e.0))
}

/// `INT LZOpenFileA(LPSTR lpFileName, LPOFSTRUCT lpReOpenBuf, WORD wStyle)`:
/// as `OpenFile`, with an LZ handle for a file opened to read. If there is no
/// file of the name to read, the name with `_` for its last character is tried
/// ("on some versions of Windows", Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LZOpenFileA(name: GuestPtr<u8>, buffer: GuestPtr<OfStruct>, style: u32) -> LzHandle {
    open_file(name, buffer, style, |name| {
        let mut bytes = zeros(name.len() + 1)?;
        bytes[..name.len()].copy_from_slice(name);
        Ok(bytes)
    })
}

/// `INT LZOpenFileW(LPWSTR lpFileName, LPOFSTRUCT lpReOpenBuf, WORD wStyle)`:
/// as [`LZOpenFileA`]. The structure holds the name in 8-bit characters, so a
/// name the ANSI code page does not have is LZERROR_BADINHANDLE (a limit).
#[unsafe(no_mangle)]
pub extern "system" fn LZOpenFileW(name: GuestPtr<u16>, buffer: GuestPtr<OfStruct>, style: u32) -> LzHandle {
    open_file(name, buffer, style, |name| {
        let (from, n, null) = (ptr::start_of(name), name.len() as i32, GuestPtr::null());
        let need = imports::WideCharToMultiByte(ACP, 0, from, n, null, 0, null, GuestPtr::null()).max(0);
        let mut bytes = zeros(need as usize + 1)?;
        let (to, mut lost) = (ptr::start_of_mut(&mut bytes), 0u32);
        imports::WideCharToMultiByte(ACP, 0, from, n, to, need, null, GuestPtr::of(&mut lost));
        if lost == 0 { Ok(bytes) } else { Err(LzError::BADINHANDLE) }
    })
}

/// The character the compressor took from the end of the name of `file`, which
/// is closed here: `None` if it told none or the file is not compressed. The last
/// error is 0, or says why the file was not opened (D1416).
fn last_character(file: FileHandle) -> Lz<Option<u8>> {
    let file = File::new(file).map_err(|_| LzError::BADVALUE)?;
    let kind = kind_of(HFile::of(file.handle())).map_err(|_| LzError::BADVALUE);
    drop(file);
    let kind = kind?;
    imports::SetLastError(Win32::SUCCESS);
    Ok(match kind {
        Kind::Compressed { last, .. } if last != 0 => Some(last),
        _ => None,
    })
}

/// `GetExpandedName`, in either character: `open` opens a name, and `wide` is a
/// byte of the ANSI code page in this character. The answer is written when the
/// file is closed again.
fn expanded_name<T: Char + PartialEq + From<u8>>(
    name: GuestPtr<T>,
    buffer: GuestPtr<T>,
    open: impl FnOnce(GuestPtr<T>) -> FileHandle,
    character: impl FnOnce(u8) -> T,
) -> Lz<()> {
    touch!(name);
    touch_room(GuestSlice::new(buffer, 1));
    let mut own = copy_in(GuestSlice::new(name, T::length(name)), 1).map_err(|_| LzError::BADVALUE)?;
    if own.is_empty() {
        imports::SetLastError(Win32::INVALID_DATA);
        return Err(LzError::BADVALUE);
    }
    own.push(T::default());
    let last = last_character(open(ptr::start_of(&own)))?;
    let n = own.len() - 2;
    if let Some(c) = last
        && own[n] == T::from(b'_')
    {
        own[n] = character(c);
    }
    put(buffer, &own);
    Ok(())
}

/// `INT GetExpandedNameA(LPSTR lpszSource, LPSTR lpszBuffer)`: the name before
/// `COMPRESS /R` put `_` for its last character, or the name as it is if the
/// file does not say (Learn). That only a name that ends so is changed is
/// inferred.
#[unsafe(no_mangle)]
pub extern "system" fn GetExpandedNameA(name: GuestPtr<u8>, buffer: GuestPtr<u8>) -> i32 {
    if name.is_null() || buffer.is_null() {
        return LzError::BADVALUE.0;
    }
    let open =
        |name| imports::CreateFileA(name, GENERIC_READ, SHARE_READ, GuestPtr::null(), OPEN_EXISTING, 0, Handle::NULL);
    value(expanded_name(name, buffer, open, |c| c).map(|()| 1))
}

/// `INT GetExpandedNameW(LPWSTR lpszSource, LPWSTR lpszBuffer)`: as
/// [`GetExpandedNameA`], but always 0, against Learn; the last error alone says
/// whether it worked (D1416). What Windows leaves in the buffer when it did not
/// is no name, and ours is left alone.
#[unsafe(no_mangle)]
pub extern "system" fn GetExpandedNameW(name: GuestPtr<u16>, buffer: GuestPtr<u16>) -> i32 {
    if name.is_null() || buffer.is_null() {
        return 0;
    }
    let open =
        |name| imports::CreateFileW(name, GENERIC_READ, SHARE_READ, GuestPtr::null(), OPEN_EXISTING, 0, Handle::NULL);
    let character = |mut c: u8| {
        let mut unit = u16::from(c);
        imports::MultiByteToWideChar(ACP, 0, GuestPtr::of(&mut c), 1, GuestPtr::of(&mut unit), 1);
        unit
    };
    // The last error tells.
    let _ = expanded_name(name, buffer, open, character);
    0
}
