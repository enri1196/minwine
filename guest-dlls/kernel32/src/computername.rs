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

use nt_types::registry::value_type;
use rtl::computername as rules;

use crate::error::*;
use crate::handle::{FileHandle, HKey};
use crate::imports::{self, RwLock};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text::{Char, Text, Units, copied, empty, narrowed, ptr_of, put, touch, touch_room, zeroed};

const KEY_QUERY_VALUE: u32 = 1;
const KEY_SET_VALUE: u32 = 2;
/// The longest value read.
const MOST: u32 = 1 << 20;

/// `COMPUTER_NAME_FORMAT`: `ComputerNamePhysicalDnsHostname` and
/// `ComputerNamePhysicalDnsDomain`.
const PHYSICAL_HOST: u32 = 5;
const PHYSICAL_DOMAIN: u32 = 6;

const ALTERNATES: &str = "AlternateComputerNames";

/// Held while the names are read, changed and written back, so that no thread of
/// the program loses another's. Between processes nothing holds them: the last to
/// write wins, as with any value of the registry.
static NAMES: RwLock<()> = RwLock::new(());

/// Units on the process heap; ERROR_NOT_ENOUGH_MEMORY when it is full.
fn text(units: impl IntoIterator<Item = u16>) -> R<Units> {
    let mut t = empty();
    for c in units {
        t.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        t.push(c);
    }
    Ok(t)
}

fn terminated(s: &str) -> R<Units> {
    text(s.encode_utf16().chain([0]))
}

/// A key below `CurrentControlSet`, closed on drop.
struct Key(HKey);

