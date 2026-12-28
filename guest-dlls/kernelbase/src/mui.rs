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

use nt_types::abi::FileMuiInfo;
use nt_types::section::sec;
use nt_types::{NtStatus, narrow};
use rtl::mui::{self, Config, InfoFile, Write};
use shell::indirect::{self, Indirect};

use pe_core::resource_file;

use crate::answer::*;
use crate::datafile::View;
use crate::env;
use crate::file;
use crate::file_version::read_whole;
use crate::handle::HKey;
use crate::nt::imports as ntdll;
use crate::ptr::{self, GuestPtr};
use crate::resource::string_of;
use crate::search;
use crate::text::*;
use crate::touch;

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
    path: GuestPtr<u16>,
    language: GuestPtr<u16>,
    language_size: GuestPtr<u32>,
    out: GuestPtr<u16>,
    size: GuestPtr<u32>,
    enumerator: GuestPtr<u64>,
) -> u32 {
    let status = ntdll::RtlGetFileMUIPath(flags, path, language, language_size, out, size, enumerator);
    set_last(match status {
        NtStatus::SUCCESS => Win32::SUCCESS,
        NtStatus::NO_MORE_FILES => NO_MORE_FILES,
        status => of_status(status),
    });
    (status == NtStatus::SUCCESS).into()
}

/// `BOOL GetFileMUIInfo(DWORD dwFlags, PCWSTR pcwszFilePath, PFILEMUIINFO
/// pFileMUIInfo, DWORD *pcbFileMUIInfo)`: `rtl::mui::file_info`'s answer
/// for the file read raw (r2 `muiinfo-*`, `satellite-*-muiinfo-*`). A file
/// that cannot be read gives its error (2 for a missing one) and a size of
/// 0; one that is not PE counts as a file without resources.
#[unsafe(no_mangle)]
pub extern "system" fn GetFileMUIInfo(
    flags: u32,
    path: GuestPtr<u16>,
    info: GuestPtr<FileMuiInfo>,
    size: GuestPtr<u32>,
) -> u32 {
    let answer = || {
        let (size, path) = (given(size)?, given(path)?);
        touch_out(size);
        let room = room_at(info.cast::<u8>(), size.read());
        touch_room(room);
        let file = read_whole(Text::new(path)?).inspect_err(|_| size.write(0))?;
        let what = match config_of(&file) {
            Some(config) => InfoFile::Mui(config),
            None => InfoFile::Plain { resources: resource_file::has_resources(&file).unwrap_or(false) },
        };
        let answer = mui::file_info(what, flags, !info.is_null(), room.len() as u32);
        // Each write at its `FILEMUIINFO` field's offset, or in the buffer
        // from `abBuffer` on (rtl computes both from `FileMuiInfo`).
        for write in answer.writes() {
            match write {
                Write::U32(at, value) => put(room.ptr().add(at as usize), &value.to_le_bytes()),
                Write::Bytes(at, bytes) => put(room.ptr().add(at as usize), bytes),
            }
        }
        size.write(answer.size);
        answer.result.map_err(Win32)
    };
    let answer = answer();
    set_last(answer.err().unwrap_or(Win32::SUCCESS));
    answer.is_ok().into()
}

// ------------------------------------------------------------ indirect strings

