//! IPv4, IPv6 and Ethernet addresses to and from ANSI and wide text (Learn's
//! ip2string.h, D1277) over `winsock`'s address text, which `ws2_32` shares.
//!
//! A bad pointer faults in the caller; the `Ex` functions refuse a null one
//! with `STATUS_INVALID_PARAMETER`, as Learn has them. Ports are in network
//! byte order.

use nt_types::socket::Addr;
use nt_types::{NtStatus, Ptr, narrow, wide};
use winsock::{prefix, text};

use crate::ptr::{GuestPtr, Pod, read_u32, write_ptr, write_u32};

/// `CHAR` and `WCHAR`: address text is ASCII in both.
trait Unit: Pod {
    fn of(ascii: u8) -> Self;
    fn unit(self) -> u16;
}

impl Unit for u8 {
    fn of(ascii: u8) -> u8 {
        ascii
    }
    fn unit(self) -> u16 {
        self.into()
    }
}

impl Unit for u16 {
    fn of(ascii: u8) -> u16 {
        ascii.into()
    }
    fn unit(self) -> u16 {
        self
    }
}

/// Write `ascii` and a NUL at `at`; the address of the NUL.
fn put<U: Unit>(at: u64, ascii: &[u8]) -> Ptr {
    let to = GuestPtr::<U>::new(at);
    for (i, &b) in ascii.iter().chain(&[0]).enumerate() {
        to.add(i).write(U::of(b));
    }
    narrow(to.add(ascii.len()).addr())
}

/// `put` for a buffer of `*len` units, which receives the units the text
/// takes with its NUL, fitting or not.
fn put_sized<U: Unit>(at: u64, len: u64, ascii: &[u8]) -> u32 {
    let need = ascii.len() as u32 + 1;
    let room = read_u32(len);
    write_u32(len, need);
    if room < need {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    put::<U>(at, ascii);
    NtStatus::SUCCESS.to_raw()
}

/// The text at `at`, read as far as a parse asks.
fn source<U: Unit>(at: u64) -> impl Fn(usize) -> u16 {
    move |i| GuestPtr::<U>::new(at).add(i).read().unit()
}

/// Store a parsed address and its terminator; a failed parse stores only
/// where it stopped.
fn finish<U: Unit, T: Pod>(parsed: prefix::Parsed<T>, s: u64, terminator: Ptr, address: Ptr) -> u32 {
    let (status, end) = match parsed {
        Ok((v, end)) => {
            GuestPtr::<T>::new(wide(address)).write(v);
            (NtStatus::SUCCESS, end)
        }
        Err(end) => (NtStatus::INVALID_PARAMETER, end),
    };
    write_ptr(wide(terminator), GuestPtr::<U>::new(s).add(end).addr());
    status.to_raw()
}

/// The text of a whole socket address, its scope and port included.
fn put_socket<U: Unit>(a: Addr, s: Ptr, len: Ptr) -> u32 {
    match text::sockaddr_text(&a) {
        Some((out, n)) => put_sized::<U>(wide(s), wide(len), &out[..n]),
        None => NtStatus::INVALID_PARAMETER.to_raw(),
    }
}

fn v4_text<U: Unit>(address: Ptr, s: Ptr) -> Ptr {
    let mut out = [0; 16];
    let n = text::ntop4(GuestPtr::new(wide(address)).read(), &mut out).unwrap_or(0);
    put::<U>(wide(s), &out[..n])
}

fn v6_text<U: Unit>(address: Ptr, s: Ptr) -> Ptr {
    let mut out = [0; 46];
    let n = text::ntop6(GuestPtr::new(wide(address)).read(), &mut out).unwrap_or(0);
    put::<U>(wide(s), &out[..n])
}

fn v4_text_ex<U: Unit>(address: Ptr, port: u16, s: Ptr, len: Ptr) -> u32 {
    if address == 0 || s == 0 || len == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    put_socket::<U>(Addr::v4(GuestPtr::new(wide(address)).read(), u16::from_be(port)), s, len)
}

fn v6_text_ex<U: Unit>(address: Ptr, scope: u32, port: u16, s: Ptr, len: Ptr) -> u32 {
    if address == 0 || s == 0 || len == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    put_socket::<U>(Addr::v6(GuestPtr::new(wide(address)).read(), u16::from_be(port), 0, scope), s, len)
}

fn v4_parse<U: Unit>(s: Ptr, strict: u8, terminator: Ptr, address: Ptr) -> u32 {
    finish::<U, _>(prefix::v4(&source::<U>(wide(s)), 0, strict != 0), wide(s), terminator, address)
}

/// Store the address at `address`, or what a failed parse has of it.
fn put_six(six: &prefix::Six, address: Ptr) {
    let to = GuestPtr::<u8>::new(wide(address));
    for (i, &b) in six.ip[..six.stored].iter().enumerate() {
        to.add(i).write(b);
    }
}

fn v6_parse<U: Unit>(s: Ptr, terminator: Ptr, address: Ptr) -> u32 {
    let six = prefix::v6_stored(&source::<U>(wide(s)), 0);
    put_six(&six, address);
    let (status, end) = match six.end {
        Ok(end) => (NtStatus::SUCCESS, Some(end)),
        Err(end) => (NtStatus::INVALID_PARAMETER, end),
    };
    if let Some(end) = end {
        write_ptr(wide(terminator), GuestPtr::<U>::new(wide(s)).add(end).addr());
    }
    status.to_raw()
}

fn v4_parse_ex<U: Unit>(s: Ptr, strict: u8, address: Ptr, port: Ptr) -> u32 {
    if s == 0 || address == 0 || port == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let Some((ip, p)) = prefix::v4_port(&source::<U>(wide(s)), strict != 0) else {
        return NtStatus::INVALID_PARAMETER.to_raw();
    };
    GuestPtr::<[u8; 4]>::new(wide(address)).write(ip);
    let Some(p) = p else { return NtStatus::INVALID_PARAMETER.to_raw() };
    GuestPtr::<u16>::new(wide(port)).write(p.to_be());
    NtStatus::SUCCESS.to_raw()
}

fn v6_parse_ex<U: Unit>(s: Ptr, address: Ptr, scope: Ptr, port: Ptr) -> u32 {
    if s == 0 || address == 0 || scope == 0 || port == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let (six, rest) = prefix::v6_scope_port(&source::<U>(wide(s)));
    put_six(&six, address);
    let Some((id, p)) = rest else { return NtStatus::INVALID_PARAMETER.to_raw() };
    write_u32(wide(scope), id);
    GuestPtr::<u16>::new(wide(port)).write(p.to_be());
    NtStatus::SUCCESS.to_raw()
}

fn ethernet_text<U: Unit>(address: Ptr, s: Ptr) -> Ptr {
    put::<U>(wide(s), &prefix::ethernet_text(GuestPtr::new(wide(address)).read()))
}

fn ethernet_parse<U: Unit>(s: Ptr, terminator: Ptr, address: Ptr) -> u32 {
    finish::<U, _>(prefix::ethernet(&source::<U>(wide(s))), wide(s), terminator, address)
}

/// `PSTR RtlIpv4AddressToStringA(const IN_ADDR *Addr, PSTR S)`: the NUL's
/// address.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv4AddressToStringA(address: Ptr, s: Ptr) -> Ptr {
    v4_text::<u8>(address, s)
}

