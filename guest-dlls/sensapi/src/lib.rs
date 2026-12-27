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
use nt_types::{NtStatus, RawCall, Sysno, window as op};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_CALL_NOT_IMPLEMENTED: u32 = 120;
const ERROR_NOACCESS: u32 = 998;

/// Which networks the host is on (`NETWORK_ALIVE_LAN`, `NETWORK_ALIVE_WAN`);
/// none when the value is 0.
#[derive(Clone, Copy)]
struct Networks(u32);

impl Networks {
    /// Ask the runtime; the Win32 error when it does not answer.
    fn alive() -> Result<Networks, u32> {
        let mut request = op::WindowCall { args: [op::network::ALIVE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] };
        let mut result = op::WindowResult::default();
        let status = ptr::gate_call(&RawCall::new(
            Sysno::MinwineWindow,
            &[u64::from(op::NETWORK), GuestPtr::of(&mut request).addr(), GuestPtr::of(&mut result).addr()],
        ));
        if status != NtStatus::SUCCESS {
            return Err(ERROR_NOACCESS);
        }
        match result.error {
            0 => Ok(Networks(result.value as u32)),
            e => Err(e),
        }
    }
}

/// `BOOL IsNetworkAlive(LPDWORD lpdwFlags)` (D737). A NULL `lpdwFlags` is
/// ERROR_INVALID_PARAMETER (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn IsNetworkAlive(flags: GuestPtr<u32>) -> u32 {
    if flags.is_null() {
        ptr::set_last_error(ERROR_INVALID_PARAMETER);
        return 0;
    }
    match Networks::alive() {
        Ok(networks) => {
            flags.write(networks.0);
            ptr::set_last_error(0);
            u32::from(networks.0 != 0)
        }
        Err(e) => {
            ptr::set_last_error(e);
            0
        }
    }
}

/// FALSE: `IsDestinationReachable` is not supported since Windows Vista (Learn).
fn not_supported() -> u32 {
    ptr::set_last_error(ERROR_CALL_NOT_IMPLEMENTED);
    0
}

/// `BOOL IsDestinationReachableA(LPCSTR lpszDestination, LPQOCINFO
/// lpQOCInfo)`. Nothing reads the `QOCINFO`.
#[unsafe(no_mangle)]
pub extern "system" fn IsDestinationReachableA(_destination: GuestPtr<u8>, _qoc: GuestPtr<u8>) -> u32 {
    not_supported()
}

/// `BOOL IsDestinationReachableW(LPCWSTR lpszDestination, LPQOCINFO
/// lpQOCInfo)`.
#[unsafe(no_mangle)]
pub extern "system" fn IsDestinationReachableW(_destination: GuestPtr<u16>, _qoc: GuestPtr<u8>) -> u32 {
    not_supported()
}
