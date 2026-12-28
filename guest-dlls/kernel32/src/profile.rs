//! The profile functions, kernel32's own (`api-ms-win-core-privateprofile`
//! is hosted by kernel32): `GetPrivateProfileSectionNamesW` and
//! `GetPrivateProfileIntW` (D740 item 2), the rest of the
//! `GetPrivateProfile*`/`WritePrivateProfile*` family (D798 item 1), and
//! `GetStringTypeExA` (D740 item 6). The file is read whole at each call;
//! the parsing and the edits are `rtl::profile`'s. The registry's
//! `IniFileMapping` is not consulted (`limit profile-ini-mapping`), and no
//! copy is cached, so the flush form of the write functions (every
//! argument NULL) has nothing to do.
//!
//! The file's bytes are locked while they are read or edited, as on Windows
//! (native runs B19 and B20, D1443): the calls of several threads and processes
//! follow one another, and none is refused.

use core::iter::Empty;

use alloc::vec::Vec;

use rtl::profile::{self, Encoding};

use crate::error::*;
use crate::imports::{self, ProcessHeap};
use crate::owned::{self, File, LockKind};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text::{self, ACP, Bytes, Char, Text, UTF8, Units, copied, copy_in, narrowed, widen};
use crate::touch;

/// The most units of a `WritePrivateProfileSection` list read (doc: "limited
/// to 65,535 bytes").
const MAX_SECTION: usize = 65535 / 2;
/// The largest file that is read.
const LARGEST: u64 = 64 << 20;

/// The full name the profile functions open for `name` (doc): a name with
/// no path is in the Windows directory; none is win.ini.
fn file_name(name: Option<&Text>) -> R<Text> {
    const MAX_PATH: usize = 260;
    let has_path = |s: &[u16]| s.iter().any(|&c| b"\\/:".iter().any(|&p| c == p.into()));
    let name = match name {
        Some(name) if has_path(name.units()) => return copied(name.units(), 1).map(Text::ended),
        Some(name) => copied(name.units(), 0)?,
        None => {
            let mut v = text::zeroed(7)?;
            v.iter_mut().zip("win.ini".encode_utf16()).for_each(|(to, c)| *to = c);
            v
        }
    };
    let mut full = text::zeroed(MAX_PATH)?;
    let n = imports::GetWindowsDirectoryW(ptr::start_of_mut(&mut full), MAX_PATH as u32) as usize;
    if n == 0 || n >= MAX_PATH {
        return Err(Win32::NOT_ENOUGH_MEMORY);
    }
    full.truncate(n);
    full.try_reserve(name.len() + 2).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    full.push(b'\\'.into());
    full.extend_from_slice(&name);
    Ok(Text::ended(full))
}

/// How a file's text is stored, which a write keeps (doc: a Unicode file
/// gets Unicode, anything else ANSI; a UTF-8 file with its mark stays
/// UTF-8, inferred).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Utf16,
    Utf8,
    Ansi,
}

/// The text of a file's bytes and how it is stored.
fn decode(bytes: &[u8]) -> R<(Units, Kind)> {
    match profile::decode(bytes) {
        Encoding::Utf16(b) => {
            let mut u = text::zeroed::<u16>(b.len() / 2)?;
            for (d, c) in u.iter_mut().zip(b.as_chunks::<2>().0) {
                *d = u16::from_le_bytes(*c);
            }
            Ok((u, Kind::Utf16))
        }
        Encoding::Utf8(b) => Ok((widen(UTF8, b, 0)?, Kind::Utf8)),
        Encoding::Ansi(b) => Ok((widen(ACP, b, 0)?, Kind::Ansi)),
    }
}

/// The text of the file `name`; nothing when it cannot be read (no file: no
/// sections, no keys).
fn contents(name: Option<&Text>) -> Option<Units> {
    let path = file_name(name).ok()?;
    let file = File::open(path.ptr(), owned::GENERIC_READ, owned::SHARE_ALL, owned::OPEN_EXISTING).ok()?;
    let bytes = {
        // A file system without locks is read all the same.
        let _locked = file.lock(LockKind::Shared);
        file.contents(LARGEST).ok()?
    };
    decode(&bytes).ok().map(|(u, _)| u)
}

