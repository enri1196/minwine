//! IPv4, IPv6 and Ethernet addresses to and from ANSI and wide text (Learn's
//! ip2string.h, D1277) over `winsock`'s address text, which `ws2_32` shares.
//!
//! A bad pointer faults in the caller; the `Ex` functions refuse a null one
//! with `STATUS_INVALID_PARAMETER`, as Learn has them. Ports are in network
//! byte order.

use nt_types::NtStatus;
use nt_types::socket::Addr;
use winsock::{prefix, text};

use crate::ptr::{GuestPtr, Pod};
use crate::secdesc::code;

/// `IN_ADDR`, `IN6_ADDR` and `DL_EUI48`: bytes in network order.
type V4 = GuestPtr<[u8; 4]>;
type V6 = GuestPtr<[u8; 16]>;
type Ethernet = GuestPtr<[u8; 6]>;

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

/// Write `ascii` and a NUL at `to`; the address of the NUL.
fn put<U: Unit>(to: GuestPtr<U>, ascii: &[u8]) -> GuestPtr<U> {
    for (i, &b) in ascii.iter().chain(&[0]).enumerate() {
        to.add(i).write(U::of(b));
    }
    to.add(ascii.len())
}

/// `put` for a buffer of `*len` units, which receives the units the text
/// takes with its NUL, fitting or not. For IPv4 the text is first, for IPv6 the
/// size (native runs A46 and A47).
fn put_sized<U: Unit>(to: GuestPtr<U>, len: GuestPtr<u32>, ascii: &[u8], text_first: bool) -> Result<(), NtStatus> {
    let need = ascii.len() as u32 + 1;
    if len.read_once() < need {
        len.write(need);
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if text_first {
        put(to, ascii);
    }
    len.write(need);
    if !text_first {
        put(to, ascii);
    }
    Ok(())
}

/// The text at `at`, read as far as a parse asks.
fn source<U: Unit>(at: GuestPtr<U>) -> impl Fn(usize) -> u16 {
    move |i| at.add(i).read().unit()
}

/// Store where a parse stopped, and then its address, if there is one: that order is
/// that of the wide forms in runs A46 and A47, and inferred for the ANSI ones.
fn finish<U: Unit, T: Pod>(
    parsed: prefix::Parsed<T>,
    s: GuestPtr<U>,
    terminator: GuestPtr<GuestPtr<U>>,
    address: GuestPtr<T>,
) -> NtStatus {
    let (Ok((_, end)) | Err(end)) = parsed;
    terminator.write(s.add(end));
    code(parsed.map(|(v, _)| address.write(v)).map_err(|_| NtStatus::INVALID_PARAMETER))
}

/// The text of a whole socket address, its scope and port included.
fn put_socket<U: Unit>(a: Addr, s: GuestPtr<U>, len: GuestPtr<u32>, text_first: bool) -> NtStatus {
    let text = text::sockaddr_text(&a).ok_or(NtStatus::INVALID_PARAMETER);
    code(text.and_then(|(out, n)| put_sized(s, len, &out[..n], text_first)))
}

fn v4_text<U: Unit>(address: V4, s: GuestPtr<U>) -> GuestPtr<U> {
    let mut out = [0; 16];
    let n = text::ntop4(address.read(), &mut out).unwrap_or(0);
    put(s, &out[..n])
}

fn v6_text<U: Unit>(address: V6, s: GuestPtr<U>) -> GuestPtr<U> {
    let mut out = [0; 46];
    let n = text::ntop6(address.read(), &mut out).unwrap_or(0);
    put(s, &out[..n])
}

fn v4_text_ex<U: Unit>(address: V4, port: u16, s: GuestPtr<U>, len: GuestPtr<u32>) -> NtStatus {
    if address.is_null() || s.is_null() || len.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    put_socket(Addr::v4(address.read(), u16::from_be(port)), s, len, true)
}

fn v6_text_ex<U: Unit>(address: V6, scope: u32, port: u16, s: GuestPtr<U>, len: GuestPtr<u32>) -> NtStatus {
    if address.is_null() || s.is_null() || len.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    put_socket(Addr::v6(address.read(), u16::from_be(port), 0, scope), s, len, false)
}

fn v4_parse<U: Unit>(s: GuestPtr<U>, strict: u8, terminator: GuestPtr<GuestPtr<U>>, address: V4) -> NtStatus {
    finish(prefix::v4(&source(s), 0, strict != 0), s, terminator, address)
}

/// Store the address at `address`, or what a failed parse has of it.
fn put_six(six: &prefix::Six, address: V6) {
    for (i, &b) in six.ip[..six.stored].iter().enumerate() {
        address.cast::<u8>().add(i).write(b);
    }
}

fn v6_parse<U: Unit>(s: GuestPtr<U>, terminator: GuestPtr<GuestPtr<U>>, address: V6) -> NtStatus {
    let six = prefix::v6_stored(&source(s), 0);
    put_six(&six, address);
    let (status, end) = match six.end {
        Ok(end) => (NtStatus::SUCCESS, Some(end)),
        Err(end) => (NtStatus::INVALID_PARAMETER, end),
    };
    if let Some(end) = end {
        terminator.write(s.add(end));
    }
    status
}

fn v4_parse_ex<U: Unit>(s: GuestPtr<U>, strict: u8, address: V4, port: GuestPtr<u16>) -> NtStatus {
    if s.is_null() || address.is_null() || port.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    let Some((ip, p)) = prefix::v4_port(&source(s), strict != 0) else { return NtStatus::INVALID_PARAMETER };
    address.write(ip);
    let Some(p) = p else { return NtStatus::INVALID_PARAMETER };
    port.write(p.to_be());
    NtStatus::SUCCESS
}

fn v6_parse_ex<U: Unit>(s: GuestPtr<U>, address: V6, scope: GuestPtr<u32>, port: GuestPtr<u16>) -> NtStatus {
    if s.is_null() || address.is_null() || scope.is_null() || port.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    let (six, rest) = prefix::v6_scope_port(&source(s));
    put_six(&six, address);
    let Some((id, p)) = rest else { return NtStatus::INVALID_PARAMETER };
    // In this order (native run A47).
    port.write(p.to_be());
    scope.write(id);
    NtStatus::SUCCESS
}

fn ethernet_text<U: Unit>(address: Ethernet, s: GuestPtr<U>) -> GuestPtr<U> {
    put(s, &prefix::ethernet_text(address.read()))
}

fn ethernet_parse<U: Unit>(s: GuestPtr<U>, terminator: GuestPtr<GuestPtr<U>>, address: Ethernet) -> NtStatus {
    finish(prefix::ethernet(&source(s)), s, terminator, address)
}

/// `PSTR RtlIpv4AddressToStringA(const IN_ADDR *Addr, PSTR S)`: the NUL's
/// address.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv4AddressToStringA(address: V4, s: GuestPtr<u8>) -> GuestPtr<u8> {
    v4_text(address, s)
}

