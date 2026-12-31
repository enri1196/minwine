//! Private fonts and glyph data (D439): AddFontResourceExW, which reads the
//! font file through ntdll (the NT file layer resolves the guest path) and
//! hands its bytes to the host's font engine; GetGlyphIndicesW,
//! GetGlyphOutlineW (and A) and GetOutlineTextMetricsW over GDI_TEXT selectors 6
//! to 9.

use nt_types::abi::{GlyphMetrics, IoStatusBlock, Mat2, ObjectAttributes, OutlineTextMetricW, UnicodeString};
use nt_types::file::{OBJ_CASE_INSENSITIVE, access, info_class, options, share};
use nt_types::wide;
use nt_types::window::{gdi_ext::text::ADD_FILE, gdi_text as t};

use crate::bridge::{set_last, text};
use crate::dc::GDI_ERROR;
use crate::handle::*;
use crate::imports::{self as k, VirtualRegion};
use crate::ptr::GuestPtr;
use crate::types::Unread;

/// The largest font file read (the host takes no more).
const MAX_FONT_FILE: u64 = 256 << 20;

/// An open file, closed when this goes.
#[derive(Debug)]
pub(crate) struct File(pub(crate) Handle);

impl Drop for File {
    fn drop(&mut self) {
        k::NtClose(self.0);
    }
}

/// The NT path of a DOS path.
pub(crate) struct NtPath(pub(crate) UnicodeString);

impl NtPath {
    pub(crate) fn of(name: GuestPtr<u16>) -> Option<NtPath> {
        if name.is_null() {
            return None;
        }
        let mut nt = UnicodeString::default();
        let done = k::RtlDosPathNameToNtPathName_U(name, GuestPtr::of(&mut nt), GuestPtr::null(), GuestPtr::null());
        (done != 0).then_some(NtPath(nt))
    }

    pub(crate) fn at(&self) -> GuestPtr<u16> {
        GuestPtr::from(self.0.buffer)
    }

    /// In UTF-16 units.
    pub(crate) fn len(&self) -> u32 {
        u32::from(self.0.length / 2)
    }

    /// The file opened for reading; `None` sets the error.
    pub(crate) fn open(&mut self) -> Option<File> {
        let mut attrs = ObjectAttributes::new(GuestPtr::of(&mut self.0).addr(), OBJ_CASE_INSENSITIVE);
        let (mut handle, mut iosb) = (Handle::NULL, IoStatusBlock::default());
        let st = k::NtOpenFile(
            GuestPtr::of(&mut handle),
            access::FILE_GENERIC_READ,
            GuestPtr::of(&mut attrs),
            GuestPtr::of(&mut iosb),
            share::READ,
            options::FILE_SYNCHRONOUS_IO_NONALERT | options::FILE_NON_DIRECTORY_FILE,
        );
        if st != 0 {
            set_last(k::RtlNtStatusToDosError(st));
            return None;
        }
        Some(File(handle))
    }
}

impl Drop for NtPath {
    fn drop(&mut self) {
        k::RtlFreeUnicodeString(GuestPtr::of(&mut self.0));
    }
}

