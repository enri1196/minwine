//! `CoWaitForMultipleHandles` and `CoWaitForMultipleObjects` (D320,
//! native run r5's wait family).

use crate::hr;

pub const COWAIT_WAITALL: u32 = 1;
pub const COWAIT_ALERTABLE: u32 = 2;
pub const COWAIT_INPUTAVAILABLE: u32 = 4;
pub const COWAIT_DISPATCH_CALLS: u32 = 8;
pub const COWAIT_DISPATCH_WINDOW_MESSAGES: u32 = 0x10;
const COWAIT_KNOWN: u32 = 0x1F;

pub const CWMO_DISPATCH_CALLS: u32 = 1;
pub const CWMO_DISPATCH_WINDOW_MESSAGES: u32 = 2;
const CWMO_KNOWN: u32 = 3;

pub const WAIT_TIMEOUT: u32 = 258;
pub const WAIT_IO_COMPLETION: u32 = 0xC0;
pub const WAIT_FAILED: u32 = u32::MAX;

/// What to do with a call's arguments before any wait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// Wait with these `COWAIT_*` flags.
    Wait(u32),
    /// Return this HRESULT, the index set to 0 (when there is one).
    Fail(u32),
    /// Return `E_INVALIDARG` without an index to write.
    NoIndex,
    /// Return this HRESULT; the index stays as it was (M9 Task 23 run r2:
    /// `CO_E_NOT_SUPPORTED`).
    Untouched(u32),
}

/// `CoWaitForMultipleHandles(flags, timeout, count, handles, index)`'s
/// argument checks; `handles_null` and `index_null` say which pointers are
/// NULL.
pub fn check_handles(flags: u32, count: u32, handles_null: bool, index_null: bool) -> Check {
    if index_null {
        return Check::NoIndex;
    }
    if count == 0 {
        return Check::Fail(hr::RPC_E_NO_SYNC);
    }
    if handles_null || flags & !COWAIT_KNOWN != 0 {
        return Check::Fail(hr::E_INVALIDARG);
    }
    if flags & COWAIT_DISPATCH_WINDOW_MESSAGES != 0 && flags & COWAIT_DISPATCH_CALLS == 0 {
        // Dispatching window messages needs COWAIT_DISPATCH_CALLS, in an
        // STA and in the MTA (M9 Task 23 run r2, the com families).
        return Check::Untouched(hr::CO_E_NOT_SUPPORTED);
    }
    Check::Wait(flags)
}

/// `CoWaitForMultipleObjects(flags, timeout, count, handles, index)`: the
/// index is 0 before anything else (a NULL index faults on Windows; the
/// caller writes first).
pub fn check_objects(flags: u32, count: u32) -> Check {
    if count == 0 {
        return Check::Fail(hr::RPC_E_NO_SYNC);
    }
    if flags & !CWMO_KNOWN != 0 || count > 63 {
        return Check::Fail(hr::E_INVALIDARG);
    }
    if flags & CWMO_DISPATCH_WINDOW_MESSAGES != 0 && flags & CWMO_DISPATCH_CALLS == 0 {
        return Check::Fail(hr::CO_E_NOT_SUPPORTED);
    }
    let mut f = 0;
    if flags & CWMO_DISPATCH_CALLS != 0 {
        f |= COWAIT_DISPATCH_CALLS;
    }
    if flags & CWMO_DISPATCH_WINDOW_MESSAGES != 0 {
        f |= COWAIT_DISPATCH_WINDOW_MESSAGES;
    }
    Check::Wait(f)
}

/// The result of a wait outside an STA, from `WaitForMultipleObjectsEx`'s
/// `r` (and the last error when it failed): the HRESULT and the index to
/// store.
pub fn outside_sta(r: u32, last_error: u32) -> (u32, u32) {
    match r {
        WAIT_TIMEOUT => (hr::RPC_S_CALLPENDING, r),
        WAIT_FAILED => (hr::from_win32(last_error), r),
        _ => (hr::S_OK, r),
    }
}

/// The result of an STA's wait: the HRESULT and the index to store, if
/// any (a timeout and a failed wait leave it, run r5).
pub fn in_sta(r: u32) -> (u32, Option<u32>) {
    match r {
        WAIT_TIMEOUT | WAIT_FAILED => (hr::RPC_S_CALLPENDING, None),
        _ => (hr::S_OK, Some(r)),
    }
}