/// `units` as the bytes of `kind`, its mark first (no mark for ANSI).
fn encode(u: &[u16], kind: Kind) -> R<Bytes> {
    match kind {
        Kind::Utf16 => {
            let mut b = copied(&[0xFF, 0xFE], 2 * u.len())?;
            for c in u {
                b.extend_from_slice(&c.to_le_bytes());
            }
            Ok(b)
        }
        Kind::Utf8 => {
            let text = narrowed(UTF8, u)?;
            let mut b = copied(&[0xEF, 0xBB, 0xBF], text.len())?;
            b.extend_from_slice(&text);
            Ok(b)
        }
        Kind::Ansi => narrowed(ACP, u),
    }
}

/// What a `GetPrivateProfileString` call answers: one string, or a list.
enum Found {
    One(Units),
    List(Vec<Units, ProcessHeap>),
}

impl Found {
    /// Owned copies of the strings of `it`.
    fn list<'a>(it: impl Iterator<Item = &'a [u16]>) -> R<Found> {
        let mut l = text::empty();
        for s in it {
            l.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
            l.push(copied(s, 0)?);
        }
        Ok(Found::List(l))
    }

    /// Into the program's `room`: one string as `copy_string` copies it, a list
    /// as `double_nul_list` does.
    fn deliver<T: Char>(&self, room: GuestSlice<T>) -> R<u32> {
        let put = |i, c| room.ptr().add(i).write(c);
        match self {
            Found::One(s) => Ok(profile::copy_string(&T::of(s)?, room.len(), put)),
            Found::List(l) => {
                let mut c = text::empty();
                c.try_reserve_exact(l.len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
                for s in l {
                    c.push(T::of(s)?);
                }
                Ok(profile::double_nul_list(c.iter().map(|v| &v[..]), room.len(), put))
            }
        }
    }
}

/// `GetPrivateProfileString`'s answer (doc): the section names with a NULL
/// section, the section's key names with a NULL key, else the key's value
/// without one pair of outer quotes, or the default without its trailing
/// blanks. `ERROR_FILE_NOT_FOUND` is set when the file cannot be read or the
/// default is used (doc: "not found, or contains invalid values"; for a missing
/// key inferred).
fn lookup(section: Option<&Text>, key: Option<&Text>, default: Option<&Text>, name: Option<&Text>) -> R<Found> {
    let t = contents(name).unwrap_or_else(|| {
        imports::SetLastError(Win32::FILE_NOT_FOUND);
        text::empty()
    });
    match (section, key) {
        (None, _) => Found::list(profile::section_names(&t)),
        (Some(s), None) => Found::list(profile::key_names(&t, s.units())),
        (Some(s), Some(k)) => {
            let v = match profile::value(&t, s.units(), k.units()) {
                Some(v) => profile::unquote(v),
                None => {
                    imports::SetLastError(Win32::FILE_NOT_FOUND);
                    profile::default_string(default.map_or(&[], Text::units))
                }
            };
            copied(v, 0).map(Found::One)
        }
    }
}

/// `GetPrivateProfileSectionNames`, in either character.
fn section_names<T: Char>(room: GuestSlice<T>, name: GuestPtr<T>) -> u32 {
    if room.is_null() {
        return 0;
    }
    text::touch_room(room);
    let found = Text::optional(name).and_then(|name| {
        let t = contents(name.as_ref()).unwrap_or_else(text::empty);
        Found::list(profile::section_names(&t))?.deliver(room)
    });
    or(found, 0)
}

/// `DWORD GetPrivateProfileSectionNamesW(LPWSTR lpszReturnBuffer, DWORD
/// nSize, LPCWSTR lpFileName)` (D740 item 2).
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileSectionNamesW(out: GuestPtr<u16>, size: u32, name: GuestPtr<u16>) -> u32 {
    section_names(GuestSlice::new(out, size as usize), name)
}

/// `DWORD GetPrivateProfileSectionNamesA(LPSTR lpszReturnBuffer, DWORD
/// nSize, LPCSTR lpFileName)` (D798 item 1): the W list in the ANSI code
/// page, the same rules counted in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileSectionNamesA(out: GuestPtr<u8>, size: u32, name: GuestPtr<u8>) -> u32 {
    section_names(GuestSlice::new(out, size as usize), name)
}

