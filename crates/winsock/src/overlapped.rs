//! `WSARecv` and `WSASend` (D914): their `WSABUF` arrays and the values an
//! overlapped call leaves in its `WSAOVERLAPPED`.

use crate::error::{
    WSAECONNABORTED, WSAECONNREFUSED, WSAECONNRESET, WSAEHOSTUNREACH, WSAEMSGSIZE, WSAENETUNREACH, WSAEOPNOTSUPP,
    WSAETIMEDOUT,
};
use crate::proto::{MSG_OOB, send_flags};

/// `WSA_OPERATION_ABORTED`, `WSA_IO_INCOMPLETE`, `WSA_IO_PENDING`
/// (`winerror.h`'s `ERROR_OPERATION_ABORTED`, `ERROR_IO_INCOMPLETE`,
/// `ERROR_IO_PENDING`).
pub const WSA_OPERATION_ABORTED: u32 = 995;
pub const WSA_IO_INCOMPLETE: u32 = 996;
pub const WSA_IO_PENDING: u32 = 997;

/// `STATUS_PENDING`: an overlapped operation's `Internal` while it runs.
pub const STATUS_PENDING: u32 = 0x103;
/// `WSAMSG.dwFlags` of a datagram that did not fit.
pub const MSG_TRUNC: u32 = 0x100;

/// `WSASendMsg`'s `dwFlags`: `MSG_DONTROUTE` alone (Learn).
pub fn message_flags<E: From<u32>>(f: i32, is_sent_to: impl FnOnce() -> Result<bool, E>) -> Result<u32, E> {
    if f & MSG_OOB != 0 { Err(WSAEOPNOTSUPP.into()) } else { send_flags(f, is_sent_to) }
}

/// Part of a run of bytes that lies in one buffer of an array.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    /// The buffer's number, and the offset in it.
    pub buffer: usize,
    pub at: usize,
    /// The offset in the run.
    pub offset: usize,
    pub len: usize,
}

/// The pieces of the run of `n` bytes that starts `skip` bytes into the buffers
/// of `lens`, in order; empty ones are left out, and a run past the end stops
/// there.
pub fn pieces(lens: impl Iterator<Item = usize>, skip: usize, n: usize) -> impl Iterator<Item = Piece> {
    let (mut skip, mut offset) = (skip, 0);
    lens.enumerate().filter_map(move |(buffer, len)| {
        let at = skip.min(len);
        skip -= at;
        let piece = Piece { buffer, at, offset, len: (len - at).min(n - offset) };
        offset += piece.len;
        (piece.len != 0).then_some(piece)
    })
}

/// How an overlapped operation ended: the NTSTATUS in its `Internal`, which
/// kernel32's functions read too (`GetOverlappedResult`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ended(u32);

impl Ended {
    pub const WELL: Ended = Ended(0);
    /// `STATUS_CANCELLED`: its thread ended, or the socket of a datagram closed.
    pub const CANCELLED: Ended = Ended(0xC000_0120);
    /// `STATUS_CONNECTION_ABORTED`: the socket of a receive closed.
    pub const ABORTED: Ended = Ended(0xC000_0241);
    /// `STATUS_LOCAL_DISCONNECT`: the socket of a send closed.
    pub const DISCONNECTED: Ended = Ended(0xC000_013B);
    /// `STATUS_CONNECTION_RESET`: the peer reset a receive's connection.
    pub const RESET: Ended = Ended(0xC000_020D);
    /// `STATUS_REMOTE_DISCONNECT`: the same under a send.
    pub const REMOTE_DISCONNECT: Ended = Ended(0xC000_013C);
    /// `STATUS_PORT_UNREACHABLE`: nobody has the port that a datagram went to.
    pub const PORT_UNREACHABLE: Ended = Ended(0xC000_023F);
    /// `STATUS_BUFFER_OVERFLOW`: a datagram was cut short.
    pub const CUT_SHORT: Ended = Ended(0x8000_0005);
    /// How a connect fails, which kernel32's functions see (inferred: the
    /// statuses whose `RtlNtStatusToDosError` Learn has for them).
    pub const REFUSED: Ended = Ended(0xC000_0236);
    pub const TIMED_OUT: Ended = Ended(0xC000_00B5);
    pub const NETWORK_UNREACHABLE: Ended = Ended(0xC000_023C);
    pub const HOST_UNREACHABLE: Ended = Ended(0xC000_023D);

