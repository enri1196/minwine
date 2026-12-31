//! Metafiles: their DCs, handles, bits and files, and their enumeration (P11,
//! D1312). `record` writes the records and `play` plays them; the formats are
//! in `crates/metafile`. A metafile's bytes are in this process, checked once,
//! before it gets its handle.

use guest_common::sync::SpinLock;
use metafile::emf::{self, HEADER_3, Header, emr};
use metafile::op::{Op, R, State};
use metafile::{Fields, embed, wmf};
use nt_types::SPtr;
use nt_types::abi::{IoStatusBlock, ObjectAttributes, Rect};
use nt_types::file::{OBJ_CASE_INSENSITIVE, access, options, share};
use nt_types::wide;
use nt_types::window::{gdi_dc as d, gdi_ext as x};

use crate::bridge::{Answer, OrLast, Slot, Win32, fail, host_dc, set_last};
use crate::convert::Converted;
use crate::dc::GDI_ERROR;
use crate::font::{File, NtPath, read_all};
use crate::handle::*;
use crate::imports::{self as k, HeapBlock, ProcessHeap};
use crate::picture::{Bytes, append, list, round, zeroed};
use crate::play::{self, Player, Seated, Table};
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice, called, keeping, start_of};
use crate::record::{self, Recorder, Reference, is_dc};
use crate::text::{AnsiName, Units};
use crate::types::Color;

// ------------------------------------------------------------ handles

/// What a handle of metafiles is for.
pub trait Metafile: Slot + Answer {
    const ENHANCED: bool;

    /// The length of the metafile that `b` begins with, if it is one.
    fn check(b: &[u8]) -> Option<usize>;

    /// The length that the start of a header says.
    fn says(head: &[u8; HEAD]) -> usize;
}

/// The bytes of a header that have its metafile's length.
const HEAD: usize = 52;

impl Metafile for HEnhMetafile {
    const ENHANCED: bool = true;

    fn check(b: &[u8]) -> Option<usize> {
        emf::check(b).map(|h| h.bytes as usize)
    }

    fn says(head: &[u8; HEAD]) -> usize {
        let [.., a, b, c, d] = *head;
        u32::from_le_bytes([a, b, c, d]) as usize
    }
}

impl Metafile for HMetafile {
    const ENHANCED: bool = false;

    fn check(b: &[u8]) -> Option<usize> {
        wmf::check(b)
    }

    fn says(head: &[u8; HEAD]) -> usize {
        // Counted in words, after the header's kind, length and version.
        let [_, _, _, _, _, _, a, b, c, d, ..] = *head;
        u32::from_le_bytes([a, b, c, d]) as usize * 2
    }
}

/// What is before a metafile's bytes: their number, and how many have them. The
/// handle is one of those.
type Head = [usize; 2];

/// The bytes of a metafile, there as long as this is: another thread, or the
/// program's own procedure, may delete the metafile meanwhile (D1468).
#[derive(Debug)]
pub struct Bits(GuestPtr<Head>);

/// Whoever counts the users of a metafile's bytes, takes them by the handle or ends
/// that.
static HANDLES: SpinLock<()> = SpinLock::new(());

impl Bits {
    /// Room for `len` bytes, which `fill` puts there. `fill` may read the program's
    /// memory.
    fn new(len: usize, fill: impl FnOnce(GuestSlice<u8>)) -> Result<Bits, Win32> {
        let size = (size_of::<Head>() + len) as u64;
        let block = HeapBlock::new(size).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        let (block, ()) = keeping(block, |b| fill(GuestSlice::new(b.start::<Head>().add(1).cast(), len)));
        let at = block.start::<Head>();
        at.write([len, 1]);
        let _ = block.into_raw();
        Ok(Bits(at))
    }

    fn copy(b: &[u8]) -> Result<Bits, Win32> {
        Bits::new(b.len(), |to| to.copy_from(b))
    }

    pub fn bytes(&self) -> &[u8] {
        let [len, _] = self.0.read();
        ptr::bytes(self.0.add(1).addr(), len)
    }

    /// Those of the metafile `h`.
    pub fn of<H: Metafile>(h: H) -> Result<Bits, Win32> {
        let _held = HANDLES.lock();
        let at = Bits::ask(x::meta_file::GET, h)?;
        let [len, users] = at.read();
        at.write([len, users + 1]);
        Ok(Bits(at))
    }

    /// The host's part `what`, which answers with where the bytes of `h` are.
    fn ask<H: Metafile>(what: u64, h: H) -> Result<GuestPtr<Head>, Win32> {
        let r = host_dc(x::META_FILE, (what, H::ENHANCED, h));
        if r.failed() {
            return Err(if r.error.is_success() { Win32::INVALID_HANDLE } else { r.error });
        }
        Ok(r.value())
    }

    /// The handle of these bytes, which are a metafile's.
    fn give<H: Metafile>(self) -> Result<H, Win32> {
        let made = host_dc(x::META_FILE, (x::meta_file::CREATE, H::ENHANCED, self.0));
        if made.failed() {
            return Err(made.error);
        }
        core::mem::forget(self);
        Ok(made.value())
    }

    /// The handle of these bytes, whose format is still to be looked at.
    fn check<H: Metafile>(self) -> Result<H, Win32> {
        // The error is inferred.
        let len = H::check(self.bytes()).ok_or(Win32::INVALID_DATA)?;
        self.0.write([len, 1]);
        self.give()
    }
}

impl Drop for Bits {
    fn drop(&mut self) {
        let held = HANDLES.lock();
        let [len, users] = self.0.read();
        self.0.write([len, users - 1]);
        drop(held);
        if users == 1 {
            drop(HeapBlock::from_raw(self.0.addr()));
        }
    }
}

