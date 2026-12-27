//! Name spaces (P17, D1325): the one provider minwine has, DNS by the
//! host's resolver, the service classes `WSALookupServiceBegin` answers,
//! and the rules that restrict a query.

use nt_types::abi::Guid;

use crate::error::{WSAEINVAL, WSASERVICE_NOT_FOUND};
use crate::proto::AF_UNSPEC;

/// `NS_*` (`winsock2.h`).
pub const NS_ALL: u32 = 0;
pub const NS_DNS: u32 = 12;
pub const NS_PNRPNAME: u32 = 38;
pub const NS_PNRPCLOUD: u32 = 39;

/// `LUP_*` (`winsock2.h`). Learn's table of `WSALookupServiceNext` has the
/// values of the two `FLUSH` flags the other way round; the SDK's count.
pub const LUP_CONTAINERS: u32 = 0x2;
pub const LUP_RETURN_NAME: u32 = 0x10;
pub const LUP_RETURN_TYPE: u32 = 0x20;
pub const LUP_RETURN_ADDR: u32 = 0x100;
pub const LUP_FLUSHPREVIOUS: u32 = 0x2000;
pub const LUP_RES_SERVICE: u32 = 0x8000;

/// The DNS provider's identifier and name: minwine's own, for a program that
/// hands back what `WSAEnumNameSpaceProviders` gave it. Windows' are not
/// documented.
pub const PROVIDER: Guid =
    Guid { data1: 0x2025_FA53, data2: 0xE9A8, data3: 0x4B15, data4: [0xA9, 0x2F, 0x4A, 0x63, 0x65, 0xB0, 0xF5, 0x23] };
pub const PROVIDER_NAME: &str = "DNS by the host's resolver";

/// Whether the DNS provider takes a request for `name_space` and, if one is
/// named, `provider`. A name space that is not installed is
/// `WSASERVICE_NOT_FOUND`, a provider that is not is `WSAEINVAL` (native run
/// B12); the two peer-to-peer ones are `WSAEINVAL`, their
/// service not operating (Learn, `GetAddrInfoEx`).
pub fn select(name_space: u32, provider: Option<Guid>) -> Result<(), u32> {
    match name_space {
        NS_ALL | NS_DNS => {}
        NS_PNRPNAME | NS_PNRPCLOUD => return Err(WSAEINVAL),
        _ => return Err(WSASERVICE_NOT_FOUND),
    }
    if provider.is_some_and(|p| p != PROVIDER) { Err(WSAEINVAL) } else { Ok(()) }
}

/// A service class of `svcguid.h` that a DNS query can answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// `SVCID_HOSTNAME`: this computer's name.
    HostName,
    /// `SVCID_INET_HOSTADDRBYNAME`: the addresses of a name.
    HostByName,
    /// `SVCID_INET_HOSTADDRBYINETSTRING`: the name of a numeric address.
    HostByText,
    /// `SVCID_TCP(port)` and `SVCID_UDP(port)`: a name's addresses with the
    /// port.
    Port { udp: bool, port: u16 },
}

/// The class `g` names. One that is nobody's is answered as a host's name is
/// (native run B12). `None` for those of `svcguid.h` that no query here answers,
/// among them the record queries (`SVCID_DNS`), whose answer is a blob.
pub fn class(g: &Guid) -> Option<Class> {
    if (g.data2, g.data3, g.data4) != (0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]) {
        return Some(Class::HostByName);
    }
    let port = g.data1 as u16;
    match (g.data1 >> 16, port) {
        (2, 0xA800) => Some(Class::HostName),
        (2, 0xA801) => Some(Class::HostByText),
        (2, 0xA803) => Some(Class::HostByName),
        (9, _) => Some(Class::Port { udp: false, port }),
        (0xA, _) => Some(Class::Port { udp: true, port }),
        _ => None,
    }
}