/// The string `id`, in the neutral order, of the file that an indirect reference names:
/// `file`, its environment variables expanded; under `directory` when that is given and
/// `file` is relative, or found as a module is when `searched`.
fn indirect_string(file: &[u16], id: u32, directory: Option<&Text>, searched: bool) -> R<Units> {
    let (backslash, colon) = (u16::from(b'\\'), u16::from(b':'));
    if file.is_empty() {
        return Err(Win32::FILE_NOT_FOUND);
    }
    let mut name = with_room(0)?;
    if let Some(directory) = directory
        && file[0] != backslash
        && file.get(1) != Some(&colon)
    {
        name = units_with(directory.units(), 1 + file.len())?;
        if name.last().is_some_and(|&last| last != backslash) {
            name.push(backslash);
        }
    }
    name.try_reserve(file.len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    name.extend_from_slice(file);
    let mut path = env::expanded(&name)?;
    if searched && !path.units().iter().any(|&c| c == backslash || c == colon) {
        match search::standard(path.units()) {
            Ok(found) => path = found,
            Err(Win32::FILE_NOT_FOUND) => {}
            Err(e) => return Err(e),
        }
    }
    // An image away from its base is still read by RVA; no code of it runs.
    let view = View::new(&file::open_to_read(path.ptr())?, sec::IMAGE)?;
    match string_of(view.module(), id)? {
        Some(string) => copy_in(string, 1),
        None => with_room(1),
    }
}

/// `string` and a NUL to `out`, which has room for them.
fn put_ended(string: &[u16], out: GuestPtr<u16>) {
    put(out, string);
    out.add(string.len()).write(0);
}

const E_FAIL: HResult = HResult(0x8000_4005);

fn load_indirect(source: &Text, out: GuestPtr<u16>, size: usize) -> Result<(), HResult> {
    let text = source.units();
    let string = match indirect::parse(text) {
        Indirect::Literal => {
            put_ended(&text[..text.len().min(size - 1)], out);
            return Ok(());
        }
        Indirect::Package => return Err(Win32::NOT_FOUND.into()),
        Indirect::Resource { file, id, .. } if id < 0 => {
            indirect_string(&text[file.0..file.1], id.unsigned_abs(), None, true)
        }
        Indirect::Resource { .. } | Indirect::Malformed => Err(Win32::INVALID_DATA),
    };
    match string {
        Ok(string) if !string.is_empty() && string.len() < size => {
            put_ended(&string, out);
            Ok(())
        }
        _ => {
            out.write(0);
            Err(E_FAIL)
        }
    }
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
pub extern "system" fn SHLoadIndirectString(
    source: GuestPtr<u16>,
    out: GuestPtr<u16>,
    size: u32,
    _reserved: GuestPtr<u8>,
) -> HResult {
    if source.is_null() {
        return Win32::INVALID_PARAMETER.into();
    }
    if out.is_null() || size == 0 {
        return E_FAIL;
    }
    touch!(source);
    touch_out(out);
    let loaded = Text::new(source).map_err(HResult::from).and_then(|text| load_indirect(&text, out, size as usize));
    loaded.err().unwrap_or(HResult::OK)
}

const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
const REG_MUI_STRING_TRUNCATE: u32 = 1;

/// The text of `key`'s value `name`, up to its first NUL, its variables expanded. It is
/// read again while it is longer than the time before.
fn value_of(key: HKey, name: &Option<Text>) -> R<Text> {
    let mut size = 512;
    let data = loop {
        let mut data: Bytes = zeroed(size as usize)?;
        let mut kind = 0u32;
        let e = Win32(crate::registry::RegQueryValueExW(
            narrow(key.wide()),
            ptr_of(name).arg(),
            0,
            GuestPtr::of(&mut kind).arg(),
            ptr::start_of_mut(&mut data).arg(),
            GuestPtr::of(&mut size).arg(),
        ));
        match e {
            Win32::SUCCESS if kind != REG_SZ && kind != REG_EXPAND_SZ => return Err(Win32::INVALID_DATA),
            Win32::SUCCESS => {
                data.truncate(size as usize);
                break data;
            }
            Win32::MORE_DATA => {}
            e => return Err(e),
        }
    };
    let mut units: Units = with_room(data.len().div_ceil(2))?;
    let read = data.chunks(2).map(|c| u16::from_le_bytes([c[0], c.get(1).copied().unwrap_or(0)]));
    units.extend(read.take_while(|&unit| unit != 0));
    env::expanded(&units)
}

/// What `RegLoadMUIString` is asked for beside the value.
struct Room {
    out: GuestPtr<u16>,
    bytes: u32,
    needed: GuestPtr<u32>,
    truncate: bool,
}

fn load_registry(key: HKey, name: GuestPtr<u16>, directory: GuestPtr<u16>, room: &Room) -> R<()> {
    touch!(name, directory);
    touch_room(room_at(room.out, room.bytes));
    touch_out(room.needed);
    let (name, directory) = (Text::optional(name)?, Text::optional(directory)?);
    let text = value_of(key, &name)?;
    let text = text.units();
    let (file, id) = match indirect::parse(text) {
        Indirect::Resource { file, id, .. } if id < 0 => (&text[file.0..file.1], id.unsigned_abs()),
        Indirect::Package => return Err(Win32::NOT_FOUND),
        // "@,-1": a reference whose file is empty, not found.
        Indirect::Malformed if text.len() > 2 && text[1] == u16::from(b',') => return Err(Win32::FILE_NOT_FOUND),
        _ => return Err(Win32::INVALID_DATA),
    };
    let string = indirect_string(file, id, directory.as_ref(), false)?;
    if string.is_empty() {
        return Err(Win32::NOT_FOUND);
    }
    let size = 2 * (string.len() as u32 + 1);
    let fits = room.bytes >= size;
    if fits || room.truncate && room.bytes >= 2 {
        let most = room.bytes as usize / 2 - 1;
        put_ended(&string[..string.len().min(most)], room.out);
    }
    if !room.needed.is_null() {
        room.needed.write(size);
    }
    if fits || room.truncate && room.bytes >= 2 { Ok(()) } else { Err(Win32::MORE_DATA) }
}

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
    key: HKey,
    value: GuestPtr<u16>,
    out: GuestPtr<u16>,
    bytes: u32,
    needed: GuestPtr<u32>,
    flags: u32,
    directory: GuestPtr<u16>,
) -> Win32 {
    let truncate = flags & REG_MUI_STRING_TRUNCATE != 0;
    if flags & !REG_MUI_STRING_TRUNCATE != 0
        || truncate && !needed.is_null()
        || !bytes.is_multiple_of(2)
        || out.is_null() && bytes != 0
    {
        return Win32::INVALID_PARAMETER;
    }
    let room = Room { out, bytes, needed, truncate };
    load_registry(key, value, directory, &room).err().unwrap_or(Win32::SUCCESS)
}

/// `LSTATUS RegLoadMUIStringA(...)`: `ERROR_CALL_NOT_IMPLEMENTED`, nothing
/// written (r2 `indirect-rega-*`: 120, the buffer untouched).
#[unsafe(no_mangle)]
pub extern "system" fn RegLoadMUIStringA(
    _key: HKey,
    _value: GuestPtr<u8>,
    _out: GuestPtr<u8>,
    _bytes: u32,
    _needed: GuestPtr<u32>,
    _flags: u32,
    _directory: GuestPtr<u8>,
) -> Win32 {
    Win32::CALL_NOT_IMPLEMENTED
}
