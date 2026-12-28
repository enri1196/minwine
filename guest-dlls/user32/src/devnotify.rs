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

//!
//! Power settings and suspend notifications (D1314) are registrations of the
//! same list. A setting's value is sent once, after the registration; that it
//! comes in user32's functions as in PowerSettingRegisterNotification, for
//! which Learn says so, is inferred. Neither a later change nor a suspend is
//! told: nothing in the host reports them to programs.

use crate::old::ptr::{self, GuestPtr};
use crate::old::{call_e, imports as k, notify, state::IsWindow};
use guest_common::sync::SpinLock;
use nt_types::abi::SystemPowerStatus;
use nt_types::window as op;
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
static LIVE: SpinLock<[Kind; SLOTS]> = SpinLock::new([Kind::Free; SLOTS]);

/// What a registration is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Free,
    Device,
    PowerSetting,
    Suspend,
}

/// A new registration's handle, or NULL.
fn register(kind: Kind) -> u64 {
    let mut live = LIVE.lock();
    let Some(i) = live.iter().position(|&l| l == Kind::Free) else { return fail(ERROR_NOT_ENOUGH_MEMORY, 0) };
    live[i] = kind;
    (&raw const MARKERS[i]) as u64
}

/// The registration `h` ends, if it is one of `kind`.
fn unregister(h: u64, kind: Kind) -> u32 {
    let mut live = LIVE.lock();
    match slot(h).filter(|&i| live[i] == kind) {
        Some(i) => {
            live[i] = Kind::Free;
            1
        }
        None => fail(ERROR_INVALID_HANDLE, 0),
    }
}

fn fail<T>(error: u32, value: T) -> T {
    ptr::set_last_error(error);
    value
}

/// The marker `h` is the address of.
fn slot(h: u64) -> Option<usize> {
    let i = h.checked_sub(MARKERS.as_ptr() as u64)?;
    (i.is_multiple_of(8) && i / 8 < SLOTS as u64).then_some((i / 8) as usize)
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
    register(Kind::Device)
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
    unregister(nt_types::wide(h), Kind::Device)
}

// ------------------------------------------------------------ power settings

const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;

const DEVICE_NOTIFY_WINDOW_HANDLE: u32 = 0;
const DEVICE_NOTIFY_SERVICE_HANDLE: u32 = 1;
const DEVICE_NOTIFY_CALLBACK: u32 = 2;

/// The settings whose value is known (`winnt.h`'s GUIDs, as their first field
/// and the last eight bytes as they lie in memory).
const SETTINGS: [([u32; 4], Setting); 8] = [
    // GUID_ACDC_POWER_SOURCE
    ([0x5D3E_9A59, 0x4B00_E9D5, 0x34FF_BDA6, 0x4865_51FF], Setting::Source),
    // GUID_BATTERY_PERCENTAGE_REMAINING
    ([0xA7AD_8041, 0x4CAE_B45A, 0xCBEE_A387, 0xE1A9_68B4], Setting::Battery),
    // GUID_MONITOR_POWER_ON
    ([0x0273_1015, 0x4526_4510, 0xA1E5_E699, 0xEA1A_BD7E], Setting::Is(1)),
    // GUID_CONSOLE_DISPLAY_STATE
    ([0x6FE6_9556, 0x47A0_704A, 0x8DC2_248F, 0x47DA_6F93], Setting::Is(1)),
    // GUID_SESSION_DISPLAY_STATUS
    ([0x2B84_C20E, 0x4DDF_AD23, 0xFF05_DB93, 0xA5FC_7EBD], Setting::Is(1)),
    // GUID_SESSION_USER_PRESENCE: PowerUserPresent
    ([0x3C0F_4548, 0x4C4D_C03F, 0x7E23_F2B9, 0x7663_68DE], Setting::Is(0)),
    // GUID_GLOBAL_USER_PRESENCE: PowerUserPresent
    ([0x786E_8A1D, 0x4344_B427, 0xE709_0792, 0xA9BE_DC0B], Setting::Is(0)),
    // GUID_SYSTEM_AWAYMODE: not in away mode
    ([0x98A7_F580, 0x48AA_01F7, 0x3544_0F9C, 0xC0E5_292C], Setting::Is(0)),
];

