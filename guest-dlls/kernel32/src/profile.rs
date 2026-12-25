//! The profile functions, kernel32's own (`api-ms-win-core-privateprofile`
//! is hosted by kernel32): `GetPrivateProfileSectionNamesW` and
//! `GetPrivateProfileIntW` (D740 item 2), the rest of the
//! `GetPrivateProfile*`/`WritePrivateProfile*` family (D798 item 1), and
//! `GetStringTypeExA` (D740 item 6). The file is read whole at each call;
//! the parsing and the edits are `rtl::profile`'s. The registry's
//! `IniFileMapping` is not consulted (`limit profile-ini-mapping`), and no
//! copy is cached, so the flush form of the write functions (every
//! argument NULL) has nothing to do.

use alloc::vec::Vec;

use guest_common::ptr::{self, GuestPtr, addr_of};
use rtl::profile::{self, Encoding};

use crate::imports::{self, ProcessHeap};
use nt_types::Ptr;

type Units = Vec<u16, ProcessHeap>;
type Bytes = Vec<u8, ProcessHeap>;

/// `GENERIC_READ`, `GENERIC_WRITE`.
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
/// `OPEN_EXISTING`, `OPEN_ALWAYS`.
const OPEN_EXISTING: u32 = 3;
const OPEN_ALWAYS: u32 = 4;
/// `FILE_SHARE_READ`.
const FILE_SHARE_READ: u32 = 1;
/// `ERROR_SUCCESS`, `ERROR_FILE_NOT_FOUND`, `ERROR_NOT_ENOUGH_MEMORY`,
/// `ERROR_ALREADY_EXISTS`.
const ERROR_SUCCESS: u32 = 0;
const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_ALREADY_EXISTS: u32 = 183;
/// The most units of a `WritePrivateProfileSection` list read (doc: "limited
/// to 65,535 bytes").
const MAX_SECTION: usize = 65535 / 2;

fn units(n: usize) -> Option<Units> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(n).ok()?;
    v.resize(n, 0);
    Some(v)
}

