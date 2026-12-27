//! `WSARecv` and `WSASend` (D914): their flags, their `WSABUF` arrays and
//! the values an overlapped call leaves in its `WSAOVERLAPPED`.

use crate::error::WSAEOPNOTSUPP;
use crate::proto::{MSG_DONTROUTE, MSG_OOB, MSG_PEEK, MSG_WAITALL};
use nt_types::socket::msg;

/// `MSG_PUSH_IMMEDIATE` (`ws2def.h`): a receive hint, nothing to do.
pub const MSG_PUSH_IMMEDIATE: i32 = 0x20;
/// `MSG_PARTIAL` (`ws2def.h`): message-oriented protocols only.
pub const MSG_PARTIAL: i32 = 0x8000;

/// `WSA_OPERATION_ABORTED`, `WSA_IO_INCOMPLETE`, `WSA_IO_PENDING`
/// (`winerror.h`'s `ERROR_OPERATION_ABORTED`, `ERROR_IO_INCOMPLETE`,
/// `ERROR_IO_PENDING`).
pub const WSA_OPERATION_ABORTED: u32 = 995;
pub const WSA_IO_INCOMPLETE: u32 = 996;
pub const WSA_IO_PENDING: u32 = 997;

/// `STATUS_PENDING` and `STATUS_CANCELLED`: an overlapped operation's
/// `Internal` while it runs, and after its socket closed under it.
pub const STATUS_PENDING: u32 = 0x103;
pub const STATUS_CANCELLED: u32 = 0xC000_0120;

/// `WSARecv`'s `*lpFlags` as neutral flags: `MSG_PEEK`, `MSG_OOB`,
/// `MSG_WAITALL` and the `MSG_PUSH_IMMEDIATE` hint (Learn); any other bit
/// is `WSAEOPNOTSUPP` (inferred).
pub fn recv_flags(f: i32) -> Result<u32, u32> {
    if f & !(MSG_OOB | MSG_PEEK | MSG_WAITALL | MSG_PUSH_IMMEDIATE) != 0 {
        return Err(WSAEOPNOTSUPP);
    }
    let mut n = 0;
    if f & MSG_OOB != 0 {
        n |= msg::OOB;
    }
    if f & MSG_PEEK != 0 {
        n |= msg::PEEK;
    }
    if f & MSG_WAITALL != 0 {
        n |= msg::WAITALL;
    }
    Ok(n)
}

/// `WSASend`'s `dwFlags` as neutral flags: `MSG_OOB` and `MSG_DONTROUTE`.
/// `MSG_PARTIAL` is for message-oriented protocols, which TCP and UDP are
/// not (Learn), so it and any other bit are `WSAEOPNOTSUPP`.
pub fn send_flags(f: i32) -> Result<u32, u32> {
    if f & !(MSG_OOB | MSG_DONTROUTE) != 0 {
        return Err(WSAEOPNOTSUPP);
    }
    let mut n = 0;
    if f & MSG_OOB != 0 {
        n |= msg::OOB;
    }
    if f & MSG_DONTROUTE != 0 {
        n |= msg::DONTROUTE;
    }
    Ok(n)
}

/// `WSASendMsg`'s `dwFlags`: `MSG_DONTROUTE` alone (Learn).
pub fn message_flags(f: i32) -> Result<u32, u32> {
    if f & MSG_OOB != 0 { Err(WSAEOPNOTSUPP) } else { send_flags(f) }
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

/// The `Internal` an overlapped operation ends with: 0, the socket closed
/// (`STATUS_CANCELLED`), or the Winsock error as a `MinwineSocket` status
/// (D749 item 2's form, which [`completion_error`] reads back).
pub fn completion_status(r: Result<(), Option<u32>>) -> u32 {
    match r {
        Ok(()) => 0,
        Err(None) => STATUS_CANCELLED,
        Err(Some(e)) => nt_types::socket::wsa_status(e).to_raw(),
    }
}

/// The Winsock error of an ended operation's `Internal`: 0 for success,
/// `WSA_OPERATION_ABORTED` for `STATUS_CANCELLED`.
pub fn completion_error(internal: u32) -> u32 {
    match internal {
        0 => 0,
        STATUS_CANCELLED => WSA_OPERATION_ABORTED,
        s => crate::error::from_status(s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::{WSAECONNRESET, WSAEMSGSIZE};
    use std::vec::Vec;

    #[test]
    fn flags() {
        assert_eq!(recv_flags(MSG_PEEK | MSG_PUSH_IMMEDIATE), Ok(msg::PEEK));
        assert_eq!(recv_flags(MSG_WAITALL | MSG_OOB), Ok(msg::WAITALL | msg::OOB));
        assert_eq!(recv_flags(MSG_PARTIAL), Err(WSAEOPNOTSUPP));
        assert_eq!(send_flags(MSG_OOB | MSG_DONTROUTE), Ok(msg::OOB | msg::DONTROUTE));
        assert_eq!(send_flags(MSG_PARTIAL), Err(WSAEOPNOTSUPP));
        assert_eq!(send_flags(MSG_PEEK), Err(WSAEOPNOTSUPP));
    }

    #[test]
    fn a_message_takes_no_out_of_band_flag() {
        assert_eq!(message_flags(MSG_DONTROUTE), Ok(msg::DONTROUTE));
        assert_eq!(message_flags(MSG_OOB), Err(WSAEOPNOTSUPP));
        assert_eq!(message_flags(MSG_PARTIAL), Err(WSAEOPNOTSUPP));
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
        assert_eq!(completion_error(completion_status(Ok(()))), 0);
        assert_eq!(completion_status(Err(None)), STATUS_CANCELLED);
        assert_eq!(completion_error(STATUS_CANCELLED), WSA_OPERATION_ABORTED);
        for e in [WSAECONNRESET, WSAEMSGSIZE] {
            assert_eq!(completion_error(completion_status(Err(Some(e)))), e);
        }
    }
}