fn delete<H: Metafile>(h: H) -> Result<(), Win32> {
    let held = HANDLES.lock();
    let b = Bits::ask(x::meta_file::DELETE, h).map(Bits);
    drop(held);
    b.map(drop)
}

/// `BOOL DeleteEnhMetaFile(HENHMETAFILE)`.
#[unsafe(no_mangle)]
pub extern "system" fn DeleteEnhMetaFile(h: HEnhMetafile) -> u32 {
    delete(h).or_last()
}

/// `BOOL DeleteMetaFile(HMETAFILE)`.
#[unsafe(no_mangle)]
pub extern "system" fn DeleteMetaFile(h: HMetafile) -> u32 {
    delete(h).or_last()
}

/// The metafile that the program's `size` bytes at `data` begin with: copied, and
/// looked at then. What is behind it is not read (run C51).
fn from_program<H: Metafile>(size: u32, data: GuestPtr<u8>) -> Result<H, Win32> {
    if data.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let mut head = [0; HEAD];
    let starts = (size as usize).min(HEAD);
    ptr::read_bytes_into(data, &mut head[..starts]);
    let from = GuestSlice::new(data, (size as usize).min(H::says(&head)));
    Bits::new(from.len(), |to| ptr::copy(to.ptr().addr(), from.ptr().addr(), from.byte_len() as u64))?.check()
}

/// `HENHMETAFILE SetEnhMetaFileBits(UINT, const BYTE *)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetEnhMetaFileBits(size: u32, data: GuestPtr<u8>) -> HEnhMetafile {
    from_program(size, data).or_last()
}

/// `HMETAFILE SetMetaFileBitsEx(UINT, const BYTE *)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetMetaFileBitsEx(size: u32, data: GuestPtr<u8>) -> HMetafile {
    from_program(size, data).or_last()
}

/// `b`'s first bytes, as many as `room` has, to the program, while `owner` has them:
/// how many.
fn put<S>(owner: S, b: impl FnOnce(&S) -> &[u8], room: u32, to: GuestPtr<u8>) -> u32 {
    keeping(owner, |owner| {
        let b = b(owner);
        let b = &b[..b.len().min(room as usize)];
        ptr::write_bytes(to, b);
        b.len() as u32
    })
    .1
}

/// The answer of a function that gives all of `b` to a caller's buffer: the size
/// without one, and nothing for one that is too small (the error is inferred).
fn give_all<S>(owner: S, b: impl Fn(&S) -> &[u8], room: u32, to: GuestPtr<u8>) -> Result<u32, Win32> {
    let len = b(&owner).len() as u32;
    if to.is_null() {
        return Ok(len);
    }
    if room < len {
        return Err(Win32::INSUFFICIENT_BUFFER);
    }
    Ok(put(owner, b, room, to))
}

/// `UINT GetEnhMetaFileBits(HENHMETAFILE, UINT, LPBYTE)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnhMetaFileBits(h: HEnhMetafile, size: u32, data: GuestPtr<u8>) -> u32 {
    Bits::of(h).and_then(|b| give_all(b, Bits::bytes, size, data)).or_last()
}

/// `UINT GetMetaFileBitsEx(HMETAFILE, UINT, LPVOID)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetMetaFileBitsEx(h: HMetafile, size: u32, data: GuestPtr<u8>) -> u32 {
    Bits::of(h).and_then(|b| give_all(b, Bits::bytes, size, data)).or_last()
}

/// `UINT GetEnhMetaFileHeader(HENHMETAFILE, UINT, ENHMETAHEADER *)`: as much of
/// the header record as the buffer takes.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnhMetaFileHeader(h: HEnhMetafile, size: u32, header: GuestPtr<u8>) -> u32 {
    let b = match Bits::of(h) {
        Ok(b) => b,
        Err(e) => return fail(e),
    };
    // Within the bytes, as `check` has seen.
    let whole = Fields(b.bytes()).u32(4).unwrap_or(0);
    if header.is_null() { whole } else { put(b, Bits::bytes, whole.min(size), header) }
}

/// The description's UTF-16 units.
fn description(b: &Bits) -> &[u8] {
    let b = b.bytes();
    Header::read(b).and_then(|h| h.description(b)).unwrap_or(&[])
}

/// `GDI_ERROR` and the last error.
fn gdi_error(e: Win32) -> u32 {
    set_last(e);
    GDI_ERROR
}

/// `UINT GetEnhMetaFileDescriptionW(HENHMETAFILE, UINT, LPWSTR)`: in
/// characters, both NULs at the end counted.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnhMetaFileDescriptionW(h: HEnhMetafile, size: u32, to: GuestPtr<u16>) -> u32 {
    let b = match Bits::of(h) {
        Ok(b) => b,
        Err(e) => return gdi_error(e),
    };
    if to.is_null() {
        return (description(&b).len() / 2) as u32;
    }
    put(b, description, size.saturating_mul(2) & !1, to.cast()) / 2
}

#[unsafe(no_mangle)]
pub extern "system" fn GetEnhMetaFileDescriptionA(h: HEnhMetafile, size: u32, to: GuestPtr<u8>) -> u32 {
    let mut a = list();
    match Bits::of(h).map(|b| crate::convert::to_ansi(description(&b), &mut a)) {
        Ok(true) => {}
        Ok(false) => return gdi_error(Win32::NOT_ENOUGH_MEMORY),
        Err(e) => return gdi_error(e),
    }
    if to.is_null() { a.len() as u32 } else { put(a, |a| &a[..], size, to) }
}