/// The full name the profile functions open for `name` (doc): a name with
/// no path is in the Windows directory; NULL is win.ini.
fn file_name(name: u64) -> Option<Units> {
    let given = if name == 0 { None } else { Some(ptr::wide_str(GuestPtr::new(name))) };
    let has_path =
        given.is_some_and(|s| s.iter().any(|c| c == u16::from(b'\\') || c == u16::from(b'/') || c == u16::from(b':')));
    let mut out = Vec::new_in(ProcessHeap::new());
    out.try_reserve_exact(given.map_or(0, |s| s.len()) + 270).ok()?;
    if !has_path {
        let mut dir = units(260)?;
        let d = imports::GetWindowsDirectoryW(dir.as_mut_ptr() as u64, 260) as usize;
        if d == 0 || d >= 260 {
            return None;
        }
        out.extend_from_slice(&dir[..d]);
        out.push(u16::from(b'\\'));
    }
    match given {
        Some(s) => out.extend(s.iter()),
        None => out.extend("win.ini".encode_utf16()),
    }
    out.push(0);
    Some(out)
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

/// A file's whole content.
fn read_all(h: u64) -> Option<Bytes> {
    let mut len = 0u64;
    if imports::GetFileSizeEx(h, addr_of(&mut len)) == 0 || len > 64 << 20 {
        return None;
    }
    let mut b: Bytes = Vec::new_in(ProcessHeap::new());
    b.try_reserve_exact(len as usize + 1).ok()?;
    b.resize(len as usize, 0);
    let mut got = 0u32;
    if len != 0 && imports::ReadFile(h, b.as_mut_ptr() as u64, len as u32, addr_of(&mut got), 0) == 0 {
        return None;
    }
    b.truncate(got as usize);
    Some(b)
}

/// The text of a file's bytes and how it is stored.
fn decode(bytes: &[u8]) -> Option<(Units, Kind)> {
    match profile::decode(bytes) {
        Encoding::Utf16(b) => {
            let mut u = units(b.len() / 2)?;
            for (d, c) in u.iter_mut().zip(b.as_chunks::<2>().0) {
                *d = u16::from_le_bytes(*c);
            }
            Some((u, Kind::Utf16))
        }
        Encoding::Utf8(b) => Some((convert(65001, b)?, Kind::Utf8)),
        Encoding::Ansi(b) => Some((convert(0, b)?, Kind::Ansi)),
    }
}

/// The file's text, or `None` when it cannot be read (no file: no
/// sections, no keys).
fn text(name: u64) -> Option<Units> {
    let path = file_name(name)?;
    let h = imports::CreateFileW(path.as_ptr() as u64, GENERIC_READ, 7, 0, OPEN_EXISTING, 0, 0);
    if h == u64::MAX {
        return None;
    }
    let bytes = read_all(h);
    imports::CloseHandle(h);
    decode(&bytes?).map(|(u, _)| u)
}

/// `units` as the bytes of `kind`, its mark first (no mark for ANSI).
fn encode(u: &[u16], kind: Kind) -> Option<Bytes> {
    let mut b: Bytes = Vec::new_in(ProcessHeap::new());
    match kind {
        Kind::Utf16 => {
            b.try_reserve_exact(2 + 2 * u.len()).ok()?;
            b.extend_from_slice(&[0xFF, 0xFE]);
            for c in u {
                b.extend_from_slice(&c.to_le_bytes());
            }
        }
        Kind::Utf8 => {
            b.try_reserve_exact(3).ok()?;
            b.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            b.extend_from_slice(&narrow(65001, u)?);
        }
        Kind::Ansi => b.extend_from_slice(&narrow(0, u)?),
    }
    Some(b)
}

/// `u` in code page `cp` (unmappable characters as the code page's default
/// character).
fn narrow(cp: u32, u: &[u16]) -> Option<Bytes> {
    let mut b: Bytes = Vec::new_in(ProcessHeap::new());
    if u.is_empty() {
        return Some(b);
    }
    let n = imports::WideCharToMultiByte(cp, 0, u.as_ptr() as u64, u.len() as i32, 0, 0, 0, 0);
    b.try_reserve_exact(n.max(0) as usize).ok()?;
    b.resize(n.max(0) as usize, 0);
    imports::WideCharToMultiByte(cp, 0, u.as_ptr() as u64, u.len() as i32, b.as_mut_ptr() as u64, n, 0, 0);
    Some(b)
}

fn convert(cp: u32, b: &[u8]) -> Option<Units> {
    if b.is_empty() {
        return Some(Vec::new_in(ProcessHeap::new()));
    }
    let n = imports::MultiByteToWideChar(cp, 0, b.as_ptr() as u64, b.len() as i32, 0, 0);
    let mut u = units(n.max(0) as usize)?;
    imports::MultiByteToWideChar(cp, 0, b.as_ptr() as u64, b.len() as i32, u.as_mut_ptr() as u64, n);
    Some(u)
}

/// The UTF-16 string at `p` as owned units; `None` for NULL or no memory.
fn owned(p: u64) -> Option<Units> {
    if p == 0 {
        return None;
    }
    let s = ptr::wide_str(GuestPtr::new(p));
    let mut v = units(s.len())?;
    s.read_into(&mut v);
    Some(v)
}

/// What a `GetPrivateProfileString` call answers: one string, or a list.
enum Found {
    One(Units),
    List(Vec<Units, ProcessHeap>),
}

/// Owned copies of the strings of `it`.
fn list<'a>(it: impl Iterator<Item = &'a [u16]>) -> Option<Found> {
    let mut l = Vec::new_in(ProcessHeap::new());
    for s in it {
        let mut v = units(s.len())?;
        v.copy_from_slice(s);
        l.try_reserve(1).ok()?;
        l.push(v);
    }
    Some(Found::List(l))
}

/// `GetPrivateProfileString`'s answer for the UTF-16 arguments (doc): the
/// section names with a NULL section, the section's key names with a NULL
/// key, else the key's value without one pair of outer quotes, or the
/// default without its trailing blanks. `ERROR_FILE_NOT_FOUND` when the
/// file cannot be read or the default is used (doc: "not found, or
/// contains invalid values"; for a missing key inferred). `None`: no
/// memory.
fn lookup(section: Option<&[u16]>, key: Option<&[u16]>, default: &[u16], name: u64) -> Option<Found> {
    let t = text(name);
    if t.is_none() {
        imports::SetLastError(ERROR_FILE_NOT_FOUND);
    }
    let t = t.unwrap_or_else(|| Vec::new_in(ProcessHeap::new()));
    match (section, key) {
        (None, _) => list(profile::section_names(&t)),
        (Some(s), None) => list(profile::key_names(&t, s)),
        (Some(s), Some(k)) => {
            let v = match profile::value(&t, s, k) {
                Some(v) => profile::unquote(v),
                None => {
                    imports::SetLastError(ERROR_FILE_NOT_FOUND);
                    profile::default_string(default)
                }
            };
            let mut out = units(v.len())?;
            out.copy_from_slice(v);
            Some(Found::One(out))
        }
    }
}

