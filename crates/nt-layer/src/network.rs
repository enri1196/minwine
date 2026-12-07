//! `IsNetworkAlive`'s answer from the host's network interfaces (D737).
//! Learn: TRUE when "one or more LAN cards ... are active"
//! (`NETWORK_ALIVE_LAN`) or there are "active RAS connections"
//! (`NETWORK_ALIVE_WAN`), FALSE with last error 0 for no connection, and a
//! nonzero last error when the call failed. Windows asks SENS (inferred);
//! minwine looks at the host's interfaces, which `sys::net` reads.

/// `NETWORK_ALIVE_LAN`, `NETWORK_ALIVE_WAN`.
pub const ALIVE_LAN: u32 = 0x1;
pub const ALIVE_WAN: u32 = 0x2;

/// `IFF_UP`, `IFF_LOOPBACK`, `IFF_RUNNING` (`linux/if.h`).
const IFF_UP: u32 = 0x1;
const IFF_LOOPBACK: u32 = 0x8;
const IFF_RUNNING: u32 = 0x40;
/// `ARPHRD_PPP`: a point-to-point link, Windows' RAS connection.
const ARPHRD_PPP: u32 = 512;
/// `ARPHRD_LOOPBACK`.
const ARPHRD_LOOPBACK: u32 = 772;

/// `ERROR_NOT_SUPPORTED`: the host's interfaces cannot be listed.
pub const NOT_SUPPORTED: u32 = 50;

/// The `lpdwFlags` answer for interfaces given as `(flags, type)` (each
/// `None` when unreadable): 0 for no connection, or `Err` when the host
/// could not be asked (`None`). An interface counts when it is up and
/// running (a bridge with no carrier is not) and is not a loopback.
pub fn alive(interfaces: Option<&[(Option<u32>, Option<u32>)]>) -> Result<u32, u32> {
    let list = interfaces.ok_or(NOT_SUPPORTED)?;
    let mut flags = 0;
    for &(f, kind) in list {
        let Some(f) = f else { continue };
        if f & (IFF_UP | IFF_RUNNING) != (IFF_UP | IFF_RUNNING) || f & IFF_LOOPBACK != 0 {
            continue;
        }
        flags |= match kind {
            Some(ARPHRD_LOOPBACK) => 0,
            Some(ARPHRD_PPP) => ALIVE_WAN,
            _ => ALIVE_LAN,
        };
    }
    Ok(flags)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_running_non_loopback_interfaces_count() {
        let lo = (Some(0x49), Some(772));
        let eth_up = (Some(0x1043), Some(1));
        let eth_no_carrier = (Some(0x1003), Some(1));
        let ppp = (Some(0x10d1), Some(512));
        assert_eq!(alive(Some(&[lo])), Ok(0));
        assert_eq!(alive(Some(&[lo, eth_no_carrier])), Ok(0), "a bridge with no carrier");
        assert_eq!(alive(Some(&[lo, eth_up])), Ok(ALIVE_LAN));
        assert_eq!(alive(Some(&[ppp])), Ok(ALIVE_WAN));
        assert_eq!(alive(Some(&[eth_up, ppp, (None, None)])), Ok(ALIVE_LAN | ALIVE_WAN));
        assert_eq!(alive(Some(&[])), Ok(0));
        assert_eq!(alive(None), Err(NOT_SUPPORTED));
    }
}
