//! The computer's names (D1305). A program may set them, for the prefix only
//! and never the host's: `SetComputerName` and its relatives write the names
//! of the next start to the registry, as on Windows, and `GetComputerName`
//! and its relatives tell those of this one. The first change after a start
//! keeps the names in use in the volatile key `ActiveComputerName`, which the
//! host's restart takes away (`docs/registry.md`). With no name set the
//! computer is `MINWINE`, as in the environment's `COMPUTERNAME` (D37).
//!
//! `COMPUTERNAME`, `USERDOMAIN` and Winsock's `gethostname` do not follow a
//! change (`limit computer-name-readers`).

use nt_types::registry::{disposition, options as ko};
use rtl::computername as rules;

use crate::answer::*;
use crate::handle::FileHandle;
use crate::pipe::{AttributeOf, attribute};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::registry;
use crate::text::*;
use crate::touch;

const DEFAULT: &str = "MINWINE";

/// `ERROR_INVALID_COMPUTERNAME`.
const INVALID_COMPUTERNAME: Win32 = Win32(1210);
/// `ERROR_PIPE_LOCAL`.
const PIPE_LOCAL: Win32 = Win32(229);

/// `COMPUTER_NAME_FORMAT`'s physical forms.
const PHYSICAL_NETBIOS: u32 = 4;
const PHYSICAL_HOST: u32 = 5;
const PHYSICAL_DOMAIN: u32 = 6;
/// `SCEX2_ALT_NETBIOS_NAME`.
const ALT_NETBIOS_NAME: u32 = 1;

/// A name in UTF-16 units: a host and a domain with their period fit.
struct Name {
    units: [u16; rules::LABEL + 1 + rules::DNS],
    n: usize,
}

impl Name {
    fn new(units: impl IntoIterator<Item = u16>) -> Name {
        let mut name = Name { units: [0; _], n: 0 };
        for (to, c) in name.units.iter_mut().zip(units) {
            *to = c;
            name.n += 1;
        }
        name
    }

    fn get(&self) -> &[u16] {
        &self.units[..self.n]
    }

    /// The program's name at `at`: `ERROR_INVALID_PARAMETER` for NULL and for one that is
    /// longer than any name.
    fn read<T: Char>(at: GuestPtr<T>) -> R<Name> {
        let name = Text::new(given(at)?)?;
        if name.units().len() > rules::DNS {
            return Err(Win32::INVALID_PARAMETER);
        }
        Ok(Name::new(name.units().iter().copied()))
    }

    /// The name and a NUL to `room`, and its length to `size`. A short buffer, or none, fails
    /// with `short`, and the size tells what it needs.
    fn give<T: Char>(&self, room: GuestSlice<T>, size: GuestPtr<u32>, short: Win32) -> R<()> {
        let told = answer(self.get(), room)?;
        size.write(told);
        if told as usize > room.len() { Err(short) } else { Ok(()) }
    }
}

/// The program's room for a name, whose size is at `size`: both can be written.
fn room_for<T: Char>(out: GuestPtr<T>, size: GuestPtr<u32>) -> GuestSlice<T> {
    size.probe_write();
    let room = room_at(out, size.read());
    touch_room(room);
    room
}

/// The names the registry holds.
#[derive(Clone, Copy)]
enum Which {
    NetBios,
    Host,
    Domain,
}

const ALL: [Which; 3] = [Which::NetBios, Which::Host, Which::Domain];

impl Which {
    /// The name of the next start: its key below `CurrentControlSet` and value.
    fn next(self) -> (&'static str, &'static str) {
        match self {
            Which::NetBios => (rules::NEXT, "ComputerName"),
            Which::Host => (rules::TCPIP, "NV Hostname"),
            Which::Domain => (rules::TCPIP, "NV Domain"),
        }
    }

    /// The value of the volatile key: the first as on Windows, the others
    /// minwine's.
    fn active(self) -> &'static str {
        match self {
            Which::NetBios => "ComputerName",
            Which::Host => "Hostname",
            Which::Domain => "Domain",
        }
    }

    fn stored(self, key: &str, value: &str) -> Option<Name> {
        let mut name = Name::new([]);
        name.n = registry::system_text(key, value, &mut name.units[..rules::DNS])?;
        // Only the domain may be empty.
        (name.n != 0 || matches!(self, Which::Domain)).then_some(name)
    }

    /// The name the next start has.
    fn of_next_start(self) -> Name {
        let (key, value) = self.next();
        self.stored(key, value).unwrap_or_else(|| match self {
            Which::Domain => Name::new([]),
            _ => Name::new(DEFAULT.encode_utf16()),
        })
    }

    /// The name in use.
    fn current(self) -> Name {
        self.stored(rules::ACTIVE, self.active()).unwrap_or_else(|| self.of_next_start())
    }

    fn set(self, name: &[u16]) -> R<()> {
        let (key, value) = self.next();
        registry::set_system_text(key, 0, &[(value, name)]).map(|_| ())
    }
}