/// `found` into a buffer of `size` elements of `T`: one string as
/// `copy_string` copies it, a list as `double_nul_list` does.
fn deliver<T: Copy + Default + guest_common::ptr::Pod>(
    found: &Found,
    convert: impl Fn(&[u16]) -> Option<Vec<T, ProcessHeap>>,
    size: usize,
    out: u64,
) -> Option<u32> {
    let p = GuestPtr::<T>::new(out);
    match found {
        Found::One(s) => Some(profile::copy_string(&convert(s)?, size, |i, c| p.add(i).write(c))),
        Found::List(l) => {
            let mut c = Vec::new_in(ProcessHeap::new());
            c.try_reserve_exact(l.len()).ok()?;
            for s in l {
                c.push(convert(s)?);
            }
            Some(profile::double_nul_list(c.iter().map(|v| &v[..]), size, |i, x| p.add(i).write(x)))
        }
    }
}

/// The same units, owned.
fn same(s: &[u16]) -> Option<Units> {
    let mut v = units(s.len())?;
    v.copy_from_slice(s);
    Some(v)
}

/// The ANSI bytes of `s`.
fn ansi(s: &[u16]) -> Option<Bytes> {
    narrow(0, s)
}

/// The UTF-16 copy of the ANSI string at `p` (NULL stays `None`); `Err`:
/// no memory.
fn from_ansi(p: u64) -> Result<Option<Units>, ()> {
    if p == 0 {
        return Ok(None);
    }
    let n = ptr::strlen(p);
    let mut b = Vec::new_in(ProcessHeap::new());
    b.try_reserve_exact(n).map_err(|_| ())?;
    b.resize(n, 0u8);
    ptr::read_bytes_into(GuestPtr::new(p), &mut b);
    convert(0, &b).map(Some).ok_or(())
}

/// A UTF-16 file name for an ANSI one, NUL-terminated, on the process heap
/// (NULL stays 0).
fn ansi_name(p: u64) -> Result<Option<Units>, ()> {
    let Some(mut u) = from_ansi(p)? else { return Ok(None) };
    u.try_reserve(1).map_err(|_| ())?;
    u.push(0);
    Ok(Some(u))
}

fn addr(u: &Option<Units>) -> u64 {
    u.as_ref().map_or(0, |u| u.as_ptr() as u64)
}

fn no_memory() -> u32 {
    imports::SetLastError(ERROR_NOT_ENOUGH_MEMORY);
    0
}

/// `DWORD GetPrivateProfileSectionNamesW(LPWSTR lpszReturnBuffer, DWORD
/// nSize, LPCWSTR lpFileName)` (D740 item 2).
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileSectionNamesW(out: Ptr, size: u32, name: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let name = nt_types::wide(name);
    if out == 0 {
        return 0;
    }
    let t = text(name).unwrap_or_else(|| Vec::new_in(ProcessHeap::new()));
    let p = GuestPtr::<u16>::new(out);
    profile::double_nul_list(profile::section_names(&t), size as usize, |i, c| p.add(i).write(c))
}

/// `DWORD GetPrivateProfileSectionNamesA(LPSTR lpszReturnBuffer, DWORD
/// nSize, LPCSTR lpFileName)` (D798 item 1): the W list in the ANSI code
/// page, the same rules counted in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileSectionNamesA(out: Ptr, size: u32, name: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let name = nt_types::wide(name);
    if out == 0 {
        return 0;
    }
    let Ok(file) = ansi_name(name) else { return no_memory() };
    let t = text(addr(&file)).unwrap_or_else(|| Vec::new_in(ProcessHeap::new()));
    match list(profile::section_names(&t)).and_then(|f| deliver(&f, ansi, size as usize, out)) {
        Some(n) => n,
        None => no_memory(),
    }
}

/// `UINT GetPrivateProfileIntW(LPCWSTR lpAppName, LPCWSTR lpKeyName, INT
/// nDefault, LPCWSTR lpFileName)` (D740 item 2).
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileIntW(section: Ptr, key: Ptr, default: i32, name: Ptr) -> u32 {
    let section = nt_types::wide(section);
    let key = nt_types::wide(key);
    let name = nt_types::wide(name);
    if section == 0 || key == 0 {
        return default as u32;
    }
    let Some(t) = text(name) else { return default as u32 };
    let (Some(s), Some(k)) = (owned(section), owned(key)) else { return default as u32 };
    match profile::value(&t, &s, &k) {
        Some(v) => profile::int(v),
        None => default as u32,
    }
}

/// `UINT GetPrivateProfileIntA(LPCSTR lpAppName, LPCSTR lpKeyName, INT
/// nDefault, LPCSTR lpFileName)` (D798 item 1): the W form's rules.
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileIntA(section: Ptr, key: Ptr, default: i32, name: Ptr) -> u32 {
    let section = nt_types::wide(section);
    let key = nt_types::wide(key);
    let name = nt_types::wide(name);
    let (Ok(s), Ok(k), Ok(f)) = (ansi_name(section), ansi_name(key), ansi_name(name)) else {
        return default as u32;
    };
    GetPrivateProfileIntW(nt_types::narrow(addr(&s)), nt_types::narrow(addr(&k)), default, nt_types::narrow(addr(&f)))
}

