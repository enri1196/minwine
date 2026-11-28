//! Private fonts and glyph data (D439): AddFontResourceExW, which reads the
//! font file through ntdll (the NT file layer resolves the guest path) and
//! hands its bytes to the host's font engine; GetGlyphIndicesW,
//! GetGlyphOutlineW and GetOutlineTextMetricsW over GDI_TEXT selectors 6
//! to 9.

use crate::imports as k;
use crate::{call, call_e, ptr};
use nt_types::file::{OBJ_CASE_INSENSITIVE, access, info_class, options, share};
use nt_types::layout::object_attributes as oa;
use nt_types::window::{self as op, gdi_text as t};

const GDI_ERROR: u32 = 0xFFFF_FFFF;
const CURRENT_PROCESS: u64 = u64::MAX;
const MEM_COMMIT_RESERVE: u32 = 0x3000;
const MEM_RELEASE: u32 = 0x8000;
const PAGE_READWRITE: u32 = 4;
/// The largest font file read (the host takes no more).
const MAX_FONT_FILE: u64 = 256 << 20;

/// Pages of the process, released when dropped.
struct Pages(u64);

impl Drop for Pages {
    fn drop(&mut self) {
        let (mut base, mut size) = (self.0, 0u64);
        k::NtFreeVirtualMemory(CURRENT_PROCESS, ptr::addr_of(&mut base), ptr::addr_of(&mut size), MEM_RELEASE);
    }
}

/// An open file handle, closed when dropped.
struct File(u64);

impl Drop for File {
    fn drop(&mut self) {
        k::NtClose(self.0);
    }
}

/// The DOS path `name` opened for reading through its NT path.
fn open(name: u64) -> Option<File> {
    let mut nt = [0u64; 2];
    if k::RtlDosPathNameToNtPathName_U(name, ptr::addr_of(&mut nt), 0, 0) == 0 {
        return None;
    }
    let mut attrs = [0u8; oa::SIZE];
    attrs[oa::LENGTH..oa::LENGTH + 4].copy_from_slice(&(oa::SIZE as u32).to_le_bytes());
    attrs[oa::OBJECT_NAME..oa::OBJECT_NAME + 8].copy_from_slice(&ptr::addr_of(&mut nt).to_le_bytes());
    attrs[oa::ATTRIBUTES..oa::ATTRIBUTES + 4].copy_from_slice(&OBJ_CASE_INSENSITIVE.to_le_bytes());
    let (mut handle, mut iosb) = (0u64, [0u64; 2]);
    let st = k::NtOpenFile(
        ptr::addr_of(&mut handle),
        access::FILE_GENERIC_READ,
        ptr::addr_of(&mut attrs),
        ptr::addr_of(&mut iosb),
        share::READ,
        options::FILE_SYNCHRONOUS_IO_NONALERT | options::FILE_NON_DIRECTORY_FILE,
    );
    k::RtlFreeUnicodeString(ptr::addr_of(&mut nt));
    (st == 0).then_some(File(handle))
}

/// The whole of `file` in fresh pages, and its size.
fn read_all(file: &File) -> Option<(Pages, u64)> {
    // FILE_STANDARD_INFORMATION: AllocationSize, EndOfFile, ...
    let (mut info, mut iosb) = ([0u64; 3], [0u64; 2]);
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
    let (mut base, mut size) = (0u64, len);
    let st = k::NtAllocateVirtualMemory(
        CURRENT_PROCESS,
        ptr::addr_of(&mut base),
        0,
        ptr::addr_of(&mut size),
        MEM_COMMIT_RESERVE,
        PAGE_READWRITE,
    );
    if st != 0 {
        return None;
    }
    let pages = Pages(base);
    let mut done = 0u64;
    while done < len {
        let mut iosb = [0u64; 2];
        let st = k::NtReadFile(file.0, 0, 0, 0, ptr::addr_of(&mut iosb), base + done, (len - done) as u32, 0, 0);
        if st != 0 || iosb[1] == 0 {
            return None;
        }
        done += iosb[1];
    }
    Some((pages, len))
}

/// `int AddFontResourceExW(LPCWSTR name, DWORD fl, PVOID res)`: the fonts
/// of the TrueType or OpenType file (a .ttc's every face), for this
/// process; the number added, 0 when the file cannot be read or holds no
/// font (no extended error, as Learn documents). FR_NOT_ENUM keeps them
/// from EnumFontFamilies; FR_PRIVATE and a public add alike last as long
/// as the process. `res` is not checked (Wine 11.22 the same).
#[unsafe(no_mangle)]
pub extern "system" fn AddFontResourceExW(name: u64, fl: u32, _res: u64) -> i32 {
    if name == 0 {
        return 0;
    }
    let Some(file) = open(name) else {
        return 0;
    };
    let Some((pages, len)) = read_all(&file) else {
        return 0;
    };
    drop(file);
    let (n, _) = call_e(op::GDI_TEXT, &[t::ADD_FONT, pages.0, len, u64::from(fl)]);
    n as i32
}

/// `DWORD GetGlyphIndicesW(HDC, LPCWSTR, int c, LPWORD pgi, DWORD fl)`: each
/// of the `c` units' glyph in the DC's font; GGI_MARK_NONEXISTING_GLYPHS
/// marks a missing one 0xFFFF, else it gets the default glyph. The count,
/// or GDI_ERROR.
#[unsafe(no_mangle)]
pub extern "system" fn GetGlyphIndicesW(hdc: u64, text: u64, count: i32, out: u64, fl: u32) -> u32 {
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
pub extern "system" fn GetGlyphOutlineW(hdc: u64, ch: u32, format: u32, gm: u64, size: u32, buf: u64, mat: u64) -> u32 {
    if mat == 0 {
        return GDI_ERROR;
    }
    let m: [u64; 4] = core::array::from_fn(|i| u64::from(ptr::read_u32(mat + 4 * i as u64)));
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

/// `UINT GetOutlineTextMetricsW(HDC, UINT cjCopy, LPOUTLINETEXTMETRICW)`:
/// OUTLINETEXTMETRICW and its four names; the size needed with a NULL
/// buffer, else the bytes copied (a smaller buffer gets the first
/// `cjCopy`); 0 for a font without outlines or a bad DC.
#[unsafe(no_mangle)]
pub extern "system" fn GetOutlineTextMetricsW(hdc: u64, size: u32, out: u64) -> u32 {
    call(op::GDI_TEXT, &[t::OUTLINE_METRICS, hdc, u64::from(size), out]) as u32
}