impl Key {
    fn open(path: &str, access: u32) -> R<Key> {
        let name = text(r"SYSTEM\CurrentControlSet\".encode_utf16().chain(path.encode_utf16()).chain([0]))?;
        let (mut key, null) = (HKey::NULL, GuestPtr::null());
        let (name, to) = (ptr::start_of(&name), GuestPtr::of(&mut key));
        let made = imports::RegCreateKeyExW(
            HKey::LOCAL_MACHINE,
            name,
            0,
            null,
            0,
            access,
            GuestPtr::null(),
            to,
            GuestPtr::null(),
        );
        made.ok()?;
        Ok(Key(key))
    }

    /// The units of a value of the type `kind`; none when there is no such
    /// value.
    fn value(&self, name: &str, kind: u32) -> R<Option<Units>> {
        let name = terminated(name)?;
        let mut data: Units = empty();
        loop {
            let (mut found, mut size) = (0u32, 2 * data.len() as u32);
            let to = if data.is_empty() { GuestPtr::null() } else { ptr::start_of_mut(&mut data).cast() };
            let (at, size_at) = (ptr::start_of(&name), GuestPtr::of(&mut size));
            match imports::RegQueryValueExW(self.0, at, GuestPtr::null(), GuestPtr::of(&mut found), to, size_at) {
                Win32::FILE_NOT_FOUND => return Ok(None),
                Win32::SUCCESS if found != kind => return Ok(None),
                Win32::SUCCESS if !to.is_null() || size == 0 => {
                    data.truncate(size as usize / 2);
                    return Ok(Some(data));
                }
                Win32::SUCCESS | Win32::MORE_DATA if size <= MOST => {
                    data = zeroed((size as usize).div_ceil(2).max(data.len() + 1))?;
                }
                Win32::SUCCESS | Win32::MORE_DATA => return Err(Win32::NOT_ENOUGH_MEMORY),
                e => return Err(e),
            }
        }
    }

    fn set(&self, name: &str, kind: u32, data: &Units) -> R<()> {
        let name = terminated(name)?;
        let from = ptr::start_of(data).cast();
        imports::RegSetValueExW(self.0, ptr::start_of(&name), 0, kind, from, 2 * data.len() as u32).ok()
    }

    /// The other names of the computer, each with its NUL.
    fn alternates(&self) -> R<Units> {
        let value = self.value(ALTERNATES, value_type::MULTI_SZ)?;
        list(value.as_deref().unwrap_or(&[]), |_| true)
    }

    fn store(&self, mut names: Units) -> R<()> {
        // An empty list is one NUL.
        names.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        names.push(0);
        self.set(ALTERNATES, value_type::MULTI_SZ, &names)
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        imports::RegCloseKey(self.0);
    }
}

fn list(value: &[u16], keep: impl Fn(&[u16]) -> bool) -> R<Units> {
    text(rules::strings(value).filter(|s| keep(s)).flat_map(|s| s.iter().copied().chain([0])))
}

/// The computer's full name after the next start: the one in use when none
/// was set.
fn primary() -> R<Units> {
    let key = Key::open(rules::TCPIP, KEY_QUERY_VALUE)?;
    let part = |value: &str, format: u32| -> R<Units> {
        if let Some(t) = key.value(value, value_type::SZ)? {
            return text(t.iter().copied().take_while(|&c| c != 0).take(rules::DNS));
        }
        let mut units = [0u16; rules::DNS + 1];
        let mut n = units.len() as u32;
        done(imports::GetComputerNameExW(format, ptr::start_of_mut(&mut units), GuestPtr::of(&mut n)))?;
        copied(&units[..n as usize], 0)
    };
    let (host, domain) = (part("NV Hostname", PHYSICAL_HOST)?, part("NV Domain", PHYSICAL_DOMAIN)?);
    let dot = (!domain.is_empty()).then_some(u16::from(b'.'));
    text(host.iter().copied().chain(dot).chain(domain.iter().copied()))
}

/// Change the names by the full name at `at`: ERROR_INVALID_PARAMETER for a flag
/// or what is no DNS name (DevNotes). `change` gets the other names and the name, while no
/// other thread changes them, and gives the names to store, if they are others.
fn change<T: Char>(at: GuestPtr<T>, flags: u32, change: impl FnOnce(&Units, &[u16]) -> R<Option<Units>>) -> Win32 {
    let change = || {
        let name = Text::optional(at)?.ok_or(Win32::INVALID_PARAMETER)?;
        let name = name.units();
        if flags != 0 || name.len() > rules::DNS || !rules::full(name) {
            return Err(Win32::INVALID_PARAMETER);
        }
        let _names = NAMES.write();
        let key = Key::open(rules::ALTERNATES, KEY_QUERY_VALUE | KEY_SET_VALUE)?;
        match change(&key.alternates()?, name)? {
            Some(names) => key.store(names),
            None => Ok(()),
        }
    };
    change().err().unwrap_or(Win32::SUCCESS)
}

/// `names` without `name`; ERROR_NOT_FOUND when it is not there.
fn without(names: &Units, name: &[u16]) -> R<Units> {
    let rest = list(names, |s| !rules::same(s, name))?;
    if rest.len() == names.len() { Err(Win32::NOT_FOUND) } else { Ok(rest) }
}

fn add<T: Char>(host: GuestPtr<T>, flags: u32) -> Win32 {
    change(host, flags, |names, name| {
        if rules::strings(names).any(|s| rules::same(s, name)) {
            return Ok(None);
        }
        text(names.iter().copied().chain(name.iter().copied()).chain([0])).map(Some)
    })
}

fn remove<T: Char>(host: GuestPtr<T>, flags: u32) -> Win32 {
    change(host, flags, |names, name| without(names, name).map(Some))
}

fn set_primary<T: Char>(host: GuestPtr<T>, flags: u32) -> Win32 {
    change(host, flags, |names, name| {
        let rest = without(names, name)?;
        let before = primary()?;
        let (host, domain) = rules::split(name);
        for (format, part) in [(PHYSICAL_HOST, host), (PHYSICAL_DOMAIN, domain)] {
            let part = Text::ended(copied(part, 1)?);
            done(imports::SetComputerNameExW(format, part.ptr()))?;
        }
        text(rest.iter().copied().chain(before.iter().copied()).chain([0])).map(Some)
    })
}

/// `DWORD AddLocalAlternateComputerNameW(LPCWSTR lpDnsFQHostname, ULONG
/// ulFlags)`: another full DNS name; one it has already stays once (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn AddLocalAlternateComputerNameW(host: GuestPtr<u16>, flags: u32) -> Win32 {
    add(host, flags)
}

