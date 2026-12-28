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

use guest_common::ptr::{self, GuestPtr, GuestSlice, addr_of, write_u32};
use nt_types::registry::{disposition, options as ko};
use nt_types::{Ptr, narrow, wide};
use rtl::computername as rules;

use crate::answer::*;
use crate::base::{self, TRUE, Wide, err, fail};
use crate::handle::FileHandle;
use crate::pipe::{AttributeOf, attribute};
use crate::registry;

const DEFAULT: &str = "MINWINE";

/// `ERROR_INVALID_COMPUTERNAME`.
const INVALID_COMPUTERNAME: u32 = 1210;
/// `ERROR_PIPE_LOCAL`.
const PIPE_LOCAL: u32 = 229;
/// `ERROR_NOT_FOUND`.
const NOT_FOUND: u32 = 1168;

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

    /// The caller's NUL-terminated string: `None` for NULL and for one that is
    /// longer than any name.
    fn read(at: u64) -> Option<Name> {
        if at == 0 {
            return None;
        }
        let n = ptr::wcslen(at);
        (n <= rules::DNS).then(|| Name::new(GuestSlice::new(GuestPtr::<u16>::new(at), n).iter()))
    }

    /// The name to `out` with a NUL when the `size` units there hold it. A
    /// short buffer, or none, fails with `short` and the size needed.
    fn give(&self, out: u64, size: u64, short: u32) -> u32 {
        if ptr::read_u32(size) as usize <= self.n || out == 0 {
            write_u32(size, self.n as u32 + 1);
            return fail(short);
        }
        let out = GuestPtr::<u16>::new(out);
        for (i, &c) in self.get().iter().chain(&[0]).enumerate() {
            out.add(i).write(c);
        }
        write_u32(size, self.n as u32);
        TRUE
    }

    /// As [`Name::give`], in bytes of the ANSI code page.
    fn give_ansi(&mut self, out: u64, size: u64, short: u32) -> u32 {
        let have = if out == 0 { 0 } else { ptr::read_u32(size) as usize };
        let n = base::to_ansi(addr_of(&mut self.units), self.n, out, have);
        write_u32(size, n as u32);
        if n >= have { fail(short) } else { TRUE }
    }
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

    fn set(self, name: &[u16]) -> Result<(), u32> {
        let (key, value) = self.next();
        registry::set_system_text(key, 0, &[(value, name)]).map(|_| ())
    }
}

/// Before the first change since the start: keep the names in use.
fn keep_current() -> Result<(), u32> {
    let names = ALL.map(Which::of_next_start);
    let made = registry::set_system_text(rules::ACTIVE, ko::VOLATILE, &[])?;
    if made == disposition::CREATED_NEW_KEY {
        let values: [_; 3] = core::array::from_fn(|i| (ALL[i].active(), names[i].get()));
        registry::set_system_text(rules::ACTIVE, ko::VOLATILE, &values)?;
    }
    Ok(())
}

/// Change the names of the next start.
fn change(names: &[(Which, &[u16])]) -> u32 {
    let r = keep_current().and_then(|()| names.iter().try_for_each(|(which, name)| which.set(name)));
    match r {
        Ok(()) => TRUE,
        Err(e) => fail(e),
    }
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

/// `BOOL GetComputerNameW(LPWSTR lpBuffer, LPDWORD nSize)`: the NetBIOS name;
/// a short buffer is `ERROR_BUFFER_OVERFLOW` with the size it needs (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetComputerNameW(out: Ptr, size: Ptr) -> u32 {
    Which::NetBios.current().give(wide(out), wide(size), err::BUFFER_OVERFLOW)
}

/// `BOOL GetComputerNameA(LPSTR lpBuffer, LPDWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetComputerNameA(out: Ptr, size: Ptr) -> u32 {
    Which::NetBios.current().give_ansi(wide(out), wide(size), err::BUFFER_OVERFLOW)
}

/// `BOOL GetComputerNameExW(COMPUTER_NAME_FORMAT NameType, LPWSTR lpBuffer,
/// LPDWORD nSize)`: a short buffer is `ERROR_MORE_DATA` with the size it needs,
/// the NUL included (Learn). No size, and a size without a buffer, are
/// `ERROR_INVALID_PARAMETER` (D1416).
#[unsafe(no_mangle)]
pub extern "system" fn GetComputerNameExW(format: u32, out: Ptr, size: Ptr) -> u32 {
    match of_format(format) {
        Some(n) if room_is_told(out, size) => n.give(wide(out), wide(size), err::MORE_DATA),
        _ => fail(err::INVALID_PARAMETER),
    }
}

fn room_is_told(out: Ptr, size: Ptr) -> bool {
    wide(size) != 0 && (wide(out) != 0 || ptr::read_u32(wide(size)) == 0)
}

