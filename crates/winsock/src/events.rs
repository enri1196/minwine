//! `WSAEventSelect`'s network event record (D749 item 7): which events are
//! selected, which are enabled (posted events stay disabled until their
//! re-enabling call), what has been recorded with which error, and which
//! host readiness to poll for next. The NT layer holds one per selected
//! socket under the socket's lock and sets the event when [`Record::post`]
//! says so.

use nt_types::socket::{fd, ready};

/// Where a socket is, for the events it can post.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// A stream socket neither connected, connecting nor listening.
    Idle,
    Connecting,
    Connected,
    Listening,
    /// A datagram socket.
    Datagram,
}

/// What a zero-wait peek at a readable stream socket found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Peek {
    Data,
    /// The peer closed its side: the stream is drained.
    End,
    /// The connection was reset or failed: this Winsock error.
    Failed(u32),
    /// Nothing after all.
    Nothing,
}

/// One socket's record.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Record {
    mask: u32,
    enabled: u32,
    recorded: u32,
    errors: [u32; fd::MAX_EVENTS],
    /// Readable input stays unpolled until a `recv` or `accept`: the
    /// data that is there is not news.
    quiet_input: bool,
}

fn slot(ev: u32) -> usize {
    ev.trailing_zeros() as usize
}

impl Record {
    /// `WSAEventSelect(mask)`: a new selection with every event enabled
    /// and the record cleared.
    pub fn select(&mut self, mask: u32) {
        *self = Record { mask: mask & fd::ALL, enabled: fd::ALL, ..Record::default() };
    }

    pub fn mask(&self) -> u32 {
        self.mask
    }

    /// The selected events that are enabled.
    pub fn armed(&self) -> u32 {
        self.mask & self.enabled
    }

    /// The host readiness ([`ready`] bits) to poll for in `phase`.
    pub fn interest(&self, phase: Phase) -> u32 {
        let a = self.armed();
        let input = !self.quiet_input;
        match phase {
            Phase::Idle => 0,
            Phase::Connecting => {
                if a & fd::CONNECT != 0 {
                    ready::WRITE
                } else {
                    0
                }
            }
            Phase::Listening => {
                if a & fd::ACCEPT != 0 && input {
                    ready::READ
                } else {
                    0
                }
            }
            Phase::Connected | Phase::Datagram => {
                let mut i = 0;
                let close = if phase == Phase::Connected { fd::CLOSE } else { 0 };
                if a & (fd::READ | close) != 0 && input {
                    i |= ready::READ;
                }
                if a & fd::OOB != 0 {
                    i |= ready::OOB;
                }
                if a & fd::WRITE != 0 {
                    i |= ready::WRITE;
                }
                i
            }
        }
    }

    /// Record `ev` with `err` if it is selected and enabled, and disable
    /// it; `true` when the caller must set the event.
    pub fn post(&mut self, ev: u32, err: u32) -> bool {
        if self.armed() & ev == 0 {
            return false;
        }
        self.recorded |= ev;
        self.errors[slot(ev)] = err;
        self.enabled &= !ev;
        true
    }

    /// Input was readable in `phase`, and a peek (for a connected stream)
    /// found `peek`: post what it means. Input then stays quiet until the
    /// next `recv` or `accept`, unless the peek found nothing.
    pub fn readable(&mut self, phase: Phase, peek: Peek) -> bool {
        let posted = match (phase, peek) {
            (_, Peek::Nothing) => return false,
            (Phase::Listening, _) => self.post(fd::ACCEPT, 0),
            (Phase::Connected, Peek::Data) => self.post(fd::READ, 0),
            (Phase::Connected, Peek::End) => self.post(fd::CLOSE, 0),
            (Phase::Connected, Peek::Failed(e)) => self.post(fd::CLOSE, e),
            (Phase::Datagram, _) => self.post(fd::READ, 0),
            _ => false,
        };
        self.quiet_input = true;
        posted
    }

    /// A `recv` or `recvfrom` (`oob` for `MSG_OOB`): `FD_READ` (or
    /// `FD_OOB`) is enabled again, and input is polled again.
    pub fn received(&mut self, oob: bool) {
        self.enabled |= if oob { fd::OOB } else { fd::READ };
        self.quiet_input = false;
    }

    /// An `accept`.
    pub fn accepted(&mut self) {
        self.enabled |= fd::ACCEPT;
        self.quiet_input = false;
    }

    /// A send that failed with `WSAEWOULDBLOCK`.
    pub fn send_blocked(&mut self) {
        self.enabled |= fd::WRITE;
    }

    /// A `connect` that started: `FD_CONNECT` and `FD_WRITE` post again.
    pub fn connecting(&mut self) {
        self.enabled |= fd::CONNECT | fd::WRITE;
    }

    /// `WSAEnumNetworkEvents`: the record, cleared in the same step.
    pub fn take(&mut self) -> (u32, [u32; fd::MAX_EVENTS]) {
        let r = (self.recorded, self.errors);
        self.recorded = 0;
        self.errors = [0; fd::MAX_EVENTS];
        r
    }
}

/// `WSAEventSelect`'s `FD_*` bits (`winsock2.h`).
pub const FD_READ: i32 = 1;
pub const FD_WRITE: i32 = 2;
pub const FD_OOB: i32 = 4;
pub const FD_ACCEPT: i32 = 8;
pub const FD_CONNECT: i32 = 0x10;
pub const FD_CLOSE: i32 = 0x20;
/// `FD_ALL_EVENTS`: the six above and QoS, group QoS, routing-interface
/// and address-list changes.
pub const FD_ALL_EVENTS: i32 = 0x3FF;

