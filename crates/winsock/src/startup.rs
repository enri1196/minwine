//! `WSAStartup`'s version negotiation and `WSADATA` (D749 item 9).

use crate::error::WSAVERNOTSUPPORTED;
use nt_types::abi::WsaData;

/// 2.2: the highest version, `MAKEWORD(2, 2)`.
pub const HIGH_VERSION: u16 = 0x0202;
/// `szDescription`, `szSystemStatus` (inferred).
pub const DESCRIPTION: &[u8] = b"WinSock 2.0";
pub const STATUS: &[u8] = b"Running";

/// The version `WSAStartup(requested)` agrees to: the lesser of the
/// request and 2.2, or `WSAVERNOTSUPPORTED` below 1.0. A `WORD` version
/// is `MAKEWORD(major, minor)`: major in the low byte.
pub fn negotiate(requested: u16) -> Result<u16, u32> {
    let (major, minor) = (requested & 0xFF, requested >> 8);
    if major == 0 {
        return Err(WSAVERNOTSUPPORTED);
    }
    Ok(if (major, minor) > (2, 2) { HIGH_VERSION } else { requested })
}

/// `WSADATA` for `version` in the program's layout (D749 item 8).
pub fn wsa_data(version: u16) -> WsaData {
    let mut d = WsaData {
        version,
        high_version: HIGH_VERSION,
        max_sockets: 0,
        max_udp_dg: 0,
        vendor_info: 0,
        description: [0; 257],
        system_status: [0; 129],
    };
    d.description[..DESCRIPTION.len()].copy_from_slice(DESCRIPTION);
    d.system_status[..STATUS.len()].copy_from_slice(STATUS);
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negotiation() {
        assert_eq!(negotiate(0x0202), Ok(0x0202));
        assert_eq!(negotiate(0x0002), Ok(0x0002), "2.0, OpenTTD's request");
        assert_eq!(negotiate(0x0101), Ok(0x0101));
        assert_eq!(negotiate(0x0303), Ok(0x0202));
        assert_eq!(negotiate(0x0302), Ok(0x0202), "2.3");
        assert_eq!(negotiate(0x0100), Err(WSAVERNOTSUPPORTED), "0.1");
        assert_eq!(negotiate(0), Err(WSAVERNOTSUPPORTED));
        let d = wsa_data(0x0202);
        assert_eq!((d.version, d.high_version, d.vendor_info), (0x0202, 0x0202, 0));
        assert_eq!(&d.description[..12], b"WinSock 2.0\0");
    }
}
