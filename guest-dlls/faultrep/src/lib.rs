//! Our faultrep.dll (D1202): `ReportFault`, the error reporting call of
//! Windows XP. minwine has no error reporting service and no reporting
//! client, so nothing is reported and the answer is the documented one for
//! that.

#![no_std]
#![allow(non_snake_case)]

use core::sync::atomic::{AtomicU32, Ordering};

use nt_types::Ptr;

guest_common::dll_entry!();

/// `frrvErrNoDW` of `EFaultRepRetVal`: "The error reporting client was unable
/// to launch." (Learn)
const NO_CLIENT: u32 = 4;

/// `EFaultRepRetVal ReportFault(LPEXCEPTION_POINTERS pep, DWORD dwOpt)`:
/// `frrvErrNoDW` for every exception. A program then handles the exception
/// itself, as it does where error reporting is off.
#[unsafe(no_mangle)]
pub extern "system" fn ReportFault(_exception: Ptr, _options: u32) -> u32 {
    static LOGGED: AtomicU32 = AtomicU32::new(0);
    if LOGGED.swap(1, Ordering::Relaxed) == 0 {
        guest_common::log::log(&[b"faultrep: ReportFault: there is no error reporting; nothing was reported (D1202)"]);
    }
    NO_CLIENT
}