/// The whole of `file` in fresh pages, and its size; `None` for an empty file
/// and one larger than a font.
pub(crate) fn read_all(file: &File) -> Option<(VirtualRegion, u64)> {
    // FILE_STANDARD_INFORMATION: AllocationSize, EndOfFile, ...
    let (mut info, mut iosb) = ([0u64; 3], IoStatusBlock::default());
    let st = k::NtQueryInformationFile(
        file.0,
        GuestPtr::of(&mut iosb),
        GuestPtr::of(&mut info),
        24,
        info_class::FILE_STANDARD_INFORMATION,
    );
    let len = info[1];
    if st != 0 || len == 0 || len > MAX_FONT_FILE {
        return None;
    }
    let pages = VirtualRegion::commit(len).ok()?;
    let base = GuestPtr::<u8>::new(pages.addr());
    let mut done = 0u64;
    while done < len {
        let mut iosb = IoStatusBlock::default();
        let (to, left) = (base.add(done as usize), (len - done) as u32);
        let st = k::NtReadFile(file.0, 0, 0, 0, GuestPtr::of(&mut iosb), to, left, 0, 0);
        if st != 0 || iosb.information == 0 {
            return None;
        }
        done += wide(iosb.information);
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
pub extern "system" fn AddFontResourceExW(name: GuestPtr<u16>, fl: u32, _res: GuestPtr<Unread>) -> i32 {
    let Some(mut path) = NtPath::of(name) else { return 0 };
    let Some(file) = path.open() else { return 0 };
    let Some((pages, len)) = read_all(&file) else { return 0 };
    drop(file);
    text(ADD_FILE, (path.at(), path.len(), fl, GuestPtr::<u8>::new(pages.addr()), len)).value()
}

/// `int AddFontResourceW(LPCWSTR name)`: AddFontResourceExW's public add,
/// which lasts as long as the process here as well.
#[unsafe(no_mangle)]
pub extern "system" fn AddFontResourceW(name: GuestPtr<u16>) -> i32 {
    AddFontResourceExW(name, 0, GuestPtr::null())
}

/// `DWORD GetGlyphIndicesW(HDC, LPCWSTR, int c, LPWORD pgi, DWORD fl)`: each
/// of the `c` units' glyph in the DC's font; GGI_MARK_NONEXISTING_GLYPHS
/// marks a missing one 0xFFFF, else it gets the default glyph. The count,
/// or GDI_ERROR.
#[unsafe(no_mangle)]
pub extern "system" fn GetGlyphIndicesW(
    hdc: HDc,
    string: GuestPtr<u16>,
    count: i32,
    out: GuestPtr<u16>,
    fl: u32,
) -> u32 {
    // Neither has an error (run C51).
    if count < 0 || out.is_null() && count > 0 {
        return GDI_ERROR;
    }
    text(t::GLYPH_INDICES, (hdc, string, count, out, fl)).told_or(GDI_ERROR)
}

/// `DWORD GetGlyphOutlineW(HDC, UINT uChar, UINT fuFormat, LPGLYPHMETRICS,
/// DWORD cjBuffer, LPVOID pvBuffer, const MAT2 *)`: the glyph's metrics and
/// its bitmap or outline (see the host's GLYPH_OUTLINE). A NULL MAT2 is
/// GDI_ERROR, as Wine 11.22 answers; the MAT2 is read here, so a bad one
/// faults in the caller.
#[unsafe(no_mangle)]
pub extern "system" fn GetGlyphOutlineW(
    hdc: HDc,
    ch: u32,
    format: u32,
    gm: GuestPtr<GlyphMetrics>,
    size: u32,
    buf: GuestPtr<u8>,
    mat: GuestPtr<Mat2>,
) -> u32 {
    if mat.is_null() {
        return GDI_ERROR;
    }
    let m = mat.read();
    let args = (hdc, ch, format, gm, size, buf, m.m11.bits(), m.m12.bits(), m.m21.bits(), m.m22.bits());
    text(t::GLYPH_OUTLINE, args).told_or(GDI_ERROR)
}

/// `GetGlyphOutlineA`: GetGlyphOutlineW for `uChar`'s character in the ANSI
/// code page, or, with GGO_GLYPH_INDEX, the same glyph index. The process's
/// code page is a single-byte one or UTF-8, so the character is the low byte
/// (inferred: Learn says only that the A form takes a character of the code
/// page; a UTF-8 lead byte is U+FFFD).
#[unsafe(no_mangle)]
pub extern "system" fn GetGlyphOutlineA(
    hdc: HDc,
    ch: u32,
    format: u32,
    gm: GuestPtr<GlyphMetrics>,
    size: u32,
    buf: GuestPtr<u8>,
    mat: GuestPtr<Mat2>,
) -> u32 {
    const GGO_GLYPH_INDEX: u32 = 0x80;
    let unit = if format & GGO_GLYPH_INDEX == 0 { u32::from(crate::text::unit_of(ch as u8)) } else { ch };
    GetGlyphOutlineW(hdc, unit, format, gm, size, buf, mat)
}

/// `UINT GetOutlineTextMetricsW(HDC, UINT cjCopy, LPOUTLINETEXTMETRICW)`:
/// OUTLINETEXTMETRICW and its four names; the size needed with a NULL
/// buffer, else the bytes copied (a smaller buffer gets the first
/// `cjCopy`); 0 for a font without outlines or a bad DC.
#[unsafe(no_mangle)]
pub extern "system" fn GetOutlineTextMetricsW(hdc: HDc, size: u32, out: GuestPtr<OutlineTextMetricW>) -> u32 {
    text(t::OUTLINE_METRICS, (hdc, size, out)).told()
}
