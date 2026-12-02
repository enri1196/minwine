//! MUI files and indirect strings (M9 Task 41 slice 3, D667 items 1 and 6,
//! D668 item 3), as native run r2 of `m9_mui_probe` shows them on
//! 10.0.26100: `GetFileMUIPath`, `GetFileMUIInfo` (kernel32 has entries
//! that run these), `SHLoadIndirectString` (shlwapi's ordinal 487 runs it)
//! and `RegLoadMUIStringA/W` (advapi32's run them). The rules are
//! `rtl::mui`'s; files are read raw (`pe::resource_file`, D181), never
//! loaded.
//!
//! An indirect string's file is mapped as an image section, read-only, for
//! the string lookup, and unmapped after: no code of it runs and it is not
//! in the loader's lists (Windows reads it as a data file; minwine's
//! `LoadLibraryEx` data-file flags are Task 46's, D445). Its satellites are
//! therefore not searched: an LN file's MUI strings are not found.

use rtl::mui::{self, Config, InfoFile, PathSource, Write};
use rtl::uilang::{self, Form};
use shell::indirect::{self, Indirect};

use crate::base::{self, Block, err};
use crate::file_version::{read_whole, resource_file};
use crate::imports;
use guest_common::ptr::{self, addr_of, read_u16, read_u32, read_u64, write_u16, write_u32, write_u64};

const NO_MORE_FILES: u32 = 18;
const INVALID_DATA: u32 = 13;
const NOT_FOUND: u32 = 1168;
const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;

/// A NUL-terminated guest string's units, copied into `buf` (`None` when
/// longer).
fn units(s: u64, buf: &mut [u16]) -> Option<usize> {
    for (i, slot) in buf.iter_mut().enumerate() {
        let u = read_u16(s + 2 * i as u64);
        if u == 0 {
            return Some(i);
        }
        *slot = u;
    }
    None
}

/// Is there a file (not a directory) at the NUL-terminated `path`?
fn file_exists(path: &mut [u16]) -> bool {
    let a = crate::fileops::GetFileAttributesW(addr_of(&mut path[0]));
    a != INVALID_FILE_ATTRIBUTES && a & FILE_ATTRIBUTE_DIRECTORY == 0
}

/// The languages of a list `RtlGet*PreferredUILanguages` writes in the ID
/// form.
fn id_list(get: impl FnOnce(u64, u64, u64) -> u32) -> uilang::Ids {
    let mut buf = [0u16; uilang::MULTI_MAX];
    let (mut num, mut len) = (0u32, buf.len() as u32);
    let mut out = uilang::Ids::new();
    if get(addr_of(&mut num), addr_of(&mut buf), addr_of(&mut len)) != 0 {
        return out;
    }
    for item in buf[..(len as usize).min(buf.len())].split(|&u| u == 0) {
        if item.is_empty() {
            break;
        }
        if let Some(id) = uilang::parse_one(item, Form::Id) {
            out.push(id);
        }
    }
    out
}

/// The languages GetFileMUIPath tries for `source`, into `out`; their
/// count. Every language of the table, in its order, for
/// `PathSource::All`.
fn path_languages(source: PathSource, out: &mut [u16; 128]) -> usize {
    let list = match source {
        PathSource::Preferred => {
            id_list(|n, b, l| imports::RtlGetThreadPreferredUILanguages(mui::MUI_LANGUAGE_ID, n, b, l))
        }
        PathSource::Installed => {
            id_list(|n, b, l| imports::RtlGetSystemPreferredUILanguages(mui::MUI_LANGUAGE_ID, 0, n, b, l))
        }
        PathSource::All => {
            let n = uilang::TABLE.len().min(out.len());
            for (slot, l) in out.iter_mut().zip(uilang::TABLE) {
                *slot = l.id;
            }
            return n;
        }
        PathSource::Nothing => uilang::Ids::new(),
    };
    out[..list.len()].copy_from_slice(list.as_slice());
    list.len()
}

/// The `RT_MUI` configuration of the file whose bytes are `file`.
fn config_of(file: &[u8]) -> Option<Config<'_>> {
    Config::parse(resource_file::named_resource(file, "MUI", 1).ok()??)
}

