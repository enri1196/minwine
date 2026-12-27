//! kernel32's own functions of the computer's names (D1305; native run
//! 49606840429: each is code there): the ANSI forms, and the names the
//! computer has beside its primary one. kernelbase keeps the primary name.
//!
//! DevNotes documents `AddLocalAlternateComputerName` alone, and the SDK
//! minwine is written against declares none of the four any more. The others'
//! rules are those of the `Net*ComputerName` functions Learn has pages for,
//! which do the same on another computer (inferred). The names are kept in
//! `Dnscache\Parameters`' `AlternateComputerNames` (inferred) and nothing
//! answers to them on a network.

use alloc::vec::Vec;

use guest_common::ptr::{self, GuestPtr, addr_of, write_u32};
use nt_types::{Ptr, SPtr, narrow, wide};
use rtl::computername as rules;

use crate::imports::{self, HeapBlock, ProcessHeap};
use crate::nt::{err, fail};

type Text = Vec<u16, ProcessHeap>;

const SUCCESS: u32 = 0;
const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_MORE_DATA: u32 = 234;
const ERROR_NOT_FOUND: u32 = 1168;

const HKEY_LOCAL_MACHINE: u64 = 0xFFFF_FFFF_8000_0002;
const KEY_QUERY_VALUE: u32 = 1;
const KEY_SET_VALUE: u32 = 2;
const REG_SZ: u32 = 1;
const REG_MULTI_SZ: u32 = 7;
/// The longest value read.
const MOST: u32 = 1 << 20;

/// `COMPUTER_NAME_FORMAT`.
const PHYSICAL_HOST: u32 = 5;
const PHYSICAL_DOMAIN: u32 = 6;

const ALTERNATES: &str = "AlternateComputerNames";

/// Units on the process heap; ERROR_NOT_ENOUGH_MEMORY when it is full.
fn text(units: impl IntoIterator<Item = u16>) -> Result<Text, u32> {
    let mut t = Vec::new_in(ProcessHeap::new());
    for c in units {
        t.try_reserve(1).map_err(|_| err::NOT_ENOUGH_MEMORY)?;
        t.push(c);
    }
    Ok(t)
}

fn terminated(s: &str) -> Result<Text, u32> {
    text(s.encode_utf16().chain([0]))
}

/// A key below `CurrentControlSet`, closed on drop.
struct Key(u64);