/// `PWSTR RtlIpv4AddressToStringW(const IN_ADDR *Addr, PWSTR S)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv4AddressToStringW(address: V4, s: GuestPtr<u16>) -> GuestPtr<u16> {
    v4_text(address, s)
}

/// `LONG RtlIpv4AddressToStringExA(const IN_ADDR *Address, USHORT Port,
/// PSTR AddressString, PULONG AddressStringLength)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv4AddressToStringExA(
    address: V4,
    port: u16,
    s: GuestPtr<u8>,
    len: GuestPtr<u32>,
) -> NtStatus {
    v4_text_ex(address, port, s, len)
}

/// `LONG RtlIpv4AddressToStringExW(const IN_ADDR *Address, USHORT Port,
/// PWSTR AddressString, PULONG AddressStringLength)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv4AddressToStringExW(
    address: V4,
    port: u16,
    s: GuestPtr<u16>,
    len: GuestPtr<u32>,
) -> NtStatus {
    v4_text_ex(address, port, s, len)
}

/// `LONG RtlIpv4StringToAddressA(PCSTR S, BOOLEAN Strict, PCSTR *Terminator,
/// IN_ADDR *Addr)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv4StringToAddressA(
    s: GuestPtr<u8>,
    strict: u8,
    terminator: GuestPtr<GuestPtr<u8>>,
    address: V4,
) -> NtStatus {
    v4_parse(s, strict, terminator, address)
}

/// `LONG RtlIpv4StringToAddressW(PCWSTR S, BOOLEAN Strict, PCWSTR
/// *Terminator, IN_ADDR *Addr)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv4StringToAddressW(
    s: GuestPtr<u16>,
    strict: u8,
    terminator: GuestPtr<GuestPtr<u16>>,
    address: V4,
) -> NtStatus {
    v4_parse(s, strict, terminator, address)
}

/// `LONG RtlIpv4StringToAddressExA(PCSTR AddressString, BOOLEAN Strict,
/// IN_ADDR *Address, PUSHORT Port)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv4StringToAddressExA(
    s: GuestPtr<u8>,
    strict: u8,
    address: V4,
    port: GuestPtr<u16>,
) -> NtStatus {
    v4_parse_ex(s, strict, address, port)
}

