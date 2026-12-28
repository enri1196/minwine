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

use guest_common::ptr::{self, GuestPtr, Pod};
use guest_common::win32::Win32;
use nt_types::abi::{
    XInputBatteryInformation, XInputCapabilities, XInputCapabilitiesEx, XInputKeystroke, XInputState, XInputVibration,
};
use nt_types::window::{self as op, gamepad as sel};
use nt_types::{NtStatus, RawCall, Sysno};

const ERROR_BAD_ARGUMENTS: Win32 = Win32(160);
const ERROR_NOACCESS: Win32 = Win32(998);
const ERROR_DEVICE_NOT_CONNECTED: Win32 = Win32(1167);

/// XUSER_INDEX_ANY.
const INDEX_ANY: u32 = 255;
/// XINPUT_FLAG_GAMEPAD: the only flag the capability queries take.
const FLAG_GAMEPAD: u32 = 1;

/// A user index, 0 to 3, or [`Slot::ANY`].
#[derive(Clone, Copy)]
struct Slot(u32);

impl Slot {
    const ANY: Slot = Slot(INDEX_ANY);

    /// The slot of `index`; one other than 0 to 3 is `ERROR_BAD_ARGUMENTS`.
    fn of(index: u32) -> Result<Slot, Win32> {
        // XUSER_MAX_COUNT.
        if index < 4 { Ok(Slot(index)) } else { Err(ERROR_BAD_ARGUMENTS) }
    }
}

/// A place that has to be there: NULL is `ERROR_BAD_ARGUMENTS`.
fn place<T>(p: GuestPtr<T>) -> Result<GuestPtr<T>, Win32> {
    if p.is_null() { Err(ERROR_BAD_ARGUMENTS) } else { Ok(p) }
}

/// The code of a result.
fn code(r: Result<Win32, Win32>) -> Win32 {
    r.unwrap_or_else(|e| e)
}

/// The operation's answer: the XInput code, after the last error was set
/// to 0 when the answer says so; or the bridge's Win32 error.
fn call(args: &[u64]) -> Result<Win32, Win32> {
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
    if result.error != 0 {
        return Err(Win32(result.error));
    }
    if result.value & sel::LAST_ERROR_ZERO != 0 {
        ptr::set_last_error(0);
    }
    Ok(Win32(result.value as u32))
}

/// A query about `slot` (with `detail`, when its operation takes one), whose
/// answer the operation writes here; the caller's `out` gets it when `written`
/// says that the answer has one.
fn query<T: Pod + Default>(
    selector: u64,
    slot: Slot,
    detail: Option<u32>,
    out: GuestPtr<T>,
    written: fn(Win32) -> bool,
) -> Result<Win32, Win32> {
    let mut answer = T::default();
    let at = GuestPtr::of(&mut answer).addr();
    let slot = u64::from(slot.0);
    let code = match detail {
        Some(detail) => call(&[selector, slot, detail.into(), at])?,
        None => call(&[selector, slot, at])?,
    };
    if written(code) {
        out.write(answer);
    }
    Ok(code)
}

fn on_success(code: Win32) -> bool {
    code.is_success()
}

/// XInputGetState and ordinal 100.
fn state(index: u32, out: GuestPtr<XInputState>, selector: u64) -> Result<Win32, Win32> {
    query(selector, Slot::of(index)?, None, place(out)?, on_success)
}

/// `DWORD XInputGetState(DWORD dwUserIndex, XINPUT_STATE *pState)`: the
/// 16-byte XINPUT_STATE, without the Guide button.
pub extern "system" fn XInputGetState(index: u32, out: GuestPtr<XInputState>) -> Win32 {
    code(state(index, out, sel::STATE))
}

/// Ordinal 100, `DWORD XInputGetStateEx(DWORD dwUserIndex, XINPUT_STATE
/// *pState)`: the same, with the Guide button (0x0400). No name, as on
/// Windows.
pub extern "system" fn XInputGetStateEx(index: u32, out: GuestPtr<XInputState>) -> Win32 {
    code(state(index, out, sel::STATE_EX))
}

/// `DWORD XInputSetState(DWORD dwUserIndex, XINPUT_VIBRATION
/// *pVibration)`: the vibration is read (by the operation) only for a
/// connected slot.
pub extern "system" fn XInputSetState(index: u32, vibration: GuestPtr<XInputVibration>) -> Win32 {
    let r = Slot::of(index).and_then(|slot| {
        let vibration = place(vibration)?;
        call(&[sel::SET_STATE, slot.0.into(), vibration.addr()])
    });
    if r == Err(ERROR_NOACCESS) {
        // The pad is connected and the vibration unreadable: Windows'
        // own read raises here.
        vibration.read_once();
    }
    code(r)
}