/// Before the first change since the start: keep the names in use.
fn keep_current() -> R<()> {
    let names = ALL.map(Which::of_next_start);
    let made = registry::set_system_text(rules::ACTIVE, ko::VOLATILE, &[])?;
    if made == disposition::CREATED_NEW_KEY {
        let values: [_; 3] = core::array::from_fn(|i| (ALL[i].active(), names[i].get()));
        registry::set_system_text(rules::ACTIVE, ko::VOLATILE, &values)?;
    }
    Ok(())
}

/// Change the names of the next start.
fn change(names: &[(Which, &[u16])]) -> R<()> {
    keep_current()?;
    names.iter().try_for_each(|(which, name)| which.set(name))
}

/// The name in use of a `COMPUTER_NAME_FORMAT`: no cluster, so the physical
/// forms are the others.
fn of_format(format: u32) -> Option<Name> {
    Some(match format {
        0 | PHYSICAL_NETBIOS => Which::NetBios.current(),
        1 | PHYSICAL_HOST => Which::Host.current(),
        2 | PHYSICAL_DOMAIN => Which::Domain.current(),
        3 | 7 => {
            let (host, domain) = (Which::Host.current(), Which::Domain.current());
            let dot = (domain.n != 0).then_some(u16::from(b'.'));
            Name::new(host.get().iter().copied().chain(dot).chain(domain.get().iter().copied()))
        }
        _ => return None,
    })
}

fn get<T: Char>(out: GuestPtr<T>, size: GuestPtr<u32>) -> R<()> {
    let room = room_for(out, size);
    Which::NetBios.current().give(room, size, BUFFER_OVERFLOW)
}

/// `BOOL GetComputerNameW(LPWSTR lpBuffer, LPDWORD nSize)`: the NetBIOS name;
/// a short buffer is `ERROR_BUFFER_OVERFLOW` with the size it needs (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetComputerNameW(out: GuestPtr<u16>, size: GuestPtr<u32>) -> u32 {
    boolean(get(out, size))
}

/// `BOOL GetComputerNameA(LPSTR lpBuffer, LPDWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetComputerNameA(out: GuestPtr<u8>, size: GuestPtr<u32>) -> u32 {
    boolean(get(out, size))
}

fn get_ex<T: Char>(format: u32, out: GuestPtr<T>, size: GuestPtr<u32>) -> R<()> {
    let room = room_for(out, given(size)?);
    if out.is_null() && size.read() != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    of_format(format).ok_or(Win32::INVALID_PARAMETER)?.give(room, size, Win32::MORE_DATA)
}

/// `BOOL GetComputerNameExW(COMPUTER_NAME_FORMAT NameType, LPWSTR lpBuffer,
/// LPDWORD nSize)`: a short buffer is `ERROR_MORE_DATA` with the size it needs,
/// the NUL included (Learn). No size, and a size without a buffer, are
/// `ERROR_INVALID_PARAMETER` (D1416).
#[unsafe(no_mangle)]
pub extern "system" fn GetComputerNameExW(format: u32, out: GuestPtr<u16>, size: GuestPtr<u32>) -> u32 {
    boolean(get_ex(format, out, size))
}

/// `BOOL GetComputerNameExA(COMPUTER_NAME_FORMAT NameType, LPSTR lpBuffer, LPDWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetComputerNameExA(format: u32, out: GuestPtr<u8>, size: GuestPtr<u32>) -> u32 {
    boolean(get_ex(format, out, size))
}

/// The NetBIOS name after the next start. A name too long or with a character no name may
/// have is `ERROR_INVALID_PARAMETER`; what is only outside Learn's standard set is taken
/// (D1416). NULL and spaces at an end are refused, the name is kept in upper case, and the
/// DNS host name stays (all inferred).
fn set_netbios(name: &Name) -> R<()> {
    if !rules::netbios(name.get()) {
        return Err(Win32::INVALID_PARAMETER);
    }
    let upper = Name::new(name.get().iter().map(|&c| rtl::case::upcase(c)));
    change(&[(Which::NetBios, upper.get())])
}

/// `BOOL SetComputerNameW(LPCWSTR lpComputerName)`
#[unsafe(no_mangle)]
pub extern "system" fn SetComputerNameW(name: GuestPtr<u16>) -> u32 {
    boolean(Name::read(name).and_then(|name| set_netbios(&name)))
}

/// `BOOL SetComputerNameA(LPCSTR lpComputerName)`
#[unsafe(no_mangle)]
pub extern "system" fn SetComputerNameA(name: GuestPtr<u8>) -> u32 {
    boolean(Name::read(name).and_then(|name| set_netbios(&name)))
}