/// `DWORD GetPrivateProfileStringW(LPCWSTR lpAppName, LPCWSTR lpKeyName,
/// LPCWSTR lpDefault, LPWSTR lpReturnedString, DWORD nSize, LPCWSTR
/// lpFileName)` (D798 item 1). A NULL buffer is 0 (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileStringW(
    section: Ptr,
    key: Ptr,
    default: Ptr,
    out: Ptr,
    size: u32,
    name: Ptr,
) -> u32 {
    let section = nt_types::wide(section);
    let key = nt_types::wide(key);
    let default = nt_types::wide(default);
    let out = nt_types::wide(out);
    let name = nt_types::wide(name);
    if out == 0 {
        return 0;
    }
    let (s, k) = (owned(section), owned(key));
    if section != 0 && s.is_none() || key != 0 && k.is_none() {
        return no_memory();
    }
    let d = if default == 0 { Some(Vec::new_in(ProcessHeap::new())) } else { owned(default) };
    let Some(d) = d else { return no_memory() };
    match lookup(s.as_deref(), k.as_deref(), &d, name).and_then(|f| deliver(&f, same, size as usize, out)) {
        Some(n) => n,
        None => no_memory(),
    }
}

/// `DWORD GetPrivateProfileStringA(...)` (D798 item 1): the arguments in
/// UTF-16 through the ANSI code page, the answer back in it; sizes and
/// counts are in bytes, by the W form's rules.
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileStringA(
    section: Ptr,
    key: Ptr,
    default: Ptr,
    out: Ptr,
    size: u32,
    name: Ptr,
) -> u32 {
    let section = nt_types::wide(section);
    let key = nt_types::wide(key);
    let default = nt_types::wide(default);
    let out = nt_types::wide(out);
    let name = nt_types::wide(name);
    if out == 0 {
        return 0;
    }
    let (Ok(s), Ok(k), Ok(d), Ok(f)) = (from_ansi(section), from_ansi(key), from_ansi(default), ansi_name(name)) else {
        return no_memory();
    };
    let d = d.unwrap_or_else(|| Vec::new_in(ProcessHeap::new()));
    match lookup(s.as_deref(), k.as_deref(), &d, addr(&f)).and_then(|f| deliver(&f, ansi, size as usize, out)) {
        Some(n) => n,
        None => no_memory(),
    }
}

/// `GetPrivateProfileSection`'s lines of `section` (doc: comments
/// left out; `nSize - 2` when cut). A NULL section has no lines
/// (inferred).
fn section_found(section: Option<&[u16]>, name: u64) -> Option<Found> {
    let t = text(name).unwrap_or_else(|| Vec::new_in(ProcessHeap::new()));
    match section {
        Some(s) => list(profile::section_lines(&t, s)),
        None => list(core::iter::empty()),
    }
}

/// `DWORD GetPrivateProfileSectionW(LPCWSTR lpAppName, LPWSTR
/// lpReturnedString, DWORD nSize, LPCWSTR lpFileName)` (D798 item 1).
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileSectionW(section: Ptr, out: Ptr, size: u32, name: Ptr) -> u32 {
    let section = nt_types::wide(section);
    let out = nt_types::wide(out);
    let name = nt_types::wide(name);
    if out == 0 {
        return 0;
    }
    let s = owned(section);
    if section != 0 && s.is_none() {
        return no_memory();
    }
    match section_found(s.as_deref(), name).and_then(|f| deliver(&f, same, size as usize, out)) {
        Some(n) => n,
        None => no_memory(),
    }
}

/// `DWORD GetPrivateProfileSectionA(LPCSTR lpAppName, LPSTR
/// lpReturnedString, DWORD nSize, LPCSTR lpFileName)` (D798 item 1).
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileSectionA(section: Ptr, out: Ptr, size: u32, name: Ptr) -> u32 {
    let section = nt_types::wide(section);
    let out = nt_types::wide(out);
    let name = nt_types::wide(name);
    if out == 0 {
        return 0;
    }
    let (Ok(s), Ok(f)) = (from_ansi(section), ansi_name(name)) else { return no_memory() };
    match section_found(s.as_deref(), addr(&f)).and_then(|f| deliver(&f, ansi, size as usize, out)) {
        Some(n) => n,
        None => no_memory(),
    }
}

