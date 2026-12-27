//! `select`'s and `WSAPoll`'s flags, translated to and from
//! [`nt_types::socket::ready`] (D749 items 5 and 6).

use crate::error::WSAEINVAL;
use nt_types::socket::ready;

/// `WSAPoll`'s flags (`winsock2.h`).
pub const POLLRDNORM: i16 = 0x100;
pub const POLLRDBAND: i16 = 0x200;
pub const POLLIN: i16 = POLLRDNORM | POLLRDBAND;
pub const POLLPRI: i16 = 0x400;
pub const POLLWRNORM: i16 = 0x10;
pub const POLLOUT: i16 = POLLWRNORM;
pub const POLLWRBAND: i16 = 0x20;
pub const POLLERR: i16 = 1;
pub const POLLHUP: i16 = 2;
pub const POLLNVAL: i16 = 4;

/// A `WSAPollFd.events` as the neutral interest; any other bit is `WSAEINVAL`,
/// `POLLPRI` and `POLLWRBAND` too, which Learn says Microsoft's provider does not
/// support (native run B15).
pub fn interest(events: i16) -> Result<u32, u32> {
    if events & !(POLLIN | POLLOUT) != 0 {
        return Err(WSAEINVAL);
    }
    let mut i = 0;
    if events & POLLRDNORM != 0 {
        i |= ready::READ;
    }
    if events & POLLRDBAND != 0 {
        i |= ready::OOB;
    }
    if events & POLLWRNORM != 0 {
        i |= ready::WRITE;
    }
    Ok(i)
}

/// The `revents` for an entry that asked for `events` and is `r`. Only
/// requested readiness is reported, except `POLLERR`, `POLLHUP` and
/// `POLLNVAL`; a failed connect is `POLLERR | POLLHUP` and as good as writable
/// (native run B9: a program that does not ask for that hears nothing of it
/// there).
pub fn revents(events: i16, r: u32) -> i16 {
    let mut out = 0;
    if r & ready::READ != 0 && events & POLLRDNORM != 0 {
        out |= POLLRDNORM;
    }
    if r & ready::OOB != 0 {
        out |= events & POLLRDBAND;
    }
    if r & (ready::WRITE | ready::CONNECT_FAILED) != 0 {
        out |= events & POLLWRNORM;
    }
    if r & (ready::ERR | ready::CONNECT_FAILED) != 0 {
        out |= POLLERR;
    }
    if r & (ready::HUP | ready::CONNECT_FAILED) != 0 {
        out |= POLLHUP;
    }
    if r & (ready::NVAL | ready::CLOSED) != 0 {
        out |= POLLNVAL;
    }
    out
}

/// `select`'s answer for one socket: (readfds, writefds, exceptfds). A
/// failed connect is in exceptfds only; a socket closed during the wait is
/// readable (inferred). [`ready::NVAL`] is no set's: `select` fails with
/// `WSAENOTSOCK` for it.
pub fn select_sets(r: u32) -> (bool, bool, bool) {
    let read = r & (ready::READ | ready::CLOSED) != 0;
    let write = r & ready::WRITE != 0 && r & ready::CONNECT_FAILED == 0;
    let except = r & (ready::OOB | ready::CONNECT_FAILED) != 0;
    (read, write, except)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flag_values() {
        assert_eq!((POLLIN, POLLOUT, POLLPRI, POLLWRBAND), (0x300, 0x10, 0x400, 0x20));
        assert_eq!((POLLERR, POLLHUP, POLLNVAL), (1, 2, 4));
    }

    #[test]
    fn both_ways() {
        assert_eq!(interest(POLLIN | POLLOUT), Ok(ready::READ | ready::OOB | ready::WRITE));
        assert_eq!(interest(POLLRDNORM), Ok(ready::READ));
        for no in [POLLERR, POLLPRI, POLLWRBAND, 0x1000] {
            assert_eq!(interest(no), Err(WSAEINVAL));
        }
        assert_eq!(revents(POLLRDNORM, ready::READ | ready::WRITE), POLLRDNORM);
        assert_eq!(revents(POLLIN, ready::READ | ready::OOB), POLLRDNORM | POLLRDBAND);
        assert_eq!(revents(POLLOUT, ready::WRITE), POLLWRNORM);
        assert_eq!(revents(POLLOUT, ready::CONNECT_FAILED), POLLERR | POLLHUP | POLLWRNORM);
        assert_eq!(revents(0, ready::HUP), POLLHUP);
        assert_eq!(revents(POLLIN, ready::NVAL), POLLNVAL);
        assert_eq!(select_sets(ready::CONNECT_FAILED | ready::WRITE), (false, false, true));
        assert_eq!(select_sets(ready::WRITE), (false, true, false));
        assert_eq!(select_sets(ready::READ | ready::HUP), (true, false, false));
    }
}
