//! Code pages (D48, D314, D368): the ANSI page is 1252, or UTF-8 when the manifest says so;
//! the OEM page is 437. US-ASCII (20127) is the fourth that is here. Every other is no valid
//! page. Characters that a page lacks become its default one; Windows takes the most alike
//! (its best-fit tables, which minwine lacks).

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{CpInfo, CpInfoExA, CpInfoExW};
use rtl::{cp437, cp1252, utf8};

use crate::ansi;
use crate::answer::*;
use crate::nls::{INVALID_FLAGS, NO_UNICODE_TRANSLATION, room, size, upto_nul};
use crate::ptr::{GuestPtr, Pod};
use crate::text::touch_out;

/// The number of a code page, or `CP_ACP`, `CP_OEMCP` or `CP_THREAD_ACP`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct CodePage(pub u32);

impl CodePage {
    const ACP: CodePage = CodePage(0);

    fn table(self) -> R<Table> {
        match self.0 {
            // CP_ACP, CP_THREAD_ACP
            0 | 3 => Ok(if ansi::utf8() { Table::Utf8 } else { Table::Ansi }),
            // CP_OEMCP
            1 => Ok(Table::Oem),
            _ => self.is_one().ok_or(Win32::INVALID_PARAMETER),
        }
    }

    /// The table of a page that is named by its own number.
    fn is_one(self) -> Option<Table> {
        [Table::Ansi, Table::Oem, Table::Ascii, Table::Utf8].into_iter().find(|table| table.page() == self)
    }
}

/// The pages that are here.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Table {
    Ansi,
    Oem,
    Ascii,
    Utf8,
}

impl Table {
    fn page(self) -> CodePage {
        CodePage(match self {
            Table::Ansi => 1252,
            Table::Oem => 437,
            Table::Ascii => 20127,
            Table::Utf8 => 65001,
        })
    }

    /// The name Windows gives it.
    fn name(self) -> &'static str {
        match self {
            Table::Ansi => "1252  (ANSI - Latin I)",
            Table::Oem => "437   (OEM - United States)",
            Table::Ascii => "20127 (US-ASCII)",
            Table::Utf8 => "65001 (UTF-8)",
        }
    }

    /// No page here has lead bytes, and `?` is the default character of all.
    fn info(self) -> CpInfo {
        let max_char_size = if self == Table::Utf8 { 4 } else { 1 };
        CpInfo { max_char_size, default_char: [b'?', 0], lead_byte: [0; 12], _pad0: 0 }
    }

    /// The default character as UTF-16.
    fn default_unit(self) -> u16 {
        if self == Table::Utf8 { 0xFFFD } else { u16::from(b'?') }
    }

    /// The unit for `byte`, in a page of single bytes. `glyphs`: the control codes of page 437
    /// as the signs they show (D664).
    fn unit(self, byte: u8, glyphs: bool) -> u16 {
        match self {
            Table::Ascii => u16::from(byte & 0x7F),
            Table::Oem if glyphs => cp437::to_glyph(byte),
            Table::Oem => cp437::to_unicode(byte),
            Table::Ansi | Table::Utf8 => cp1252::to_unicode(byte),
        }
    }

    /// The byte for `unit`, in a page of single bytes.
    fn byte(self, unit: u16) -> Option<u8> {
        match self {
            Table::Ascii => u8::try_from(unit).ok().filter(u8::is_ascii),
            Table::Oem => cp437::from_unicode(unit),
            Table::Ansi | Table::Utf8 => cp1252::from_unicode(unit),
        }
    }
}

/// `UINT GetACP(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetACP() -> CodePage {
    CodePage(ansi::acp())
}

/// `UINT GetOEMCP(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetOEMCP() -> CodePage {
    Table::Oem.page()
}

/// `BOOL IsValidCodePage(UINT CodePage)`: the ones we convert. The last error stays (run B36).
#[unsafe(no_mangle)]
pub extern "system" fn IsValidCodePage(page: CodePage) -> u32 {
    page.is_one().is_some().into()
}

/// `BOOL IsDBCSLeadByteEx(UINT CodePage, BYTE TestChar)`
#[unsafe(no_mangle)]
pub extern "system" fn IsDBCSLeadByteEx(page: CodePage, byte: u8) -> u32 {
    or(crt::classification::dbcs_lead_byte(page.0, byte).map(u32::from).ok_or(Win32::INVALID_PARAMETER), 0)
}

/// `BOOL IsDBCSLeadByte(BYTE TestChar)` (D738): `IsDBCSLeadByteEx` for
/// `CP_ACP` (Learn: "the system default Windows ANSI code page"). The ANSI
/// pages minwine has are single-byte (or UTF-8), so it is FALSE for every
/// byte, with the last error unchanged.
#[unsafe(no_mangle)]
pub extern "system" fn IsDBCSLeadByte(byte: u8) -> u32 {
    IsDBCSLeadByteEx(CodePage::ACP, byte)
}