/// Edit the file `name` names: `edit` gets its text and emits the new text,
/// returning false for no change. The file is opened once for reading and
/// writing, shared for reading only, so no other writer interleaves (doc:
/// the operation is atomic; a writer that finds it open fails with
/// `ERROR_SHARING_VIOLATION`, inferred); it is created when missing (doc),
/// and a file created for an edit that changes nothing is deleted again.
/// The text keeps its storage (doc for Unicode and ANSI; [`Kind`]). TRUE,
/// or FALSE with the file system's error.
fn edit_file(name: u64, edit: impl FnOnce(&[u16], &mut dyn FnMut(&[u16])) -> bool) -> u32 {
    let Some(path) = file_name(name) else { return no_memory() };
    let h =
        imports::CreateFileW(path.as_ptr() as u64, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ, 0, OPEN_ALWAYS, 0, 0);
    if h == u64::MAX {
        return 0;
    }
    let existed = imports::GetLastError() == ERROR_ALREADY_EXISTS;
    let r = (|| -> Result<bool, u32> {
        let bytes = read_all(h).ok_or_else(imports::GetLastError)?;
        let (text, kind) = decode(&bytes).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        let mut out: Units = Vec::new_in(ProcessHeap::new());
        let mut full = false;
        let changed = edit(&text, &mut |s| {
            if out.try_reserve(s.len()).is_ok() {
                out.extend_from_slice(s);
            } else {
                full = true;
            }
        });
        if full {
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
        if !changed {
            return Ok(false);
        }
        let bytes = encode(&out, kind).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        let mut done = 0u32;
        let ok = imports::SetFilePointerEx(h, 0, 0, 0) != 0
            && imports::WriteFile(h, bytes.as_ptr() as u64, bytes.len() as u32, addr_of(&mut done), 0) != 0
            && imports::SetEndOfFile(h) != 0;
        if ok { Ok(true) } else { Err(imports::GetLastError()) }
    })();
    imports::CloseHandle(h);
    if !existed && !matches!(r, Ok(true)) {
        imports::DeleteFileW(path.as_ptr() as u64);
    }
    match r {
        Ok(_) => {
            imports::SetLastError(ERROR_SUCCESS);
            1
        }
        Err(e) => {
            imports::SetLastError(e);
            0
        }
    }
}

/// `BOOL WritePrivateProfileStringW(LPCWSTR lpAppName, LPCWSTR lpKeyName,
/// LPCWSTR lpString, LPCWSTR lpFileName)` (D798 item 1): `rtl::profile`'s
/// `write_key`, or `write_section` deleting the section for a NULL key
/// (doc). A NULL section is the flush form (doc: every argument NULL
/// flushes and answers 0): 0, the last error untouched (inferred for a
/// NULL section alone).
#[unsafe(no_mangle)]
pub extern "system" fn WritePrivateProfileStringW(section: Ptr, key: Ptr, string: Ptr, name: Ptr) -> u32 {
    let section = nt_types::wide(section);
    let key = nt_types::wide(key);
    let string = nt_types::wide(string);
    let name = nt_types::wide(name);
    let Some(s) = owned(section) else {
        return if section == 0 { 0 } else { no_memory() };
    };
    let (k, v) = (owned(key), owned(string));
    if key != 0 && k.is_none() || string != 0 && v.is_none() {
        return no_memory();
    }
    edit_file(name, |t, emit| match &k {
        Some(k) => profile::write_key(t, &s, k, v.as_deref(), &mut |x| emit(x)),
        None => {
            let none: Option<core::iter::Empty<&[u16]>> = None;
            profile::write_section(t, &s, none, &mut |x| emit(x))
        }
    })
}

/// `BOOL WritePrivateProfileStringA(...)` (D798 item 1): the arguments in
/// UTF-16 through the ANSI code page; the file's storage decides what is
/// written, as for the W form.
#[unsafe(no_mangle)]
pub extern "system" fn WritePrivateProfileStringA(section: Ptr, key: Ptr, string: Ptr, name: Ptr) -> u32 {
    let section = nt_types::wide(section);
    let key = nt_types::wide(key);
    let string = nt_types::wide(string);
    let name = nt_types::wide(name);
    let (Ok(s), Ok(k), Ok(v), Ok(f)) = (ansi_name(section), ansi_name(key), ansi_name(string), ansi_name(name)) else {
        return no_memory();
    };
    WritePrivateProfileStringW(
        nt_types::narrow(addr(&s)),
        nt_types::narrow(addr(&k)),
        nt_types::narrow(addr(&v)),
        nt_types::narrow(addr(&f)),
    )
}

/// `ERROR_INVALID_DATA`, `ERROR_BAD_LENGTH`, `ERROR_INVALID_PARAMETER`.
const ERROR_INVALID_DATA: u32 = 13;
const ERROR_BAD_LENGTH: u32 = 24;
const ERROR_INVALID_PARAMETER: u32 = 87;

/// `BOOL GetPrivateProfileStructW(LPCWSTR lpszSection, LPCWSTR lpszKey,
/// LPVOID lpStruct, UINT uSizeStruct, LPCWSTR szFile)`: the bytes
/// `WritePrivateProfileStruct` wrote, once their checksum is right (Learn);
/// otherwise nothing is written. Seen (D1158): no such file or key, like
/// another size, is `ERROR_BAD_LENGTH`, and a wrong checksum
/// `ERROR_INVALID_DATA`. That a value which is not hexadecimal is
/// `ERROR_INVALID_DATA` too is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileStructW(section: Ptr, key: Ptr, out: Ptr, size: u32, name: Ptr) -> u32 {
    let section = nt_types::wide(section);
    let key = nt_types::wide(key);
    let out = nt_types::wide(out);
    let name = nt_types::wide(name);
    let e = 'e: {
        if section == 0 || key == 0 || out == 0 {
            break 'e ERROR_INVALID_PARAMETER;
        }
        let (Some(s), Some(k)) = (owned(section), owned(key)) else { return no_memory() };
        let Some(t) = text(name) else { break 'e ERROR_BAD_LENGTH };
        let Some(v) = profile::value(&t, &s, &k) else { break 'e ERROR_BAD_LENGTH };
        match profile::struct_data(v, size as usize) {
            Ok(data) => {
                let p = GuestPtr::<u8>::new(out);
                for (i, b) in data.enumerate() {
                    p.add(i).write(b);
                }
                return 1;
            }
            Err(profile::StructError::Size) => ERROR_BAD_LENGTH,
            Err(profile::StructError::Data) => ERROR_INVALID_DATA,
        }
    };
    imports::SetLastError(e);
    0
}

/// `BOOL GetPrivateProfileStructA(LPCSTR lpszSection, LPCSTR lpszKey, LPVOID
/// lpStruct, UINT uSizeStruct, LPCSTR szFile)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileStructA(section: Ptr, key: Ptr, out: Ptr, size: u32, name: Ptr) -> u32 {
    let section = nt_types::wide(section);
    let key = nt_types::wide(key);
    let out = nt_types::wide(out);
    let name = nt_types::wide(name);
    let (Ok(s), Ok(k), Ok(f)) = (ansi_name(section), ansi_name(key), ansi_name(name)) else { return no_memory() };
    GetPrivateProfileStructW(
        nt_types::narrow(addr(&s)),
        nt_types::narrow(addr(&k)),
        nt_types::narrow(out),
        size,
        nt_types::narrow(addr(&f)),
    )
}