impl Key {
    fn open(path: &str, access: u32) -> Result<Key, u32> {
        let mut name = text(r"SYSTEM\CurrentControlSet\".encode_utf16().chain(path.encode_utf16()).chain([0]))?;
        let mut h = 0u64;
        let name = name.as_mut_ptr() as u64;
        match imports::RegCreateKeyExW(HKEY_LOCAL_MACHINE, name, 0, 0, 0, access, 0, addr_of(&mut h), 0) {
            SUCCESS => Ok(Key(h)),
            e => Err(e),
        }
    }

    /// The units of a value of the type `kind`; none when there is no such
    /// value.
    fn value(&self, name: &str, kind: u32) -> Result<Option<Text>, u32> {
        let mut name = terminated(name)?;
        let mut data = text([])?;
        loop {
            let (mut found, mut size) = (0u32, 2 * data.len() as u32);
            let to = if data.is_empty() { 0 } else { data.as_mut_ptr() as u64 };
            let name = name.as_mut_ptr() as u64;
            let r = imports::RegQueryValueExW(self.0, name, 0, addr_of(&mut found), to, addr_of(&mut size));
            match r {
                ERROR_FILE_NOT_FOUND => return Ok(None),
                SUCCESS if found != kind => return Ok(None),
                SUCCESS if to != 0 || size == 0 => {
                    data.truncate(size as usize / 2);
                    return Ok(Some(data));
                }
                SUCCESS | ERROR_MORE_DATA if size <= MOST => {
                    let units = (size as usize).div_ceil(2).max(data.len() + 1);
                    data.try_reserve(units - data.len()).map_err(|_| err::NOT_ENOUGH_MEMORY)?;
                    data.resize(units, 0);
                }
                SUCCESS | ERROR_MORE_DATA => return Err(err::NOT_ENOUGH_MEMORY),
                e => return Err(e),
            }
        }
    }

    fn set(&self, name: &str, kind: u32, data: &mut Text) -> u32 {
        match terminated(name) {
            Ok(mut name) => imports::RegSetValueExW(
                self.0,
                name.as_mut_ptr() as u64,
                0,
                kind,
                data.as_mut_ptr() as u64,
                2 * data.len() as u32,
            ),
            Err(e) => e,
        }
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        imports::RegCloseKey(self.0);
    }
}

/// The caller's NUL-terminated string, or none for NULL and one longer than a
/// name.
fn name(at: u64) -> Result<Option<Text>, u32> {
    if at == 0 {
        return Ok(None);
    }
    let n = ptr::wcslen(at);
    if n > rules::DNS { Ok(None) } else { text(ptr::GuestSlice::new(GuestPtr::<u16>::new(at), n).iter()).map(Some) }
}

/// The other names of the computer, each with its NUL.
fn alternates(key: &Key) -> Result<Text, u32> {
    let value = key.value(ALTERNATES, REG_MULTI_SZ)?;
    list(value.as_deref().unwrap_or(&[]), |_| true)
}

fn list(value: &[u16], keep: impl Fn(&[u16]) -> bool) -> Result<Text, u32> {
    text(rules::strings(value).filter(|s| keep(s)).flat_map(|s| s.iter().copied().chain([0])))
}

/// The computer's full name after the next start: the one in use when none
/// was set.
fn primary() -> Result<Text, u32> {
    let key = Key::open(rules::TCPIP, KEY_QUERY_VALUE)?;
    let part = |value: &str, format: u32| -> Result<Text, u32> {
        if let Some(t) = key.value(value, REG_SZ)? {
            return text(t.iter().copied().take_while(|&c| c != 0).take(rules::DNS));
        }
        let mut units = [0u16; rules::DNS + 1];
        let mut n = units.len() as u32;
        if imports::GetComputerNameExW(format, addr_of(&mut units), addr_of(&mut n)) == 0 {
            return Err(imports::GetLastError());
        }
        text(units[..n as usize].iter().copied())
    };
    let (host, domain) = (part("NV Hostname", PHYSICAL_HOST)?, part("NV Domain", PHYSICAL_DOMAIN)?);
    let dot = (!domain.is_empty()).then_some(u16::from(b'.'));
    text(host.iter().copied().chain(dot).chain(domain.iter().copied()))
}

/// Do `f` with the full name at `at`: ERROR_INVALID_PARAMETER for a flag or
/// what is no DNS name (DevNotes).
fn with_name(at: Ptr, flags: u32, f: impl FnOnce(&[u16]) -> Result<(), u32>) -> u32 {
    let r = match name(wide(at)) {
        Ok(Some(n)) if flags == 0 && rules::full(&n) => f(&n),
        Ok(_) => Err(ERROR_INVALID_PARAMETER),
        Err(e) => Err(e),
    };
    r.err().unwrap_or(SUCCESS)
}

fn store(key: &Key, mut names: Text) -> Result<(), u32> {
    // An empty list is one NUL.
    names.try_reserve(1).map_err(|_| err::NOT_ENOUGH_MEMORY)?;
    names.push(0);
    match key.set(ALTERNATES, REG_MULTI_SZ, &mut names) {
        SUCCESS => Ok(()),
        e => Err(e),
    }
}

/// `DWORD AddLocalAlternateComputerNameW(LPCWSTR lpDnsFQHostname, ULONG
/// ulFlags)`: another full DNS name; one it has already stays once (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn AddLocalAlternateComputerNameW(host: Ptr, flags: u32) -> u32 {
    with_name(host, flags, |n| {
        let key = Key::open(rules::ALTERNATES, KEY_QUERY_VALUE | KEY_SET_VALUE)?;
        let names = alternates(&key)?;
        if rules::strings(&names).any(|s| rules::same(s, n)) {
            return Ok(());
        }
        store(&key, text(names.iter().copied().chain(n.iter().copied()).chain([0]))?)
    })
}