/// `GetPrivateProfileInt`, in either character: the default too when there is no
/// memory.
fn int<T: Char>(section: GuestPtr<T>, key: GuestPtr<T>, default: i32, name: GuestPtr<T>) -> u32 {
    if section.is_null() || key.is_null() {
        return default as u32;
    }
    touch!(section, key, name);
    let found = || {
        let (section, key, name) = (Text::new(section).ok()?, Text::new(key).ok()?, Text::optional(name).ok()?);
        let t = contents(name.as_ref())?;
        profile::value(&t, section.units(), key.units()).map(profile::int)
    };
    found().unwrap_or(default as u32)
}

/// `UINT GetPrivateProfileIntW(LPCWSTR lpAppName, LPCWSTR lpKeyName, INT
/// nDefault, LPCWSTR lpFileName)` (D740 item 2).
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileIntW(
    section: GuestPtr<u16>,
    key: GuestPtr<u16>,
    default: i32,
    name: GuestPtr<u16>,
) -> u32 {
    int(section, key, default, name)
}

/// `UINT GetPrivateProfileIntA(LPCSTR lpAppName, LPCSTR lpKeyName, INT
/// nDefault, LPCSTR lpFileName)` (D798 item 1): the W form's rules.
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileIntA(
    section: GuestPtr<u8>,
    key: GuestPtr<u8>,
    default: i32,
    name: GuestPtr<u8>,
) -> u32 {
    int(section, key, default, name)
}

/// `GetPrivateProfileString`, in either character.
fn string<T: Char>(
    section: GuestPtr<T>,
    key: GuestPtr<T>,
    default: GuestPtr<T>,
    room: GuestSlice<T>,
    name: GuestPtr<T>,
) -> u32 {
    if room.is_null() {
        return 0;
    }
    touch!(section, key, default, name);
    text::touch_room(room);
    let found = || {
        let (section, key) = (Text::optional(section)?, Text::optional(key)?);
        let (default, name) = (Text::optional(default)?, Text::optional(name)?);
        lookup(section.as_ref(), key.as_ref(), default.as_ref(), name.as_ref())
    };
    or(found().and_then(|f| f.deliver(room)), 0)
}

/// `DWORD GetPrivateProfileStringW(LPCWSTR lpAppName, LPCWSTR lpKeyName,
/// LPCWSTR lpDefault, LPWSTR lpReturnedString, DWORD nSize, LPCWSTR
/// lpFileName)` (D798 item 1). A NULL buffer is 0 (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileStringW(
    section: GuestPtr<u16>,
    key: GuestPtr<u16>,
    default: GuestPtr<u16>,
    out: GuestPtr<u16>,
    size: u32,
    name: GuestPtr<u16>,
) -> u32 {
    string(section, key, default, GuestSlice::new(out, size as usize), name)
}

/// `DWORD GetPrivateProfileStringA(...)` (D798 item 1): the arguments in
/// UTF-16 through the ANSI code page, the answer back in it; sizes and
/// counts are in bytes, by the W form's rules.
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileStringA(
    section: GuestPtr<u8>,
    key: GuestPtr<u8>,
    default: GuestPtr<u8>,
    out: GuestPtr<u8>,
    size: u32,
    name: GuestPtr<u8>,
) -> u32 {
    string(section, key, default, GuestSlice::new(out, size as usize), name)
}

/// `GetPrivateProfileSection`, in either character: the lines of `section`
/// (doc: comments left out; `nSize - 2` when cut). A NULL section has no lines
/// (inferred).
fn section<T: Char>(section: GuestPtr<T>, room: GuestSlice<T>, name: GuestPtr<T>) -> u32 {
    if room.is_null() {
        return 0;
    }
    touch!(section, name);
    text::touch_room(room);
    let found = || {
        let (section, name) = (Text::optional(section)?, Text::optional(name)?);
        let t = contents(name.as_ref()).unwrap_or_else(text::empty);
        match section {
            Some(s) => Found::list(profile::section_lines(&t, s.units())),
            None => Found::list(core::iter::empty()),
        }
    };
    or(found().and_then(|f| f.deliver(room)), 0)
}

/// `DWORD GetPrivateProfileSectionW(LPCWSTR lpAppName, LPWSTR
/// lpReturnedString, DWORD nSize, LPCWSTR lpFileName)` (D798 item 1).
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileSectionW(
    app: GuestPtr<u16>,
    out: GuestPtr<u16>,
    size: u32,
    name: GuestPtr<u16>,
) -> u32 {
    section(app, GuestSlice::new(out, size as usize), name)
}