/// `DWORD AddLocalAlternateComputerNameA(LPCSTR lpDnsFQHostname, ULONG ulFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn AddLocalAlternateComputerNameA(host: GuestPtr<u8>, flags: u32) -> Win32 {
    add(host, flags)
}

/// `DWORD RemoveLocalAlternateComputerNameW(LPCWSTR lpAltDnsFQHostname, ULONG
/// ulFlags)`: a name that is not there is ERROR_NOT_FOUND (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RemoveLocalAlternateComputerNameW(host: GuestPtr<u16>, flags: u32) -> Win32 {
    remove(host, flags)
}

/// `DWORD RemoveLocalAlternateComputerNameA(LPCSTR lpAltDnsFQHostname, ULONG ulFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn RemoveLocalAlternateComputerNameA(host: GuestPtr<u8>, flags: u32) -> Win32 {
    remove(host, flags)
}

/// `DWORD SetLocalPrimaryComputerNameW(LPCWSTR lpAltDnsFQHostname, ULONG
/// ulFlags)`: an alternate name becomes the computer's after the next start,
/// and the one it had an alternate (Learn, of `NetSetPrimaryComputerName`). A
/// name that is no alternate is ERROR_NOT_FOUND (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetLocalPrimaryComputerNameW(host: GuestPtr<u16>, flags: u32) -> Win32 {
    set_primary(host, flags)
}

/// `DWORD SetLocalPrimaryComputerNameA(LPCSTR lpAltDnsFQHostname, ULONG ulFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn SetLocalPrimaryComputerNameA(host: GuestPtr<u8>, flags: u32) -> Win32 {
    set_primary(host, flags)
}

/// `COMPUTER_NAME_TYPE`: `PrimaryComputerName`, `AlternateComputerNames` and
/// `AllComputerNames`, or an error.
const PRIMARY: u32 = 0;
const OTHERS: u32 = 1;
const ALL: u32 = 2;

/// The names of `kind`, each with its NUL, and one more NUL.
fn names(kind: u32) -> R<Units> {
    let _names = NAMES.read();
    let mut out = empty();
    if kind != OTHERS {
        out = text(primary()?.iter().copied().chain([0]))?;
    }
    if kind != PRIMARY {
        let others = Key::open(rules::ALTERNATES, KEY_QUERY_VALUE)?.alternates()?;
        out = text(out.iter().chain(others.iter()).copied())?;
    }
    if out.is_empty() {
        out = text([0])?;
    }
    text(out.iter().copied().chain([0]))
}

/// `EnumerateLocalComputerNames`, in either character.
fn enumerate<T: Char>(kind: u32, flags: u32, out: GuestPtr<T>, size: GuestPtr<u32>) -> Win32 {
    if size.is_null() || kind > ALL || flags != 0 {
        return Win32::INVALID_PARAMETER;
    }
    let room = size.read_once() as usize;
    size.probe_write();
    touch_room(GuestSlice::new(out, room));
    let all = match names(kind).and_then(|names| T::of(&names)) {
        Ok(all) => all,
        Err(e) => return e,
    };
    size.write(all.len() as u32);
    if out.is_null() || room < all.len() {
        return Win32::MORE_DATA;
    }
    put(out, &all);
    Win32::SUCCESS
}

