//! Private fonts and glyph data (D439): AddFontResourceExW, which reads the
//! font file through ntdll (the NT file layer resolves the guest path) and
//! hands its bytes to the host's font engine; GetGlyphIndicesW,
//! GetGlyphOutlineW (and A) and GetOutlineTextMetricsW over GDI_TEXT selectors 6
//! to 9.

use crate::imports::{self as k, VirtualRegion};
use crate::ptr::GuestPtr;
use crate::{call, call_e, ptr};
use nt_types::abi::{IoStatusBlock, Mat2, ObjectAttributes, UnicodeString};
use nt_types::file::{OBJ_CASE_INSENSITIVE, access, info_class, options, share};
use nt_types::window::{self as op, gdi_ext::text::ADD_FILE, gdi_text as t};
use nt_types::{Ptr, SPtr};

const GDI_ERROR: u32 = 0xFFFF_FFFF;
/// The largest font file read (the host takes no more).
const MAX_FONT_FILE: u64 = 256 << 20;

/// An open file handle, closed when dropped.
pub(crate) struct File(pub(crate) u64);

impl Drop for File {
    fn drop(&mut self) {
        k::NtClose(self.0);
    }
}

/// The NT path of a DOS path.
pub(crate) struct NtPath(pub(crate) UnicodeString);

impl NtPath {
    pub(crate) fn of(name: u64) -> Option<NtPath> {
        let mut nt = UnicodeString::default();
        let ok = name != 0 && k::RtlDosPathNameToNtPathName_U(name, ptr::addr_of(&mut nt), 0, 0) != 0;
        ok.then_some(NtPath(nt))
    }

    pub(crate) fn units_at(&self) -> u64 {
        GuestPtr::from(self.0.buffer).addr()
    }

    /// In UTF-16 units.
    pub(crate) fn len(&self) -> u64 {
        u64::from(self.0.length / 2)
    }

    /// The file opened for reading; `None` sets the error.
    pub(crate) fn open(&mut self) -> Option<File> {
        let mut attrs = ObjectAttributes::new(ptr::addr_of(&mut self.0), OBJ_CASE_INSENSITIVE);
        let (mut handle, mut iosb) = (0u64, IoStatusBlock::default());
        let st = k::NtOpenFile(
            ptr::addr_of(&mut handle),
            access::FILE_GENERIC_READ,
            ptr::addr_of(&mut attrs),
            ptr::addr_of(&mut iosb),
            share::READ,
            options::FILE_SYNCHRONOUS_IO_NONALERT | options::FILE_NON_DIRECTORY_FILE,
        );
        if st != 0 {
            ptr::set_last_error(k::RtlNtStatusToDosError(st));
        }
        (st == 0).then_some(File(handle))
    }
}

impl Drop for NtPath {
    fn drop(&mut self) {
        k::RtlFreeUnicodeString(ptr::addr_of(&mut self.0));
    }
}

/// The whole of `file` in fresh pages, and its size; `None` for an empty file
/// and one larger than a font.
pub(crate) fn read_all(file: &File) -> Option<(VirtualRegion, u64)> {
    // FILE_STANDARD_INFORMATION: AllocationSize, EndOfFile, ...
    let (mut info, mut iosb) = ([0u64; 3], IoStatusBlock::default());
    let st = k::NtQueryInformationFile(
        file.0,
        ptr::addr_of(&mut iosb),
        ptr::addr_of(&mut info),
        24,
        info_class::FILE_STANDARD_INFORMATION,
    );
    let len = info[1];
    if st != 0 || len == 0 || len > MAX_FONT_FILE {
        return None;
    }
    let pages = VirtualRegion::commit(len).ok()?;
    let base = pages.addr();
    let mut done = 0u64;
    while done < len {
        let mut iosb = IoStatusBlock::default();
        let st = k::NtReadFile(file.0, 0, 0, 0, ptr::addr_of(&mut iosb), base + done, (len - done) as u32, 0, 0);
        if st != 0 || iosb.information == 0 {
            return None;
        }
        done += nt_types::wide(iosb.information);
    }
    Some((pages, len))
}

/// `int AddFontResourceExW(LPCWSTR name, DWORD fl, PVOID res)`: the fonts
/// of the TrueType or OpenType file (a .ttc's every face), for this
/// process; the number added, 0 when the file cannot be read or holds no
/// font. One that is not there is ERROR_FILE_NOT_FOUND (native run 51923981536,
/// against Learn's "no extended error information"). FR_NOT_ENUM keeps them
/// from EnumFontFamilies; FR_PRIVATE and a public add alike last until
/// RemoveFontResourceExW or the end of the process (D1310). `res` is not checked (Wine 11.22 the same).
#[unsafe(no_mangle)]
pub extern "system" fn AddFontResourceExW(name: Ptr, fl: u32, _res: Ptr) -> i32 {
    let Some(mut path) = NtPath::of(nt_types::wide(name)) else {
        return 0;
    };
    let Some(file) = path.open() else {
        return 0;
    };
    let Some((pages, len)) = read_all(&file) else {
        return 0;
    };
    drop(file);
    let (n, _) = call_e(op::GDI_TEXT, &[ADD_FILE, path.units_at(), path.len(), u64::from(fl), pages.addr(), len]);
    n as i32
}