/// `BOOL GetFileMUIPath(DWORD dwFlags, PCWSTR pcwszFilePath, PWSTR
/// pwszLanguage, PULONG pcchLanguage, PWSTR pwszFileMUIPath, PULONG
/// pcchFileMUIPath, PULONGLONG pululEnumerator)`: the next satellite of an
/// LN file (r2 `muipath-*`, `satellite-*-muipath-*`). The languages are
/// `rtl::mui::path_source`'s; for each in turn from the enumerator, the
/// satellite `<directory>\<language>\<file>.mui` is the first that exists.
/// Both language forms in the flags are 87, nothing written; a file that
/// cannot be read or has no LN configuration, and the end of the
/// languages, are 18 (`ERROR_NO_MORE_FILES`) with only the enumerator
/// written. A found satellite writes its language (as four hex digits with
/// `MUI_LANGUAGE_ID`, else its name) and its path, leaving both counts
/// alone; a path buffer that is missing or too small gets its size in
/// `*pcchFileMUIPath` instead, and the call still succeeds (r1
/// `muipath-kernelbase-sizeq`, `-short`). A language buffer too small is
/// 122, a minwine choice r2 does not exercise.
#[unsafe(no_mangle)]
pub extern "system" fn GetFileMUIPath(
    flags: u32,
    path: u64,
    lang: u64,
    lcch: u64,
    out: u64,
    pcch: u64,
    en: u64,
) -> u32 {
    if mui::path_flags_invalid(flags) || path == 0 || pcch == 0 || en == 0 || (lang != 0 && lcch == 0) {
        return base::fail(err::INVALID_PARAMETER);
    }
    let start = mui::enumerator::start(read_u64(en));
    let mut name = [0u16; 520];
    let Some(n) = units(path, &mut name) else {
        write_u64(en, mui::enumerator::next(start));
        return base::fail(NO_MORE_FILES);
    };
    let ln =
        read_whole(path, 0).is_some_and(|(b, len)| config_of(ptr::bytes(b.0, len as usize)).is_some_and(|c| c.is_ln()));
    let mut langs = [0u16; 128];
    let count = if ln { path_languages(mui::path_source(flags), &mut langs) } else { 0 };
    let mut sat = [0u16; 600];
    for (i, &id) in langs[..count].iter().enumerate().skip(start) {
        let Some(l) = uilang::by_id(id) else { continue };
        let Some(k) = mui::satellite_path(&name[..n], l.name, &mut sat[..599]) else { continue };
        sat[k] = 0;
        if !file_exists(&mut sat) {
            continue;
        }
        if lang != 0 {
            let mut one = [0u16; 16];
            let form = if flags & mui::MUI_LANGUAGE_ID != 0 { Form::Id } else { Form::Name };
            let m = uilang::write_one(id, form, &mut one);
            if read_u32(lcch) < m as u32 + 1 {
                return base::fail(err::INSUFFICIENT_BUFFER);
            }
            for (j, &u) in one[..m].iter().enumerate() {
                write_u16(lang + 2 * j as u64, u);
            }
            write_u16(lang + 2 * m as u64, 0);
        }
        if out == 0 || read_u32(pcch) < k as u32 + 1 {
            write_u32(pcch, k as u32 + 1);
        } else {
            ptr::copy(out, addr_of(&mut sat[0]), 2 * k as u64);
            write_u16(out + 2 * k as u64, 0);
        }
        write_u64(en, mui::enumerator::next(i + 1));
        base::set_error(err::SUCCESS);
        return 1;
    }
    write_u64(en, mui::enumerator::next(count.max(start)));
    base::fail(NO_MORE_FILES)
}