/// `BOOL WritePrivateProfileStructW(LPCWSTR lpszSection, LPCWSTR lpszKey,
/// LPVOID lpStruct, UINT uSizeStruct, LPCWSTR szFile)`: the bytes and their
/// checksum as `WritePrivateProfileStringW`'s string; a NULL struct deletes
/// the key and a NULL key the section (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn WritePrivateProfileStructW(section: Ptr, key: Ptr, data: Ptr, size: u32, name: Ptr) -> u32 {
    let section = nt_types::wide(section);
    let key = nt_types::wide(key);
    let data = nt_types::wide(data);
    let name = nt_types::wide(name);
    if key == 0 || data == 0 {
        return WritePrivateProfileStringW(nt_types::narrow(section), nt_types::narrow(key), 0, nt_types::narrow(name));
    }
    let mut v: Units = Vec::new_in(ProcessHeap::new());
    if v.try_reserve_exact(2 * size as usize + 3).is_err() {
        return no_memory();
    }
    let p = GuestPtr::<u8>::new(data);
    profile::struct_value((0..size as usize).map(|i| p.add(i).read()), |c| v.push(c));
    v.push(0);
    WritePrivateProfileStringW(
        nt_types::narrow(section),
        nt_types::narrow(key),
        nt_types::narrow(v.as_ptr() as u64),
        nt_types::narrow(name),
    )
}

/// `BOOL WritePrivateProfileStructA(LPCSTR lpszSection, LPCSTR lpszKey,
/// LPVOID lpStruct, UINT uSizeStruct, LPCSTR szFile)`.
#[unsafe(no_mangle)]
pub extern "system" fn WritePrivateProfileStructA(section: Ptr, key: Ptr, data: Ptr, size: u32, name: Ptr) -> u32 {
    let section = nt_types::wide(section);
    let key = nt_types::wide(key);
    let data = nt_types::wide(data);
    let name = nt_types::wide(name);
    let (Ok(s), Ok(k), Ok(f)) = (ansi_name(section), ansi_name(key), ansi_name(name)) else { return no_memory() };
    WritePrivateProfileStructW(
        nt_types::narrow(addr(&s)),
        nt_types::narrow(addr(&k)),
        nt_types::narrow(data),
        size,
        nt_types::narrow(addr(&f)),
    )
}