/// `int AddFontResourceW(LPCWSTR name)`: AddFontResourceExW's public add,
/// which lasts as long as the process here as well.
#[unsafe(no_mangle)]
pub extern "system" fn AddFontResourceW(name: Ptr) -> i32 {
    AddFontResourceExW(name, 0, nt_types::narrow(0))
}

/// `DWORD GetGlyphIndicesW(HDC, LPCWSTR, int c, LPWORD pgi, DWORD fl)`: each
/// of the `c` units' glyph in the DC's font; GGI_MARK_NONEXISTING_GLYPHS
/// marks a missing one 0xFFFF, else it gets the default glyph. The count,
/// or GDI_ERROR.
#[unsafe(no_mangle)]
pub extern "system" fn GetGlyphIndicesW(hdc: SPtr, text: Ptr, count: i32, out: Ptr, fl: u32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let text = nt_types::wide(text);
    let out = nt_types::wide(out);
    if count < 0 {
        return GDI_ERROR;
    }
    let (v, e) = call_e(op::GDI_TEXT, &[t::GLYPH_INDICES, hdc, text, count as u64, out, u64::from(fl)]);
    if e != 0 {
        ptr::set_last_error(e);
        return GDI_ERROR;
    }
    v as u32
}

/// `DWORD GetGlyphOutlineW(HDC, UINT uChar, UINT fuFormat, LPGLYPHMETRICS,
/// DWORD cjBuffer, LPVOID pvBuffer, const MAT2 *)`: the glyph's metrics and
/// its bitmap or outline (see the host's GLYPH_OUTLINE). A NULL MAT2 is
/// GDI_ERROR, as Wine 11.22 answers; the MAT2 is read here, so a bad one
/// faults in the caller.
#[unsafe(no_mangle)]
pub extern "system" fn GetGlyphOutlineW(
    hdc: SPtr,
    ch: u32,
    format: u32,
    gm: Ptr,
    size: u32,
    buf: Ptr,
    mat: Ptr,
) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let gm = nt_types::wide(gm);
    let buf = nt_types::wide(buf);
    let mat = nt_types::wide(mat);
    if mat == 0 {
        return GDI_ERROR;
    }
    let m2 = GuestPtr::<Mat2>::new(mat).read();
    let m = [m2.m11, m2.m12, m2.m21, m2.m22].map(|f| u64::from(f.bits()));
    let (v, e) = call_e(
        op::GDI_TEXT,
        &[t::GLYPH_OUTLINE, hdc, u64::from(ch), u64::from(format), gm, u64::from(size), buf, m[0], m[1], m[2], m[3]],
    );
    if e != 0 {
        ptr::set_last_error(e);
        return GDI_ERROR;
    }
    v as u32
}

/// `GetGlyphOutlineA`: GetGlyphOutlineW for `uChar`'s character in the ANSI
/// code page, or, with GGO_GLYPH_INDEX, the same glyph index. The process's
/// code page is a single-byte one or UTF-8, so the character is the low byte
/// (inferred: Learn says only that the A form takes a character of the code
/// page; a UTF-8 lead byte is U+FFFD).
#[unsafe(no_mangle)]
pub extern "system" fn GetGlyphOutlineA(
    hdc: SPtr,
    ch: u32,
    format: u32,
    gm: Ptr,
    size: u32,
    buf: Ptr,
    mat: Ptr,
) -> u32 {
    const GGO_GLYPH_INDEX: u32 = 0x80;
    let mut unit = ch;
    if format & GGO_GLYPH_INDEX == 0 {
        let (mut byte, mut w, mut n) = (ch as u8, 0u16, 0u32);
        k::RtlMultiByteToUnicodeN(ptr::addr_of(&mut w), 2, ptr::addr_of(&mut n), ptr::addr_of(&mut byte), 1);
        unit = u32::from(w);
    }
    GetGlyphOutlineW(hdc, unit, format, gm, size, buf, mat)
}

/// `UINT GetOutlineTextMetricsW(HDC, UINT cjCopy, LPOUTLINETEXTMETRICW)`:
/// OUTLINETEXTMETRICW and its four names; the size needed with a NULL
/// buffer, else the bytes copied (a smaller buffer gets the first
/// `cjCopy`); 0 for a font without outlines or a bad DC.
#[unsafe(no_mangle)]
pub extern "system" fn GetOutlineTextMetricsW(hdc: SPtr, size: u32, out: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let out = nt_types::wide(out);
    call(op::GDI_TEXT, &[t::OUTLINE_METRICS, hdc, u64::from(size), out]) as u32
}