/// `BOOL GetFileMUIInfo(DWORD dwFlags, PCWSTR pcwszFilePath, PFILEMUIINFO
/// pFileMUIInfo, DWORD *pcbFileMUIInfo)`: `rtl::mui::file_info`'s answer
/// for the file read raw (r2 `muiinfo-*`, `satellite-*-muiinfo-*`). A file
/// that cannot be read gives its error (2 for a missing one) and a size of
/// 0; one that is not PE counts as a file without resources.
#[unsafe(no_mangle)]
pub extern "system" fn GetFileMUIInfo(flags: u32, path: u64, info: u64, pcb: u64) -> u32 {
    if pcb == 0 || path == 0 {
        return base::fail(err::INVALID_PARAMETER);
    }
    let Some((file, len)) = read_whole(path, 0) else {
        let e = ptr::last_error();
        write_u32(pcb, 0);
        return base::fail(e);
    };
    let bytes = ptr::bytes(file.0, len as usize);
    let what = match config_of(bytes) {
        Some(c) => InfoFile::Mui(c),
        None => InfoFile::Plain { resources: resource_file::has_resources(bytes).unwrap_or(false) },
    };
    let cap = if info == 0 { 0 } else { read_u32(pcb) };
    let r = mui::file_info(what, flags, info != 0, cap);
    for w in r.writes() {
        match w {
            Write::U32(at, v) => write_u32(info + u64::from(at), v),
            Write::Bytes(at, d) => {
                for (i, &b) in d.iter().enumerate() {
                    ptr::write_u8(info + u64::from(at) + i as u64, b);
                }
            }
        }
    }
    write_u32(pcb, r.size);
    match r.result {
        Ok(()) => {
            base::set_error(err::SUCCESS);
            1
        }
        Err(e) => base::fail(e),
    }
}

// ------------------------------------------------------------ indirect strings

const SEC_IMAGE: u32 = 0x0100_0000;
const PAGE_READONLY: u32 = 0x2;
const SECTION_MAP_READ: u32 = 0x4;
const SECTION_QUERY: u32 = 0x1;

/// An image mapped for its resources, unmapped on drop.
struct ImageView(u64);

impl ImageView {
    /// Map the file at the NUL-terminated `path` as an image section,
    /// read-only; the Win32 error on failure.
    fn map(path: u64) -> Result<ImageView, u32> {
        let file = match base::open_dos(path, nt_types::file::access::FILE_GENERIC_READ, 0) {
            Ok(h) => h,
            Err(s) => return Err(rtl::error::dos_error(s)),
        };
        let mut section = 0u64;
        let s = imports::NtCreateSection(
            addr_of(&mut section),
            SECTION_QUERY | SECTION_MAP_READ,
            0,
            0,
            PAGE_READONLY,
            SEC_IMAGE,
            file,
        );
        base::close(file);
        if s != 0 {
            return Err(rtl::error::dos_error(s));
        }
        let (mut view, mut size) = (0u64, 0u64);
        let s = imports::NtMapViewOfSection(
            section,
            base::CURRENT_PROCESS,
            addr_of(&mut view),
            0,
            0,
            0,
            addr_of(&mut size),
            2,
            0,
            PAGE_READONLY,
        );
        base::close(section);
        // An image mapped away from its base is still read by RVA.
        if s != 0 && s != 0x4000_0003 {
            return Err(rtl::error::dos_error(s));
        }
        Ok(ImageView(view))
    }
}

impl Drop for ImageView {
    fn drop(&mut self) {
        imports::NtUnmapViewOfSection(base::CURRENT_PROCESS, self.0);
    }
}