/// The strings of a double-NUL list of UTF-16 units at `p`, at most
/// [`MAX_SECTION`] units read.
fn entries(p: u64) -> Option<Units> {
    let g = GuestPtr::<u16>::new(p);
    let mut n = 0;
    while n + 1 < MAX_SECTION && !(g.add(n).read() == 0 && (n == 0 || g.add(n - 1).read() == 0)) {
        n += 1;
    }
    let mut v = units(n)?;
    ptr::GuestSlice::new(g, n).read_into(&mut v);
    Some(v)
}

/// `BOOL WritePrivateProfileSectionW(LPCWSTR lpAppName, LPCWSTR lpString,
/// LPCWSTR lpFileName)` (D798 item 1): the section's lines replaced by the
/// list's strings, each written as given (inferred); a missing section is
/// added at the end (doc). A NULL list deletes the section (inferred). A
/// NULL section is the flush form, as for `WritePrivateProfileStringW`.
#[unsafe(no_mangle)]
pub extern "system" fn WritePrivateProfileSectionW(section: Ptr, string: Ptr, name: Ptr) -> u32 {
    let section = nt_types::wide(section);
    let string = nt_types::wide(string);
    let name = nt_types::wide(name);
    let Some(s) = owned(section) else {
        return if section == 0 { 0 } else { no_memory() };
    };
    let list = if string == 0 { None } else { Some(entries(string)) };
    if let Some(None) = list {
        return no_memory();
    }
    let list = list.flatten();
    edit_file(name, |t, emit| {
        let it = list.as_ref().map(|l| l.split(|&c| c == 0).filter(|e| !e.is_empty()));
        profile::write_section(t, &s, it, &mut |x| emit(x))
    })
}

/// `BOOL WritePrivateProfileSectionA(LPCSTR lpAppName, LPCSTR lpString,
/// LPCSTR lpFileName)` (D798 item 1): the list through the ANSI code page.
#[unsafe(no_mangle)]
pub extern "system" fn WritePrivateProfileSectionA(section: Ptr, string: Ptr, name: Ptr) -> u32 {
    let section = nt_types::wide(section);
    let string = nt_types::wide(string);
    let name = nt_types::wide(name);
    let (Ok(s), Ok(f)) = (ansi_name(section), ansi_name(name)) else { return no_memory() };
    if string == 0 {
        return WritePrivateProfileSectionW(nt_types::narrow(addr(&s)), 0, nt_types::narrow(addr(&f)));
    }
    let g = GuestPtr::<u8>::new(string);
    let mut n = 0;
    while n + 1 < 65535 && !(g.add(n).read() == 0 && (n == 0 || g.add(n - 1).read() == 0)) {
        n += 1;
    }
    let mut b = Vec::new_in(ProcessHeap::new());
    if b.try_reserve_exact(n + 2).is_err() {
        return no_memory();
    }
    b.resize(n, 0u8);
    ptr::read_bytes_into(g, &mut b);
    b.extend_from_slice(&[0, 0]);
    let Some(w) = convert(0, &b) else { return no_memory() };
    WritePrivateProfileSectionW(
        nt_types::narrow(addr(&s)),
        nt_types::narrow(w.as_ptr() as u64),
        nt_types::narrow(addr(&f)),
    )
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
pub extern "system" fn GetProfileIntW(section: Ptr, key: Ptr, default: i32) -> u32 {
    let section = nt_types::wide(section);
    let key = nt_types::wide(key);
    GetPrivateProfileIntW(nt_types::narrow(section), nt_types::narrow(key), default, 0)
}

/// `UINT GetProfileIntA(LPCSTR lpAppName, LPCSTR lpKeyName, INT nDefault)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetProfileIntA(section: Ptr, key: Ptr, default: i32) -> u32 {
    let section = nt_types::wide(section);
    let key = nt_types::wide(key);
    GetPrivateProfileIntA(nt_types::narrow(section), nt_types::narrow(key), default, 0)
}

/// `DWORD GetProfileStringW(LPCWSTR lpAppName, LPCWSTR lpKeyName, LPCWSTR
/// lpDefault, LPWSTR lpReturnedString, DWORD nSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetProfileStringW(section: Ptr, key: Ptr, default: Ptr, out: Ptr, size: u32) -> u32 {
    let section = nt_types::wide(section);
    let key = nt_types::wide(key);
    let default = nt_types::wide(default);
    let out = nt_types::wide(out);
    GetPrivateProfileStringW(
        nt_types::narrow(section),
        nt_types::narrow(key),
        nt_types::narrow(default),
        nt_types::narrow(out),
        size,
        0,
    )
}