/// `DWORD RemoveLocalAlternateComputerNameW(LPCWSTR lpAltDnsFQHostname, ULONG
/// ulFlags)`: a name that is not there is ERROR_NOT_FOUND (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RemoveLocalAlternateComputerNameW(host: Ptr, flags: u32) -> u32 {
    with_name(host, flags, |n| {
        let key = Key::open(rules::ALTERNATES, KEY_QUERY_VALUE | KEY_SET_VALUE)?;
        let names = alternates(&key)?;
        let rest = list(&names, |s| !rules::same(s, n))?;
        if rest.len() == names.len() { Err(ERROR_NOT_FOUND) } else { store(&key, rest) }
    })
}

/// `DWORD SetLocalPrimaryComputerNameW(LPCWSTR lpAltDnsFQHostname, ULONG
/// ulFlags)`: an alternate name becomes the computer's after the next start,
/// and the one it had an alternate (Learn, of `NetSetPrimaryComputerName`). A
/// name that is no alternate is ERROR_NOT_FOUND (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetLocalPrimaryComputerNameW(host: Ptr, flags: u32) -> u32 {
    with_name(host, flags, |n| {
        let key = Key::open(rules::ALTERNATES, KEY_QUERY_VALUE | KEY_SET_VALUE)?;
        let names = alternates(&key)?;
        let rest = list(&names, |s| !rules::same(s, n))?;
        if rest.len() == names.len() {
            return Err(ERROR_NOT_FOUND);
        }
        let before = primary()?;
        let (host, domain) = rules::split(n);
        for (format, part) in [(PHYSICAL_HOST, host), (PHYSICAL_DOMAIN, domain)] {
            let mut part = text(part.iter().copied().chain([0]))?;
            if imports::SetComputerNameExW(format, part.as_mut_ptr() as u64) == 0 {
                return Err(imports::GetLastError());
            }
        }
        store(&key, text(rest.iter().copied().chain(before.iter().copied()).chain([0]))?)
    })
}

/// The names of `kind` (`PrimaryComputerName`, `AlternateComputerNames`,
/// `AllComputerNames`), each with its NUL, and one more NUL.
fn names(kind: u32, flags: u32) -> Result<Text, u32> {
    if kind > 2 || flags != 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let mut out = text([])?;
    if kind != 1 {
        out = text(primary()?.iter().copied().chain([0]))?;
    }
    if kind != 0 {
        let others = alternates(&Key::open(rules::ALTERNATES, KEY_QUERY_VALUE)?)?;
        out = text(out.iter().chain(others.iter()).copied())?;
    }
    if out.is_empty() {
        out = text([0])?;
    }
    text(out.iter().copied().chain([0]))
}

/// `DWORD EnumerateLocalComputerNamesW(COMPUTER_NAME_TYPE NameType, ULONG
/// ulFlags, LPWSTR lpDnsFQHostname, LPDWORD nSize)`: the names one after
/// another, ended by an empty one. A short buffer is ERROR_MORE_DATA, and
/// `nSize` gets the units written or needed, every NUL counted. The whole
/// contract is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn EnumerateLocalComputerNamesW(kind: u32, flags: u32, out: Ptr, size: Ptr) -> u32 {
    let (out, size) = (GuestPtr::<u16>::new(wide(out)), wide(size));
    if size == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let all = match names(kind, flags) {
        Ok(all) => all,
        Err(e) => return e,
    };
    let room = ptr::read_u32(size) as usize;
    write_u32(size, all.len() as u32);
    if out.is_null() || room < all.len() {
        return ERROR_MORE_DATA;
    }
    for (i, &c) in all.iter().enumerate() {
        out.add(i).write(c);
    }
    SUCCESS
}

/// The ANSI form of a function that takes a name and flags.
fn ansi(host: Ptr, flags: u32, f: extern "system" fn(Ptr, u32) -> u32) -> u32 {
    match crate::wide(wide(host)) {
        Ok(w) => f(narrow(w.as_ref().map_or(0, HeapBlock::addr)), flags),
        Err(()) => err::NOT_ENOUGH_MEMORY,
    }
}

/// `DWORD AddLocalAlternateComputerNameA(LPCSTR lpDnsFQHostname, ULONG ulFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn AddLocalAlternateComputerNameA(host: Ptr, flags: u32) -> u32 {
    ansi(host, flags, AddLocalAlternateComputerNameW)
}