/// `DWORD GetPrivateProfileSectionA(LPCSTR lpAppName, LPSTR
/// lpReturnedString, DWORD nSize, LPCSTR lpFileName)` (D798 item 1).
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileSectionA(
    app: GuestPtr<u8>,
    out: GuestPtr<u8>,
    size: u32,
    name: GuestPtr<u8>,
) -> u32 {
    section(app, GuestSlice::new(out, size as usize), name)
}

/// Edit the file `name` names: `edit` gets its text and emits the new text,
/// returning false for no change. The file is made when it is not there, and
/// stays when the edit changes nothing (native run B19); others may have it open
/// for reading and writing. All of its bytes are locked from the reading to the
/// writing, so another edit waits for this one (doc: the operation is atomic;
/// run B20). The text keeps its storage (doc for Unicode and ANSI; [`Kind`]).
fn edit_file(name: Option<&Text>, edit: impl FnOnce(&[u16], &mut dyn FnMut(&[u16])) -> bool) -> R<()> {
    let path = file_name(name)?;
    let access = owned::GENERIC_READ | owned::GENERIC_WRITE;
    let file = File::open(path.ptr(), access, owned::SHARE_READ_WRITE, owned::OPEN_ALWAYS)?;
    // A file system without locks is written all the same.
    let _locked = file.lock(LockKind::Exclusive);
    let (text, kind) = decode(&file.contents(LARGEST)?)?;
    let mut new: Units = text::empty();
    let mut full = false;
    let changed = edit(&text, &mut |s| {
        if new.try_reserve(s.len()).is_ok() {
            new.extend_from_slice(s);
        } else {
            full = true;
        }
    });
    if full {
        return Err(Win32::NOT_ENOUGH_MEMORY);
    }
    if changed {
        let bytes = encode(&new, kind)?;
        file.seek(0)?;
        file.write(&bytes)?;
        done(imports::SetEndOfFile(file.handle()))?;
    }
    Ok(())
}

/// The `BOOL` of an edit: a success clears the last error.
fn edited(r: R<()>) -> u32 {
    if r.is_ok() {
        imports::SetLastError(Win32::SUCCESS);
    }
    boolean(r)
}

/// `rtl::profile`'s `write_key`, or `write_section` deleting the section for no
/// key (doc).
fn write_value(section: &Text, key: Option<&Text>, value: Option<&[u16]>, name: Option<&Text>) -> R<()> {
    edit_file(name, |t, emit| match key {
        Some(key) => profile::write_key(t, section.units(), key.units(), value, &mut |x| emit(x)),
        None => profile::write_section(t, section.units(), None::<Empty<&[u16]>>, &mut |x| emit(x)),
    })
}

/// `WritePrivateProfileString`, in either character. A NULL section is the flush
/// form (doc: every argument NULL flushes and answers 0): 0, the last error
/// untouched (inferred for a NULL section alone).
fn write_string<T: Char>(section: GuestPtr<T>, key: GuestPtr<T>, value: GuestPtr<T>, name: GuestPtr<T>) -> u32 {
    if section.is_null() {
        return 0;
    }
    touch!(section, key, value, name);
    let write = || {
        let (section, key) = (Text::new(section)?, Text::optional(key)?);
        let (value, name) = (Text::optional(value)?, Text::optional(name)?);
        write_value(&section, key.as_ref(), value.as_ref().map(Text::units), name.as_ref())
    };
    edited(write())
}

/// `BOOL WritePrivateProfileStringW(LPCWSTR lpAppName, LPCWSTR lpKeyName,
/// LPCWSTR lpString, LPCWSTR lpFileName)` (D798 item 1).
#[unsafe(no_mangle)]
pub extern "system" fn WritePrivateProfileStringW(
    section: GuestPtr<u16>,
    key: GuestPtr<u16>,
    value: GuestPtr<u16>,
    name: GuestPtr<u16>,
) -> u32 {
    write_string(section, key, value, name)
}

/// `BOOL WritePrivateProfileStringA(...)` (D798 item 1): the arguments in
/// UTF-16 through the ANSI code page; the file's storage decides what is
/// written, as for the W form.
#[unsafe(no_mangle)]
pub extern "system" fn WritePrivateProfileStringA(
    section: GuestPtr<u8>,
    key: GuestPtr<u8>,
    value: GuestPtr<u8>,
    name: GuestPtr<u8>,
) -> u32 {
    write_string(section, key, value, name)
}

