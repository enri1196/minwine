//! The reasons a window gives for blocking the system's shutdown (D1121):
//! kept with the window, as a property, until it takes them back. minwine
//! never shuts the system down, so nothing shows them.

use crate::imports::{self as k, HeapBlock};
use crate::props::{GetPropW, RemovePropW, SetPropW};
use crate::ptr::{self, GuestPtr};
use crate::state::GetWindowThreadProcessId;
use nt_types::{Ptr, SPtr, narrow, wide};

/// The property's name, no program's own.
const NAME: [u16; 13] = {
    let s = b"minwine.block";
    let mut out = [0u16; 13];
    let mut i = 0;
    while i < 13 {
        out[i] = s[i] as u16;
        i += 1;
    }
    out
};
/// Learn: MAX_STR_BLOCKREASON.
const MAX_REASON: usize = 256;
const ACCESS_DENIED: u32 = 5;
const NOT_ENOUGH_MEMORY: u32 = 8;
const INVALID_PARAMETER: u32 = 87;
const NOT_FOUND: u32 = 1168;
const INSUFFICIENT_BUFFER: u32 = 122;

fn fail(e: u32) -> u32 {
    ptr::set_last_error(e);
    0
}

fn with_name<T>(f: impl FnOnce(Ptr) -> T) -> T {
    let mut name = [0u16; 14];
    name[..13].copy_from_slice(&NAME);
    f(narrow(ptr::addr_of(&mut name)))
}

/// `hwnd`'s thread is the caller's; else the last error is set.
fn own(hwnd: SPtr) -> bool {
    match GetWindowThreadProcessId(hwnd, narrow(0)) {
        0 => false,
        t if t == k::GetCurrentThreadId() => true,
        _ => fail(ACCESS_DENIED) != 0,
    }
}

fn drop_reason(hwnd: SPtr) -> bool {
    let old = with_name(|n| RemovePropW(hwnd, n));
    HeapBlock::from_raw(old).is_some()
}

/// `BOOL ShutdownBlockReasonCreate(HWND, LPCWSTR)`: by the window's own
/// thread only; a second reason takes the first one's place.
#[unsafe(no_mangle)]
pub extern "system" fn ShutdownBlockReasonCreate(hwnd: SPtr, reason: Ptr) -> u32 {
    if !own(hwnd) {
        return 0;
    }
    let at = wide(reason);
    if at == 0 {
        return fail(INVALID_PARAMETER);
    }
    let n = ptr::wcslen(at).min(MAX_REASON - 1);
    let Some(b) = HeapBlock::new(2 * (n as u64 + 1)) else { return fail(NOT_ENOUGH_MEMORY) };
    ptr::copy(b.addr(), at, 2 * n as u64);
    GuestPtr::<u16>::new(b.addr()).add(n).write(0);
    drop_reason(hwnd);
    if with_name(|name| SetPropW(hwnd, name, narrow(b.addr()))) == 0 {
        return 0;
    }
    b.into_raw();
    1
}

/// `BOOL ShutdownBlockReasonDestroy(HWND)`
#[unsafe(no_mangle)]
pub extern "system" fn ShutdownBlockReasonDestroy(hwnd: SPtr) -> u32 {
    if !own(hwnd) {
        return 0;
    }
    if drop_reason(hwnd) { 1 } else { fail(NOT_FOUND) }
}

/// `BOOL ShutdownBlockReasonQuery(HWND, LPWSTR, DWORD *pcchBuff)`: the
/// characters needed, the NUL included, go to `*pcchBuff` either way.
#[unsafe(no_mangle)]
pub extern "system" fn ShutdownBlockReasonQuery(hwnd: SPtr, out: Ptr, count: Ptr) -> u32 {
    let (out, count) = (wide(out), wide(count));
    if count == 0 {
        return fail(INVALID_PARAMETER);
    }
    let at = with_name(|n| GetPropW(hwnd, n));
    if at == 0 {
        return fail(NOT_FOUND);
    }
    let need = ptr::wcslen(at) as u32 + 1;
    let count = GuestPtr::<u32>::new(count);
    let have = count.read();
    count.write(need);
    if out == 0 {
        return 1;
    }
    if have < need {
        return fail(INSUFFICIENT_BUFFER);
    }
    ptr::copy(out, at, 2 * u64::from(need));
    1
}
