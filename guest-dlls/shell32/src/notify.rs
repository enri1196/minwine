//! `Shell_NotifyIconA/W` (D1202). minwine has no notification area, so no
//! icon can be added, changed or removed: every message fails, as Windows'
//! calls do while no taskbar runs. The structure's size is checked first.

use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::ptr::GuestPtr;
use nt_types::Ptr;
use nt_types::abi::{NOTIFY_ICON_DATA_A_SIZES, NOTIFY_ICON_DATA_W_SIZES};

use crate::imports as k;

const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_INVALID_PARAMETER: u32 = 87;
/// `NIM_SETVERSION`, the last message.
const LAST_MESSAGE: u32 = 4;

/// FALSE for message `message` about the `NOTIFYICONDATA` at `data`, whose
/// `cbSize` is one of `sizes`: ERROR_NOT_SUPPORTED, or ERROR_INVALID_PARAMETER
/// for a call Windows would not take either (both codes inferred).
fn refuse(message: u32, data: u64, sizes: &[u32; 4]) -> u32 {
    if message > LAST_MESSAGE || data == 0 || !sizes.contains(&GuestPtr::<u32>::new(data).read()) {
        k::SetLastError(ERROR_INVALID_PARAMETER);
        return 0;
    }
    static LOGGED: AtomicU32 = AtomicU32::new(0);
    if LOGGED.swap(1, Ordering::Relaxed) == 0 {
        guest_common::log::log(&[
            b"shell32: Shell_NotifyIcon: there is no notification area; no icon is shown (D1202)",
        ]);
    }
    k::SetLastError(ERROR_NOT_SUPPORTED);
    0
}

/// `BOOL Shell_NotifyIconW(DWORD dwMessage, PNOTIFYICONDATAW lpData)`.
#[unsafe(no_mangle)]
pub extern "system" fn Shell_NotifyIconW(message: u32, data: Ptr) -> u32 {
    refuse(message, nt_types::wide(data), &NOTIFY_ICON_DATA_W_SIZES)
}

/// `BOOL Shell_NotifyIconA(DWORD dwMessage, PNOTIFYICONDATAA lpData)`.
#[unsafe(no_mangle)]
pub extern "system" fn Shell_NotifyIconA(message: u32, data: Ptr) -> u32 {
    refuse(message, nt_types::wide(data), &NOTIFY_ICON_DATA_A_SIZES)
}