/// `DWORD EnumerateLocalComputerNamesW(COMPUTER_NAME_TYPE NameType, ULONG
/// ulFlags, LPWSTR lpDnsFQHostname, LPDWORD nSize)`: the names one after
/// another, ended by an empty one. A short buffer is ERROR_MORE_DATA, and
/// `nSize` gets the units written or needed, every NUL counted. The whole
/// contract is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn EnumerateLocalComputerNamesW(
    kind: u32,
    flags: u32,
    out: GuestPtr<u16>,
    size: GuestPtr<u32>,
) -> Win32 {
    enumerate(kind, flags, out, size)
}

/// `DWORD EnumerateLocalComputerNamesA(COMPUTER_NAME_TYPE NameType, ULONG
/// ulFlags, LPSTR lpDnsFQHostname, LPDWORD nSize)`: `nSize` in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn EnumerateLocalComputerNamesA(
    kind: u32,
    flags: u32,
    out: GuestPtr<u8>,
    size: GuestPtr<u32>,
) -> Win32 {
    enumerate(kind, flags, out, size)
}

/// `BOOL DnsHostnameToComputerNameW(LPCWSTR Hostname, LPWSTR ComputerName,
/// LPDWORD nSize)`: kernelbase's `DnsHostnameToComputerNameExW` has the rules.
#[unsafe(no_mangle)]
pub extern "system" fn DnsHostnameToComputerNameW(host: GuestPtr<u16>, out: GuestPtr<u16>, size: GuestPtr<u32>) -> u32 {
    imports::DnsHostnameToComputerNameExW(host, out, size)
}

/// `BOOL DnsHostnameToComputerNameA(LPCSTR Hostname, LPSTR ComputerName,
/// LPDWORD nSize)`: `nSize` in bytes, which a short buffer leaves as it was,
/// against Learn (D1416).
#[unsafe(no_mangle)]
pub extern "system" fn DnsHostnameToComputerNameA(host: GuestPtr<u8>, out: GuestPtr<u8>, size: GuestPtr<u32>) -> u32 {
    let convert = || {
        let size = given(size)?;
        let mut units = [0u16; rules::NETBIOS + 1];
        let mut n = units.len() as u32;
        {
            let host = Text::optional(host)?;
            let (to, n) = (ptr::start_of_mut(&mut units), GuestPtr::of(&mut n));
            done(imports::DnsHostnameToComputerNameExW(ptr_of(&host), to, n))?;
        }
        let room = size.read_once();
        size.probe_write();
        // The name with its NUL.
        let len = answer(&units[..=n as usize], GuestSlice::new(out, room as usize))?.ok_or(Win32::MORE_DATA)?;
        size.write(len as u32 - 1);
        Ok(())
    };
    touch(host);
    boolean(convert())
}

/// `text` in the ANSI code page to `out`, when it fits: its bytes.
fn answer(text: &[u16], out: GuestSlice<u8>) -> R<Option<usize>> {
    touch_room(out);
    let bytes = narrowed(crate::text::ACP, text)?;
    if out.is_null() || bytes.len() > out.len() {
        return Ok(None);
    }
    put(out.ptr(), &bytes);
    Ok(Some(bytes.len()))
}

/// `BOOL GetNamedPipeClientComputerNameA(HANDLE Pipe, LPSTR
/// ClientComputerName, ULONG ClientComputerNameLength)`: the length in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn GetNamedPipeClientComputerNameA(pipe: FileHandle, out: GuestPtr<u8>, length: u32) -> u32 {
    let name = || {
        let mut units = [0u16; rules::DNS + 1];
        let size = size_of_val(&units) as u32;
        done(imports::GetNamedPipeClientComputerNameW(pipe, ptr::start_of_mut(&mut units), size))?;
        let n = units.iter().position(|&c| c == 0).map_or(units.len(), |i| i + 1);
        answer(&units[..n], GuestSlice::new(out, length as usize))?.ok_or(Win32::INSUFFICIENT_BUFFER)?;
        Ok(())
    };
    boolean(name())
}