/// `DWORD GetProfileStringA(LPCSTR lpAppName, LPCSTR lpKeyName, LPCSTR
/// lpDefault, LPSTR lpReturnedString, DWORD nSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetProfileStringA(section: Ptr, key: Ptr, default: Ptr, out: Ptr, size: u32) -> u32 {
    let section = nt_types::wide(section);
    let key = nt_types::wide(key);
    let default = nt_types::wide(default);
    let out = nt_types::wide(out);
    GetPrivateProfileStringA(
        nt_types::narrow(section),
        nt_types::narrow(key),
        nt_types::narrow(default),
        nt_types::narrow(out),
        size,
        0,
    )
}

/// `DWORD GetProfileSectionW(LPCWSTR lpAppName, LPWSTR lpReturnedString,
/// DWORD nSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetProfileSectionW(section: Ptr, out: Ptr, size: u32) -> u32 {
    let section = nt_types::wide(section);
    let out = nt_types::wide(out);
    GetPrivateProfileSectionW(nt_types::narrow(section), nt_types::narrow(out), size, 0)
}

/// `DWORD GetProfileSectionA(LPCSTR lpAppName, LPSTR lpReturnedString,
/// DWORD nSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetProfileSectionA(section: Ptr, out: Ptr, size: u32) -> u32 {
    let section = nt_types::wide(section);
    let out = nt_types::wide(out);
    GetPrivateProfileSectionA(nt_types::narrow(section), nt_types::narrow(out), size, 0)
}

/// `BOOL WriteProfileStringW(LPCWSTR lpAppName, LPCWSTR lpKeyName, LPCWSTR
/// lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn WriteProfileStringW(section: Ptr, key: Ptr, string: Ptr) -> u32 {
    let section = nt_types::wide(section);
    let key = nt_types::wide(key);
    let string = nt_types::wide(string);
    WritePrivateProfileStringW(nt_types::narrow(section), nt_types::narrow(key), nt_types::narrow(string), 0)
}

/// `BOOL WriteProfileStringA(LPCSTR lpAppName, LPCSTR lpKeyName, LPCSTR
/// lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn WriteProfileStringA(section: Ptr, key: Ptr, string: Ptr) -> u32 {
    let section = nt_types::wide(section);
    let key = nt_types::wide(key);
    let string = nt_types::wide(string);
    WritePrivateProfileStringA(nt_types::narrow(section), nt_types::narrow(key), nt_types::narrow(string), 0)
}

/// `BOOL WriteProfileSectionW(LPCWSTR lpAppName, LPCWSTR lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn WriteProfileSectionW(section: Ptr, string: Ptr) -> u32 {
    let section = nt_types::wide(section);
    let string = nt_types::wide(string);
    WritePrivateProfileSectionW(nt_types::narrow(section), nt_types::narrow(string), 0)
}

/// `BOOL WriteProfileSectionA(LPCSTR lpAppName, LPCSTR lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn WriteProfileSectionA(section: Ptr, string: Ptr) -> u32 {
    let section = nt_types::wide(section);
    let string = nt_types::wide(string);
    WritePrivateProfileSectionA(nt_types::narrow(section), nt_types::narrow(string), 0)
}

/// `BOOL GetStringTypeExA(LCID Locale, DWORD dwInfoType, LPCSTR lpSrcStr,
/// int cchSrc, LPWORD lpCharType)` (D740 item 6): kernel32's own
/// (`api-ms-win-core-localization-ansi` is hosted by kernel32). Each byte
/// gets the type of the character it belongs to in the process's ANSI code
/// page (`rtl::bytechar`; the locale's code page is the process's in
/// minwine, D210), through `GetStringTypeW`. The same buffer for both is
/// `ERROR_INVALID_PARAMETER` (doc).
#[unsafe(no_mangle)]
pub extern "system" fn GetStringTypeExA(_locale: u32, kind: u32, src: Ptr, count: i32, out: Ptr) -> u32 {
    let src = nt_types::wide(src);
    let out = nt_types::wide(out);
    if src == 0 || out == 0 || src == out {
        imports::SetLastError(87);
        return 0;
    }
    let n = if count < 0 { ptr::strlen(src) + 1 } else { count as usize };
    let mut b: Vec<u8, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    let Some(mut u) = units(n.max(1)) else {
        imports::SetLastError(8);
        return 0;
    };
    if b.try_reserve_exact(n).is_err() {
        imports::SetLastError(8);
        return 0;
    }
    b.resize(n, 0);
    ptr::read_bytes_into(GuestPtr::new(src), &mut b);
    let cp = imports::GetACP();
    for (i, d) in u.iter_mut().take(n).enumerate() {
        *d = rtl::bytechar::unit_of(&b, i, cp);
    }
    imports::GetStringTypeW(kind, u.as_ptr() as u64, n as i32, out)
}
