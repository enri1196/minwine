//! SetThreadExecutionState and GetSystemPowerStatus (D436), over the
//! private window bridge's power operation (`nt_types::window::power`).
//! On Windows both are kernel32's; here kernelbase implements them and
//! kernel32 forwards.

use nt_types::abi::SystemPowerStatus;
use nt_types::{NtStatus, RawCall, Sysno, window as op};

use crate::answer::{NOACCESS, R, Win32, boolean, or_zero};
use crate::ptr::{self, GuestPtr};

/// What `call` asks.
enum Ask {
    /// Keep the calling thread's `EXECUTION_STATE`; the answer is the one before.
    State(u32),
    /// Fill this in.
    Status(GuestPtr<SystemPowerStatus>),
}

fn call(ask: Ask) -> R<u64> {
    let (selector, argument) = match ask {
        Ask::State(flags) => (op::power::EXECUTION_STATE, u64::from(flags)),
        Ask::Status(to) => (op::power::STATUS, to.addr()),
    };
    let mut request = op::WindowCall { args: [selector, argument, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] };
    let mut result = op::WindowResult::default();
    let (request, answer) = (GuestPtr::of(&mut request).addr(), GuestPtr::of(&mut result).addr());
    let call = RawCall::new(Sysno::MinwineWindow, &[u64::from(op::POWER), request, answer]);
    if ptr::gate_call(&call) != NtStatus::SUCCESS {
        return Err(NOACCESS);
    }
    match Win32(result.error) {
        Win32::SUCCESS => Ok(result.value),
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
    or_zero(call(Ask::State(flags)).map(|before| before as u32))
}

/// `BOOL GetSystemPowerStatus(LPSYSTEM_POWER_STATUS lpSystemPowerStatus)`:
/// the AC line, the batteries and their times from the host's power
/// supplies, 255 and 0xFFFFFFFF where unknown. The host answers into a
/// local [`SystemPowerStatus`], which is written here, so a bad pointer
/// faults in the caller's thread.
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemPowerStatus(out: GuestPtr<SystemPowerStatus>) -> u32 {
    let mut status = SystemPowerStatus::default();
    boolean(call(Ask::Status(GuestPtr::of(&mut status))).map(|_| out.write(status)))
}