    /// The statuses that Windows was seen to leave (native runs B4 to B6), with
    /// their Winsock errors; the first with an error is the one that
    /// [`Ended::of`] takes. Any other error is in `Internal` as a
    /// `MinwineSocket` status (D749 item 2).
    const SEEN: [(Ended, u32); 12] = [
        (Ended::WELL, 0),
        (Ended::CANCELLED, WSA_OPERATION_ABORTED),
        (Ended::ABORTED, WSAECONNABORTED),
        (Ended::DISCONNECTED, WSAECONNABORTED),
        (Ended::RESET, WSAECONNRESET),
        (Ended::REMOTE_DISCONNECT, WSAECONNRESET),
        (Ended::PORT_UNREACHABLE, WSAECONNRESET),
        (Ended::CUT_SHORT, WSAEMSGSIZE),
        (Ended::REFUSED, WSAECONNREFUSED),
        (Ended::TIMED_OUT, WSAETIMEDOUT),
        (Ended::NETWORK_UNREACHABLE, WSAENETUNREACH),
        (Ended::HOST_UNREACHABLE, WSAEHOSTUNREACH),
    ];

    /// The end with Winsock's result `r`.
    pub fn of(r: Result<(), u32>) -> Ended {
        let e = r.err().unwrap_or(0);
        let seen = Ended::SEEN.iter().find(|(_, error)| *error == e);
        seen.map_or(Ended(nt_types::socket::wsa_status(e).to_raw()), |(ended, _)| *ended)
    }

    /// What an `Internal` says; [`STATUS_PENDING`] is no end.
    pub fn from_status(status: u32) -> Option<Ended> {
        (status != STATUS_PENDING).then_some(Ended(status))
    }

    pub const fn status(self) -> u32 {
        self.0
    }

    /// Its Winsock error, 0 for none.
    pub fn error(self) -> u32 {
        let seen = Ended::SEEN.iter().find(|(ended, _)| *ended == self);
        seen.map_or_else(|| crate::error::from_status(self.0), |(_, error)| *error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::WSAEFAULT;
    use crate::proto::{MSG_DONTROUTE, MSG_PARTIAL};
    use std::vec::Vec;

    #[test]
    fn a_message_takes_no_out_of_band_flag() {
        let of = |f| message_flags(f, || Ok(true));
        assert_eq!(of(MSG_DONTROUTE), Ok(nt_types::socket::msg::DONTROUTE));
        assert_eq!(of(MSG_OOB), Err(WSAEOPNOTSUPP));
        assert_eq!(of(MSG_PARTIAL), Err(WSAEOPNOTSUPP));
    }

    #[test]
    fn pieces_of_a_run() {
        let lens = [3usize, 0, 4, 5];
        let of = |skip, n| -> Vec<_> {
            pieces(lens.into_iter(), skip, n).map(|p| (p.buffer, p.at, p.offset, p.len)).collect()
        };
        assert_eq!(of(0, 9), [(0, 0, 0, 3), (2, 0, 3, 4), (3, 0, 7, 2)]);
        assert_eq!(of(0, 0), []);
        assert_eq!(of(0, 12).last(), Some(&(3, 0, 7, 5)));
        assert_eq!(of(2, 3), [(0, 2, 0, 1), (2, 0, 1, 2)]);
        assert_eq!(of(3, 100), [(2, 0, 0, 4), (3, 0, 4, 5)]);
        assert_eq!(of(8, 2), [(3, 1, 0, 2)]);
        assert_eq!(of(12, 1), []);
    }

    /// Runs one after another give every byte once, whatever their lengths.
    #[test]
    fn runs_one_after_another_cover_the_buffers() {
        let lens = [7usize, 0, 1, 16, 0, 3];
        let total: usize = lens.iter().sum();
        for step in 1..=total + 1 {
            let mut all = Vec::new();
            let mut skip = 0;
            while skip < total {
                let before = all.len();
                for p in pieces(lens.into_iter(), skip, step) {
                    assert_eq!(p.offset, all.len() - before);
                    all.extend((p.at..p.at + p.len).map(|i| (p.buffer, i)));
                }
                skip += step;
            }
            let want: Vec<_> = lens.iter().enumerate().flat_map(|(b, n)| (0..*n).map(move |i| (b, i))).collect();
            assert_eq!(all, want, "step {step}");
        }
    }

    #[test]
    fn completion_values_round_trip() {
        assert_eq!(Ended::of(Ok(())), Ended::WELL);
        assert_eq!(Ended::WELL.error(), 0);
        for e in [WSA_OPERATION_ABORTED, WSAECONNABORTED, WSAECONNRESET, WSAEMSGSIZE, WSAEFAULT, WSAECONNREFUSED] {
            assert_eq!(Ended::of(Err(e)).error(), e);
        }
        assert_eq!(Ended::of(Err(WSAECONNRESET)).status(), 0xC000_020D);
        assert_eq!(Ended::of(Err(WSAEMSGSIZE)).status(), 0x8000_0005);
        assert_eq!(Ended::DISCONNECTED.error(), WSAECONNABORTED);
        assert_eq!(Ended::PORT_UNREACHABLE.error(), WSAECONNRESET);
        assert_eq!(Ended::from_status(STATUS_PENDING), None);
    }
}