#[derive(Clone, Copy)]
enum Setting {
    /// SYSTEM_POWER_CONDITION: mains (0) or battery (1).
    Source,
    Battery,
    Is(u32),
}

nt_types::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `POWERBROADCAST_SETTING` (`winuser.h`) with a DWORD of data.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    struct PowerBroadcastSetting {
        guid: [u32; 4] = 0,
        length: u32 = 16,
        data: u32 = 20,
    }
}

/// `HPOWERNOTIFY RegisterPowerSettingNotification(HANDLE recipient, LPCGUID
/// setting, DWORD flags)`. A setting minwine knows no value of is registered
/// and never told.
#[unsafe(no_mangle)]
pub extern "system" fn RegisterPowerSettingNotification(recipient: SPtr, setting: Ptr, flags: u32) -> u64 {
    let setting = nt_types::wide(setting);
    match flags {
        DEVICE_NOTIFY_WINDOW_HANDLE => {}
        // A service's handler is advapi32's.
        DEVICE_NOTIFY_SERVICE_HANDLE => return fail(ERROR_NOT_SUPPORTED, 0),
        _ => return fail(ERROR_INVALID_PARAMETER, 0),
    }
    if setting == 0 {
        return fail(ERROR_INVALID_PARAMETER, 0);
    }
    if IsWindow(recipient) == 0 {
        return fail(ERROR_INVALID_WINDOW_HANDLE, 0);
    }
    let guid = GuestPtr::<[u32; 4]>::new(setting).read();
    let h = register(Kind::PowerSetting);
    if h != 0
        && let Some(i) = SETTINGS.iter().position(|s| s.0 == guid)
    {
        call_e(op::MESSAGE_INFO, &[8, nt_types::wide_s(recipient), i as u64]);
    }
    h
}

/// The value of setting `i` to window `hwnd` (`private::POWER`).
pub(crate) fn tell_setting(hwnd: u64, i: u64) {
    const WM_POWERBROADCAST: u32 = 0x218;
    const PBT_POWERSETTINGCHANGE: u64 = 0x8013;
    let Some((guid, setting)) = SETTINGS.get(i as usize) else { return };
    let mut s = SystemPowerStatus::default();
    k::GetSystemPowerStatus(ptr::addr_of(&mut s));
    let data = match *setting {
        Setting::Source => u32::from(s.ac_line_status == 0),
        // 255: no battery, whose machine is full.
        Setting::Battery => u32::from(s.battery_life_percent.min(100)),
        Setting::Is(v) => v,
    };
    let mut p = PowerBroadcastSetting { guid: *guid, length: 4, data };
    notify(hwnd, WM_POWERBROADCAST, PBT_POWERSETTINGCHANGE, ptr::addr_of(&mut p));
}

#[unsafe(no_mangle)]
pub extern "system" fn UnregisterPowerSettingNotification(h: Ptr) -> u32 {
    unregister(nt_types::wide(h), Kind::PowerSetting)
}

/// `HPOWERNOTIFY RegisterSuspendResumeNotification(HANDLE recipient, DWORD
/// flags)`: a window, or a DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS (callback,
/// context).
#[unsafe(no_mangle)]
pub extern "system" fn RegisterSuspendResumeNotification(recipient: SPtr, flags: u32) -> u64 {
    match flags {
        DEVICE_NOTIFY_WINDOW_HANDLE if IsWindow(recipient) == 0 => return fail(ERROR_INVALID_WINDOW_HANDLE, 0),
        DEVICE_NOTIFY_WINDOW_HANDLE => {}
        DEVICE_NOTIFY_CALLBACK => {
            let at = nt_types::wide_s(recipient);
            if at == 0 || GuestPtr::<Ptr>::new(at).read() == 0 {
                return fail(ERROR_INVALID_PARAMETER, 0);
            }
        }
        _ => return fail(ERROR_INVALID_PARAMETER, 0),
    }
    register(Kind::Suspend)
}

#[unsafe(no_mangle)]
pub extern "system" fn UnregisterSuspendResumeNotification(h: Ptr) -> u32 {
    unregister(nt_types::wide(h), Kind::Suspend)
}
