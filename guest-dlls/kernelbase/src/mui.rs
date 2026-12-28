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

use rtl::mui::{self, Config, InfoFile, Write};
use shell::indirect::{self, Indirect};

use crate::base::{self, err};
use crate::file_version::{read_whole, resource_file};
use crate::imports;
use crate::imports::HeapBlock;
use guest_common::ptr::{self, GuestPtr, addr_of, read_u32, write_u16, write_u32};
use nt_types::abi::FileMuiInfo;
use nt_types::{Ptr, SPtr};

const NO_MORE_FILES: u32 = 18;
const INVALID_DATA: u32 = 13;
const NOT_FOUND: u32 = 1168;

/// A NUL-terminated guest string's units, copied into `buf` (`None` when
/// longer).
fn units(s: u64, buf: &mut [u16]) -> Option<usize> {
    for (i, slot) in buf.iter_mut().enumerate() {
        let u = GuestPtr::<u16>::new(s).add(i).read();
        if u == 0 {
            return Some(i);
        }
        *slot = u;
    }
    None
}

/// The `RT_MUI` configuration of the file whose bytes are `file`.
fn config_of(file: &[u8]) -> Option<Config<'_>> {
    Config::parse(resource_file::named_resource(file, "MUI", 1).ok()??)
}

/// `BOOL GetFileMUIPath(DWORD dwFlags, PCWSTR pcwszFilePath, PWSTR
/// pwszLanguage, PULONG pcchLanguage, PWSTR pwszFileMUIPath, PULONG
/// pcchFileMUIPath, PULONGLONG pululEnumerator)`: ntdll's
/// `RtlGetFileMUIPath` (D671: native run r1 of `m9_rtlmuipath_probe`
/// found the same languages, paths, lengths and enumerator for every file
/// and flag), its status as BOOL and last error: success TRUE,
/// `STATUS_NO_MORE_FILES` 18, `STATUS_INVALID_PARAMETER` 87.
#[unsafe(no_mangle)]
pub extern "system" fn GetFileMUIPath(
    flags: u32,
    path: Ptr,
    lang: Ptr,
    lcch: Ptr,
    out: Ptr,
    pcch: Ptr,
    en: Ptr,
) -> u32 {
    let path = nt_types::wide(path);
    let lang = nt_types::wide(lang);
    let lcch = nt_types::wide(lcch);
    let out = nt_types::wide(out);
    let pcch = nt_types::wide(pcch);
    let en = nt_types::wide(en);
    match imports::RtlGetFileMUIPath(flags, path, lang, lcch, out, pcch, en) {
        0 => {
            base::set_error(err::SUCCESS);
            1
        }
        0x8000_0006 => base::fail(NO_MORE_FILES),
        s => base::fail(imports::RtlNtStatusToDosError(s)),
    }
}

