//! SetThreadExecutionState and GetSystemPowerStatus (D436), over the
//! private window bridge's power operation (`nt_types::window::power`).
//! On Windows both are kernel32's; here kernelbase implements them and
//! kernel32 forwards.

use guest_common::ptr::{self, GuestPtr};
use nt_types::Ptr;
use nt_types::abi::SystemPowerStatus;
use nt_types::{NtStatus, RawCall, Sysno, window as op};

/// One power operation: the value, or the Win32 error.
fn call(selector: u64, arg: u64) -> Result<u64, u32> {
    let mut request = op::WindowCall { args: [selector, arg, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] };
    let mut result = op::WindowResult::default();
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(op::POWER), ptr::addr_of(&mut request), ptr::addr_of(&mut result)],
    ));
    if status != NtStatus::SUCCESS {
        return Err(998);
    }
    match result.error {
        0 => Ok(result.value),
        e => Err(e),
    }
}

/// `EXECUTION_STATE SetThreadExecutionState(EXECUTION_STATE esFlags)`: the
/// calling thread's previous state; NULL with ERROR_INVALID_PARAMETER for
/// flags Learn rules out (an unknown bit, ES_USER_PRESENT,
/// ES_AWAYMODE_REQUIRED without ES_CONTINUOUS). While some thread keeps
/// ES_DISPLAY_REQUIRED the host's screen saver is inhibited.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadExecutionState(flags: u32) -> u32 {
    match call(op::power::EXECUTION_STATE, u64::from(flags)) {
        Ok(v) => v as u32,
        Err(e) => {
            ptr::set_last_error(e);
            0
        }
    }
}

/// `BOOL GetSystemPowerStatus(LPSYSTEM_POWER_STATUS lpSystemPowerStatus)`:
/// the AC line, the batteries and their times from the host's power
/// supplies, 255 and 0xFFFFFFFF where unknown. The host answers into a
/// local [`SystemPowerStatus`], which is written here, so a bad pointer
/// faults in the caller's thread.
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemPowerStatus(out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let mut s = SystemPowerStatus::default();
    if let Err(e) = call(op::power::STATUS, ptr::addr_of(&mut s)) {
        ptr::set_last_error(e);
        return 0;
    }
    GuestPtr::<SystemPowerStatus>::new(out).write(s);
    1
}
