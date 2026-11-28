//! Raw input (M9 Task 28, D431): thin exports over window-bridge operation
//! 107's raw selectors. The host validates, answers and copies the records
//! into the caller's buffers; an error is the UINT functions' -1 with the
//! thread's last error (native runs r1 to r3 of `m9_mouse_probe`).
use crate::{call_e, ptr};
use nt_types::window::{self as op, mouse as sel};

/// A UINT raw-input function: the value, or -1 with the last error.
fn raw(args: &[u64]) -> u32 {
    let (v, e) = call_e(op::MOUSE, args);
    if e != 0 {
        ptr::set_last_error(e);
        return u32::MAX;
    }
    v as u32
}

/// RegisterRawInputDevices: all or nothing; FALSE with
/// ERROR_INVALID_PARAMETER or ERROR_INVALID_FLAGS for a bad entry.
#[unsafe(no_mangle)]
pub extern "system" fn RegisterRawInputDevices(devices: u64, count: u32, size: u32) -> u32 {
    let (v, e) = call_e(op::MOUSE, &[sel::RAW_REGISTER, devices, u64::from(count), u64::from(size)]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    v as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetRegisteredRawInputDevices(devices: u64, count: u64, size: u32) -> u32 {
    raw(&[sel::RAW_REGISTERED, devices, count, u64::from(size)])
}

#[unsafe(no_mangle)]
pub extern "system" fn GetRawInputDeviceList(list: u64, count: u64, size: u32) -> u32 {
    raw(&[sel::RAW_DEVICES, list, count, u64::from(size)])
}

#[unsafe(no_mangle)]
pub extern "system" fn GetRawInputDeviceInfoW(device: u64, command: u32, data: u64, size: u64) -> u32 {
    raw(&[sel::RAW_DEVICE_INFO, device, u64::from(command), data, size, 0])
}

/// GetRawInputDeviceInfoA: RIDI_DEVICENAME's size is twice the character
/// count, as Windows reports it (r1 `ridi-name-chars-a-mouse`).
#[unsafe(no_mangle)]
pub extern "system" fn GetRawInputDeviceInfoA(device: u64, command: u32, data: u64, size: u64) -> u32 {
    raw(&[sel::RAW_DEVICE_INFO, device, u64::from(command), data, size, 1])
}

/// GetRawInputData: a record reads from the removal of its WM_INPUT until
/// the thread's next retrieval (D431).
#[unsafe(no_mangle)]
pub extern "system" fn GetRawInputData(h: u64, command: u32, data: u64, size: u64, header: u32) -> u32 {
    raw(&[sel::RAW_DATA, h, u64::from(command), data, size, u64::from(header)])
}

/// GetRawInputBuffer: the calling thread's queued records, removing their
/// WM_INPUT messages.
#[unsafe(no_mangle)]
pub extern "system" fn GetRawInputBuffer(data: u64, size: u64, header: u32) -> u32 {
    raw(&[sel::RAW_BUFFER, data, size, u64::from(header)])
}