/// `UINT GetEnhMetaFilePaletteEntries(HENHMETAFILE, UINT, PALETTEENTRY *)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnhMetaFilePaletteEntries(h: HEnhMetafile, count: u32, to: GuestPtr<Color>) -> u32 {
    fn entries(b: &Bits) -> &[u8] {
        let b = b.bytes();
        let n = Header::read(b).map_or(0, |h| h.palette);
        let last = emf::records(b).last().unwrap_or(&[]);
        emf::palette(last, n).filter(|_| n != 0).unwrap_or(&[])
    }
    let b = match Bits::of(h) {
        Ok(b) => b,
        Err(e) => return gdi_error(e),
    };
    if to.is_null() {
        return (entries(&b).len() / 4) as u32;
    }
    put(b, entries, count.saturating_mul(4) & !3, to.cast()) / 4
}

/// `UINT GetEnhMetaFilePixelFormat(HENHMETAFILE, UINT,
/// PIXELFORMATDESCRIPTOR *)`: the size, and the format when it fits.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnhMetaFilePixelFormat(h: HEnhMetafile, size: u32, to: GuestPtr<u8>) -> u32 {
    /// Within the header record (MS-EMF 2.3.4.2); `None` when it is not.
    fn format(b: &Bits) -> Option<&[u8]> {
        let b = b.bytes();
        let Some(h) = Header::read(b).filter(|h| h.pixel_format.0 != 0) else { return Some(&[]) };
        let (n, at) = h.pixel_format;
        Fields(b.get(..h.size as usize).unwrap_or(&[])).slice(at as usize, n as usize)
    }
    let b = match Bits::of(h) {
        Ok(b) => b,
        Err(e) => return gdi_error(e),
    };
    let Some(n) = format(&b).map(|f| f.len() as u32) else { return gdi_error(Win32::INVALID_DATA) };
    if !to.is_null() && n <= size {
        put(b, |b| format(b).unwrap_or(&[]), n, to);
    }
    n
}

// ------------------------------------------------------------ files

/// The file `name` opened, or with `create` made anew.
fn open(name: GuestPtr<u16>, create: bool) -> Result<File, Win32> {
    const FILE_OPEN: u32 = 1;
    const FILE_OVERWRITE_IF: u32 = 5;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
    let mut path = NtPath::of(name).ok_or(Win32::PATH_NOT_FOUND)?;
    let mut attrs = ObjectAttributes::new(GuestPtr::of(&mut path.0).addr(), OBJ_CASE_INSENSITIVE);
    let (mut handle, mut iosb) = (Handle::NULL, IoStatusBlock::default());
    let (wanted, shared, how) = if create {
        (access::FILE_GENERIC_WRITE, 0, FILE_OVERWRITE_IF)
    } else {
        (access::FILE_GENERIC_READ, share::READ, FILE_OPEN)
    };
    let st = k::NtCreateFile(
        GuestPtr::of(&mut handle),
        wanted,
        GuestPtr::of(&mut attrs),
        GuestPtr::of(&mut iosb),
        0,
        FILE_ATTRIBUTE_NORMAL,
        shared,
        how,
        options::FILE_SYNCHRONOUS_IO_NONALERT | options::FILE_NON_DIRECTORY_FILE,
        0,
        0,
    );
    if st == 0 { Ok(File(handle)) } else { Err(k::RtlNtStatusToDosError(st)) }
}

/// All of `b` to `file`.
fn write(file: &File, b: &[u8]) -> Result<(), Win32> {
    let mut left = b;
    while !left.is_empty() {
        let mut iosb = IoStatusBlock::default();
        let n = left.len().min(1 << 30) as u32;
        let st = k::NtWriteFile(file.0, 0, 0, 0, GuestPtr::of(&mut iosb), start_of(left), n, 0, 0);
        let done = wide(iosb.information) as usize;
        if st != 0 || done == 0 {
            return Err(k::RtlNtStatusToDosError(st));
        }
        left = left.get(done..).unwrap_or(&[]);
    }
    Ok(())
}

fn from_file<H: Metafile>(name: GuestPtr<u16>) -> Result<H, Win32> {
    if name.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let file = open(name, false)?;
    let (pages, len) = read_all(&file).ok_or(Win32::INVALID_DATA)?;
    drop(file);
    Bits::copy(ptr::bytes(pages.addr(), len as usize))?.check()
}

/// The A form of a function whose name may be NULL.
fn with_name<T: Answer>(name: GuestPtr<u8>, f: impl FnOnce(GuestPtr<u16>) -> T) -> T {
    match AnsiName::read(name) {
        Ok(name) => f(name.at()),
        Err(e) => fail(e),
    }
}

/// The bytes of `h` with a handle of their own, or in the file `name` too.
fn copy<H: Metafile>(h: H, name: GuestPtr<u16>) -> Result<H, Win32> {
    let (b, copied) = keeping(Bits::of(h)?, |b| {
        if !name.is_null() {
            write(&open(name, true)?, b.bytes())?;
        }
        Bits::copy(b.bytes())
    });
    drop(b);
    copied?.give()
}

/// `HENHMETAFILE CopyEnhMetaFileW(HENHMETAFILE, LPCWSTR)`: without a name to
/// memory.
#[unsafe(no_mangle)]
pub extern "system" fn CopyEnhMetaFileW(h: HEnhMetafile, name: GuestPtr<u16>) -> HEnhMetafile {
    copy(h, name).or_last()
}

#[unsafe(no_mangle)]
pub extern "system" fn CopyEnhMetaFileA(h: HEnhMetafile, name: GuestPtr<u8>) -> HEnhMetafile {
    with_name(name, |name| CopyEnhMetaFileW(h, name))
}

/// `HMETAFILE CopyMetaFileW(HMETAFILE, LPCWSTR)`.
#[unsafe(no_mangle)]
pub extern "system" fn CopyMetaFileW(h: HMetafile, name: GuestPtr<u16>) -> HMetafile {
    copy(h, name).or_last()
}