/// The string of an indirect reference: the file (`units[file]`, its
/// environment variables expanded; with `dir` prepended when relative, or
/// with `search` looked up as a module), string `id` in the neutral
/// order. `f` gets its units and count; the error is a Win32 one.
fn load_indirect<R>(
    text: &[u16],
    file: (usize, usize),
    id: u32,
    dir: u64,
    search: bool,
    f: impl FnOnce(u64, u32) -> R,
) -> Result<R, u32> {
    if file.0 >= file.1 {
        return Err(err::FILE_NOT_FOUND);
    }
    let mut raw = [0u16; 1024];
    let mut n = 0;
    if dir != 0 && !(file.1 - file.0 >= 2 && text[file.0 + 1] == u16::from(b':') || text[file.0] == u16::from(b'\\')) {
        n = units(dir, &mut raw[..900]).ok_or(err::FILENAME_EXCED_RANGE)?;
        if n > 0 && raw[n - 1] != u16::from(b'\\') {
            raw[n] = u16::from(b'\\');
            n += 1;
        }
    }
    let part = &text[file.0..file.1];
    if n + part.len() >= raw.len() {
        return Err(err::FILENAME_EXCED_RANGE);
    }
    raw[n..n + part.len()].copy_from_slice(part);
    raw[n + part.len()] = 0;
    let mut path = [0u16; 1024];
    let k = crate::env::ExpandEnvironmentStringsW(addr_of(&mut raw[0]), addr_of(&mut path[0]), path.len() as u32);
    if k == 0 || k as usize > path.len() {
        return Err(err::FILENAME_EXCED_RANGE);
    }
    let mut found = [0u16; 1024];
    let relative = !path.iter().take_while(|&&u| u != 0).any(|&u| u == u16::from(b'\\') || u == u16::from(b':'));
    let at = if search && relative {
        let m = crate::fileops::SearchPathW(0, addr_of(&mut path[0]), 0, found.len() as u32, addr_of(&mut found[0]), 0);
        if m == 0 || m as usize >= found.len() { addr_of(&mut path[0]) } else { addr_of(&mut found[0]) }
    } else {
        addr_of(&mut path[0])
    };
    let view = ImageView::map(at)?;
    let Some((s, len)) = crate::resource::string_of(view.0, id, 0) else { return Err(ptr::last_error()) };
    Ok(f(s, len))
}

/// `HRESULT SHLoadIndirectString(PCWSTR pszSource, PWSTR pszOutBuf, UINT
/// cchOutBuf, void **ppvReserved)` (r2 `indirect-sh-*`): a string not
/// starting with `@` is copied, cut to the buffer; `@file,-id[;comment]`
/// loads string `id` of the file, found as a module is, and fails with
/// `E_FAIL` when the string is missing, empty or longer than the buffer
/// holds (`gen-1-cch4`); a positive ID, and any other `@` form, are
/// `E_FAIL`; a package reference is `HRESULT_FROM_WIN32(ERROR_NOT_FOUND)`.
/// Every `E_FAIL` empties the buffer, except for a buffer of 0 units, which
/// is not written (`cch0`).
#[unsafe(no_mangle)]
pub extern "system" fn SHLoadIndirectString(src: u64, out: u64, cch: u32, _reserved: u64) -> u32 {
    const S_OK: u32 = 0;
    const E_FAIL: u32 = 0x8000_4005;
    const E_NOT_FOUND: u32 = 0x8007_0490;
    if out == 0 || cch == 0 || src == 0 {
        return E_FAIL;
    }
    let Some(text) = Block::new(2 * 4096) else { return 0x8007_000E };
    let t = ptr::u16_slice_mut(text.0, 4096);
    let Some(n) = units(src, t) else {
        write_u16(out, 0);
        return E_FAIL;
    };
    let t = &t[..n];
    let fail = || {
        write_u16(out, 0);
        E_FAIL
    };
    match indirect::parse(t) {
        Indirect::Literal => {
            let k = n.min(cch as usize - 1);
            for (i, &u) in t[..k].iter().enumerate() {
                write_u16(out + 2 * i as u64, u);
            }
            write_u16(out + 2 * k as u64, 0);
            S_OK
        }
        Indirect::Package => E_NOT_FOUND,
        Indirect::Malformed => fail(),
        Indirect::Resource { id, .. } if id >= 0 => fail(),
        Indirect::Resource { file, id, .. } => {
            let r = load_indirect(t, file, id.unsigned_abs(), 0, true, |s, len| {
                if len == 0 || len >= cch {
                    return false;
                }
                ptr::copy(out, s, 2 * u64::from(len));
                write_u16(out + 2 * u64::from(len), 0);
                true
            });
            if r == Ok(true) { S_OK } else { fail() }
        }
    }
}

const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
const REG_MUI_STRING_TRUNCATE: u32 = 1;

