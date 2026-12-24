//! Our xinput1_4.dll (M9 Task 29, D452 to D456): the seven documented
//! XInput functions and the ordinal-only 100 (XInputGetStateEx) and 108
//! (XInputGetCapabilitiesEx) SDL looks up, over window-bridge operation 112
//! (`nt_types::window::GAMEPAD`, `docs/abi.md` "M9 gamepads and XInput").
//!
//! Each function checks D453's arguments itself, in Windows' order (the
//! user index, then ordinal 108's first argument, the flags, then a null
//! pointer), and answers them without the operation and without touching
//! the last error (run r1). Everything else is the operation's: it answers
//! from the runtime's model of the pads, and its `LAST_ERROR_ZERO` bit
//! means the last error becomes 0 (a 1167 or 4306 answer that queried a
//! slot, D453).
//!
//! Outputs are written by the operation into this DLL's own stack buffers
//! and copied to the caller's here, only when the answer writes them (a
//! connected slot; for XInputGetBatteryInformation an empty one too), so a
//! bad non-null pointer is never touched for an empty slot (r1
//! `getstate-bad-0`, `caps-bad-0`) and raises the access violation of the
//! caller's own write on a connected one, in the caller's thread, as
//! Windows' write would. The inputs XInputSetState and
//! XInputGetAudioDeviceIds read (the vibration, the counts) are read by the
//! operation only for a connected slot (r1 `setstate-bad-0`); when it could
//! not read or write them (ERROR_NOACCESS), the same accesses are made here,
//! which raise the access violation in the caller.

#![no_std]
#![allow(non_snake_case)]

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

// Export `name` at its `exports.def` ordinal: rustc would export a
// `#[no_mangle]` function by name at an ordinal of its own choosing, so
// each export is an assembly label that jumps to the Rust function, which
// guest-build's `-export:name,@N[,NONAME]` directive exports (as
// oleaut32's, D321).
guest_common::own_entry! {
    XInputGetState,
    XInputSetState,
    XInputGetCapabilities,
    XInputEnable,
    XInputGetBatteryInformation,
    XInputGetKeystroke,
    XInputGetAudioDeviceIds,
    XInputGetStateEx,
    XInputGetCapabilitiesEx,
}

use core::mem::size_of;
use nt_types::Ptr;

use guest_common::ptr;
use nt_types::abi::{XInputBatteryInformation, XInputCapabilities, XInputCapabilitiesEx, XInputKeystroke, XInputState};
use nt_types::window::{self as op, gamepad as sel};
use nt_types::{NtStatus, RawCall, Sysno};

const ERROR_INVALID_DATA: u32 = 13;
const ERROR_BAD_ARGUMENTS: u32 = 160;
const ERROR_NOACCESS: u32 = 998;
const ERROR_DEVICE_NOT_CONNECTED: u32 = 1167;

/// XUSER_MAX_COUNT and XUSER_INDEX_ANY.
const SLOTS: u32 = 4;
const INDEX_ANY: u32 = 255;
/// XINPUT_FLAG_GAMEPAD: the only flag the capability queries take.
const FLAG_GAMEPAD: u32 = 1;

/// A user index other than 0 to 3.
fn bad_index(index: u32) -> bool {
    index >= SLOTS
}

/// The operation's answer: the XInput code, after the last error was set
/// to 0 when the answer says so; or the bridge's Win32 error.
fn call(args: &[u64]) -> Result<u32, u32> {
    let mut request = op::WindowCall::default();
    for (s, a) in request.args.iter_mut().zip(args) {
        *s = *a;
    }
    let mut result = op::WindowResult::default();
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(op::GAMEPAD), ptr::addr_of(&mut request), ptr::addr_of(&mut result)],
    ));
    if status != NtStatus::SUCCESS {
        // No bridge: no pad (never success).
        return Ok(ERROR_DEVICE_NOT_CONNECTED);
    }
    match result.error {
        0 => {
            if result.value & sel::LAST_ERROR_ZERO != 0 {
                ptr::set_last_error(0);
            }
            Ok(result.value as u32)
        }
        e => Err(e),
    }
}

