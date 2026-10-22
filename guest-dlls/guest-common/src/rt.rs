//! Panic handling and fail-fast for guest DLLs.
//!
//! Guest DLL code must not panic; a panic is a bug in our compatibility
//! layer. It terminates the guest process with `STATUS_INTERNAL_ERROR`
//! through the gate and never unwinds (`panic = "abort"`).

use nt_types::{Handle, NtStatus, RawCall, Sysno};

/// Terminate the process with `status`. Never returns: if the gate is not
/// there or returns, execute `ud2`.
pub fn fail_fast(status: NtStatus) -> ! {
    let call = RawCall::new(Sysno::NtTerminateProcess, &[Handle::CURRENT_PROCESS.0, status.to_raw() as u64]);
    let _ = crate::ptr::gate_call(&call);
    // SAFETY: `ud2` raises an invalid-opcode fault; it has no other effect.
    unsafe { core::arch::asm!("ud2", options(noreturn, nomem, nostack)) }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    fail_fast(NtStatus::INTERNAL_ERROR)
}