/// `PWSTR RtlIpv4AddressToStringW(const IN_ADDR *Addr, PWSTR S)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv4AddressToStringW(address: Ptr, s: Ptr) -> Ptr {
    v4_text::<u16>(address, s)
}

/// `LONG RtlIpv4AddressToStringExA(const IN_ADDR *Address, USHORT Port,
/// PSTR AddressString, PULONG AddressStringLength)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv4AddressToStringExA(address: Ptr, port: u16, s: Ptr, len: Ptr) -> u32 {
    v4_text_ex::<u8>(address, port, s, len)
}

/// `LONG RtlIpv4AddressToStringExW(const IN_ADDR *Address, USHORT Port,
/// PWSTR AddressString, PULONG AddressStringLength)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv4AddressToStringExW(address: Ptr, port: u16, s: Ptr, len: Ptr) -> u32 {
    v4_text_ex::<u16>(address, port, s, len)
}

/// `LONG RtlIpv4StringToAddressA(PCSTR S, BOOLEAN Strict, PCSTR *Terminator,
/// IN_ADDR *Addr)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv4StringToAddressA(s: Ptr, strict: u8, terminator: Ptr, address: Ptr) -> u32 {
    v4_parse::<u8>(s, strict, terminator, address)
}

/// `LONG RtlIpv4StringToAddressW(PCWSTR S, BOOLEAN Strict, PCWSTR
/// *Terminator, IN_ADDR *Addr)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv4StringToAddressW(s: Ptr, strict: u8, terminator: Ptr, address: Ptr) -> u32 {
    v4_parse::<u16>(s, strict, terminator, address)
}

