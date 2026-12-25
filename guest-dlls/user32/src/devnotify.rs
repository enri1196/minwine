//! Device notifications (M10 target program, D775): RegisterDeviceNotificationW
//! and UnregisterDeviceNotification, as Wwise's motion plug-in in
//! the program's executable registers its window for every device interface class
//! (`DEVICE_NOTIFY_ALL_INTERFACE_CLASSES`) and stores the handle unchecked.
//!
//! minwine models no device arrival or removal (setupapi and cfgmgr32
//! answer an empty device set, hid has no collections: D764, D770), so a
//! registration is recorded and never notified: no WM_DEVICECHANGE is
//! sent.
//!
//! Windows checks only the filter's device type (native run 48535403403,
//! D781): a window handle that is not a window, an unknown flag, a handle
//! filter with `DEVICE_NOTIFY_ALL_INTERFACE_CLASSES` and a 12-byte
//! interface filter all got a handle; a volume filter got NULL and
//! `ERROR_INVALID_DATA`. A NULL filter is NULL and
//! `ERROR_INVALID_PARAMETER` (native run 48553838401, D784).

use crate::ptr::{self, GuestPtr};
use guest_common::sync::SpinLock;
use nt_types::{Ptr, SPtr};

const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_DATA: u32 = 13;
const ERROR_INVALID_PARAMETER: u32 = 87;

/// `DBT_DEVTYP_DEVICEINTERFACE` and `DBT_DEVTYP_HANDLE` (Learn: the only
/// filters RegisterDeviceNotification takes).
const DEVTYP_DEVICEINTERFACE: u32 = 5;
const DEVTYP_HANDLE: u32 = 6;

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
/// interface or a handle filter, whatever its size (observed).
fn filter_ok(filter: u64) -> bool {
    let [_size, kind, _reserved] = GuestPtr::<[u32; 3]>::new(filter).read();
    matches!(kind, DEVTYP_DEVICEINTERFACE | DEVTYP_HANDLE)
}

/// `HDEVNOTIFY RegisterDeviceNotificationW(HANDLE hRecipient, LPVOID
/// NotificationFilter, DWORD Flags)`: a handle, or NULL with the last
/// error.
#[unsafe(no_mangle)]
pub extern "system" fn RegisterDeviceNotificationW(_recipient: SPtr, filter: Ptr, _flags: u32) -> u64 {
    let _recipient = nt_types::wide_s(_recipient);
    let filter = nt_types::wide(filter);
    if filter == 0 {
        return fail(ERROR_INVALID_PARAMETER, 0);
    }
    if !filter_ok(filter) {
        return fail(ERROR_INVALID_DATA, 0);
    }
    let mut live = LIVE.lock();
    let Some(i) = live.iter().position(|&l| !l) else { return fail(ERROR_NOT_ENOUGH_MEMORY, 0) };
    live[i] = true;
    (&raw const MARKERS[i]) as u64
}

/// RegisterDeviceNotificationA (D1314): the A and W functions take the same
/// filter, whose class is a GUID; only the messages of an ANSI window have
/// their device names in bytes, and none is sent.
#[unsafe(no_mangle)]
pub extern "system" fn RegisterDeviceNotificationA(recipient: SPtr, filter: Ptr, flags: u32) -> u64 {
    RegisterDeviceNotificationW(recipient, filter, flags)
}

/// `BOOL UnregisterDeviceNotification(HDEVNOTIFY Handle)`: the
/// registration ends; a handle that is not live is ERROR_INVALID_HANDLE.
#[unsafe(no_mangle)]
pub extern "system" fn UnregisterDeviceNotification(h: Ptr) -> u32 {
    let h = nt_types::wide(h);
    let Some(i) = slot_of(h) else { return fail(ERROR_INVALID_HANDLE, 0) };
    LIVE.lock()[i] = false;
    1
}
