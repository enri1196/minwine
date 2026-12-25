//! `WSARecv` and `WSASend` (D914): their flags, their `WSABUF` arrays and
//! the values an overlapped call leaves in its `WSAOVERLAPPED`.

use crate::error::{WSAEINVAL, WSAEOPNOTSUPP};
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

/// The total length of a buffer array's lengths, or `WSAEINVAL` for an
/// empty array (inferred: Learn names no error for a zero count).
pub fn total(lens: impl Iterator<Item = u32>, count: u32) -> Result<u64, u32> {
    if count == 0 {
        return Err(WSAEINVAL);
    }
    Ok(lens.map(u64::from).sum())
}

/// The pieces that spread `n` bytes over buffers of `lens`, in order:
/// `(buffer index, offset in the data, length)`, empty buffers skipped.
pub fn pieces(lens: &[u32], n: usize) -> impl Iterator<Item = (usize, usize, usize)> + '_ {
    let mut at = 0usize;
    lens.iter().enumerate().filter_map(move |(i, &len)| {
        let take = (len as usize).min(n - at);
        if take == 0 {
            return None;
        }
        let p = (i, at, take);
        at += take;
        Some(p)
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
    fn totals_and_pieces() {
        assert_eq!(total([].into_iter(), 0), Err(WSAEINVAL));
        assert_eq!(total([3, 0, u32::MAX].into_iter(), 3), Ok(3 + u64::from(u32::MAX)));
        let lens = [3, 0, 4, 5];
        let all: Vec<_> = pieces(&lens, 9).collect();
        assert_eq!(all, [(0, 0, 3), (2, 3, 4), (3, 7, 2)]);
        assert_eq!(pieces(&lens, 0).count(), 0);
        let full: Vec<_> = pieces(&lens, 12).collect();
        assert_eq!(full.last(), Some(&(3, 7, 5)));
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