/// `LONG RtlIpv4StringToAddressExA(PCSTR AddressString, BOOLEAN Strict,
/// IN_ADDR *Address, PUSHORT Port)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv4StringToAddressExA(s: Ptr, strict: u8, address: Ptr, port: Ptr) -> u32 {
    v4_parse_ex::<u8>(s, strict, address, port)
}

/// `LONG RtlIpv4StringToAddressExW(PCWSTR AddressString, BOOLEAN Strict,
/// IN_ADDR *Address, PUSHORT Port)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv4StringToAddressExW(s: Ptr, strict: u8, address: Ptr, port: Ptr) -> u32 {
    v4_parse_ex::<u16>(s, strict, address, port)
}

/// `PSTR RtlIpv6AddressToStringA(const IN6_ADDR *Addr, PSTR S)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv6AddressToStringA(address: Ptr, s: Ptr) -> Ptr {
    v6_text::<u8>(address, s)
}

/// `PWSTR RtlIpv6AddressToStringW(const IN6_ADDR *Addr, PWSTR S)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv6AddressToStringW(address: Ptr, s: Ptr) -> Ptr {
    v6_text::<u16>(address, s)
}

/// `LONG RtlIpv6AddressToStringExA(const IN6_ADDR *Address, ULONG ScopeId,
/// USHORT Port, PSTR AddressString, PULONG AddressStringLength)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv6AddressToStringExA(address: Ptr, scope: u32, port: u16, s: Ptr, len: Ptr) -> u32 {
    v6_text_ex::<u8>(address, scope, port, s, len)
}

/// `LONG RtlIpv6AddressToStringExW(const IN6_ADDR *Address, ULONG ScopeId,
/// USHORT Port, PWSTR AddressString, PULONG AddressStringLength)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv6AddressToStringExW(address: Ptr, scope: u32, port: u16, s: Ptr, len: Ptr) -> u32 {
    v6_text_ex::<u16>(address, scope, port, s, len)
}

/// `LONG RtlIpv6StringToAddressA(PCSTR S, PCSTR *Terminator, IN6_ADDR *Addr)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv6StringToAddressA(s: Ptr, terminator: Ptr, address: Ptr) -> u32 {
    v6_parse::<u8>(s, terminator, address)
}

/// `LONG RtlIpv6StringToAddressW(PCWSTR S, PCWSTR *Terminator, IN6_ADDR
/// *Addr)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv6StringToAddressW(s: Ptr, terminator: Ptr, address: Ptr) -> u32 {
    v6_parse::<u16>(s, terminator, address)
}

/// `LONG RtlIpv6StringToAddressExA(PCSTR AddressString, IN6_ADDR *Address,
/// PULONG ScopeId, PUSHORT Port)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv6StringToAddressExA(s: Ptr, address: Ptr, scope: Ptr, port: Ptr) -> u32 {
    v6_parse_ex::<u8>(s, address, scope, port)
}

/// `LONG RtlIpv6StringToAddressExW(PCWSTR AddressString, IN6_ADDR *Address,
/// PULONG ScopeId, PUSHORT Port)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv6StringToAddressExW(s: Ptr, address: Ptr, scope: Ptr, port: Ptr) -> u32 {
    v6_parse_ex::<u16>(s, address, scope, port)
}

/// `PSTR RtlEthernetAddressToStringA(const DL_EUI48 *Addr, PSTR S)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEthernetAddressToStringA(address: Ptr, s: Ptr) -> Ptr {
    ethernet_text::<u8>(address, s)
}

/// `PWSTR RtlEthernetAddressToStringW(const DL_EUI48 *Addr, PWSTR S)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEthernetAddressToStringW(address: Ptr, s: Ptr) -> Ptr {
    ethernet_text::<u16>(address, s)
}

/// `LONG RtlEthernetStringToAddressA(PCSTR S, PCSTR *Terminator, DL_EUI48
/// *Addr)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEthernetStringToAddressA(s: Ptr, terminator: Ptr, address: Ptr) -> u32 {
    ethernet_parse::<u8>(s, terminator, address)
}

/// `LONG RtlEthernetStringToAddressW(PCWSTR S, PCWSTR *Terminator, DL_EUI48
/// *Addr)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEthernetStringToAddressW(s: Ptr, terminator: Ptr, address: Ptr) -> u32 {
    ethernet_parse::<u16>(s, terminator, address)
}
