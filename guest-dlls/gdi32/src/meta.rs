//! Metafiles: their DCs, handles, bits and files, and their enumeration (P11,
//! D1312). `record` writes the records and `play` plays them; the formats are
//! in `crates/metafile`. A metafile's bytes are in this process, checked once,
//! before it gets its handle.

use crate::convert::Converted;
use crate::font::{File, NtPath, read_all};
use crate::imports::{self as k, HeapBlock, ProcessHeap};
use crate::picture::{
    Bytes, ERROR_INVALID_HANDLE, ERROR_INVALID_PARAMETER, ERROR_NOT_ENOUGH_MEMORY, list, round, zeroed,
};
use crate::play::{self, HANDLE, Player};
use crate::ptr::{self, GuestPtr};
use crate::raw;
use crate::record::{self, Recorder, Reference};
use metafile::emf::{self, HEADER_3, Header, emr};
use metafile::op::{Op, R, State};
use metafile::{Fields, embed, wmf};
use nt_types::abi::{IoStatusBlock, ObjectAttributes};
use nt_types::file::{OBJ_CASE_INSENSITIVE, access, options, share};
use nt_types::window::{self as op, gdi_dc as d, gdi_ext as x};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

const GDI_ERROR: u32 = 0xFFFF_FFFF;
const ERROR_INVALID_DATA: u32 = 13;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
/// The length of a metafile's bytes, before them.
const HEAD: u64 = 16;

fn fail<T: Default>(error: u32) -> T {
    ptr::set_last_error(error);
    T::default()
}

// ------------------------------------------------------------ handles

/// A handle for the checked metafile `b`.
fn keep(b: &[u8], enh: bool) -> u64 {
    let len = b.len() as u64;
    let Some(block) = HeapBlock::new(HEAD + len) else { return fail(ERROR_NOT_ENOUGH_MEMORY) };
    ptr::write_u64(block.addr(), len);
    ptr::copy(block.addr() + HEAD, b.as_ptr() as u64, len);
    let (h, e) = raw(op::GDI_DC, &[x::META_FILE, x::meta_file::CREATE, enh.into(), block.addr()]);
    if h == 0 {
        return fail(e);
    }
    block.into_raw();
    h
}

/// The bytes of metafile `h`: there until it is deleted.
pub fn bits<'a>(h: u64, enh: bool) -> Option<&'a [u8]> {
    let (at, e) = raw(op::GDI_DC, &[x::META_FILE, x::meta_file::GET, enh.into(), h]);
    if at == 0 {
        ptr::set_last_error(if e == 0 { ERROR_INVALID_HANDLE } else { e });
        return None;
    }
    Some(ptr::bytes(at + HEAD, ptr::read_u64(at) as usize))
}

fn delete(h: u64, enh: bool) -> u32 {
    let (at, e) = raw(op::GDI_DC, &[x::META_FILE, x::meta_file::DELETE, enh.into(), h]);
    if at == 0 {
        return fail(if e == 0 { ERROR_INVALID_HANDLE } else { e });
    }
    drop(HeapBlock::from_raw(at));
    1
}

/// A handle for `b`, whose format is still to be looked at.
fn take(b: &[u8], enh: bool) -> u64 {
    let len = if enh { emf::check(b).map(|h| h.bytes as usize) } else { wmf::check(b) };
    // The error is inferred.
    len.map_or_else(|| fail(ERROR_INVALID_DATA), |len| keep(&b[..len], enh))
}

/// Finish a function that gives `b` to a caller's buffer: the size without
/// one, and nothing for one that is too small (the error is inferred).
fn give(b: &[u8], size: u32, to: u64) -> u32 {
    if to != 0 {
        if (size as usize) < b.len() {
            return fail(ERROR_INSUFFICIENT_BUFFER);
        }
        ptr::copy(to, b.as_ptr() as u64, b.len() as u64);
    }
    b.len() as u32
}

/// `BOOL DeleteEnhMetaFile(HENHMETAFILE)`.
#[unsafe(no_mangle)]
pub extern "system" fn DeleteEnhMetaFile(h: SPtr) -> u32 {
    delete(wide_s(h), true)
}

/// `BOOL DeleteMetaFile(HMETAFILE)`.
#[unsafe(no_mangle)]
pub extern "system" fn DeleteMetaFile(h: SPtr) -> u32 {
    delete(wide_s(h), false)
}

/// `HENHMETAFILE SetEnhMetaFileBits(UINT, const BYTE *)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetEnhMetaFileBits(size: u32, data: Ptr) -> u64 {
    if wide(data) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    take(ptr::bytes(wide(data), size as usize), true)
}