/// `GetPrivateProfileStruct`, in either character: the bytes
/// `WritePrivateProfileStruct` wrote, once their checksum is right (Learn);
/// otherwise nothing is written. Seen (D1158): no such file or key, like
/// another size, is `ERROR_BAD_LENGTH`, and a wrong checksum
/// `ERROR_INVALID_DATA`. That a value which is not hexadecimal is
/// `ERROR_INVALID_DATA` too is inferred.
fn structure<T: Char>(section: GuestPtr<T>, key: GuestPtr<T>, room: GuestSlice<u8>, name: GuestPtr<T>) -> R<()> {
    let (section, key) = (given(section)?, given(key)?);
    let to = given(room.ptr())?;
    touch!(section, key, name);
    text::touch_room(room);
    let (section, key, name) = (Text::new(section)?, Text::new(key)?, Text::optional(name)?);
    let t = contents(name.as_ref()).ok_or(BAD_LENGTH)?;
    let value = profile::value(&t, section.units(), key.units()).ok_or(BAD_LENGTH)?;
    let data = profile::struct_data(value, room.len()).map_err(|e| match e {
        profile::StructError::Size => BAD_LENGTH,
        profile::StructError::Data => Win32::INVALID_DATA,
    })?;
    data.enumerate().for_each(|(i, b)| to.add(i).write(b));
    Ok(())
}

/// `BOOL GetPrivateProfileStructW(LPCWSTR lpszSection, LPCWSTR lpszKey,
/// LPVOID lpStruct, UINT uSizeStruct, LPCWSTR szFile)`
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileStructW(
    section: GuestPtr<u16>,
    key: GuestPtr<u16>,
    out: GuestPtr<u8>,
    size: u32,
    name: GuestPtr<u16>,
) -> u32 {
    boolean(structure(section, key, GuestSlice::new(out, size as usize), name))
}

/// `BOOL GetPrivateProfileStructA(LPCSTR lpszSection, LPCSTR lpszKey, LPVOID
/// lpStruct, UINT uSizeStruct, LPCSTR szFile)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileStructA(
    section: GuestPtr<u8>,
    key: GuestPtr<u8>,
    out: GuestPtr<u8>,
    size: u32,
    name: GuestPtr<u8>,
) -> u32 {
    boolean(structure(section, key, GuestSlice::new(out, size as usize), name))
}

/// `WritePrivateProfileStruct`, in either character: the bytes and their checksum
/// as `WritePrivateProfileString`'s string; a NULL struct deletes the key and a
/// NULL key the section (Learn). A size whose text no memory can hold is
/// `ERROR_INVALID_PARAMETER` (native run B19: 2 GB in a 32-bit process).
fn write_structure<T: Char>(section: GuestPtr<T>, key: GuestPtr<T>, data: GuestSlice<u8>, name: GuestPtr<T>) -> u32 {
    if key.is_null() || data.is_null() {
        return write_string(section, key, GuestPtr::null(), name);
    }
    if section.is_null() {
        return 0;
    }
    let write = || {
        // Two digits for each byte and for the checksum.
        let digits = data.len().checked_add(1).and_then(|n| n.checked_mul(2)).ok_or(Win32::INVALID_PARAMETER)?;
        touch!(section, key, name);
        text::touch_data(data);
        let mut value: Units = text::empty();
        value.try_reserve_exact(digits).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        profile::struct_value(data.iter(), |c| value.push(c));
        let (section, key, name) = (Text::new(section)?, Text::new(key)?, Text::optional(name)?);
        write_value(&section, Some(&key), Some(&value), name.as_ref())
    };
    edited(write())
}

/// `BOOL WritePrivateProfileStructW(LPCWSTR lpszSection, LPCWSTR lpszKey,
/// LPVOID lpStruct, UINT uSizeStruct, LPCWSTR szFile)`
#[unsafe(no_mangle)]
pub extern "system" fn WritePrivateProfileStructW(
    section: GuestPtr<u16>,
    key: GuestPtr<u16>,
    data: GuestPtr<u8>,
    size: u32,
    name: GuestPtr<u16>,
) -> u32 {
    write_structure(section, key, GuestSlice::new(data, size as usize), name)
}