/// The DNS suffix, the host name with the NetBIOS name it gives, or the NetBIOS name alone,
/// after the next start. Another type and a name Learn does not allow are
/// `ERROR_INVALID_PARAMETER`, as is a host name without a NetBIOS name (the code is
/// inferred).
fn set_ex<T: Char>(format: u32, name: GuestPtr<T>) -> R<()> {
    let name = Name::read(name)?;
    let units = name.get();
    match format {
        PHYSICAL_NETBIOS => set_netbios(&name),
        PHYSICAL_HOST if rules::host(units) => {
            let short = rtl::shortname::computer_name(units.iter().copied());
            let (short, n) = short.ok_or(Win32::INVALID_PARAMETER)?;
            change(&[(Which::Host, units), (Which::NetBios, &short[..n])])
        }
        PHYSICAL_DOMAIN if rules::domain(units) => change(&[(Which::Domain, units)]),
        _ => Err(Win32::INVALID_PARAMETER),
    }
}

/// `BOOL SetComputerNameExW(COMPUTER_NAME_FORMAT NameType, LPCWSTR lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn SetComputerNameExW(format: u32, name: GuestPtr<u16>) -> u32 {
    boolean(set_ex(format, name))
}

/// `BOOL SetComputerNameExA(COMPUTER_NAME_FORMAT NameType, LPCSTR lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn SetComputerNameExA(format: u32, name: GuestPtr<u8>) -> u32 {
    boolean(set_ex(format, name))
}

/// `BOOL SetComputerNameEx2W(COMPUTER_NAME_FORMAT NameType, DWORD Flags,
/// LPCWSTR lpBuffer)`: `SetComputerNameExW` with flags; only the SDK's header
/// tells of it. `SCEX2_ALT_NETBIOS_NAME` has no documented meaning and is
/// `ERROR_NOT_SUPPORTED`; another flag is `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetComputerNameEx2W(format: u32, flags: u32, name: GuestPtr<u16>) -> u32 {
    boolean(match flags {
        0 => set_ex(format, name),
        ALT_NETBIOS_NAME => Err(Win32::NOT_SUPPORTED),
        _ => Err(Win32::INVALID_PARAMETER),
    })
}

/// `BOOL DnsHostnameToComputerNameExW(LPCWSTR Hostname, LPWSTR ComputerName,
/// LPDWORD nSize)`: the leftmost label cut to 15 characters. A short buffer is
/// `ERROR_MORE_DATA` with the size it needs, the NUL not counted (Learn, of
/// `DnsHostnameToComputerName`); a name that is none is
/// `ERROR_INVALID_COMPUTERNAME`, and so is NULL (D1416).
#[unsafe(no_mangle)]
pub extern "system" fn DnsHostnameToComputerNameExW(
    host: GuestPtr<u16>,
    out: GuestPtr<u16>,
    size: GuestPtr<u32>,
) -> u32 {
    let convert = || {
        if host.is_null() {
            return Err(INVALID_COMPUTERNAME);
        }
        touch!(host);
        let room = room_for(out, given(size)?);
        let host = Text::new(host)?;
        let (name, n) = rtl::shortname::computer_name(host.units().iter().copied()).ok_or(INVALID_COMPUTERNAME)?;
        let told = answer(&name[..n], room)?;
        size.write(n as u32);
        if told as usize > room.len() { Err(Win32::MORE_DATA) } else { Ok(()) }
    };
    boolean(convert())
}

/// `BOOL GetNamedPipeClientComputerNameW(HANDLE Pipe, LPWSTR
/// ClientComputerName, ULONG ClientComputerNameLength)`: the name of the
/// computer a client called from. Every client of a minwine pipe is on this
/// one, which is `ERROR_PIPE_LOCAL` (inferred from that code's text); a pipe
/// without a client fails as `GetNamedPipeClientProcessId`. A name set as the
/// connection's attribute `ClientComputerName` is told.
#[unsafe(no_mangle)]
pub extern "system" fn GetNamedPipeClientComputerNameW(pipe: FileHandle, out: GuestPtr<u8>, length: u32) -> u32 {
    let get = |name: &core::ffi::CStr, value| {
        let name = name.to_bytes_with_nul();
        attribute(pipe, AttributeOf::Connection, GuestSlice::new(ptr::start_of(name), name.len()), value).map(|_| ())
    };
    let mut pid = 0u32;
    let process = get(c"ClientProcessId", GuestSlice::new(GuestPtr::of(&mut pid).cast(), size_of::<u32>()));
    boolean(process.and_then(|()| {
        get(c"ClientComputerName", GuestSlice::new(out, length as usize)).map_err(|e| match e {
            Win32::NOT_FOUND => PIPE_LOCAL,
            e => e,
        })
    }))
}