// ------------------------------------------------------------ conversions

const MB_ERR_INVALID_CHARS: u32 = 0x8;
/// Code page 437 only (M9 Task 40, D664 item 4).
const MB_USEGLYPHCHARS: u32 = 0x4;
/// `MB_PRECOMPOSED` and `MB_COMPOSITE`, whose texts are the same here.
const MB_FORMS: u32 = 0x1 | 0x2;
const MB_FLAGS: u32 = MB_FORMS | MB_USEGLYPHCHARS | MB_ERR_INVALID_CHARS;

const WC_ERR_INVALID_CHARS: u32 = 0x80;
/// `WC_COMPOSITECHECK` and `WC_NO_BEST_FIT_CHARS`.
const WC_FLAGS: u32 = WC_COMPOSITECHECK | 0x400;
const WC_COMPOSITECHECK: u32 = 0x200;
/// `WC_DISCARDNS`, `WC_SEPCHARS` and `WC_DEFAULTCHAR`, which say how `WC_COMPOSITECHECK`
/// works: the pages of single bytes take them with it only, UTF-8 always (runs B34 and B37).
const WC_COMPOSITES: u32 = 0x10 | 0x20 | 0x40;

/// The answer of a conversion that makes `n` characters, of which those that fit in `room`
/// have been written (run B34): none is room for all. That one of the text was invalid is an
/// error with `strict`, but the text is there.
fn converted(n: usize, room: usize, invalid: bool, strict: bool) -> R<i32> {
    if room != 0 && n > room {
        Err(Win32::INSUFFICIENT_BUFFER)
    } else if invalid && strict {
        Err(NO_UNICODE_TRANSLATION)
    } else {
        size(n)
    }
}

/// `int MultiByteToWideChar(UINT CodePage, DWORD dwFlags, LPCCH lpMultiByteStr,
/// int cbMultiByte, LPWSTR lpWideCharStr, int cchWideChar)`
#[unsafe(no_mangle)]
pub extern "system" fn MultiByteToWideChar(
    page: CodePage,
    flags: u32,
    from: GuestPtr<u8>,
    n: i32,
    to: GuestPtr<u16>,
    count: i32,
) -> i32 {
    let convert = || {
        let table = page.table()?;
        // One place for both is no error without room (run B36).
        if n == 0 || count != 0 && from.addr() == to.addr() {
            return Err(Win32::INVALID_PARAMETER);
        }
        let (from, to) = (given(from)?, room(to, count)?);
        // UTF-8 takes both forms at once (run B37).
        if flags & !MB_FLAGS != 0 || flags & MB_FORMS == MB_FORMS && table != Table::Utf8 {
            return Err(INVALID_FLAGS);
        }
        let from = upto_nul(from, n);
        // The program's bytes are read one at a time: no Rust reference covers them while
        // `to`, which may overlap them, is written (D683).
        let give = |i: usize, u: u16| {
            if i < to.len() {
                to.ptr().add(i).write(u);
            }
        };
        if table == Table::Utf8 {
            let all = utf8::to_utf16(from.iter(), None, give);
            let invalid = all.status == NtStatus::SOME_NOT_MAPPED;
            return converted(all.units, to.len(), invalid, flags & MB_ERR_INVALID_CHARS != 0);
        }
        let glyphs = flags & MB_USEGLYPHCHARS != 0;
        from.iter().take(to.len()).enumerate().for_each(|(i, b)| give(i, table.unit(b, glyphs)));
        converted(from.len(), to.len(), false, false)
    };
    or(convert(), 0)
}

