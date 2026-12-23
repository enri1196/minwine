//! Our sensapi.dll (M9 Task 46, D737). Notepad++ imports `IsNetworkAlive`
//! and `IsDestinationReachableW`.
//!
//! - `IsNetworkAlive` asks the runtime, through window-bridge operation 116
//!   (`nt_types::window::NETWORK`), which looks at the host's network
//!   interfaces: TRUE with `NETWORK_ALIVE_LAN` (and `_WAN` for a PPP link)
//!   when one that is not a loopback is up and running, FALSE with last
//!   error 0 when none is (Learn's "no connection"). Windows asks SENS
//!   (inferred). Nothing is sent on the network.
//! - `IsDestinationReachableA/W`: FALSE with `ERROR_CALL_NOT_IMPLEMENTED`,
//!   which Learn says Windows Vista and later always answer.

#![no_std]
#![allow(non_snake_case)]

use guest_common::ptr::{self, GuestPtr};
use nt_types::Ptr;
use nt_types::{NtStatus, RawCall, Sysno, window as op};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_CALL_NOT_IMPLEMENTED: u32 = 120;
const ERROR_NOACCESS: u32 = 998;

/// One network operation: the value, or the Win32 error.
fn call(selector: u64) -> Result<u64, u32> {
    let mut request = op::WindowCall { args: [selector, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] };
    let mut result = op::WindowResult::default();
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(op::NETWORK), ptr::addr_of(&mut request), ptr::addr_of(&mut result)],
    ));
    if status != NtStatus::SUCCESS {
        return Err(ERROR_NOACCESS);
    }
    match result.error {
        0 => Ok(result.value),
        e => Err(e),
    }
}

/// `BOOL IsNetworkAlive(LPDWORD lpdwFlags)` (D737). A NULL `lpdwFlags` is
/// ERROR_INVALID_PARAMETER (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn IsNetworkAlive(flags: Ptr) -> u32 {
    let flags = nt_types::wide(flags);
    if flags == 0 {
        ptr::set_last_error(ERROR_INVALID_PARAMETER);
        return 0;
    }
    match call(op::network::ALIVE) {
        Ok(f) => {
            GuestPtr::<u32>::new(flags).write(f as u32);
            ptr::set_last_error(0);
            u32::from(f != 0)
        }
        Err(e) => {
            ptr::set_last_error(e);
            0
        }
    }
}

/// `BOOL IsDestinationReachableA(LPCSTR lpszDestination, LPQOCINFO
/// lpQOCInfo)`: not supported since Windows Vista (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn IsDestinationReachableA(_destination: Ptr, _qoc: Ptr) -> u32 {
    ptr::set_last_error(ERROR_CALL_NOT_IMPLEMENTED);
    0
}

/// `BOOL IsDestinationReachableW(LPCWSTR lpszDestination, LPQOCINFO
/// lpQOCInfo)`: not supported since Windows Vista (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn IsDestinationReachableW(_destination: Ptr, _qoc: Ptr) -> u32 {
    ptr::set_last_error(ERROR_CALL_NOT_IMPLEMENTED);
    0
}
