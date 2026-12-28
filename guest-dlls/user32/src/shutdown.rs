//! The reasons a window gives for blocking the system's shutdown (D1139), kept until it
//! takes them back or is gone. minwine never shuts the system down, so nothing shows them.
//! A window's reason is this process's to ask for: the host does not have it (D1499).

use crate::bridge::{Win32, error, fail};
use crate::handle::Hwnd;
use crate::list::List;
use crate::ptr::{GuestPtr, GuestSlice, Monitor, thread_id, wide_str};
use crate::window::Window;

/// Learn: MAX_STR_BLOCKREASON, with the NUL.
const MAX_REASON: usize = 256;

#[derive(Clone, Copy)]
struct Reason {
    hwnd: Hwnd,
    /// The window's thread.
    thread: u32,
    text: [u16; MAX_REASON],
}

impl Reason {
    /// The units before the NUL.
    fn len(&self) -> usize {
        self.text.iter().position(|c| *c == 0).unwrap_or(MAX_REASON - 1)
    }
}

static REASONS: Monitor<List<Reason>> = Monitor::new(List::new());

/// `hwnd`'s thread, when it is the caller's.
fn own(hwnd: Hwnd) -> Result<u32, Win32> {
    match hwnd.thread() {
        0 => Err(error::INVALID_WINDOW_HANDLE),
        t if t == thread_id() => Ok(t),
        _ => Err(Win32::ACCESS_DENIED),
    }
}

/// `BOOL ShutdownBlockReasonCreate(HWND, LPCWSTR)`: by the window's own
/// thread only; a second reason takes the first one's place. Not for a child, nor without a
/// reason; an empty one is one (native run D35).
#[unsafe(no_mangle)]
pub extern "system" fn ShutdownBlockReasonCreate(hwnd: Hwnd, reason: GuestPtr<u16>) -> u32 {
    let thread = match own(hwnd) {
        Ok(thread) => thread,
        Err(e) => return fail(e),
    };
    if hwnd.is_child() || reason.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    let mut text = [0u16; MAX_REASON];
    let given = wide_str(reason);
    let n = given.len().min(MAX_REASON - 1);
    GuestSlice::new(given.ptr(), n).read_into(&mut text[..n]);
    let kept = REASONS.with(|all| {
        all.retain(|r| r.hwnd != hwnd);
        all.push(Reason { hwnd, thread, text })
    });
    if kept == Some(true) { 1 } else { fail(Win32::NOT_ENOUGH_MEMORY) }
}

/// `BOOL ShutdownBlockReasonDestroy(HWND)`
#[unsafe(no_mangle)]
pub extern "system" fn ShutdownBlockReasonDestroy(hwnd: Hwnd) -> u32 {
    if let Err(e) = own(hwnd) {
        return fail(e);
    }
    if forget(|r| r.hwnd == hwnd) { 1 } else { fail(Win32::NOT_FOUND) }
}

/// `BOOL ShutdownBlockReasonQuery(HWND, LPWSTR, DWORD *pcchBuff)`: the
/// characters needed, the NUL included, go to `*pcchBuff` either way.
#[unsafe(no_mangle)]
pub extern "system" fn ShutdownBlockReasonQuery(hwnd: Hwnd, out: GuestPtr<u16>, count: GuestPtr<u32>) -> u32 {
    if count.is_null() || hwnd.is_desktop() {
        return fail(Win32::INVALID_PARAMETER);
    }
    if !hwnd.is_valid() {
        return 0;
    }
    let Some(reason) = REASONS.with(|all| all.iter().find(|r| r.hwnd == hwnd).copied()).flatten() else {
        return fail(Win32::NOT_FOUND);
    };
    let need = reason.len() + 1;
    let have = count.read();
    count.write(need as u32);
    if out.is_null() {
        return 1;
    }
    if (have as usize) < need {
        return fail(Win32::INSUFFICIENT_BUFFER);
    }
    GuestSlice::new(out, need).copy_from(&reason.text[..need]);
    1
}

/// Drop the reasons that are `gone`; was there one?
fn forget(gone: impl Fn(&Reason) -> bool) -> bool {
    REASONS.with(|all| {
        let n = all.len();
        all.retain(|r| !gone(r));
        all.len() != n
    }) == Some(true)
}

/// Window `hwnd` is being destroyed.
pub(crate) fn destroyed(hwnd: Hwnd) {
    forget(|r| r.hwnd == hwnd);
}

/// The calling thread ends, and its windows with it.
pub(crate) fn thread_gone() {
    let me = thread_id();
    forget(|r| r.thread == me);
}
