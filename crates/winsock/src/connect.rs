//! `WSAConnectByList`, `WSAConnectByName` and `WSAAccept` (P17, D1325):
//! which address a socket can connect to, the time limit, and what a
//! condition function answered.

use nt_types::abi::TimeVal;
use nt_types::socket::{Addr, family};

use crate::error::WSAEINVAL;

/// `a` as a socket of family `fam` reaches it: its own family as it is, and
/// an IPv4 address from an IPv6 socket in the IPv4-mapped form (RFC 4291).
pub fn reachable(fam: u32, a: Addr) -> Option<Addr> {
    match (fam, a.family) {
        (f, g) if f == g => Some(a),
        (family::V6, family::V4) => {
            let mut ip = [0u8; 16];
            ip[10..12].fill(0xFF);
            ip[12..].copy_from_slice(&a.v4_ip());
            Some(Addr::v6(ip, a.port, 0, 0))
        }
        _ => None,
    }
}

/// A `timeval` time limit in milliseconds, rounded up. A negative part is
/// `WSAEINVAL` (native run B14), and a limit past 2^32 - 2 is that.
pub fn millis(t: TimeVal) -> Result<u32, u32> {
    let sec = u64::try_from(t.sec).map_err(|_| WSAEINVAL)?;
    let usec = u64::try_from(t.usec).map_err(|_| WSAEINVAL)?;
    Ok((sec * 1000 + usec.div_ceil(1000)).min(u64::from(u32::MAX - 1)) as u32)
}

/// What to do with a connection a condition function looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// `CF_ACCEPT`
    Accept,
    /// `CF_REJECT`
    Reject,
    /// `CF_DEFER`
    Defer,
    /// No valid answer.
    Invalid,
}

/// A condition function's return value.
pub fn verdict(r: i32) -> Verdict {
    match r {
        0 => Verdict::Accept,
        1 => Verdict::Reject,
        2 => Verdict::Defer,
        _ => Verdict::Invalid,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ipv6_socket_reaches_ipv4_by_the_mapped_form() {
        let v4 = Addr::v4([192, 0, 2, 7], 80);
        assert_eq!(reachable(family::V4, v4), Some(v4));
        let mapped = reachable(family::V6, v4).unwrap();
        assert_eq!(mapped.ip, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF, 192, 0, 2, 7]);
        assert_eq!((mapped.family, mapped.port), (family::V6, 80));
        assert_eq!(reachable(family::V4, Addr::v6([1; 16], 80, 0, 0)), None);
    }

    #[test]
    fn time_limits() {
        assert_eq!(millis(TimeVal { sec: 1, usec: 1 }), Ok(1001));
        assert_eq!(millis(TimeVal { sec: 0, usec: 0 }), Ok(0));
        assert_eq!(millis(TimeVal { sec: -1, usec: 0 }), Err(WSAEINVAL));
        assert_eq!(millis(TimeVal { sec: 0, usec: -1 }), Err(WSAEINVAL));
        assert_eq!(millis(TimeVal { sec: i32::MAX, usec: 0 }), Ok(u32::MAX - 1));
    }

    #[test]
    fn verdicts() {
        assert_eq!(
            [0, 1, 2, 3, -1].map(verdict),
            [Verdict::Accept, Verdict::Reject, Verdict::Defer, Verdict::Invalid, Verdict::Invalid]
        );
    }
}