/// A query whose answer the operation writes into `buf`, copied to the
/// caller's `out` when `written` says the answer wrote it.
fn query(args: &[u64], buf: &mut [u8], out: u64, written: fn(u32) -> bool) -> u32 {
    let mut a = [0u64; 4];
    a[..args.len()].copy_from_slice(args);
    a[args.len()] = buf.as_mut_ptr() as u64;
    match call(&a[..=args.len()]) {
        Ok(code) => {
            if written(code) {
                ptr::copy(out, buf.as_ptr() as u64, buf.len() as u64);
            }
            code
        }
        // Our own buffer: never in practice.
        Err(e) => e,
    }
}

fn on_success(code: u32) -> bool {
    code == 0
}

/// XInputGetState and ordinal 100.
fn get_state(index: u32, out: u64, selector: u64) -> u32 {
    if bad_index(index) || out == 0 {
        return ERROR_BAD_ARGUMENTS;
    }
    let mut b = [0u8; size_of::<XInputState>()];
    query(&[selector, u64::from(index)], &mut b, out, on_success)
}

/// `DWORD XInputGetState(DWORD dwUserIndex, XINPUT_STATE *pState)`: the
/// 16-byte XINPUT_STATE, without the Guide button.
pub extern "system" fn XInputGetState(index: u32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    get_state(index, out, sel::STATE)
}

/// Ordinal 100, `DWORD XInputGetStateEx(DWORD dwUserIndex, XINPUT_STATE
/// *pState)`: the same, with the Guide button (0x0400). No name, as on
/// Windows.
pub extern "system" fn XInputGetStateEx(index: u32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    get_state(index, out, sel::STATE_EX)
}

/// `DWORD XInputSetState(DWORD dwUserIndex, XINPUT_VIBRATION
/// *pVibration)`: the vibration is read (by the operation) only for a
/// connected slot.
pub extern "system" fn XInputSetState(index: u32, vibration: Ptr) -> u32 {
    let vibration = nt_types::wide(vibration);
    if bad_index(index) || vibration == 0 {
        return ERROR_BAD_ARGUMENTS;
    }
    match call(&[sel::SET_STATE, u64::from(index), vibration]) {
        Ok(code) => code,
        Err(ERROR_NOACCESS) => {
            // The pad is connected and the vibration unreadable: Windows'
            // own read raises here.
            let _ = ptr::read_u32_volatile(vibration);
            ERROR_NOACCESS
        }
        Err(e) => e,
    }
}

/// The capability queries' checks after the index (and ordinal 108's
/// first argument): the flags, then the pointer.
fn caps(index: u32, flags: u32, out: u64, selector: u64, buf: &mut [u8]) -> u32 {
    if flags > FLAG_GAMEPAD || out == 0 {
        return ERROR_BAD_ARGUMENTS;
    }
    query(&[selector, u64::from(index), u64::from(flags)], buf, out, on_success)
}

/// `DWORD XInputGetCapabilities(DWORD dwUserIndex, DWORD dwFlags,
/// XINPUT_CAPABILITIES *pCapabilities)`: 20 bytes.
pub extern "system" fn XInputGetCapabilities(index: u32, flags: u32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if bad_index(index) {
        return ERROR_BAD_ARGUMENTS;
    }
    let mut b = [0u8; size_of::<XInputCapabilities>()];
    caps(index, flags, out, sel::CAPS, &mut b)
}