/// `BOOL GetComputerNameExA(COMPUTER_NAME_FORMAT NameType, LPSTR lpBuffer, LPDWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetComputerNameExA(format: u32, out: Ptr, size: Ptr) -> u32 {
    match of_format(format) {
        Some(mut n) if room_is_told(out, size) => n.give_ansi(wide(out), wide(size), err::MORE_DATA),
        _ => fail(err::INVALID_PARAMETER),
    }
}

/// `BOOL SetComputerNameW(LPCWSTR lpComputerName)`: the NetBIOS name after the
/// next start. A name too long or with a character no name may have is
/// `ERROR_INVALID_PARAMETER`; what is only outside Learn's standard set is
/// taken (D1416). NULL and spaces at an end are refused, the name is kept in
/// upper case, and the DNS host name stays (all inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetComputerNameW(name: Ptr) -> u32 {
    match Name::read(wide(name)) {
        Some(n) if rules::netbios(n.get()) => set_netbios(&n),
        _ => fail(err::INVALID_PARAMETER),
    }
}

fn set_netbios(name: &Name) -> u32 {
    let upper = Name::new(name.get().iter().map(|&c| rtl::case::upcase(c)));
    change(&[(Which::NetBios, upper.get())])
}

/// `BOOL SetComputerNameA(LPCSTR lpComputerName)`
#[unsafe(no_mangle)]
pub extern "system" fn SetComputerNameA(name: Ptr) -> u32 {
    match Wide::from_ansi(wide(name)) {
        Some(w) => SetComputerNameW(narrow(w.ptr())),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// `BOOL SetComputerNameExW(COMPUTER_NAME_FORMAT NameType, LPCWSTR lpBuffer)`:
/// the DNS suffix, the host name with the NetBIOS name it gives, or the
/// NetBIOS name alone, after the next start. Another type and a name Learn
/// does not allow are `ERROR_INVALID_PARAMETER`, as is a host name without a
/// NetBIOS name (the code is inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetComputerNameExW(format: u32, name: Ptr) -> u32 {
    let Some(n) = Name::read(wide(name)) else { return fail(err::INVALID_PARAMETER) };
    match format {
        PHYSICAL_NETBIOS if rules::netbios(n.get()) => set_netbios(&n),
        PHYSICAL_HOST if rules::host(n.get()) => match rtl::shortname::computer_name(n.get().iter().copied()) {
            Some((short, k)) => change(&[(Which::Host, n.get()), (Which::NetBios, &short[..k])]),
            None => fail(err::INVALID_PARAMETER),
        },
        PHYSICAL_DOMAIN if rules::domain(n.get()) => change(&[(Which::Domain, n.get())]),
        _ => fail(err::INVALID_PARAMETER),
    }
}

/// `BOOL SetComputerNameExA(COMPUTER_NAME_FORMAT NameType, LPCSTR lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn SetComputerNameExA(format: u32, name: Ptr) -> u32 {
    match Wide::from_ansi(wide(name)) {
        Some(w) => SetComputerNameExW(format, narrow(w.ptr())),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// `BOOL SetComputerNameEx2W(COMPUTER_NAME_FORMAT NameType, DWORD Flags,
/// LPCWSTR lpBuffer)`: `SetComputerNameExW` with flags; only the SDK's header
/// tells of it. `SCEX2_ALT_NETBIOS_NAME` has no documented meaning and is
/// `ERROR_NOT_SUPPORTED`; another flag is `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetComputerNameEx2W(format: u32, flags: u32, name: Ptr) -> u32 {
    match flags {
        0 => SetComputerNameExW(format, name),
        ALT_NETBIOS_NAME => fail(err::NOT_SUPPORTED),
        _ => fail(err::INVALID_PARAMETER),
    }
}

/// `BOOL DnsHostnameToComputerNameExW(LPCWSTR Hostname, LPWSTR ComputerName,
/// LPDWORD nSize)`: the leftmost label cut to 15 characters. A short buffer is
/// `ERROR_MORE_DATA` with the size it needs, the NUL not counted (Learn, of
/// `DnsHostnameToComputerName`); a name that is none is
/// `ERROR_INVALID_COMPUTERNAME`, and so is NULL (D1416).
#[unsafe(no_mangle)]
pub extern "system" fn DnsHostnameToComputerNameExW(host: Ptr, out: Ptr, size: Ptr) -> u32 {
    let (host, size) = (wide(host), wide(size));
    if host == 0 {
        return fail(INVALID_COMPUTERNAME);
    }
    if size == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let units = GuestSlice::new(GuestPtr::<u16>::new(host), ptr::wcslen(host));
    let Some((name, n)) = rtl::shortname::computer_name(units.iter()) else { return fail(INVALID_COMPUTERNAME) };
    let r = Name::new(name[..n].iter().copied()).give(wide(out), size, err::MORE_DATA);
    write_u32(size, n as u32);
    r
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
            Win32(NOT_FOUND) => Win32(PIPE_LOCAL),
            e => e,
        })
    }))
}