/// `BOOL WritePrivateProfileStructA(LPCSTR lpszSection, LPCSTR lpszKey,
/// LPVOID lpStruct, UINT uSizeStruct, LPCSTR szFile)`.
#[unsafe(no_mangle)]
pub extern "system" fn WritePrivateProfileStructA(
    section: GuestPtr<u8>,
    key: GuestPtr<u8>,
    data: GuestPtr<u8>,
    size: u32,
    name: GuestPtr<u8>,
) -> u32 {
    write_structure(section, key, GuestSlice::new(data, size as usize), name)
}

/// The strings of the double-NUL list at `p`, their NULs included, at most
/// `most` characters read.
fn list_at<T: Char + PartialEq>(p: GuestPtr<T>, most: usize) -> GuestSlice<T> {
    let nul = |i| p.add(i).read() == T::default();
    let mut n = 0;
    while n + 1 < most && !(nul(n) && (n == 0 || nul(n - 1))) {
        n += 1;
    }
    GuestSlice::new(p, n)
}

/// `WritePrivateProfileSection`, in either character: the section's lines
/// replaced by the list's strings, each written as given (inferred); a missing
/// section is added at the end (doc). A NULL list deletes the section
/// (inferred). A NULL section is the flush form, as for
/// `WritePrivateProfileString`.
fn write_section<T: Char + PartialEq>(section: GuestPtr<T>, list: GuestPtr<T>, most: usize, name: GuestPtr<T>) -> u32 {
    if section.is_null() {
        return 0;
    }
    touch!(section, name);
    let list = (!list.is_null()).then(|| list_at(list, most));
    let write = || {
        let list = list.map(T::read).transpose()?;
        let (section, name) = (Text::new(section)?, Text::optional(name)?);
        edit_file(name.as_ref(), |t, emit| {
            let lines =
                list.as_ref().map(|l| l[..l.len().min(MAX_SECTION - 1)].split(|&c| c == 0).filter(|e| !e.is_empty()));
            profile::write_section(t, section.units(), lines, &mut |x| emit(x))
        })
    };
    edited(write())
}

/// `BOOL WritePrivateProfileSectionW(LPCWSTR lpAppName, LPCWSTR lpString,
/// LPCWSTR lpFileName)` (D798 item 1).
#[unsafe(no_mangle)]
pub extern "system" fn WritePrivateProfileSectionW(
    section: GuestPtr<u16>,
    list: GuestPtr<u16>,
    name: GuestPtr<u16>,
) -> u32 {
    write_section(section, list, MAX_SECTION, name)
}

/// `BOOL WritePrivateProfileSectionA(LPCSTR lpAppName, LPCSTR lpString,
/// LPCSTR lpFileName)` (D798 item 1): the list through the ANSI code page.
#[unsafe(no_mangle)]
pub extern "system" fn WritePrivateProfileSectionA(
    section: GuestPtr<u8>,
    list: GuestPtr<u8>,
    name: GuestPtr<u8>,
) -> u32 {
    write_section(section, list, 65535, name)
}

// ------------------------------------------------------------ win.ini (D862)
//
// `GetProfile*` and `WriteProfile*` are the private-profile functions on
// win.ini in the Windows directory (Learn), which a NULL file name names
// here ([`file_name`]). Learn's `IniFileMapping` redirection of win.ini's
// sections to the registry is not consulted, as for the private-profile
// functions (`limit profile-ini-mapping`): with no win.ini, every value is
// the caller's default.

/// `UINT GetProfileIntW(LPCWSTR lpAppName, LPCWSTR lpKeyName, INT nDefault)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetProfileIntW(section: GuestPtr<u16>, key: GuestPtr<u16>, default: i32) -> u32 {
    int(section, key, default, GuestPtr::null())
}

/// `UINT GetProfileIntA(LPCSTR lpAppName, LPCSTR lpKeyName, INT nDefault)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetProfileIntA(section: GuestPtr<u8>, key: GuestPtr<u8>, default: i32) -> u32 {
    int(section, key, default, GuestPtr::null())
}

