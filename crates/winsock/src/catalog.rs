//! The transport protocols (P17, D1325): the `WSAPROTOCOL_INFO` of
//! `WSAEnumProtocols` and `WSADuplicateSocket`.

use nt_types::abi::{Guid, Plain, WsaProtocolInfoW};
use nt_types::socket::{family, kind, proto as np};

use crate::proto::{SOCKADDR_IN_SIZE, SOCKADDR_IN6_SIZE, family_to, kind_to, protocol_to};

/// The size of `WSAPROTOCOL_INFOA`: the W form with 256 `CHAR`s of name.
pub const INFO_A_SIZE: usize = NAME_AT + NAME_LEN;
const NAME_LEN: usize = 256;
const NAME_AT: usize = <WsaProtocolInfoW as Plain>::SIZE - 2 * NAME_LEN;

/// `XP1_*` service flags of `WSAPROTOCOL_INFO` (`winsock2.h`) for TCP and
/// UDP (the combinations are inferred).
const XP1_TCP: u32 = 0x2 | 0x4 | 0x20 | 0x40 | 0x2_0000;
const XP1_UDP: u32 = 0x1 | 0x8 | 0x200 | 0x400 | 0x2_0000;
/// `PFL_MATCHES_PROTOCOL_ZERO`.
const PFL_MATCHES_PROTOCOL_ZERO: u32 = 8;

/// The protocols a socket can have, as neutral family, kind and protocol, in
/// the order `WSAEnumProtocols` lists them (minwine's own).
pub const PROTOCOLS: [(u32, u32, u32); 4] = [
    (family::V4, kind::STREAM, np::TCP),
    (family::V4, kind::DGRAM, np::UDP),
    (family::V6, kind::STREAM, np::TCP),
    (family::V6, kind::DGRAM, np::UDP),
];

/// The entries of [`PROTOCOLS`] a filter lets through, with their catalog
/// entry number, which counts from 1. `None` is no filter.
pub fn listed(filter: Option<&[i32]>) -> impl Iterator<Item = (u32, (u32, u32, u32))> + '_ {
    (1..).zip(PROTOCOLS).filter(move |(_, (_, _, p))| filter.is_none_or(|f| f.contains(&protocol_to(*p))))
}

/// The information of one protocol. The provider's GUID is zero: Windows'
/// is not documented.
pub fn info((fam, k, p): (u32, u32, u32), catalog_entry_id: u32, provider_reserved: u32) -> WsaProtocolInfoW {
    let v6 = fam == family::V6;
    let tcp = k == kind::STREAM;
    let size = if v6 { SOCKADDR_IN6_SIZE } else { SOCKADDR_IN_SIZE } as i32;
    let name = match (tcp, v6) {
        (true, false) => "MSAFD Tcpip [TCP/IP]",
        (false, false) => "MSAFD Tcpip [UDP/IP]",
        (true, true) => "MSAFD Tcpip [TCP/IPv6]",
        (false, true) => "MSAFD Tcpip [UDP/IPv6]",
    };
    let mut protocol_name = [0u16; NAME_LEN];
    for (d, u) in protocol_name.iter_mut().zip(name.encode_utf16()) {
        *d = u;
    }
    WsaProtocolInfoW {
        service_flags1: if tcp { XP1_TCP } else { XP1_UDP },
        service_flags2: 0,
        service_flags3: 0,
        service_flags4: 0,
        provider_flags: PFL_MATCHES_PROTOCOL_ZERO,
        provider_id: Guid::default(),
        catalog_entry_id,
        chain_len: 1,
        chain_entries: [0; 7],
        version: 2,
        address_family: family_to(fam),
        max_sockaddr: size,
        min_sockaddr: size,
        socket_type: kind_to(k),
        protocol: protocol_to(p),
        protocol_max_offset: 0,
        network_byte_order: 0,
        security_scheme: 0,
        message_size: if tcp { 0 } else { 0xFFF7 },
        provider_reserved,
        protocol_name,
    }
}

/// `w` as a `WSAPROTOCOL_INFOA`. The names are ASCII.
pub fn narrow(w: &WsaProtocolInfoW) -> [u8; INFO_A_SIZE] {
    let mut bytes = [0u8; <WsaProtocolInfoW as Plain>::SIZE];
    w.write_to(&mut bytes);
    let mut a = [0u8; INFO_A_SIZE];
    a[..NAME_AT].copy_from_slice(&bytes[..NAME_AT]);
    let name = w.protocol_name;
    for (d, u) in a[NAME_AT..].iter_mut().zip(name) {
        *d = u as u8;
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    #[test]
    fn the_filter_takes_protocol_numbers() {
        let ids = |f: Option<&[i32]>| listed(f).map(|(id, _)| id).collect::<Vec<_>>();
        assert_eq!(ids(None), [1, 2, 3, 4]);
        assert_eq!(ids(Some(&[6])), [1, 3]);
        assert_eq!(ids(Some(&[17, 6])), [1, 2, 3, 4]);
        assert_eq!(ids(Some(&[1])), []);
        assert_eq!(ids(Some(&[])), []);
    }

    #[test]
    fn the_ansi_form_is_372_bytes() {
        assert_eq!(INFO_A_SIZE, 372);
        let a = narrow(&info(PROTOCOLS[3], 7, 9));
        assert_eq!(a[36], 7);
        assert_eq!(a[76], 23);
        assert_eq!(a[112], 9);
        assert!(a[116..].starts_with(b"MSAFD Tcpip [UDP/IPv6]\0"));
    }
}