/// `HMETAFILE SetMetaFileBitsEx(UINT, const BYTE *)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetMetaFileBitsEx(size: u32, data: Ptr) -> u64 {
    if wide(data) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    take(ptr::bytes(wide(data), size as usize), false)
}

/// `UINT GetEnhMetaFileBits(HENHMETAFILE, UINT, LPBYTE)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnhMetaFileBits(h: SPtr, size: u32, data: Ptr) -> u32 {
    bits(wide_s(h), true).map_or(0, |b| give(b, size, wide(data)))
}

/// `UINT GetMetaFileBitsEx(HMETAFILE, UINT, LPVOID)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetMetaFileBitsEx(h: SPtr, size: u32, data: Ptr) -> u32 {
    bits(wide_s(h), false).map_or(0, |b| give(b, size, wide(data)))
}

/// `UINT GetEnhMetaFileHeader(HENHMETAFILE, UINT, ENHMETAHEADER *)`: as much of
/// the header record as the buffer takes.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnhMetaFileHeader(h: SPtr, size: u32, header: Ptr) -> u32 {
    let Some(b) = bits(wide_s(h), true) else { return 0 };
    let whole = Fields(b).u32(4).unwrap_or(0);
    if wide(header) == 0 {
        return whole;
    }
    let n = whole.min(size);
    ptr::copy(wide(header), b.as_ptr() as u64, n.into());
    n
}

/// The description's UTF-16 units; `Err` for no metafile.
fn description<'a>(h: SPtr) -> Result<&'a [u8], u32> {
    let b = bits(wide_s(h), true).ok_or(GDI_ERROR)?;
    Ok(Header::read(b).and_then(|h| h.description(b)).unwrap_or(&[]))
}

/// `UINT GetEnhMetaFileDescriptionW(HENHMETAFILE, UINT, LPWSTR)`: in
/// characters, both NULs at the end counted.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnhMetaFileDescriptionW(h: SPtr, size: u32, to: Ptr) -> u32 {
    let d = match description(h) {
        Ok(d) => d,
        Err(e) => return e,
    };
    let n = (d.len() / 2) as u32;
    if wide(to) == 0 {
        return n;
    }
    let n = n.min(size);
    ptr::copy(wide(to), d.as_ptr() as u64, 2 * u64::from(n));
    n
}

#[unsafe(no_mangle)]
pub extern "system" fn GetEnhMetaFileDescriptionA(h: SPtr, size: u32, to: Ptr) -> u32 {
    let d = match description(h) {
        Ok(d) => d,
        Err(e) => return e,
    };
    let mut a = list();
    if !crate::convert::to_ansi(d, &mut a) {
        ptr::set_last_error(ERROR_NOT_ENOUGH_MEMORY);
        return GDI_ERROR;
    }
    let n = a.len() as u32;
    if wide(to) == 0 {
        return n;
    }
    let n = n.min(size);
    ptr::copy(wide(to), a.as_ptr() as u64, n.into());
    n
}

/// `UINT GetEnhMetaFilePaletteEntries(HENHMETAFILE, UINT, PALETTEENTRY *)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnhMetaFilePaletteEntries(h: SPtr, count: u32, to: Ptr) -> u32 {
    let Some(b) = bits(wide_s(h), true) else { return GDI_ERROR };
    let n = Header::read(b).map_or(0, |h| h.palette);
    let last = emf::records(b).last().unwrap_or(&[]);
    let entries = emf::palette(last, n).filter(|_| n != 0).unwrap_or(&[]);
    let n = (entries.len() / 4) as u32;
    if wide(to) == 0 {
        return n;
    }
    let n = n.min(count);
    ptr::copy(wide(to), entries.as_ptr() as u64, 4 * u64::from(n));
    n
}

/// `UINT GetEnhMetaFilePixelFormat(HENHMETAFILE, UINT,
/// PIXELFORMATDESCRIPTOR *)`: the size, and the format when it fits.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnhMetaFilePixelFormat(h: SPtr, size: u32, to: Ptr) -> u32 {
    let Some(b) = bits(wide_s(h), true) else { return GDI_ERROR };
    let Some(h) = Header::read(b) else { return 0 };
    let (n, at) = h.pixel_format;
    if n == 0 {
        return 0;
    }
    // Within the header record (MS-EMF 2.3.4.2).
    let Some(f) = Fields(b.get(..h.size as usize).unwrap_or(&[])).slice(at as usize, n as usize) else {
        ptr::set_last_error(ERROR_INVALID_DATA);
        return GDI_ERROR;
    };
    if wide(to) != 0 && n <= size {
        ptr::copy(wide(to), f.as_ptr() as u64, n.into());
    }
    n
}