/// `LSTATUS RegLoadMUIStringW(HKEY hKey, LPCWSTR pszValue, LPWSTR
/// pszOutBuf, DWORD cbOutBuf, LPDWORD pcbData, DWORD Flags, LPCWSTR
/// pszDirectory)` (r2 `indirect-reg-*`). Flags other than
/// `REG_MUI_STRING_TRUNCATE`, that flag with `pcbData`, and an odd size are
/// 87. The value (absent: 2) must be `REG_SZ` or `REG_EXPAND_SZ` (else 13)
/// and is expanded either way; it must be `@file,-id` (any other text,
/// a positive ID, a malformed reference: 13; a package reference: 1168).
/// The file is the reference's path, under `pszDirectory` when that is
/// given and the path relative, and it is not searched for (`reldir-null`:
/// 2). A missing file is 2, a missing string block FindResource's error, an
/// empty string 1168. A buffer that is missing or too small gets 234 and
/// the size in `*pcbData` (with the NUL), unless the truncate flag cuts the
/// string to it.
#[unsafe(no_mangle)]
pub extern "system" fn RegLoadMUIStringW(
    key: u64,
    value: u64,
    out: u64,
    cb: u32,
    pcb: u64,
    flags: u32,
    dir: u64,
) -> u32 {
    if flags & !REG_MUI_STRING_TRUNCATE != 0
        || flags & REG_MUI_STRING_TRUNCATE != 0 && pcb != 0
        || !cb.is_multiple_of(2)
        || out == 0 && cb != 0
    {
        return err::INVALID_PARAMETER;
    }
    let (mut kind, mut size) = (0u32, 0u32);
    let e = crate::registry::RegQueryValueExW(key, value, 0, addr_of(&mut kind), 0, addr_of(&mut size));
    if e != 0 {
        return e;
    }
    if kind != REG_SZ && kind != REG_EXPAND_SZ {
        return INVALID_DATA;
    }
    let Some(data) = Block::new(u64::from(size) + 4) else { return err::NOT_ENOUGH_MEMORY };
    let e = crate::registry::RegQueryValueExW(key, value, 0, addr_of(&mut kind), data.0, addr_of(&mut size));
    if e != 0 {
        return e;
    }
    // Terminate what the value holds.
    ptr::write_u8(data.0 + u64::from(size), 0);
    ptr::write_u8(data.0 + u64::from(size) + 1, 0);
    let Some(text) = Block::new(2 * 4096) else { return err::NOT_ENOUGH_MEMORY };
    let k = crate::env::ExpandEnvironmentStringsW(data.0, text.0, 4096);
    if k == 0 || k > 4096 {
        return INVALID_DATA;
    }
    let t = ptr::u16_slice_mut(text.0, k as usize - 1);
    let (file, id) = match indirect::parse(&*t) {
        Indirect::Resource { file, id, .. } if id < 0 => (file, id.unsigned_abs()),
        Indirect::Package => return NOT_FOUND,
        // "@,-1": a reference whose file is empty, not found.
        Indirect::Malformed if t.len() > 2 && t[1] == u16::from(b',') => return err::FILE_NOT_FOUND,
        _ => return INVALID_DATA,
    };
    let r = load_indirect(t, file, id, dir, false, |s, len| {
        if len == 0 {
            return NOT_FOUND;
        }
        let need = 2 * (len + 1);
        let fits = out != 0 && cb >= need;
        if !fits && !(flags & REG_MUI_STRING_TRUNCATE != 0 && out != 0 && cb >= 2) {
            if pcb != 0 {
                write_u32(pcb, need);
            }
            return err::MORE_DATA;
        }
        let k = if fits { len } else { cb / 2 - 1 };
        ptr::copy(out, s, 2 * u64::from(k));
        write_u16(out + 2 * u64::from(k), 0);
        if pcb != 0 {
            write_u32(pcb, need);
        }
        0
    });
    r.unwrap_or_else(|e| e)
}

/// `LSTATUS RegLoadMUIStringA(...)`: `ERROR_CALL_NOT_IMPLEMENTED`, nothing
/// written (r2 `indirect-rega-*`: 120, the buffer untouched).
#[unsafe(no_mangle)]
pub extern "system" fn RegLoadMUIStringA(
    _key: u64,
    _value: u64,
    _out: u64,
    _cb: u32,
    _pcb: u64,
    _flags: u32,
    _dir: u64,
) -> u32 {
    err::CALL_NOT_IMPLEMENTED
}
