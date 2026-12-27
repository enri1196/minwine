//! The wait for a request whose `IO_STATUS_BLOCK` is on the stack of the call
//! that made it (D1415).

use nt_types::NtStatus;

use crate::ptr::{addr_of, load_u32};

const MILLISECOND: i64 = 10_000;
/// The longest single wait, in milliseconds.
const LONGEST: i64 = 128;

/// Wait until the request that will write the `IO_STATUS_BLOCK` at `iosb` has
/// written it, and return its status. The block held `STATUS_PENDING` when the
/// request was made; its `Information` is written before its `Status` (D263).
///
/// `wait` waits on the file for a relative timeout (the address of a
/// `LARGE_INTEGER`), `sleep` only for the time. The file's event says no more
/// than that some request of the file is over, or nothing at all: the program
/// may have closed the handle, or turned the event off
/// (`FILE_SKIP_SET_EVENT_ON_HANDLE`). Only the block tells.
#[cold]
#[inline(never)]
pub fn settle(iosb: u64, wait: impl Fn(u64) -> u32, sleep: impl Fn(u64)) -> u32 {
    let mut ms = 1;
    loop {
        // `Status` is the first member in both widths.
        let status = load_u32(iosb);
        if NtStatus(status) != NtStatus::PENDING {
            return status;
        }
        let mut time = -ms * MILLISECOND;
        if NtStatus(wait(addr_of(&mut time))) == NtStatus::TIMEOUT {
            ms = (2 * ms).min(LONGEST);
        } else if NtStatus(load_u32(iosb)) == NtStatus::PENDING {
            // Set by another request, and it stays set until the next begins.
            let mut time = -MILLISECOND;
            sleep(addr_of(&mut time));
        }
    }
}