// ------------------------------------------------------------ files

/// The file `name` (UTF-16), opened, or with `create` made anew.
fn open(name: u64, create: bool) -> Option<File> {
    const FILE_OPEN: u32 = 1;
    const FILE_OVERWRITE_IF: u32 = 5;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
    const ERROR_PATH_NOT_FOUND: u32 = 3;
    let Some(mut path) = NtPath::of(name) else { return fail(ERROR_PATH_NOT_FOUND) };
    let mut attrs = ObjectAttributes::new(ptr::addr_of(&mut path.0), OBJ_CASE_INSENSITIVE);
    let (mut handle, mut iosb) = (0u64, IoStatusBlock::default());
    let (wanted, shared, how) = if create {
        (access::FILE_GENERIC_WRITE, 0, FILE_OVERWRITE_IF)
    } else {
        (access::FILE_GENERIC_READ, share::READ, FILE_OPEN)
    };
    let st = k::NtCreateFile(
        ptr::addr_of(&mut handle),
        wanted,
        ptr::addr_of(&mut attrs),
        ptr::addr_of(&mut iosb),
        0,
        FILE_ATTRIBUTE_NORMAL,
        shared,
        how,
        options::FILE_SYNCHRONOUS_IO_NONALERT | options::FILE_NON_DIRECTORY_FILE,
        0,
        0,
    );
    if st != 0 {
        return fail(k::RtlNtStatusToDosError(st));
    }
    Some(File(handle))
}

/// All of `b` to `file`.
fn write(file: &File, b: &[u8]) -> bool {
    let mut done = 0;
    while done < b.len() {
        let mut iosb = IoStatusBlock::default();
        let (at, n) = (b.as_ptr() as u64 + done as u64, (b.len() - done).min(1 << 30) as u32);
        let st = k::NtWriteFile(file.0, 0, 0, 0, ptr::addr_of(&mut iosb), at, n, 0, 0);
        if st != 0 || wide(iosb.information) == 0 {
            ptr::set_last_error(k::RtlNtStatusToDosError(st));
            return false;
        }
        done += wide(iosb.information) as usize;
    }
    true
}

fn from_file(name: u64, enh: bool) -> u64 {
    if name == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let Some(file) = open(name, false) else { return 0 };
    let Some((pages, len)) = read_all(&file) else { return fail(ERROR_INVALID_DATA) };
    take(ptr::bytes(pages.addr(), len as usize), enh)
}

/// The A form of a function whose name may be NULL.
fn with_name(name: Ptr, f: impl FnOnce(Ptr) -> u64) -> u64 {
    if wide(name) == 0 {
        return f(name);
    }
    crate::ext_font::widen_z(name).map_or(0, |w| f(narrow(w.addr())))
}

fn copy(h: u64, name: u64, enh: bool) -> u64 {
    let Some(b) = bits(h, enh) else { return 0 };
    if name != 0 && !open(name, true).is_some_and(|f| write(&f, b)) {
        return 0;
    }
    keep(b, enh)
}

/// `HENHMETAFILE CopyEnhMetaFileW(HENHMETAFILE, LPCWSTR)`: without a name to
/// memory.
#[unsafe(no_mangle)]
pub extern "system" fn CopyEnhMetaFileW(h: SPtr, name: Ptr) -> u64 {
    copy(wide_s(h), wide(name), true)
}

#[unsafe(no_mangle)]
pub extern "system" fn CopyEnhMetaFileA(h: SPtr, name: Ptr) -> u64 {
    with_name(name, |name| CopyEnhMetaFileW(h, name))
}

/// `HMETAFILE CopyMetaFileW(HMETAFILE, LPCWSTR)`.
#[unsafe(no_mangle)]
pub extern "system" fn CopyMetaFileW(h: SPtr, name: Ptr) -> u64 {
    copy(wide_s(h), wide(name), false)
}

#[unsafe(no_mangle)]
pub extern "system" fn CopyMetaFileA(h: SPtr, name: Ptr) -> u64 {
    with_name(name, |name| CopyMetaFileW(h, name))
}

/// `HENHMETAFILE GetEnhMetaFileW(LPCWSTR)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnhMetaFileW(name: Ptr) -> u64 {
    from_file(wide(name), true)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetEnhMetaFileA(name: Ptr) -> u64 {
    with_name(name, |name| GetEnhMetaFileW(name))
}