/// Whether a query's `lpafpProtocols` lets an address of `family` with
/// `protocol` (Windows' values) through: no entry is no restriction, and a 0
/// in an entry stands for any (inferred).
pub fn admits(entries: impl IntoIterator<Item = (i32, i32)>, family: i32, protocol: i32) -> bool {
    let mut any = false;
    for (f, p) in entries {
        any = true;
        if (f == AF_UNSPEC || f == family) && (p == 0 || p == protocol) {
            return true;
        }
    }
    !any
}

/// `WSALookupServiceNext`'s flags: those of the query and the call together
/// restrict, but for the two that tell how to behave, which are the call's
/// (Learn).
pub fn restricted(begin: u32, next: u32) -> u32 {
    const BEHAVIOUR: u32 = LUP_FLUSHPREVIOUS | LUP_RES_SERVICE;
    begin & next & !BEHAVIOUR | next & BEHAVIOUR | begin & LUP_RES_SERVICE
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::{AF_INET, AF_INET6, IPPROTO_TCP, IPPROTO_UDP};

    fn svc(data1: u32) -> Guid {
        Guid { data1, data2: 0, data3: 0, data4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46] }
    }

    #[test]
    fn only_dns_is_installed() {
        assert_eq!(select(NS_ALL, None), Ok(()));
        assert_eq!(select(NS_DNS, Some(PROVIDER)), Ok(()));
        assert_eq!(select(NS_DNS, Some(svc(1))), Err(WSAEINVAL));
        // NS_BTH and NS_NLA: no Bluetooth, no network location service.
        assert_eq!(select(16, None), Err(WSASERVICE_NOT_FOUND));
        assert_eq!(select(15, None), Err(WSASERVICE_NOT_FOUND));
        assert_eq!(select(NS_PNRPCLOUD, None), Err(WSAEINVAL));
    }

    #[test]
    fn classes() {
        assert_eq!(class(&svc(0x2A800)), Some(Class::HostName));
        assert_eq!(class(&svc(0x2A801)), Some(Class::HostByText));
        // SVCID_INET_SERVICEBYNAME
        assert_eq!(class(&svc(0x2A802)), None);
        assert_eq!(class(&svc(0x2A803)), Some(Class::HostByName));
        assert_eq!(class(&svc(0x9_0050)), Some(Class::Port { udp: false, port: 80 }));
        assert_eq!(class(&svc(0xA_0035)), Some(Class::Port { udp: true, port: 53 }));
        // SVCID_NETWARE, a record query, and foreign GUIDs.
        assert_eq!(class(&svc(0xB_0001)), None);
        assert_eq!(class(&Guid { data3: 1, ..svc(0x9_0035) }), Some(Class::HostByName));
        assert_eq!(class(&PROVIDER), Some(Class::HostByName));
    }

    #[test]
    fn protocol_restrictions() {
        assert!(admits([], AF_INET, IPPROTO_TCP));
        assert!(admits([(AF_INET6, IPPROTO_TCP), (AF_INET, IPPROTO_TCP)], AF_INET, IPPROTO_TCP));
        assert!(!admits([(AF_INET, IPPROTO_UDP)], AF_INET, IPPROTO_TCP));
        assert!(!admits([(AF_INET6, 0)], AF_INET, IPPROTO_TCP));
        assert!(admits([(AF_UNSPEC, 0)], AF_INET6, IPPROTO_UDP));
    }

    #[test]
    fn next_never_widens_the_query() {
        let begin = LUP_RETURN_NAME | LUP_RETURN_ADDR;
        assert_eq!(restricted(begin, LUP_RETURN_NAME | LUP_RETURN_TYPE), LUP_RETURN_NAME);
        assert_eq!(restricted(begin, LUP_FLUSHPREVIOUS), LUP_FLUSHPREVIOUS);
        assert_eq!(restricted(begin | LUP_FLUSHPREVIOUS, begin), begin);
        assert_eq!(restricted(LUP_RES_SERVICE, 0), LUP_RES_SERVICE);
    }
}