/// The `FD_*` events minwine posts, with their neutral bits, in the order
/// of `iErrorCode`'s slots (`FD_READ_BIT` 0 to `FD_CLOSE_BIT` 5).
const EVENTS: [(i32, u32); 6] = [
    (FD_READ, fd::READ),
    (FD_WRITE, fd::WRITE),
    (FD_OOB, fd::OOB),
    (FD_ACCEPT, fd::ACCEPT),
    (FD_CONNECT, fd::CONNECT),
    (FD_CLOSE, fd::CLOSE),
];

/// `WSAEventSelect`'s `lNetworkEvents` as neutral bits. The four events of
/// `FD_ALL_EVENTS` minwine never posts (QoS, routing and address-list
/// changes) are accepted and dropped: nothing posts them, as on a host
/// without QoS (inferred). A bit outside `FD_ALL_EVENTS` is `WSAEINVAL`.
pub fn mask_from(l: i32) -> Result<u32, u32> {
    if l & !FD_ALL_EVENTS != 0 {
        return Err(crate::error::WSAEINVAL);
    }
    Ok(EVENTS.iter().filter(|(w, _)| l & w != 0).fold(0, |m, (_, n)| m | n))
}

/// `WSAEnumNetworkEvents`' answer from [`nt_types::socket::op::ENUM_EVENTS`]'s
/// neutral events and error slots: `lNetworkEvents` and `iErrorCode[10]`,
/// each event's error in its `FD_*_BIT` slot.
pub fn network_events_to(events: u32, errors: &[u32; fd::MAX_EVENTS]) -> (i32, [i32; fd::MAX_EVENTS]) {
    let mut l = 0;
    let mut out = [0i32; fd::MAX_EVENTS];
    for (i, (w, n)) in EVENTS.iter().enumerate() {
        if events & n != 0 {
            l |= w;
            out[i] = errors[slot(*n)] as i32;
        }
    }
    (l, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fd_bits_translate_both_ways() {
        assert_eq!(mask_from(FD_READ | FD_CLOSE), Ok(fd::READ | fd::CLOSE));
        assert_eq!(mask_from(FD_ALL_EVENTS), Ok(fd::ALL));
        assert_eq!(mask_from(0x400), Err(crate::error::WSAEINVAL));
        let mut errors = [0; fd::MAX_EVENTS];
        errors[slot(fd::CONNECT)] = 10061;
        let (l, e) = network_events_to(fd::CONNECT | fd::WRITE, &errors);
        assert_eq!(l, FD_CONNECT | FD_WRITE);
        assert_eq!((e[4], e[1], e[0]), (10061, 0, 0));
    }

    #[test]
    fn read_is_posted_once_until_recv() {
        let mut r = Record::default();
        r.select(fd::READ | fd::CLOSE | fd::WRITE);
        assert_eq!(r.interest(Phase::Connected), ready::READ | ready::WRITE);
        assert!(r.post(fd::WRITE, 0));
        assert!(!r.post(fd::WRITE, 0), "FD_WRITE waits for a blocked send");
        assert!(r.readable(Phase::Connected, Peek::Data));
        assert_eq!(r.interest(Phase::Connected), 0, "neither FD_READ nor FD_CLOSE until recv");
        r.received(false);
        assert_eq!(r.interest(Phase::Connected), ready::READ);
        assert!(r.readable(Phase::Connected, Peek::End));
        let (ev, err) = r.take();
        assert_eq!(ev, fd::READ | fd::WRITE | fd::CLOSE);
        assert_eq!(err, [0; 10]);
        r.received(false);
        assert!(!r.readable(Phase::Connected, Peek::End), "FD_CLOSE is posted once");
        assert_eq!(r.take().0, 0);
        r.send_blocked();
        assert!(r.post(fd::WRITE, 0));
    }

    #[test]
    fn connect_accept_and_errors() {
        let mut r = Record::default();
        r.select(fd::CONNECT | fd::WRITE | fd::READ);
        assert_eq!(r.interest(Phase::Idle), 0);
        assert_eq!(r.interest(Phase::Connecting), ready::WRITE);
        assert!(r.post(fd::CONNECT, 10061));
        let (ev, err) = r.take();
        assert_eq!((ev, err[4]), (fd::CONNECT, 10061));
        assert_eq!(r.interest(Phase::Connecting), 0);
        r.connecting();
        assert_eq!(r.interest(Phase::Connecting), ready::WRITE);
        let mut l = Record::default();
        l.select(fd::ACCEPT);
        assert_eq!(l.interest(Phase::Listening), ready::READ);
        assert!(l.readable(Phase::Listening, Peek::Data));
        assert_eq!(l.interest(Phase::Listening), 0);
        l.accepted();
        assert_eq!(l.interest(Phase::Listening), ready::READ);
        let mut c = Record::default();
        c.select(fd::CLOSE);
        assert!(c.readable(Phase::Connected, Peek::Failed(10054)));
        assert_eq!(c.take().1[5], 10054);
        c.select(0);
        assert_eq!(c.interest(Phase::Connected), 0);
    }
}