#[unsafe(no_mangle)]
pub extern "system" fn CopyMetaFileA(h: HMetafile, name: GuestPtr<u8>) -> HMetafile {
    with_name(name, |name| CopyMetaFileW(h, name))
}

/// `HENHMETAFILE GetEnhMetaFileW(LPCWSTR)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnhMetaFileW(name: GuestPtr<u16>) -> HEnhMetafile {
    from_file(name).or_last()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetEnhMetaFileA(name: GuestPtr<u8>) -> HEnhMetafile {
    with_name(name, |name| GetEnhMetaFileW(name))
}

/// `HMETAFILE GetMetaFileW(LPCWSTR)`: a file with the bytes of
/// GetMetaFileBitsEx. Learn has it for compatibility only.
#[unsafe(no_mangle)]
pub extern "system" fn GetMetaFileW(name: GuestPtr<u16>) -> HMetafile {
    from_file(name).or_last()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMetaFileA(name: GuestPtr<u8>) -> HMetafile {
    with_name(name, |name| GetMetaFileW(name))
}

// ------------------------------------------------------------ recording

/// A recorder on a new DC.
fn recorder(wmf: bool, file: Option<File>) -> Result<Recorder, Win32> {
    Ok(Recorder::new(play::meta_dc(wmf)?, wmf, file))
}

/// Begin the EMF: a place for the header, and the description's UTF-16.
fn begin_emf(r: &mut Recorder, hdc: HDc, frame: Option<R>, about: &[u8]) {
    let or = if hdc.is_null() { r.hdc() } else { hdc };
    let (device, millimeters) = play::device(or);
    r.reference = Reference { device, millimeters };
    r.frame = frame;
    r.description = (about.len() / 2) as u32;
    let mut b = zeroed(HEADER_3).unwrap_or_else(list);
    let pad = about.len() % 4;
    for part in [about, &[0; 4][..pad]] {
        if b.is_empty() || !append(&mut b, part) {
            return r.w.fail();
        }
    }
    r.w.copy(&b);
}

/// End the EMF; `at`: the record of the WMF embedded in it.
fn end_emf(r: &mut Recorder, at: Option<usize>) {
    let n = (r.palette.len() / 4) as u32;
    let size = (emf::EOF_SIZE + r.palette.len()) as u32;
    r.w.emf(emr::EOF).u32(n).u32(16).put(&r.palette).u32(size);
    r.w.end_emf();
    let size = (HEADER_3 as u32 + 2 * r.description).next_multiple_of(4);
    let description = if r.description == 0 { (0, 0) } else { (r.description, HEADER_3 as u32) };
    let h = Header { size, description, ..record::header(r) };
    r.w.patch_file(0, &h.to_bytes());
    if let Some(at) = at {
        r.w.seal(at);
    }
}

fn begin_wmf(r: &mut Recorder) {
    r.w.put(&[0; wmf::HEADER]);
}

fn end_wmf(r: &mut Recorder) {
    r.w.wmf(wmf::meta::EOF).end_wmf();
    let h = record::wmf_header(r);
    r.w.patch_file(0, &h.to_bytes());
}

/// Let `r` record what is drawn on its DC, whose handle this is.
fn start(r: Recorder) -> Result<HDc, Win32> {
    if r.w.failed() { Err(Win32::NOT_ENOUGH_MEMORY) } else { record::begin(r) }
}

/// The units of a description, up to two NULs, which count.
fn described(at: GuestPtr<u16>) -> usize {
    let mut n = 0;
    while at.add(n).read_once() != 0 || at.add(n + 1).read_once() != 0 {
        n += 1;
    }
    n + 2
}

/// [`described`] of one in the ANSI code page.
fn described_a(at: GuestPtr<u8>) -> usize {
    let mut n = 0;
    while at.add(n).read_once() != 0 || at.add(n + 1).read_once() != 0 {
        n += 1;
    }
    n + 2
}

/// What CreateEnhMetaFile is given beside the names.
struct Wanted {
    hdc: HDc,
    frame: Option<R>,
    /// The description's UTF-16.
    about: Bytes,
}

impl Wanted {
    /// Read before anything is made.
    fn read(hdc: HDc, frame: GuestPtr<Rect>, about: GuestPtr<u16>) -> Result<Wanted, Win32> {
        if !hdc.is_null() && !is_dc(hdc) {
            return Err(Win32::INVALID_HANDLE);
        }
        // Learn wants its left and top less than its right and bottom; one that
        // has them the other way round counts as none (inferred).
        let frame = (!frame.is_null()).then(|| crate::dc::rect(frame)).filter(|r| r[0] <= r[2] && r[1] <= r[3]);
        let n = if about.is_null() { 0 } else { described(about) };
        let copy = zeroed(2 * n).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        let (about, ()) = keeping(copy, |b| ptr::read_bytes_into(about.cast(), b));
        Ok(Wanted { hdc, frame, about })
    }

    fn create(&self, name: GuestPtr<u16>) -> Result<HDc, Win32> {
        let file = if name.is_null() { None } else { Some(open(name, true)?) };
        let mut r = recorder(false, file)?;
        begin_emf(&mut r, self.hdc, self.frame, &self.about);
        start(r)
    }
}

/// `HDC CreateEnhMetaFileW(HDC, LPCWSTR file, const RECT *, LPCWSTR
/// description)`: the file is made here and written when the metafile is
/// closed.
#[unsafe(no_mangle)]
pub extern "system" fn CreateEnhMetaFileW(
    hdc: HDc,
    name: GuestPtr<u16>,
    frame: GuestPtr<Rect>,
    about: GuestPtr<u16>,
) -> HDc {
    // A bad name leaves nothing behind.
    Wanted::read(hdc, frame, about).and_then(|w| keeping(w, |w| w.create(name)).1).or_last()
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateEnhMetaFileA(
    hdc: HDc,
    name: GuestPtr<u8>,
    frame: GuestPtr<Rect>,
    about: GuestPtr<u8>,
) -> HDc {
    let units = if about.is_null() { None } else { Some(Units::read(about, described_a(about) as i32)) };
    let units = match units.transpose() {
        Ok(u) => u,
        Err(e) => return fail(e),
    };
    let (_, hdc) = keeping(units, |units| {
        let about = units.as_ref().map_or(GuestPtr::null(), Units::at);
        with_name(name, |name| CreateEnhMetaFileW(hdc, name, frame, about))
    });
    hdc
}

/// `HDC CreateMetaFileW(LPCWSTR file)`.
#[unsafe(no_mangle)]
pub extern "system" fn CreateMetaFileW(name: GuestPtr<u16>) -> HDc {
    let file = if name.is_null() { Ok(None) } else { open(name, true).map(Some) };
    file.and_then(|file| recorder(true, file))
        .and_then(|mut r| {
            begin_wmf(&mut r);
            start(r)
        })
        .or_last()
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateMetaFileA(name: GuestPtr<u8>) -> HDc {
    with_name(name, |name| CreateMetaFileW(name))
}

/// The metafile a finished recorder made: a handle, and the file it was to go
/// to.
fn finished<H: Metafile>(r: &Recorder) -> Result<H, Win32> {
    if r.w.failed() {
        return Err(Win32::NOT_ENOUGH_MEMORY);
    }
    let b = Bits::copy(r.w.bytes())?;
    if let Some(file) = &r.file {
        write(file, r.w.bytes())?;
    }
    b.give()
}

/// `HENHMETAFILE CloseEnhMetaFile(HDC)`.
#[unsafe(no_mangle)]
pub extern "system" fn CloseEnhMetaFile(hdc: HDc) -> HEnhMetafile {
    let Some(mut r) = record::end(hdc, false) else { return fail(Win32::INVALID_HANDLE) };
    end_emf(&mut r, None);
    finished(&r).or_last()
}

/// `HMETAFILE CloseMetaFile(HDC)`.
#[unsafe(no_mangle)]
pub extern "system" fn CloseMetaFile(hdc: HDc) -> HMetafile {
    let Some(mut r) = record::end(hdc, true) else { return fail(Win32::INVALID_HANDLE) };
    end_wmf(&mut r);
    finished(&r).or_last()
}

/// `BOOL GdiComment(HDC, UINT, const BYTE *)`.
#[unsafe(no_mangle)]
pub extern "system" fn GdiComment(hdc: HDc, size: u32, data: GuestPtr<u8>) -> u32 {
    if data.is_null() && size != 0 {
        return fail(Win32::INVALID_PARAMETER);
    }
    if !hdc.is_meta() {
        // On a DC that records nothing it is TRUE all the same (run 52106714478).
        return if is_dc(hdc) { 1 } else { fail(Win32::INVALID_HANDLE) };
    }
    let Some(b) = zeroed(size as usize) else { return fail(Win32::NOT_ENOUGH_MEMORY) };
    let (b, ()) = keeping(b, |b| ptr::read_bytes_into(data, b));
    let done = record::with(hdc, |r| {
        // A WMF being made of an EMF leaves them out.
        if !r.wmf {
            r.emit(&Op::Comment(&b));
        }
        !r.wmf || r.converting.is_some()
    });
    if done == Some(true) || done.is_none() && is_dc(hdc) { 1 } else { fail(Win32::INVALID_HANDLE) }
}

// ------------------------------------------------------------ playing

/// While an EMF is played on a WMF's DC, the records are the other format's.
struct Converting(HDc);

impl Converting {
    /// `None` when they were already, and on another DC.
    fn begin(hdc: HDc) -> Option<Converting> {
        let begun = record::with(hdc, |r| {
            let begin = r.wmf && r.converting.is_none();
            if begin {
                r.converting = Some(Converted::new());
            }
            begin
        });
        (begun == Some(true)).then_some(Converting(hdc))
    }
}

impl Drop for Converting {
    fn drop(&mut self) {
        // What the conversion remembered goes outside the recorder.
        drop(record::with(self.0, |r| r.converting.take()));
    }
}

/// `ENHMFENUMPROC` and `MFENUMPROC`: the DC, the HANDLETABLE, the record, the
/// number of handles and the program's data.
pub type RecordProc = FnPtr<extern "system" fn(HDc, GuestPtr<HGdiObj>, GuestPtr<u8>, i32, SPtr) -> i32>;

/// What an enumeration has, in the order it goes: the player gives the DC back as it
/// was, then the objects of the table go. A procedure that leaves by an exception
/// ends it, too.
struct Shown {
    _player: Option<Seated>,
    table: Table,
    _converting: Option<Converting>,
}

impl Shown {
    /// Each record to the procedure until it answers 0; whether it saw them all.
    fn all<'a>(self, hdc: HDc, records: impl Iterator<Item = &'a [u8]>, (proc, data): (RecordProc, SPtr)) -> bool {
        let table = self.table.handles();
        let (_, all) = keeping(self, |_| {
            let mut records = records;
            records.all(|r| called(proc).call((hdc, table.ptr(), start_of(r), table.len() as i32, data)) != 0)
        });
        all
    }
}

/// Play the EMF `b`, whose handle is `own`, in `rect`; whether all of it could be.
fn play_emf(hdc: HDc, own: HEnhMetafile, b: &[u8], rect: R) -> Result<bool, Win32> {
    let h = Header::read(b).ok_or(Win32::INVALID_DATA)?;
    if !is_dc(hdc) {
        return Err(Win32::INVALID_HANDLE);
    }
    let _converting = Converting::begin(hdc);
    let table = Table::enhanced(h.handles, own).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
    let mut p = Player::enhanced(hdc, table.handles(), &h, rect).ok_or(Win32::INVALID_PARAMETER)?;
    // One that cannot be played does not keep the others from it (inferred).
    let mut ok = true;
    for r in emf::records(b) {
        ok &= emf::decode(r).is_some_and(|op| p.play(&op));
    }
    Ok(ok)
}

/// Show the EMF `b`, whose handle is `own`, to a procedure. Without a DC there is no
/// player: the records are only shown.
fn show_emf(hdc: HDc, own: HEnhMetafile, b: &[u8], rect: Option<R>, proc: (RecordProc, SPtr)) -> Result<bool, Win32> {
    let h = Header::read(b).filter(|h| rect.is_none() || !blank(h)).ok_or(Win32::INVALID_DATA)?;
    let mut shown = Shown {
        _player: None,
        table: Table::enhanced(h.handles, own).ok_or(Win32::NOT_ENOUGH_MEMORY)?,
        _converting: None,
    };
    if let Some(rect) = rect {
        if !is_dc(hdc) {
            return Err(Win32::INVALID_HANDLE);
        }
        shown._converting = Converting::begin(hdc);
        let p = Player::enhanced(hdc, shown.table.handles(), &h, rect).ok_or(Win32::INVALID_PARAMETER)?;
        shown._player = Some(Seated::new(p).ok_or(Win32::NOT_ENOUGH_MEMORY)?);
    }
    Ok(shown.all(hdc, emf::records(b), proc))
}

/// How many handles the WMF `b` has.
fn handles(b: &[u8]) -> u16 {
    wmf::Header::read(b).map_or(0, |h| h.objects)
}

/// As [`play_emf`], for the WMF `b`.
fn play_wmf(hdc: HDc, b: &[u8]) -> Result<bool, Win32> {
    if !is_dc(hdc) {
        return Err(Win32::INVALID_HANDLE);
    }
    let table = Table::windows(handles(b)).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
    let (mut p, mut ok) = (Player::new(hdc, table.handles(), true, false), true);
    for r in wmf::records(b) {
        ok &= wmf::decode(r).is_some_and(|op| p.play(&op));
    }
    Ok(ok)
}

/// As [`show_emf`], for the WMF `b`.
fn show_wmf(hdc: HDc, b: &[u8], proc: (RecordProc, SPtr)) -> Result<bool, Win32> {
    let table = Table::windows(handles(b)).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
    let mut shown = Shown { _player: None, table, _converting: None };
    if !hdc.is_null() {
        if !is_dc(hdc) {
            return Err(Win32::INVALID_HANDLE);
        }
        let p = Player::new(hdc, shown.table.handles(), true, false);
        shown._player = Some(Seated::new(p).ok_or(Win32::NOT_ENOUGH_MEMORY)?);
    }
    Ok(shown.all(hdc, wmf::records(b), proc))
}

/// Whether nothing was drawn on an EMF, and its frame is empty.
fn blank(h: &Header) -> bool {
    let empty = |r: &R, far: i32| r[2] <= r[0].saturating_sub(far) && r[3] <= r[1].saturating_sub(far);
    // The bounds have the last pixels within.
    empty(&h.frame, 0) && empty(&h.bounds, 1)
}

/// `BOOL PlayEnhMetaFile(HDC, HENHMETAFILE, const RECT *)`. One on which
/// nothing was drawn does not play (run 52106714478: one of a comment only;
/// the error is inferred).
#[unsafe(no_mangle)]
pub extern "system" fn PlayEnhMetaFile(hdc: HDc, h: HEnhMetafile, rect: GuestPtr<Rect>) -> u32 {
    let played = || {
        let b = Bits::of(h)?;
        if rect.is_null() || hdc.is_null() {
            return Err(Win32::INVALID_PARAMETER);
        }
        if Header::read(b.bytes()).is_some_and(|h| blank(&h)) {
            return Err(Win32::INVALID_DATA); // run C51
        }
        let (b, rect) = keeping(b, |_| crate::dc::rect(rect));
        play_emf(hdc, h, b.bytes(), rect)
    };
    played().map(u32::from).or_last()
}

/// `BOOL EnumEnhMetaFile(HDC, HENHMETAFILE, ENHMFENUMPROC, LPVOID, const RECT
/// *)`.
#[unsafe(no_mangle)]
pub extern "system" fn EnumEnhMetaFile(
    hdc: HDc,
    h: HEnhMetafile,
    proc: RecordProc,
    data: SPtr,
    rect: GuestPtr<Rect>,
) -> u32 {
    let shown = || {
        let b = Bits::of(h)?;
        // A DC needs the rectangle (the error is inferred).
        if proc.is_null() || !hdc.is_null() && rect.is_null() {
            return Err(Win32::INVALID_PARAMETER);
        }
        let (_, shown) = keeping(b, |b| {
            let rect = (!hdc.is_null()).then(|| crate::dc::rect(rect));
            show_emf(hdc, h, b.bytes(), rect, (proc, data))
        });
        shown
    };
    shown().map(u32::from).or_last()
}

/// `BOOL PlayMetaFile(HDC, HMETAFILE)`.
#[unsafe(no_mangle)]
pub extern "system" fn PlayMetaFile(hdc: HDc, h: HMetafile) -> u32 {
    Bits::of(h).and_then(|b| play_wmf(hdc, b.bytes())).map(u32::from).or_last()
}

/// `BOOL EnumMetaFile(HDC, HMETAFILE, MFENUMPROC, LPARAM)`: META_EOF is no
/// record of it (known from Wine only).
#[unsafe(no_mangle)]
pub extern "system" fn EnumMetaFile(hdc: HDc, h: HMetafile, proc: RecordProc, data: SPtr) -> u32 {
    let shown = || {
        let b = Bits::of(h)?;
        if proc.is_null() {
            return Err(Win32::INVALID_PARAMETER);
        }
        keeping(b, |b| show_wmf(hdc, b.bytes(), (proc, data))).1
    };
    shown().map(u32::from).or_last()
}

/// Play a record of the program's, of `len` bytes: what is decoded is a copy, so
/// that nobody changes it meanwhile. The handle table may be the program's.
fn play_copy(
    hdc: HDc,
    table: GuestSlice<HGdiObj>,
    rec: GuestPtr<u8>,
    len: Option<usize>,
    wmf: bool,
) -> Result<bool, Win32> {
    let copy = zeroed(len.ok_or(Win32::INVALID_DATA)?).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
    let (_, played) = keeping(copy, |b| {
        ptr::read_bytes_into(rec, b);
        let op = if wmf { wmf::decode(b) } else { emf::decode(b) };
        Ok(play::play_record(hdc, table, wmf, &op.ok_or(Win32::INVALID_DATA)?))
    });
    played
}

/// `BOOL PlayEnhMetaFileRecord(HDC, HANDLETABLE *, const ENHMETARECORD *,
/// UINT)`.
#[unsafe(no_mangle)]
pub extern "system" fn PlayEnhMetaFileRecord(hdc: HDc, table: GuestPtr<HGdiObj>, rec: GuestPtr<u8>, count: u32) -> u32 {
    if rec.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    let size = rec.cast::<u32>().add(1).read_once() as usize;
    let table = GuestSlice::new(table, if table.is_null() { 0 } else { count as usize });
    play_copy(hdc, table, rec, Some(size).filter(|&n| n >= 8), false).map(u32::from).or_last()
}

/// `BOOL PlayMetaFileRecord(HDC, HANDLETABLE *, METARECORD *, UINT)`.
#[unsafe(no_mangle)]
pub extern "system" fn PlayMetaFileRecord(hdc: HDc, table: GuestPtr<HGdiObj>, rec: GuestPtr<u8>, count: u32) -> u32 {
    if rec.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    let words = rec.cast::<u32>().read_once() as usize;
    let table = GuestSlice::new(table, if table.is_null() { 0 } else { count as usize });
    let size = Some(words).filter(|&n| n >= 3).and_then(|n| n.checked_mul(2));
    play_copy(hdc, table, rec, size, true).map(u32::from).or_last()
}

// ------------------------------------------------------------ one format from the other

const MM_TEXT: u32 = 1;
const MM_ISOTROPIC: u32 = 7;
const MM_ANISOTROPIC: u32 = 8;

/// The logical units of a metric mapping mode in 0.01 mm; `None` for the
/// others.
fn metric(mode: u32) -> Option<f64> {
    Some(match mode {
        2 => 10.0,
        3 => 1.0,
        4 => 25.4,
        5 => 2.54,
        6 => 2540.0 / 1440.0,
        _ => return None,
    })
}

/// 0.01 mm to each of `hdc`'s pixels.
fn pixel(hdc: HDc) -> (f64, f64) {
    let (px, mm) = play::device(hdc);
    let per = |mm: i32, px: i32| f64::from(mm.max(1)) * 100.0 / f64::from(px.max(1));
    (per(mm.0, px.0), per(mm.1, px.1))
}

/// The WMF of the EMF `b` in the mapping mode `mode`, its picture's upper left
/// corner at the origin. A scalable one's coordinates are the reference
/// device's pixels; so are MM_TEXT's. The EMF goes along in escapes, for
/// SetWinMetaFileBits to give back (inferred: MS-WMF has the record and says
/// nothing of who writes it).
fn to_wmf(b: &[u8], mode: u32, reference: HDc) -> Result<Bytes, Win32> {
    let h = Header::read(b).ok_or(Win32::INVALID_DATA)?;
    let size = [0, 1].map(|n| f64::from(h.frame[n + 2]) - f64::from(h.frame[n]));
    if size.iter().any(|&v| v < 0.0) {
        return Err(Win32::INVALID_DATA);
    }
    let (px, py) = pixel(reference);
    // What a word holds bounds the picture; it is made coarser to fit.
    const MOST: f64 = 32000.0;
    let (mut w, mut h) = match metric(mode) {
        Some(unit) => (size[0] / unit, size[1] / unit),
        None => (size[0] / px, size[1] / py),
    };
    let largest = if w > h { w } else { h };
    if mode >= MM_ISOTROPIC && largest > MOST {
        (w, h) = (w * MOST / largest, h * MOST / largest);
    }
    let (w, h) = (round(w).max(1), round(h).max(1));
    let mut r = recorder(true, None)?;
    begin_wmf(&mut r);
    r.w.embed_emf(b);
    let hdc = start(r)?;
    crate::dc::SetMapMode(hdc, mode as i32);
    crate::dc::SetWindowOrgEx(hdc, 0, 0, GuestPtr::null());
    if mode >= MM_ISOTROPIC {
        crate::dc::SetWindowExtEx(hdc, w, h, GuestPtr::null());
        // Whoever plays it says how large it gets.
        let _ = host_dc(d::EXTENT, (hdc, false, 1u32, w, h, 0i32, 0i32, GuestPtr::<u8>::null()));
    }
    let down = if metric(mode).is_some() { -h } else { h };
    // Records that cannot be converted are left out (inferred).
    let _ = play_emf(hdc, HEnhMetafile::NULL, b, [0, 0, w, down]);
    let mut r = record::end(hdc, true).ok_or(Win32::INVALID_HANDLE)?;
    end_wmf(&mut r);
    if r.w.failed() {
        return Err(Win32::NOT_ENOUGH_MEMORY);
    }
    crate::picture::owned(r.w.bytes()).ok_or(Win32::NOT_ENOUGH_MEMORY)
}

/// `UINT GetWinMetaFileBits(HENHMETAFILE, UINT, LPBYTE, INT, HDC)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetWinMetaFileBits(
    h: HEnhMetafile,
    size: u32,
    data: GuestPtr<u8>,
    mode: i32,
    reference: HDc,
) -> u32 {
    let given = || {
        let b = Bits::of(h)?;
        let mode = mode as u32;
        // The errors are inferred.
        if !(MM_TEXT..=MM_ANISOTROPIC).contains(&mode) {
            return Err(Win32::INVALID_PARAMETER);
        }
        if !is_dc(reference) {
            return Err(Win32::INVALID_HANDLE);
        }
        // One that SetWinMetaFileBits made of a WMF for the same mode has it
        // still, and says the mode in its next record.
        let mapped = emf::records(b.bytes()).nth(2).and_then(emf::decode);
        let same = matches!(mapped, Some(Op::State(State::MapMode, m)) if m == mode);
        if same && embed::wmf_in(b.bytes()).is_some() {
            return give_all(b, |b| embed::wmf_in(b.bytes()).unwrap_or(&[]), size, data);
        }
        if Header::read(b.bytes()).is_some_and(|h| blank(&h)) {
            return Ok(0); // and no error (run C51)
        }
        let w = to_wmf(b.bytes(), mode, reference)?;
        drop(b);
        give_all(w, |w| &w[..], size, data)
    };
    given().or_last()
}

/// `METAFILEPICT`'s mm, xExt and yExt.
type Pict = [u32; 3];

/// Where a WMF's picture is: its frame in 0.01 mm and its mapping mode, from
/// the METAFILEPICT, on the reference device `hdc`.
fn pictured(pict: Option<Pict>, hdc: HDc) -> Option<(R, u32)> {
    let (px, mm) = play::device(hdc);
    let whole = (f64::from(mm.0) * 100.0, f64::from(mm.1) * 100.0);
    let Some([mode, x, y]) = pict else {
        return Some(([0, 0, round(whole.0), round(whole.1)], MM_ANISOTROPIC));
    };
    let (x, y) = (f64::from(x as i32), f64::from(y as i32));
    let size = match metric(mode) {
        Some(unit) => (x * unit, y * unit),
        None if mode == MM_TEXT => {
            let (w, h) = pixel(hdc);
            (x * w, y * h)
        }
        // No size, or the ratio of one: as large as the device has room for.
        None if x == 0.0 || y == 0.0 => whole,
        None if x < 0.0 || y < 0.0 => {
            let (x, y) = (x.abs(), y.abs());
            let (a, b) = (whole.0 / x, whole.1 / y);
            let by = if a < b { a } else { b };
            (x * by, y * by)
        }
        None => (x, y),
    };
    let far = [size.0, size.1].map(|v| round(v.abs()));
    let ok = (MM_TEXT..=MM_ANISOTROPIC).contains(&mode) && far.iter().all(|&v| v > 0) && px.0 > 0 && px.1 > 0;
    ok.then_some(([0, 0, far[0], far[1]], mode))
}

/// `HENHMETAFILE SetWinMetaFileBits(UINT, const BYTE *, HDC, const METAFILEPICT
/// *)`: the WMF's records, played into an EMF in the picture's mapping mode.
/// The WMF stays in it as its first record.
#[unsafe(no_mangle)]
pub extern "system" fn SetWinMetaFileBits(
    size: u32,
    data: GuestPtr<u8>,
    reference: HDc,
    pict: GuestPtr<Pict>,
) -> HEnhMetafile {
    if data.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    if !reference.is_null() && !is_dc(reference) {
        return fail(Win32::INVALID_HANDLE);
    }
    let Some(copy) = zeroed(size as usize) else { return fail(Win32::NOT_ENOUGH_MEMORY) };
    let (b, pict) = keeping(copy, |b| {
        ptr::read_bytes_into(data, b);
        // Nothing asks for the picture when the EMF is in the WMF; a bad pointer is
        // a fault all the same (inferred).
        (!pict.is_null()).then(|| pict.read())
    });
    to_emf(&b, reference, pict).or_last()
}

/// The EMF of the WMF that `b` begins with.
fn to_emf(b: &[u8], reference: HDc, pict: Option<Pict>) -> Result<HEnhMetafile, Win32> {
    // The error is inferred.
    let len = wmf::check(b).ok_or(Win32::INVALID_DATA)?;
    let b = &b[..len];
    if let Some(e) = embed::emf_in(b, ProcessHeap::new())
        && emf::check(&e).is_some()
    {
        return Bits::copy(&e)?.check();
    }
    let mut r = recorder(false, None)?;
    let on = if reference.is_null() { r.hdc() } else { reference };
    let (frame, mode) = pictured(pict, on).ok_or(Win32::INVALID_PARAMETER)?;
    let (px, py) = pixel(on);
    begin_emf(&mut r, reference, Some(frame), &[]);
    let at = r.w.bytes().len();
    r.w.embed_wmf(b);
    let hdc = start(r)?;
    crate::dc::SetMapMode(hdc, mode as i32);
    if mode >= MM_ISOTROPIC {
        let (w, h) = (round(f64::from(frame[2]) / px).max(1), round(f64::from(frame[3]) / py).max(1));
        crate::dc::SetWindowExtEx(hdc, w, h, GuestPtr::null());
        crate::dc::SetViewportExtEx(hdc, w, h, GuestPtr::null());
    }
    // Records that cannot be played are left out (inferred).
    let _ = play_wmf(hdc, b);
    let mut r = record::end(hdc, false).ok_or(Win32::INVALID_HANDLE)?;
    end_emf(&mut r, Some(at));
    finished(&r)
}