/// `BOOL GetFileMUIInfo(DWORD dwFlags, PCWSTR pcwszFilePath, PFILEMUIINFO
/// pFileMUIInfo, DWORD *pcbFileMUIInfo)`: `rtl::mui::file_info`'s answer
/// for the file read raw (r2 `muiinfo-*`, `satellite-*-muiinfo-*`). A file
/// that cannot be read gives its error (2 for a missing one) and a size of
/// 0; one that is not PE counts as a file without resources.
#[unsafe(no_mangle)]
pub extern "system" fn GetFileMUIInfo(flags: u32, path: Ptr, info: Ptr, pcb: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let info = nt_types::wide(info);
    let pcb = nt_types::wide(pcb);
    if pcb == 0 || path == 0 {
        return base::fail(err::INVALID_PARAMETER);
    }
    let Some(file) = read_whole(path, 0) else {
        let e = ptr::last_error();
        write_u32(pcb, 0);
        return base::fail(e);
    };
    let bytes = &file[..];
    let what = match config_of(bytes) {
        Some(c) => InfoFile::Mui(c),
        None => InfoFile::Plain { resources: resource_file::has_resources(bytes).unwrap_or(false) },
    };
    let cap = if info == 0 { 0 } else { read_u32(pcb) };
    let r = mui::file_info(what, flags, info != 0, cap);
    // Each write at its `FILEMUIINFO` field's offset, or in the buffer
    // from `abBuffer` on (rtl computes both from `FileMuiInfo`).
    let out = GuestPtr::<FileMuiInfo>::new(info).cast::<u8>();
    for w in r.writes() {
        match w {
            Write::U32(at, v) => out.add(at as usize).cast::<u32>().write(v),
            Write::Bytes(at, d) => ptr::write_bytes(out.add(at as usize), d),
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
    let k = crate::env::ExpandEnvironmentStringsW(
        GuestPtr::new(addr_of(&mut raw[0])),
        GuestPtr::new(addr_of(&mut path[0])),
        path.len() as u32,
    );
    if k == 0 || k as usize > path.len() {
        return Err(err::FILENAME_EXCED_RANGE);
    }
    let mut found = [0u16; 1024];
    let relative = !path.iter().take_while(|&&u| u != 0).any(|&u| u == u16::from(b'\\') || u == u16::from(b':'));
    let at = if search && relative {
        let m = crate::search::SearchPathW(
            GuestPtr::null(),
            GuestPtr::new(addr_of(&mut path[0])),
            GuestPtr::null(),
            found.len() as u32,
            GuestPtr::new(addr_of(&mut found[0])),
            GuestPtr::null(),
        );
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
pub extern "system" fn SHLoadIndirectString(src: Ptr, out: Ptr, cch: u32, _reserved: Ptr) -> u32 {
    let src = nt_types::wide(src);
    let out = nt_types::wide(out);
    const S_OK: u32 = 0;
    const E_FAIL: u32 = 0x8000_4005;
    const E_NOT_FOUND: u32 = 0x8007_0490;
    if out == 0 || cch == 0 || src == 0 {
        return E_FAIL;
    }
    let Some(mut text) = base::zeros::<u16>(4096) else { return 0x8007_000E };
    let Some(n) = units(src, &mut text) else {
        write_u16(out, 0);
        return E_FAIL;
    };
    let t = &text[..n];
    let fail = || {
        write_u16(out, 0);
        E_FAIL
    };
    match indirect::parse(t) {
        Indirect::Literal => {
            let k = n.min(cch as usize - 1);
            for (i, &u) in t[..k].iter().enumerate() {
                GuestPtr::<u16>::new(out).add(i).write(u);
            }
            GuestPtr::<u16>::new(out).add(k).write(0);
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
                GuestPtr::<u16>::new(out).add(len as usize).write(0);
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
    key: SPtr,
    value: Ptr,
    out: Ptr,
    cb: u32,
    pcb: Ptr,
    flags: u32,
    dir: Ptr,
) -> u32 {
    let key = nt_types::wide_s(key);
    let value = nt_types::wide(value);
    let out = nt_types::wide(out);
    let pcb = nt_types::wide(pcb);
    let dir = nt_types::wide(dir);
    if flags & !REG_MUI_STRING_TRUNCATE != 0
        || flags & REG_MUI_STRING_TRUNCATE != 0 && pcb != 0
        || !cb.is_multiple_of(2)
        || out == 0 && cb != 0
    {
        return err::INVALID_PARAMETER;
    }
    let (mut kind, mut size) = (0u32, 0u32);
    let e = crate::registry::RegQueryValueExW(
        nt_types::narrow(key),
        nt_types::narrow(value),
        0,
        nt_types::narrow(addr_of(&mut kind)),
        0,
        nt_types::narrow(addr_of(&mut size)),
    );
    if e != 0 {
        return e;
    }
    if kind != REG_SZ && kind != REG_EXPAND_SZ {
        return INVALID_DATA;
    }
    let Some(data) = HeapBlock::new(u64::from(size) + 4) else { return err::NOT_ENOUGH_MEMORY };
    let e = crate::registry::RegQueryValueExW(
        nt_types::narrow(key),
        nt_types::narrow(value),
        0,
        nt_types::narrow(addr_of(&mut kind)),
        nt_types::narrow(data.addr()),
        nt_types::narrow(addr_of(&mut size)),
    );
    if e != 0 {
        return e;
    }
    // Terminate what the value holds.
    let end = GuestPtr::<u8>::new(data.addr()).add(size as usize);
    end.write(0);
    end.add(1).write(0);
    let Some(mut text) = base::zeros::<u16>(4096) else { return err::NOT_ENOUGH_MEMORY };
    let k = crate::env::ExpandEnvironmentStringsW(
        GuestPtr::new(data.addr()),
        GuestPtr::new(text.as_mut_ptr() as u64),
        4096,
    );
    if k == 0 || k > 4096 {
        return INVALID_DATA;
    }
    let t = &text[..k as usize - 1];
    let (file, id) = match indirect::parse(t) {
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
        GuestPtr::<u16>::new(out).add(k as usize).write(0);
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
    _key: SPtr,
    _value: Ptr,
    _out: Ptr,
    _cb: u32,
    _pcb: Ptr,
    _flags: u32,
    _dir: Ptr,
) -> u32 {
    let _key = nt_types::wide_s(_key);
    let _value = nt_types::wide(_value);
    let _out = nt_types::wide(_out);
    let _pcb = nt_types::wide(_pcb);
    let _dir = nt_types::wide(_dir);
    err::CALL_NOT_IMPLEMENTED
}