/// `int WideCharToMultiByte(UINT CodePage, DWORD dwFlags, LPCWCH lpWideCharStr,
/// int cchWideChar, LPSTR lpMultiByteStr, int cbMultiByte, LPCCH lpDefaultChar,
/// LPBOOL lpUsedDefaultChar)`: UTF-8 has a default character of its own. It does not look at
/// the program's, and says whether it used it when all of the text is there (run B36; that it
/// says so too where that is an error is inferred).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn WideCharToMultiByte(
    page: CodePage,
    flags: u32,
    from: GuestPtr<u16>,
    n: i32,
    to: GuestPtr<u8>,
    count: i32,
    default: GuestPtr<u8>,
    used_default: GuestPtr<u32>,
) -> i32 {
    let convert = || {
        let table = page.table()?;
        // One place for both is no error without room (run B36).
        if n == 0 || count != 0 && from.addr() == to.addr() {
            return Err(Win32::INVALID_PARAMETER);
        }
        let (from, to) = (given(from)?, room(to, count)?);
        let more = match table {
            Table::Utf8 => WC_COMPOSITES | WC_ERR_INVALID_CHARS,
            _ if flags & WC_COMPOSITECHECK != 0 => WC_COMPOSITES,
            _ => 0,
        };
        if flags & !(WC_FLAGS | more) != 0 {
            return Err(INVALID_FLAGS);
        }
        let from = upto_nul(from, n);
        let give = |i: usize, b: u8| {
            if i < to.len() {
                to.ptr().add(i).write(b);
            }
        };
        if table == Table::Utf8 {
            let mut start = utf8::to_utf8(from.iter(), (!to.is_empty()).then_some(to.len()), give);
            if start.status == NtStatus::BUFFER_TOO_SMALL {
                // No character is cut in two.
                start.units = usize::MAX;
            }
            let invalid = start.status == NtStatus::SOME_NOT_MAPPED;
            if !used_default.is_null() && start.units != usize::MAX {
                used_default.write(invalid.into());
            }
            return converted(start.units, to.len(), invalid, flags & WC_ERR_INVALID_CHARS != 0);
        }
        // Both fault before anything is written (run B34).
        let instead = if default.is_null() { cp1252::DEFAULT_CHAR } else { default.read_once() };
        touch_out(used_default);
        // Without room the text is looked at only for whether each character is there.
        let looked_at = if !to.is_empty() {
            to.len()
        } else if used_default.is_null() {
            0
        } else {
            from.len()
        };
        let mut used = false;
        for (i, u) in from.iter().take(looked_at).enumerate() {
            let byte = table.byte(u);
            used |= byte.is_none();
            give(i, byte.unwrap_or(instead));
        }
        if !used_default.is_null() {
            used_default.write(u32::from(used));
        }
        converted(from.len(), to.len(), false, false)
    };
    or(convert(), 0)
}

// ------------------------------------------------------------ what a page is

/// `BOOL GetCPInfo(UINT CodePage, LPCPINFO lpCPInfo)`: the two bytes behind the last member
/// stay (run B37).
#[unsafe(no_mangle)]
pub extern "system" fn GetCPInfo(page: CodePage, info: GuestPtr<CpInfo>) -> u32 {
    boolean(given(info).and_then(|info| {
        let known = page.table()?.info();
        field!(info, CpInfo.max_char_size).write(known.max_char_size);
        field!(info, CpInfo.default_char).write(known.default_char);
        field!(info, CpInfo.lead_byte).write(known.lead_byte);
        Ok(())
    }))
}

/// The table that `GetCPInfoEx*` is asked about. UTF-8 takes any flags (run B37).
fn asked<T>(page: CodePage, flags: u32, info: GuestPtr<T>) -> R<Table> {
    given(info)?;
    let table = page.table()?;
    if flags == 0 || table == Table::Utf8 { Ok(table) } else { Err(INVALID_FLAGS) }
}

/// `BOOL GetCPInfoExW(UINT CodePage, DWORD dwFlags, LPCPINFOEXW lpCPInfoEx)`: behind the
/// name nothing is written (runs B34 and B36).
#[unsafe(no_mangle)]
pub extern "system" fn GetCPInfoExW(page: CodePage, flags: u32, info: GuestPtr<CpInfoExW>) -> u32 {
    boolean(asked(page, flags, info).map(|table| {
        let head = table.info();
        field!(info, CpInfoExW.max_char_size).write(head.max_char_size);
        field!(info, CpInfoExW.default_char).write(head.default_char);
        field!(info, CpInfoExW.lead_byte).write(head.lead_byte);
        field!(info, CpInfoExW.unicode_default_char).write(table.default_unit());
        field!(info, CpInfoExW.code_page).write(table.page().0);
        put_name(table, field!(info, CpInfoExW.code_page_name).cast::<u16>());
    }))
}

/// `BOOL GetCPInfoExA(UINT CodePage, DWORD dwFlags, LPCPINFOEXA lpCPInfoEx)`: as
/// [`GetCPInfoExW`].
#[unsafe(no_mangle)]
pub extern "system" fn GetCPInfoExA(page: CodePage, flags: u32, info: GuestPtr<CpInfoExA>) -> u32 {
    boolean(asked(page, flags, info).map(|table| {
        let head = table.info();
        field!(info, CpInfoExA.max_char_size).write(head.max_char_size);
        field!(info, CpInfoExA.default_char).write(head.default_char);
        field!(info, CpInfoExA.lead_byte).write(head.lead_byte);
        field!(info, CpInfoExA.unicode_default_char).write(table.default_unit());
        field!(info, CpInfoExA.code_page).write(table.page().0);
        put_name(table, field!(info, CpInfoExA.code_page_name).cast::<u8>());
    }))
}

/// The name of `table`, which is of ASCII and shorter than any structure's room, and its NUL.
fn put_name<T: Pod + From<u8>>(table: Table, to: GuestPtr<T>) {
    for (i, b) in table.name().bytes().chain([0]).enumerate() {
        to.add(i).write(b.into());
    }
}