/// Ordinal 108, `DWORD XInputGetCapabilitiesEx(DWORD a, DWORD dwUserIndex,
/// DWORD dwFlags, XINPUT_CAPABILITIES_EX *pCapabilities)`: 32 bytes. The
/// index comes first, then `a`, which must be 1 (else ERROR_INVALID_DATA,
/// r1 `capsex-*`). No name, as on Windows.
pub extern "system" fn XInputGetCapabilitiesEx(a: u32, index: u32, flags: u32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if bad_index(index) {
        return ERROR_BAD_ARGUMENTS;
    }
    if a != 1 {
        return ERROR_INVALID_DATA;
    }
    let mut b = [0u8; size_of::<XInputCapabilitiesEx>()];
    caps(index, flags, out, sel::CAPS_EX, &mut b)
}

/// `void XInputEnable(BOOL enable)`: any nonzero value enables. The last
/// error is left alone.
pub extern "system" fn XInputEnable(enable: u32) {
    let _ = call(&[sel::ENABLE, u64::from(enable != 0)]);
}

/// `DWORD XInputGetBatteryInformation(DWORD dwUserIndex, BYTE devType,
/// XINPUT_BATTERY_INFORMATION *pBatteryInformation)`: 2 bytes, written for
/// an empty slot too (BATTERY_TYPE_DISCONNECTED, r1 `battery-0-0`). Any
/// device type is taken.
pub extern "system" fn XInputGetBatteryInformation(index: u32, device: u8, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if bad_index(index) || out == 0 {
        return ERROR_BAD_ARGUMENTS;
    }
    let mut b = [0u8; size_of::<XInputBatteryInformation>()];
    query(&[sel::BATTERY, u64::from(index), u64::from(device)], &mut b, out, |code| {
        code == 0 || code == ERROR_DEVICE_NOT_CONNECTED
    })
}

/// `DWORD XInputGetKeystroke(DWORD dwUserIndex, DWORD dwReserved,
/// PXINPUT_KEYSTROKE pKeystroke)`: the 8-byte XINPUT_KEYSTROKE (D456);
/// XUSER_INDEX_ANY takes the oldest of any slot. The reserved argument is
/// ignored.
pub extern "system" fn XInputGetKeystroke(index: u32, _reserved: u32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if (bad_index(index) && index != INDEX_ANY) || out == 0 {
        return ERROR_BAD_ARGUMENTS;
    }
    let mut b = [0u8; size_of::<XInputKeystroke>()];
    query(&[sel::KEYSTROKE, u64::from(index)], &mut b, out, on_success)
}

/// `DWORD XInputGetAudioDeviceIds(DWORD dwUserIndex, LPWSTR
/// pRenderDeviceId, UINT *pRenderCount, LPWSTR pCaptureDeviceId, UINT
/// *pCaptureCount)`: a buffer needs its count and one count is needed (r1,
/// D456). A connected pad has no headset: both counts 0, an empty string in
/// a buffer of a unit or more. Not gated by XInputEnable.
pub extern "system" fn XInputGetAudioDeviceIds(index: u32, rb: Ptr, rc: Ptr, cb: Ptr, cc: Ptr) -> u32 {
    let rb = nt_types::wide(rb);
    let rc = nt_types::wide(rc);
    let cb = nt_types::wide(cb);
    let cc = nt_types::wide(cc);
    if bad_index(index) || (rc == 0 && cc == 0) || (rb != 0 && rc == 0) || (cb != 0 && cc == 0) {
        return ERROR_BAD_ARGUMENTS;
    }
    match call(&[sel::AUDIO, u64::from(index), rb, rc, cb, cc]) {
        Ok(code) => code,
        Err(ERROR_NOACCESS) => {
            // The pad is connected and a count or buffer is out of reach:
            // the connected answer's own accesses, in its order, raise here.
            for (buffer, count) in [(rb, rc), (cb, cc)] {
                if count == 0 {
                    continue;
                }
                if buffer != 0 && ptr::read_u32(count) >= 1 {
                    ptr::write_u16(buffer, 0);
                }
                ptr::write_u32(count, 0);
            }
            ERROR_NOACCESS
        }
        Err(e) => e,
    }
}