/// `HMETAFILE GetMetaFileW(LPCWSTR)`: a file with the bytes of
/// GetMetaFileBitsEx. Learn has it for compatibility only.
#[unsafe(no_mangle)]
pub extern "system" fn GetMetaFileW(name: Ptr) -> u64 {
    from_file(wide(name), false)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMetaFileA(name: Ptr) -> u64 {
    with_name(name, |name| GetMetaFileW(name))
}

// ------------------------------------------------------------ recording

/// A recorder on a new DC.
pub fn recorder(wmf: bool) -> Option<Recorder> {
    let (hdc, e) = raw(op::GDI_DC, &[x::META_DC, wmf.into()]);
    if hdc == 0 {
        return fail(e);
    }
    Some(Recorder::new(hdc, wmf))
}

/// Begin the EMF: a place for the header, and the description.
pub fn begin_emf(r: &mut Recorder, hdc: u64, frame: Option<R>, about: &[u8]) {
    let or = if hdc == 0 { r.hdc } else { hdc };
    let (device, millimeters) = play::device(or);
    r.reference = Reference { device, millimeters };
    r.frame = frame;
    r.description = (about.len() / 2) as u32;
    let mut b = zeroed(HEADER_3).unwrap_or_else(list);
    let pad = about.len() % 4;
    for part in [about, &[0; 4][..pad]] {
        if b.is_empty() || !crate::picture::append(&mut b, part) {
            return r.w.fail();
        }
    }
    r.w.copy(&b);
}

/// End the EMF; `at`: the record of the WMF embedded in it.
pub fn end_emf(r: &mut Recorder, at: Option<usize>) {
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

pub fn begin_wmf(r: &mut Recorder) {
    r.w.put(&[0; wmf::HEADER]);
}

pub fn end_wmf(r: &mut Recorder) {
    r.w.wmf(wmf::meta::EOF).end_wmf();
    let h = record::wmf_header(r);
    r.w.patch_file(0, &h.to_bytes());
}

/// Let `r` record what is drawn on its DC, whose handle this is.
fn start(r: Recorder) -> u64 {
    let hdc = r.hdc;
    if r.w.failed() {
        discard(r);
        return fail(ERROR_NOT_ENOUGH_MEMORY);
    }
    let r = match guest_common::try_box!(r, ProcessHeap::new()) {
        Ok(r) => r,
        Err(_) => {
            crate::DeleteDC(narrow(hdc));
            return fail(ERROR_NOT_ENOUGH_MEMORY);
        }
    };
    match record::begin(r) {
        Ok(()) => hdc,
        Err(r) => {
            discard(*r);
            fail(ERROR_NOT_ENOUGH_MEMORY)
        }
    }
}

/// The DC and the file go with the recorder.
pub fn discard(r: Recorder) {
    if r.file != 0 {
        drop(File(r.file));
    }
    crate::DeleteDC(narrow(r.hdc));
}

/// The DC `hdc` was deleted.
pub fn forget(hdc: u64) {
    if let Some(r) = record::end(hdc)
        && r.file != 0
    {
        drop(File(r.file));
    }
}

/// How many characters a description has: up to two NULs, which count.
fn described(at: u64) -> usize {
    let unit = |n| GuestPtr::<u16>::new(at).add(n).read();
    let mut n = 0;
    while unit(n) != 0 || unit(n + 1) != 0 {
        n += 1;
    }
    n + 2
}

/// `HDC CreateEnhMetaFileW(HDC, LPCWSTR file, const RECT *, LPCWSTR
/// description)`: the file is made here and written when the metafile is
/// closed.
#[unsafe(no_mangle)]
pub extern "system" fn CreateEnhMetaFileW(hdc: SPtr, name: Ptr, frame: Ptr, about: Ptr) -> u64 {
    let hdc = wide_s(hdc);
    if hdc != 0 && record::object_type(hdc) == 0 {
        return fail(ERROR_INVALID_HANDLE);
    }
    let about = match wide(about) {
        0 => &[],
        at => ptr::bytes(at, 2 * described(at)),
    };
    // Learn wants its left and top less than its right and bottom; one that
    // has them the other way round counts as none (inferred).
    let frame = match wide(frame) {
        0 => None,
        at => Some(crate::dc::rect(at)).filter(|r| r[0] <= r[2] && r[1] <= r[3]),
    };
    let file = match wide(name) {
        0 => 0,
        name => {
            let Some(f) = open(name, true) else { return 0 };
            let h = f.0;
            core::mem::forget(f);
            h
        }
    };
    let Some(mut r) = recorder(false) else {
        drop((file != 0).then_some(File(file)));
        return 0;
    };
    r.file = file;
    begin_emf(&mut r, hdc, frame, about);
    start(r)
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateEnhMetaFileA(hdc: SPtr, name: Ptr, frame: Ptr, about: Ptr) -> u64 {
    let mut n = 0;
    let at = wide(about);
    let byte = |n| GuestPtr::<u8>::new(at).add(n).read();
    let wide_about = if at == 0 {
        None
    } else {
        while byte(n) != 0 || byte(n + 1) != 0 {
            n += 1;
        }
        match crate::text::widen(at, n as i32 + 2) {
            Some((w, _)) => Some(w),
            None => return fail(ERROR_NOT_ENOUGH_MEMORY),
        }
    };
    let about = wide_about.as_ref().map_or(0, HeapBlock::addr);
    with_name(name, |name| CreateEnhMetaFileW(hdc, name, frame, narrow(about)))
}

/// `HDC CreateMetaFileW(LPCWSTR file)`.
#[unsafe(no_mangle)]
pub extern "system" fn CreateMetaFileW(name: Ptr) -> u64 {
    let file = match wide(name) {
        0 => None,
        name => match open(name, true) {
            None => return 0,
            f => f,
        },
    };
    let Some(mut r) = recorder(true) else { return 0 };
    if let Some(f) = file {
        r.file = f.0;
        core::mem::forget(f);
    }
    begin_wmf(&mut r);
    start(r)
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateMetaFileA(name: Ptr) -> u64 {
    with_name(name, |name| CreateMetaFileW(name))
}

/// The metafile a finished recorder made: a handle, and the file it was to go
/// to.
pub fn finished(r: Recorder) -> u64 {
    let h = if r.w.failed() { fail(record::NO_MEMORY) } else { keep(r.w.bytes(), !r.wmf) };
    let h = if h != 0 && r.file != 0 {
        let f = File(r.file);
        let ok = write(&f, r.w.bytes());
        core::mem::forget(f);
        if ok {
            h
        } else {
            let e = ptr::last_error();
            delete(h, !r.wmf);
            fail(e)
        }
    } else {
        h
    };
    let e = ptr::last_error();
    discard(r);
    ptr::set_last_error(e);
    h
}

fn close(hdc: u64, wmf: bool) -> u64 {
    let known = record::with(hdc, |r| r.wmf == wmf) == Some(true);
    let Some(mut r) = known.then(|| record::end(hdc)).flatten() else { return fail(ERROR_INVALID_HANDLE) };
    if wmf {
        end_wmf(&mut r);
    } else {
        end_emf(&mut r, None);
    }
    finished(*r)
}

/// `HENHMETAFILE CloseEnhMetaFile(HDC)`.
#[unsafe(no_mangle)]
pub extern "system" fn CloseEnhMetaFile(hdc: SPtr) -> u64 {
    close(wide_s(hdc), false)
}

/// `HMETAFILE CloseMetaFile(HDC)`.
#[unsafe(no_mangle)]
pub extern "system" fn CloseMetaFile(hdc: SPtr) -> u64 {
    close(wide_s(hdc), true)
}

/// `BOOL GdiComment(HDC, UINT, const BYTE *)`.
#[unsafe(no_mangle)]
pub extern "system" fn GdiComment(hdc: SPtr, size: u32, data: Ptr) -> u32 {
    if wide(data) == 0 && size != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let b = if size == 0 { &[] } else { ptr::bytes(wide(data), size as usize) };
    let done = record::with(wide_s(hdc), |r| {
        // A WMF being made of an EMF leaves them out.
        if !r.wmf {
            r.emit(&Op::Comment(b));
        }
        !r.wmf || r.converting.is_some()
    });
    // On a DC that records nothing it is TRUE all the same (run 52106714478).
    let nothing = done.is_none() && record::object_type(wide_s(hdc)) != 0;
    if done == Some(true) || nothing { 1 } else { fail(ERROR_INVALID_HANDLE) }
}

// ------------------------------------------------------------ playing

/// A HANDLETABLE of `n` handles, the first of an EMF its own.
fn table(n: u16, own: u64) -> Option<Bytes> {
    let mut t = zeroed(usize::from(n.max(1)) * HANDLE as usize)?;
    if own != 0 {
        ptr::write_ptr(t.as_mut_ptr() as u64, own);
    }
    Some(t)
}

/// While an EMF is played on a WMF's DC, the records are the other format's:
/// true when they were not already.
fn convert(hdc: u64) -> bool {
    record::with(hdc, |r| {
        let begin = r.wmf && r.converting.is_none();
        if begin {
            r.converting = Some(Converted::new());
        }
        begin
    }) == Some(true)
}

fn converted(hdc: u64) {
    record::with(hdc, |r| r.converting = None);
}

/// A procedure of the program, with its data.
type Proc = Option<(u64, SPtr)>;

/// One record to the program: false when it is to go no further.
fn ask(f: u64, data: SPtr, hdc: u64, table: u64, rec: &[u8], n: u32) -> bool {
    let proc = ptr::GuestFn::<extern "system" fn(Ptr, Ptr, Ptr, i32, SPtr) -> i32>::new(f);
    proc.call((narrow(hdc), narrow(table), narrow(rec.as_ptr() as u64), n as i32, data)) != 0
}

/// Play or enumerate the EMF `b`, whose handle is `own`.
pub fn run_emf(hdc: u64, own: u64, b: &[u8], rect: Option<R>, proc: Proc) -> u32 {
    let Some(h) = Header::read(b) else { return fail(ERROR_INVALID_DATA) };
    let Some(mut t) = table(h.handles, own) else { return fail(ERROR_NOT_ENOUGH_MEMORY) };
    let (at, n) = (t.as_mut_ptr() as u64, u32::from(h.handles.max(1)));
    let Some(rect) = rect.filter(|_| hdc != 0) else {
        // Without a DC the records are only shown.
        let Some((f, data)) = proc else { return fail(ERROR_INVALID_HANDLE) };
        let all = emf::records(b).all(|r| ask(f, data, 0, at, r, n));
        play::clear(at, n, false);
        return all.into();
    };
    if record::object_type(hdc) == 0 {
        return fail(ERROR_INVALID_HANDLE);
    }
    let converting = convert(hdc);
    let Some(mut p) = Player::enhanced(hdc, at, n, &h, rect) else {
        if converting {
            converted(hdc);
        }
        return fail(ERROR_INVALID_PARAMETER);
    };
    let ok = match proc {
        None => {
            // One that cannot be played does not keep the others from it
            // (inferred).
            let mut ok = true;
            for r in emf::records(b) {
                ok &= emf::decode(r).is_some_and(|op| p.play(&op));
            }
            p.finish();
            ok
        }
        Some((f, data)) => {
            if !play::seat(p) {
                if converting {
                    converted(hdc);
                }
                return fail(ERROR_NOT_ENOUGH_MEMORY);
            }
            let all = emf::records(b).all(|r| ask(f, data, hdc, at, r, n));
            if let Some(p) = play::unseat(at) {
                p.finish();
            }
            all
        }
    };
    if converting {
        converted(hdc);
    }
    ok.into()
}

/// The same for the WMF `b`.
pub fn run_wmf(hdc: u64, b: &[u8], proc: Proc) -> u32 {
    let n = wmf::Header::read(b).map_or(0, |h| h.objects);
    let Some(mut t) = table(n, 0) else { return fail(ERROR_NOT_ENOUGH_MEMORY) };
    let (at, n) = (t.as_mut_ptr() as u64, u32::from(n));
    if hdc != 0 && record::object_type(hdc) == 0 || hdc == 0 && proc.is_none() {
        return fail(ERROR_INVALID_HANDLE);
    }
    let player = || Player::new(hdc, at, n, true, false);
    let Some((f, data)) = proc else {
        let (mut p, mut ok) = (player(), true);
        for r in wmf::records(b) {
            ok &= wmf::decode(r).is_some_and(|op| p.play(&op));
        }
        p.finish();
        return ok.into();
    };
    if hdc != 0 && !play::seat(player()) {
        return fail(ERROR_NOT_ENOUGH_MEMORY);
    }
    let all = wmf::records(b).all(|r| ask(f, data, hdc, at, r, n));
    match play::unseat(at) {
        Some(p) => p.finish(),
        None => play::clear(at, n, true),
    }
    all.into()
}

/// `BOOL PlayEnhMetaFile(HDC, HENHMETAFILE, const RECT *)`. One on which
/// nothing was drawn does not play (run 52106714478: one of a comment only;
/// that the empty frame is why, and the error, are inferred).
#[unsafe(no_mangle)]
pub extern "system" fn PlayEnhMetaFile(hdc: SPtr, h: SPtr, rect: Ptr) -> u32 {
    let Some(b) = bits(wide_s(h), true) else { return 0 };
    if wide(rect) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if wide_s(hdc) == 0 || Header::read(b).is_some_and(|h| h.frame[2] <= h.frame[0] && h.frame[3] <= h.frame[1]) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    run_emf(wide_s(hdc), wide_s(h), b, Some(crate::dc::rect(wide(rect))), None)
}

/// `BOOL EnumEnhMetaFile(HDC, HENHMETAFILE, ENHMFENUMPROC, LPVOID, const RECT
/// *)`.
#[unsafe(no_mangle)]
pub extern "system" fn EnumEnhMetaFile(hdc: SPtr, h: SPtr, proc: Ptr, data: SPtr, rect: Ptr) -> u32 {
    let Some(b) = bits(wide_s(h), true) else { return 0 };
    // The procedure may delete the metafile.
    let Some(b) = crate::picture::owned(b) else { return fail(ERROR_NOT_ENOUGH_MEMORY) };
    // A DC needs the rectangle (the error is inferred).
    if wide(proc) == 0 || wide_s(hdc) != 0 && wide(rect) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let rect = (wide_s(hdc) != 0).then(|| crate::dc::rect(wide(rect)));
    run_emf(wide_s(hdc), wide_s(h), &b, rect, Some((wide(proc), data)))
}

/// `BOOL PlayMetaFile(HDC, HMETAFILE)`.
#[unsafe(no_mangle)]
pub extern "system" fn PlayMetaFile(hdc: SPtr, h: SPtr) -> u32 {
    bits(wide_s(h), false).map_or(0, |b| run_wmf(wide_s(hdc), b, None))
}

/// `BOOL EnumMetaFile(HDC, HMETAFILE, MFENUMPROC, LPARAM)`: META_EOF is no
/// record of it (known from Wine only).
#[unsafe(no_mangle)]
pub extern "system" fn EnumMetaFile(hdc: SPtr, h: SPtr, proc: Ptr, data: SPtr) -> u32 {
    let Some(b) = bits(wide_s(h), false) else { return 0 };
    if wide(proc) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    // The procedure may delete the metafile.
    let Some(b) = crate::picture::owned(b) else { return fail(ERROR_NOT_ENOUGH_MEMORY) };
    run_wmf(wide_s(hdc), &b, Some((wide(proc), data)))
}

/// `BOOL PlayEnhMetaFileRecord(HDC, HANDLETABLE *, const ENHMETARECORD *,
/// UINT)`.
#[unsafe(no_mangle)]
pub extern "system" fn PlayEnhMetaFileRecord(hdc: SPtr, table: Ptr, rec: Ptr, count: u32) -> u32 {
    let at = wide(rec);
    if at == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let [_, size] = GuestPtr::<[u32; 2]>::new(at).read().map(|v| v as usize);
    let op = if size < 8 { None } else { emf::decode(ptr::bytes(at, size)) };
    let Some(op) = op else { return fail(ERROR_INVALID_DATA) };
    play::play_record(wide_s(hdc), wide(table), count, false, &op).into()
}

/// `BOOL PlayMetaFileRecord(HDC, HANDLETABLE *, METARECORD *, UINT)`.
#[unsafe(no_mangle)]
pub extern "system" fn PlayMetaFileRecord(hdc: SPtr, table: Ptr, rec: Ptr, count: u32) -> u32 {
    let at = wide(rec);
    if at == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let size = ptr::read_u32(at) as usize;
    let op = if size < 3 { None } else { size.checked_mul(2).and_then(|n| wmf::decode(ptr::bytes(at, n))) };
    let Some(op) = op else { return fail(ERROR_INVALID_DATA) };
    play::play_record(wide_s(hdc), wide(table), count, true, &op).into()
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
fn pixel(hdc: u64) -> (f64, f64) {
    let (px, mm) = play::device(hdc);
    let per = |mm: i32, px: i32| f64::from(mm.max(1)) * 100.0 / f64::from(px.max(1));
    (per(mm.0, px.0), per(mm.1, px.1))
}

/// The WMF of the EMF `b` in the mapping mode `mode`, its picture's upper left
/// corner at the origin. A scalable one's coordinates are the reference
/// device's pixels; so are MM_TEXT's. The EMF goes along in escapes, for
/// SetWinMetaFileBits to give back (inferred: MS-WMF has the record and says
/// nothing of who writes it).
fn to_wmf(b: &[u8], mode: u32, reference: u64) -> Option<Recorder> {
    let Some(h) = Header::read(b) else { return fail(ERROR_INVALID_DATA) };
    let size = [0, 1].map(|n| f64::from(h.frame[n + 2]) - f64::from(h.frame[n]));
    if size.iter().any(|&v| v <= 0.0) {
        return fail(ERROR_INVALID_DATA);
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
    let mut r = recorder(true)?;
    begin_wmf(&mut r);
    r.w.embed_emf(b);
    let hdc = start(r);
    if hdc == 0 {
        return None;
    }
    let (dc, none) = (narrow(hdc), narrow(0));
    crate::dc::SetMapMode(narrow(hdc), mode as i32);
    crate::dc::SetWindowOrgEx(dc, 0, 0, none);
    if mode >= MM_ISOTROPIC {
        crate::dc::SetWindowExtEx(dc, w, h, none);
        // Whoever plays it says how large it gets.
        raw(op::GDI_DC, &[d::EXTENT, hdc, 0, 1, crate::s(w), crate::s(h), 0, 0, 0]);
    }
    let down = if metric(mode).is_some() { -h } else { h };
    // Records that cannot be converted are left out (inferred).
    run_emf(hdc, 0, b, Some([0, 0, w, down]), None);
    let mut r = record::end(hdc)?;
    end_wmf(&mut r);
    Some(*r)
}

/// `UINT GetWinMetaFileBits(HENHMETAFILE, UINT, LPBYTE, INT, HDC)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetWinMetaFileBits(h: SPtr, size: u32, data: Ptr, mode: i32, reference: SPtr) -> u32 {
    let Some(b) = bits(wide_s(h), true) else { return 0 };
    let mode = mode as u32;
    // The errors are inferred.
    if !(MM_TEXT..=MM_ANISOTROPIC).contains(&mode) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if record::object_type(wide_s(reference)) == 0 {
        return fail(ERROR_INVALID_HANDLE);
    }
    // One that SetWinMetaFileBits made of a WMF for the same mode has it
    // still, and says the mode in its next record.
    let mapped = emf::records(b).nth(2).and_then(emf::decode);
    if let (Some(w), Some(Op::State(State::MapMode, m))) = (embed::wmf_in(b), mapped)
        && m == mode
    {
        return give(w, size, wide(data));
    }
    let Some(r) = to_wmf(b, mode, wide_s(reference)) else { return 0 };
    let n = if r.w.failed() { fail(ERROR_NOT_ENOUGH_MEMORY) } else { give(r.w.bytes(), size, wide(data)) };
    let e = ptr::last_error();
    discard(r);
    ptr::set_last_error(e);
    n
}

/// Where a WMF's picture is: its frame in 0.01 mm and its mapping mode, from
/// the METAFILEPICT at `pict`, on the reference device `hdc`.
fn pictured(pict: u64, hdc: u64) -> Option<(R, u32)> {
    let (px, mm) = play::device(hdc);
    let whole = (f64::from(mm.0) * 100.0, f64::from(mm.1) * 100.0);
    if pict == 0 {
        return Some(([0, 0, round(whole.0), round(whole.1)], MM_ANISOTROPIC));
    }
    let [mode, x, y] = GuestPtr::<[u32; 3]>::new(pict).read();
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
pub extern "system" fn SetWinMetaFileBits(size: u32, data: Ptr, reference: SPtr, pict: Ptr) -> u64 {
    let reference = wide_s(reference);
    if wide(data) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if reference != 0 && record::object_type(reference) == 0 {
        return fail(ERROR_INVALID_HANDLE);
    }
    let b = ptr::bytes(wide(data), size as usize);
    // The error is inferred.
    let Some(len) = wmf::check(b) else { return fail(ERROR_INVALID_DATA) };
    let b = &b[..len];
    if let Some(e) = embed::emf_in(b, ProcessHeap::new())
        && emf::check(&e).is_some()
    {
        return take(&e, true);
    }
    let Some(mut r) = recorder(false) else { return 0 };
    let on = if reference == 0 { r.hdc } else { reference };
    let Some((frame, mode)) = pictured(wide(pict), on) else {
        discard(r);
        return fail(ERROR_INVALID_PARAMETER);
    };
    let (px, py) = pixel(on);
    begin_emf(&mut r, reference, Some(frame), &[]);
    let at = r.w.bytes().len();
    r.w.embed_wmf(b);
    let hdc = start(r);
    if hdc == 0 {
        return 0;
    }
    let (dc, none) = (narrow(hdc), narrow(0));
    crate::dc::SetMapMode(narrow(hdc), mode as i32);
    if mode >= MM_ISOTROPIC {
        let (w, h) = (round(f64::from(frame[2]) / px).max(1), round(f64::from(frame[3]) / py).max(1));
        crate::dc::SetWindowExtEx(dc, w, h, none);
        crate::dc::SetViewportExtEx(dc, w, h, none);
    }
    // Records that cannot be played are left out (inferred).
    run_wmf(hdc, b, None);
    let Some(mut r) = record::end(hdc) else { return fail(ERROR_INVALID_HANDLE) };
    end_emf(&mut r, Some(at));
    finished(*r)
}
