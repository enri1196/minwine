//! Device notifications (M10 Witcher 3, D775): RegisterDeviceNotificationW
//! and UnregisterDeviceNotification, as Wwise's motion plug-in in
//! witcher3.exe registers its window for every device interface class
//! (`DEVICE_NOTIFY_ALL_INTERFACE_CLASSES`) and stores the handle unchecked.
//!
//! minwine models no device arrival or removal (setupapi and cfgmgr32
//! answer an empty device set, hid has no collections: D764, D770), so a
//! registration is recorded and never notified: no WM_DEVICECHANGE is
//! sent. The validation and its error codes are inferred (Learn documents
//! only NULL and GetLastError); m10_witcher_imports observes them.

use crate::ptr::{self, GuestPtr};
use guest_common::sync::SpinLock;

const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_DATA: u32 = 13;
const ERROR_INVALID_FLAGS: u32 = 1004;
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;

/// `DEVICE_NOTIFY_SERVICE_HANDLE` and `DEVICE_NOTIFY_ALL_INTERFACE_CLASSES`.
const NOTIFY_SERVICE: u32 = 0x1;
const NOTIFY_ALL_CLASSES: u32 = 0x4;
/// `DBT_DEVTYP_DEVICEINTERFACE` and `DBT_DEVTYP_HANDLE` (Learn: the only
/// filters RegisterDeviceNotification takes).
const DEVTYP_DEVICEINTERFACE: u32 = 5;
const DEVTYP_HANDLE: u32 = 6;
/// The smallest filter of each type: `DEV_BROADCAST_DEVICEINTERFACE_W`
/// up to its name's first unit (12 + 16 + 2), and `DEV_BROADCAST_HANDLE`
/// up to its handle (16 + 8).
const MIN_INTERFACE: u32 = 30;
const MIN_HANDLE: u32 = 24;

const SLOTS: usize = 256;

/// The live registrations: a handle is the address of its marker.
static MARKERS: [u64; SLOTS] = [0; SLOTS];
static LIVE: SpinLock<[bool; SLOTS]> = SpinLock::new([false; SLOTS]);

fn fail<T>(error: u32, value: T) -> T {
    ptr::set_last_error(error);
    value
}

fn slot_of(h: u64) -> Option<usize> {
    let base = MARKERS.as_ptr() as u64;
    if h < base || !(h - base).is_multiple_of(8) || (h - base) / 8 >= SLOTS as u64 {
        return None;
    }
    let i = ((h - base) / 8) as usize;
    LIVE.lock()[i].then_some(i)
}

/// Whether the filter at `filter` is one RegisterDeviceNotification takes:
/// its `DEV_BROADCAST_HDR` (size, device type, reserved) names an
/// interface or a handle filter of at least that type's size, and
/// `DEVICE_NOTIFY_ALL_INTERFACE_CLASSES` comes only with an interface
/// filter (Learn).
fn filter_ok(filter: u64, flags: u32) -> bool {
    if filter == 0 {
        return false;
    }
    let [size, kind, _reserved] = GuestPtr::<[u32; 3]>::new(filter).read();
    match kind {
        DEVTYP_DEVICEINTERFACE => size >= MIN_INTERFACE,
        DEVTYP_HANDLE => size >= MIN_HANDLE && flags & NOTIFY_ALL_CLASSES == 0,
        _ => false,
    }
}

/// `HDEVNOTIFY RegisterDeviceNotificationW(HANDLE hRecipient, LPVOID
/// NotificationFilter, DWORD Flags)`: a handle, or NULL with the last
/// error.
#[unsafe(no_mangle)]
pub extern "system" fn RegisterDeviceNotificationW(recipient: u64, filter: u64, flags: u32) -> u64 {
    if flags & !(NOTIFY_SERVICE | NOTIFY_ALL_CLASSES) != 0 {
        return fail(ERROR_INVALID_FLAGS, 0);
    }
    // minwine runs no services, so no handle is a service status handle.
    if flags & NOTIFY_SERVICE != 0 {
        return fail(ERROR_INVALID_HANDLE, 0);
    }
    if crate::state::IsWindow(recipient) == 0 {
        return fail(ERROR_INVALID_WINDOW_HANDLE, 0);
    }
    if !filter_ok(filter, flags) {
        return fail(ERROR_INVALID_DATA, 0);
    }
    let mut live = LIVE.lock();
    let Some(i) = live.iter().position(|&l| !l) else { return fail(ERROR_NOT_ENOUGH_MEMORY, 0) };
    live[i] = true;
    (&raw const MARKERS[i]) as u64
}

/// `BOOL UnregisterDeviceNotification(HDEVNOTIFY Handle)`: the
/// registration ends; a handle that is not live is ERROR_INVALID_HANDLE.
#[unsafe(no_mangle)]
pub extern "system" fn UnregisterDeviceNotification(h: u64) -> u32 {
    let Some(i) = slot_of(h) else { return fail(ERROR_INVALID_HANDLE, 0) };
    LIVE.lock()[i] = false;
    1
}