/// `DWORD GetProfileStringW(LPCWSTR lpAppName, LPCWSTR lpKeyName, LPCWSTR
/// lpDefault, LPWSTR lpReturnedString, DWORD nSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetProfileStringW(
    section: GuestPtr<u16>,
    key: GuestPtr<u16>,
    default: GuestPtr<u16>,
    out: GuestPtr<u16>,
    size: u32,
) -> u32 {
    string(section, key, default, GuestSlice::new(out, size as usize), GuestPtr::null())
}

/// `DWORD GetProfileStringA(LPCSTR lpAppName, LPCSTR lpKeyName, LPCSTR
/// lpDefault, LPSTR lpReturnedString, DWORD nSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetProfileStringA(
    section: GuestPtr<u8>,
    key: GuestPtr<u8>,
    default: GuestPtr<u8>,
    out: GuestPtr<u8>,
    size: u32,
) -> u32 {
    string(section, key, default, GuestSlice::new(out, size as usize), GuestPtr::null())
}

/// `DWORD GetProfileSectionW(LPCWSTR lpAppName, LPWSTR lpReturnedString,
/// DWORD nSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetProfileSectionW(app: GuestPtr<u16>, out: GuestPtr<u16>, size: u32) -> u32 {
    section(app, GuestSlice::new(out, size as usize), GuestPtr::null())
}

/// `DWORD GetProfileSectionA(LPCSTR lpAppName, LPSTR lpReturnedString,
/// DWORD nSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetProfileSectionA(app: GuestPtr<u8>, out: GuestPtr<u8>, size: u32) -> u32 {
    section(app, GuestSlice::new(out, size as usize), GuestPtr::null())
}

/// `BOOL WriteProfileStringW(LPCWSTR lpAppName, LPCWSTR lpKeyName, LPCWSTR
/// lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn WriteProfileStringW(section: GuestPtr<u16>, key: GuestPtr<u16>, value: GuestPtr<u16>) -> u32 {
    write_string(section, key, value, GuestPtr::null())
}

/// `BOOL WriteProfileStringA(LPCSTR lpAppName, LPCSTR lpKeyName, LPCSTR
/// lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn WriteProfileStringA(section: GuestPtr<u8>, key: GuestPtr<u8>, value: GuestPtr<u8>) -> u32 {
    write_string(section, key, value, GuestPtr::null())
}

/// `BOOL WriteProfileSectionW(LPCWSTR lpAppName, LPCWSTR lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn WriteProfileSectionW(section: GuestPtr<u16>, list: GuestPtr<u16>) -> u32 {
    write_section(section, list, MAX_SECTION, GuestPtr::null())
}

/// `BOOL WriteProfileSectionA(LPCSTR lpAppName, LPCSTR lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn WriteProfileSectionA(section: GuestPtr<u8>, list: GuestPtr<u8>) -> u32 {
    write_section(section, list, 65535, GuestPtr::null())
}

/// `BOOL GetStringTypeExA(LCID Locale, DWORD dwInfoType, LPCSTR lpSrcStr,
/// int cchSrc, LPWORD lpCharType)` (D740 item 6): kernel32's own
/// (`api-ms-win-core-localization-ansi` is hosted by kernel32). Each byte
/// gets the type of the character it belongs to in the process's ANSI code
/// page (`rtl::bytechar`; the locale's code page is the process's in
/// minwine, D210), through `GetStringTypeW`. The same buffer for both is
/// `ERROR_INVALID_PARAMETER` (doc).
#[unsafe(no_mangle)]
pub extern "system" fn GetStringTypeExA(
    _locale: u32,
    kind: u32,
    from: GuestPtr<u8>,
    count: i32,
    out: GuestPtr<u16>,
) -> u32 {
    let types = || {
        let (from, out) = (given(from)?, given(out)?);
        if from.addr() == out.addr() {
            return Err(Win32::INVALID_PARAMETER);
        }
        let n = if count < 0 { u8::length(from) + 1 } else { count as usize };
        let count = text::count(n)?;
        let from = GuestSlice::new(from, n);
        text::touch_data(from);
        text::touch_room(GuestSlice::new(out, n));
        let bytes = copy_in(from, 0)?;
        let mut units = text::zeroed::<u16>(n.max(1))?;
        let cp = imports::GetACP();
        for (i, d) in units.iter_mut().take(n).enumerate() {
            *d = rtl::bytechar::unit_of(&bytes, i, cp);
        }
        done(imports::GetStringTypeW(kind, ptr::start_of(&units), count, out))
    };
    boolean(types())
}
