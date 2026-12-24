//! WaitForInputIdle (D1201): a process tells that its input is idle when a
//! thread of it first finds no message, in GetMessage before the wait or in
//! PeekMessage, by a named event of its own that stays signaled. The waiter
//! and the process each make the event or open the other's, so it does not
//! matter who comes first.

use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, GuestPtr};
use core::sync::atomic::{AtomicBool, Ordering};
use nt_types::{SPtr, narrow, wide_s};

const WAIT_FAILED: u32 = u32::MAX;
const WAIT_TIMEOUT: u32 = 258;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_GEN_FAILURE: u32 = 31;
const INFINITE: u32 = u32::MAX;
/// Milliseconds between two looks for the image name.
const STEP: u32 = 5;
const PREFIX: &[u8] = b"Local\\minwine.input-idle.";

static TOLD: AtomicBool = AtomicBool::new(false);

/// Process `pid`'s event, made when it does not exist yet; 0 on failure.
fn event(pid: u32) -> u64 {
    let mut name = [0u16; PREFIX.len() + 11];
    for (to, &c) in name.iter_mut().zip(PREFIX) {
        *to = u16::from(c);
    }
    let digits = pid.checked_ilog10().unwrap_or(0) as usize + 1;
    let mut left = pid;
    for to in name[PREFIX.len()..PREFIX.len() + digits].iter_mut().rev() {
        *to = u16::from(b'0') + (left % 10) as u16;
        left /= 10;
    }
    k::CreateEventW(0, 1, 0, ptr::addr_of(&mut name))
}

/// Whether this process has still to tell that its input is idle.
pub fn untold() -> bool {
    !TOLD.load(Ordering::Relaxed)
}

/// This process has no input pending: said once, the last error kept.
pub fn tell() {
    if TOLD.swap(true, Ordering::Relaxed) {
        return;
    }
    let error = ptr::last_error();
    // The handle stays open: the event lasts as long as the process.
    let h = event(k::GetCurrentProcessId());
    if h != 0 {
        k::SetEvent(h);
    }
    ptr::set_last_error(error);
}

/// Whether the program `process` runs is one for the graphical subsystem:
/// Learn has the function return at once for a console application. `None`
/// when its headers cannot be read.
fn is_graphical(process: u64) -> Option<bool> {
    const GENERIC_READ: u32 = 0x8000_0000;
    const SHARE_ALL: u32 = 7;
    const OPEN_EXISTING: u32 = 3;
    const HEAD: usize = 4096;
    const E_LFANEW: usize = 0x3C;
    /// OptionalHeader.Subsystem from the NT headers, in both formats.
    const SUBSYSTEM: usize = 0x5C;
    const WINDOWS_GUI: u16 = 2;
    let mut units = 32768u32;
    let path = HeapBlock::new(2 * u64::from(units))?;
    if k::QueryFullProcessImageNameW(process, 0, path.addr(), ptr::addr_of(&mut units)) == 0 {
        return None;
    }
    let file = k::CreateFileW(path.addr(), GENERIC_READ, SHARE_ALL, 0, OPEN_EXISTING, 0, 0);
    if file == u64::MAX || file == u64::from(u32::MAX) {
        return None;
    }
    let mut head = [0u8; HEAD];
    let mut got = 0u32;
    k::ReadFile(file, ptr::addr_of(&mut head), HEAD as u32, ptr::addr_of(&mut got), 0);
    k::CloseHandle(file);
    let head = &head[..(got as usize).min(HEAD)];
    let nt = u32::from_le_bytes(head.get(E_LFANEW..E_LFANEW + 4)?.try_into().ok()?) as usize;
    let at = nt.checked_add(SUBSYSTEM)?;
    let field = head.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([field[0], field[1]]) == WINDOWS_GUI)
}

/// `DWORD WaitForInputIdle(HANDLE, DWORD ms)`: 0 once the process has had
/// no input to work on, which it keeps being for good (Learn: the function
/// waits only once), WAIT_TIMEOUT, or WAIT_FAILED at once for a console
/// application. A process that ends first is WAIT_FAILED (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn WaitForInputIdle(process: SPtr, ms: u32) -> u32 {
    let process = wide_s(process);
    let pid = k::GetProcessId(process);
    if pid == 0 {
        return WAIT_FAILED;
    }
    // A process just made has no image name for a moment.
    let (mut left, mut graphical) = (ms, is_graphical(process));
    while graphical.is_none() && ptr::last_error() == ERROR_GEN_FAILURE && left > STEP {
        let mut one = narrow(process);
        if k::WaitForMultipleObjects(1, ptr::addr_of(&mut one), 0, STEP) != WAIT_TIMEOUT {
            return WAIT_FAILED;
        }
        if ms != INFINITE {
            left -= STEP;
        }
        graphical = is_graphical(process);
    }
    if graphical == Some(false) {
        return WAIT_FAILED;
    }
    let h = event(pid);
    if h == 0 {
        ptr::set_last_error(ERROR_NOT_ENOUGH_MEMORY);
        return WAIT_FAILED;
    }
    let mut handles = [narrow(h), narrow(process)];
    let r = k::WaitForMultipleObjects(2, GuestPtr::of(&mut handles).addr(), 0, left);
    k::CloseHandle(h);
    match r {
        0 | WAIT_TIMEOUT => r,
        _ => WAIT_FAILED,
    }
}