/// `LONG RtlIpv4StringToAddressExW(PCWSTR AddressString, BOOLEAN Strict,
/// IN_ADDR *Address, PUSHORT Port)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv4StringToAddressExW(
    s: GuestPtr<u16>,
    strict: u8,
    address: V4,
    port: GuestPtr<u16>,
) -> NtStatus {
    v4_parse_ex(s, strict, address, port)
}

/// `PSTR RtlIpv6AddressToStringA(const IN6_ADDR *Addr, PSTR S)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv6AddressToStringA(address: V6, s: GuestPtr<u8>) -> GuestPtr<u8> {
    v6_text(address, s)
}

/// `PWSTR RtlIpv6AddressToStringW(const IN6_ADDR *Addr, PWSTR S)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv6AddressToStringW(address: V6, s: GuestPtr<u16>) -> GuestPtr<u16> {
    v6_text(address, s)
}

/// `LONG RtlIpv6AddressToStringExA(const IN6_ADDR *Address, ULONG ScopeId,
/// USHORT Port, PSTR AddressString, PULONG AddressStringLength)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv6AddressToStringExA(
    address: V6,
    scope: u32,
    port: u16,
    s: GuestPtr<u8>,
    len: GuestPtr<u32>,
) -> NtStatus {
    v6_text_ex(address, scope, port, s, len)
}

/// `LONG RtlIpv6AddressToStringExW(const IN6_ADDR *Address, ULONG ScopeId,
/// USHORT Port, PWSTR AddressString, PULONG AddressStringLength)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv6AddressToStringExW(
    address: V6,
    scope: u32,
    port: u16,
    s: GuestPtr<u16>,
    len: GuestPtr<u32>,
) -> NtStatus {
    v6_text_ex(address, scope, port, s, len)
}

/// `LONG RtlIpv6StringToAddressA(PCSTR S, PCSTR *Terminator, IN6_ADDR *Addr)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv6StringToAddressA(
    s: GuestPtr<u8>,
    terminator: GuestPtr<GuestPtr<u8>>,
    address: V6,
) -> NtStatus {
    v6_parse(s, terminator, address)
}

/// `LONG RtlIpv6StringToAddressW(PCWSTR S, PCWSTR *Terminator, IN6_ADDR
/// *Addr)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv6StringToAddressW(
    s: GuestPtr<u16>,
    terminator: GuestPtr<GuestPtr<u16>>,
    address: V6,
) -> NtStatus {
    v6_parse(s, terminator, address)
}

/// `LONG RtlIpv6StringToAddressExA(PCSTR AddressString, IN6_ADDR *Address,
/// PULONG ScopeId, PUSHORT Port)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv6StringToAddressExA(
    s: GuestPtr<u8>,
    address: V6,
    scope: GuestPtr<u32>,
    port: GuestPtr<u16>,
) -> NtStatus {
    v6_parse_ex(s, address, scope, port)
}

/// `LONG RtlIpv6StringToAddressExW(PCWSTR AddressString, IN6_ADDR *Address,
/// PULONG ScopeId, PUSHORT Port)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIpv6StringToAddressExW(
    s: GuestPtr<u16>,
    address: V6,
    scope: GuestPtr<u32>,
    port: GuestPtr<u16>,
) -> NtStatus {
    v6_parse_ex(s, address, scope, port)
}

/// `PSTR RtlEthernetAddressToStringA(const DL_EUI48 *Addr, PSTR S)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEthernetAddressToStringA(address: Ethernet, s: GuestPtr<u8>) -> GuestPtr<u8> {
    ethernet_text(address, s)
}

/// `PWSTR RtlEthernetAddressToStringW(const DL_EUI48 *Addr, PWSTR S)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEthernetAddressToStringW(address: Ethernet, s: GuestPtr<u16>) -> GuestPtr<u16> {
    ethernet_text(address, s)
}

/// `LONG RtlEthernetStringToAddressA(PCSTR S, PCSTR *Terminator, DL_EUI48
/// *Addr)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEthernetStringToAddressA(
    s: GuestPtr<u8>,
    terminator: GuestPtr<GuestPtr<u8>>,
    address: Ethernet,
) -> NtStatus {
    ethernet_parse(s, terminator, address)
}

/// `LONG RtlEthernetStringToAddressW(PCWSTR S, PCWSTR *Terminator, DL_EUI48
/// *Addr)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEthernetStringToAddressW(
    s: GuestPtr<u16>,
    terminator: GuestPtr<GuestPtr<u16>>,
    address: Ethernet,
) -> NtStatus {
    ethernet_parse(s, terminator, address)
}