/// `DWORD RemoveLocalAlternateComputerNameA(LPCSTR lpAltDnsFQHostname, ULONG ulFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn RemoveLocalAlternateComputerNameA(host: Ptr, flags: u32) -> u32 {
    ansi(host, flags, RemoveLocalAlternateComputerNameW)
}

/// `DWORD SetLocalPrimaryComputerNameA(LPCSTR lpAltDnsFQHostname, ULONG ulFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn SetLocalPrimaryComputerNameA(host: Ptr, flags: u32) -> u32 {
    ansi(host, flags, SetLocalPrimaryComputerNameW)
}

/// `n` units at `from` in the ANSI code page to the `room` bytes at `out`: the
/// bytes there are, written when they fit.
fn to_ansi(from: u64, n: usize, out: u64, room: u32) -> u32 {
    let need = imports::WideCharToMultiByte(0, 0, from, n as i32, 0, 0, 0, 0) as u32;
    if out != 0 && need <= room {
        imports::WideCharToMultiByte(0, 0, from, n as i32, out, need as i32, 0, 0);
    }
    need
}

/// `DWORD EnumerateLocalComputerNamesA(COMPUTER_NAME_TYPE NameType, ULONG
/// ulFlags, LPSTR lpDnsFQHostname, LPDWORD nSize)`: `nSize` in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn EnumerateLocalComputerNamesA(kind: u32, flags: u32, out: Ptr, size: Ptr) -> u32 {
    let (out, size) = (wide(out), wide(size));
    if size == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let mut all = match names(kind, flags) {
        Ok(all) => all,
        Err(e) => return e,
    };
    let room = ptr::read_u32(size);
    let need = to_ansi(all.as_mut_ptr() as u64, all.len(), out, room);
    write_u32(size, need);
    if out == 0 || need > room { ERROR_MORE_DATA } else { SUCCESS }
}

/// `BOOL DnsHostnameToComputerNameW(LPCWSTR Hostname, LPWSTR ComputerName,
/// LPDWORD nSize)`: kernelbase's `DnsHostnameToComputerNameExW` has the rules.
#[unsafe(no_mangle)]
pub extern "system" fn DnsHostnameToComputerNameW(host: Ptr, out: Ptr, size: Ptr) -> u32 {
    imports::DnsHostnameToComputerNameExW(wide(host), wide(out), wide(size))
}

/// `BOOL DnsHostnameToComputerNameA(LPCSTR Hostname, LPSTR ComputerName,
/// LPDWORD nSize)`: `nSize` in bytes, which a short buffer leaves as it was,
/// against Learn (D1416).
#[unsafe(no_mangle)]
pub extern "system" fn DnsHostnameToComputerNameA(host: Ptr, out: Ptr, size: Ptr) -> u32 {
    let (out, size) = (wide(out), wide(size));
    if size == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let Ok(host) = crate::wide(wide(host)) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let mut units = [0u16; rules::NETBIOS + 1];
    let mut n = units.len() as u32;
    let host = host.as_ref().map_or(0, HeapBlock::addr);
    if imports::DnsHostnameToComputerNameExW(host, addr_of(&mut units), addr_of(&mut n)) == 0 {
        return 0;
    }
    let room = ptr::read_u32(size);
    // The name with its NUL.
    let need = to_ansi(addr_of(&mut units), n as usize + 1, out, room);
    if out == 0 || need > room {
        return fail(ERROR_MORE_DATA);
    }
    write_u32(size, need - 1);
    1
}

/// `BOOL GetNamedPipeClientComputerNameA(HANDLE Pipe, LPSTR
/// ClientComputerName, ULONG ClientComputerNameLength)`: the length in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn GetNamedPipeClientComputerNameA(pipe: SPtr, out: Ptr, length: u32) -> u32 {
    const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
    let out = wide(out);
    let mut units = [0u16; rules::DNS + 1];
    let size = size_of_val(&units) as u32;
    if imports::GetNamedPipeClientComputerNameW(nt_types::wide_s(pipe), addr_of(&mut units), size) == 0 {
        return 0;
    }
    let n = units.iter().position(|&c| c == 0).map_or(units.len(), |i| i + 1);
    if out == 0 || to_ansi(addr_of(&mut units), n, out, length) > length { fail(ERROR_INSUFFICIENT_BUFFER) } else { 1 }
}