/// The capability queries' checks after the index (and ordinal 108's
/// first argument): the flags, then the pointer.
fn capabilities<T: Pod + Default>(slot: Slot, flags: u32, out: GuestPtr<T>, selector: u64) -> Result<Win32, Win32> {
    if flags > FLAG_GAMEPAD {
        return Err(ERROR_BAD_ARGUMENTS);
    }
    query(selector, slot, Some(flags), place(out)?, on_success)
}

/// `DWORD XInputGetCapabilities(DWORD dwUserIndex, DWORD dwFlags,
/// XINPUT_CAPABILITIES *pCapabilities)`: 20 bytes.
pub extern "system" fn XInputGetCapabilities(index: u32, flags: u32, out: GuestPtr<XInputCapabilities>) -> Win32 {
    code(Slot::of(index).and_then(|slot| capabilities(slot, flags, out, sel::CAPS)))
}

/// Ordinal 108, `DWORD XInputGetCapabilitiesEx(DWORD a, DWORD dwUserIndex,
/// DWORD dwFlags, XINPUT_CAPABILITIES_EX *pCapabilities)`: 32 bytes. The
/// index comes first, then `a`, which must be 1 (else ERROR_INVALID_DATA,
/// r1 `capsex-*`). No name, as on Windows.
pub extern "system" fn XInputGetCapabilitiesEx(
    a: u32,
    index: u32,
    flags: u32,
    out: GuestPtr<XInputCapabilitiesEx>,
) -> Win32 {
    code(Slot::of(index).and_then(|slot| {
        if a != 1 {
            return Err(Win32::INVALID_DATA);
        }
        capabilities(slot, flags, out, sel::CAPS_EX)
    }))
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
pub extern "system" fn XInputGetBatteryInformation(
    index: u32,
    device: u8,
    out: GuestPtr<XInputBatteryInformation>,
) -> Win32 {
    let written = |code: Win32| code.is_success() || code == ERROR_DEVICE_NOT_CONNECTED;
    code(Slot::of(index).and_then(|slot| query(sel::BATTERY, slot, Some(device.into()), place(out)?, written)))
}

/// `DWORD XInputGetKeystroke(DWORD dwUserIndex, DWORD dwReserved,
/// PXINPUT_KEYSTROKE pKeystroke)`: the 8-byte XINPUT_KEYSTROKE (D456);
/// XUSER_INDEX_ANY takes the oldest of any slot. The reserved argument is
/// ignored.
pub extern "system" fn XInputGetKeystroke(index: u32, _reserved: u32, out: GuestPtr<XInputKeystroke>) -> Win32 {
    let slot = if index == INDEX_ANY { Ok(Slot::ANY) } else { Slot::of(index) };
    code(slot.and_then(|slot| query(sel::KEYSTROKE, slot, None, place(out)?, on_success)))
}

/// `DWORD XInputGetAudioDeviceIds(DWORD dwUserIndex, LPWSTR
/// pRenderDeviceId, UINT *pRenderCount, LPWSTR pCaptureDeviceId, UINT
/// *pCaptureCount)`: a buffer needs its count and one count is needed (r1,
/// D456). A connected pad has no headset: both counts 0, an empty string in
/// a buffer of a unit or more. Not gated by XInputEnable.
pub extern "system" fn XInputGetAudioDeviceIds(
    index: u32,
    render: GuestPtr<u16>,
    render_count: GuestPtr<u32>,
    capture: GuestPtr<u16>,
    capture_count: GuestPtr<u32>,
) -> Win32 {
    let ends = [(render, render_count), (capture, capture_count)];
    let slot = match Slot::of(index) {
        Ok(slot) => slot,
        Err(e) => return e,
    };
    if ends.iter().all(|(_, count)| count.is_null()) || ends.iter().any(|(id, count)| !id.is_null() && count.is_null())
    {
        return ERROR_BAD_ARGUMENTS;
    }
    let [a, b, c, d] = [render.addr(), render_count.addr(), capture.addr(), capture_count.addr()];
    let r = call(&[sel::AUDIO, slot.0.into(), a, b, c, d]);
    if r == Err(ERROR_NOACCESS) {
        // The pad is connected and a count or buffer is out of reach:
        // the connected answer's own accesses, in its order, raise here.
        for (id, count) in ends.into_iter().filter(|(_, count)| !count.is_null()) {
            if !id.is_null() && count.read() >= 1 {
                id.write(0);
            }
            count.write(0);
        }
    }
    code(r)
}
