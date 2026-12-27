//! Our faultrep.dll (D1202, D1420): `ReportFault`, the error reporting call
//! of Windows XP. minwine has no error reporting service and no reporting
//! client, so nothing is reported and the answer is the documented one for
//! that.

#![no_std]
#![allow(non_snake_case)]

use core::sync::atomic::{AtomicBool, Ordering};

use guest_common::ptr::GuestPtr;
use nt_types::abi::ExceptionPointers;

guest_common::dll_entry!();

/// What `ReportFault` answers of `EFaultRepRetVal`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum FaultRepRetVal {
    /// `frrvErrNoDW`: "The error reporting client was unable to launch."
    /// (Learn)
    NoClient = 4,
}

/// `EFaultRepRetVal ReportFault(LPEXCEPTION_POINTERS pep, DWORD dwOpt)`:
/// `frrvErrNoDW` for every exception. A program then handles the exception
/// itself, as it does where error reporting is off.
#[unsafe(no_mangle)]
pub extern "system" fn ReportFault(_exception: GuestPtr<ExceptionPointers>, _options: u32) -> FaultRepRetVal {
    static LOGGED: AtomicBool = AtomicBool::new(false);
    if !LOGGED.swap(true, Ordering::Relaxed) {
        guest_common::log::log(&[b"faultrep: ReportFault: there is no error reporting; nothing was reported (D1202)"]);
    }
    FaultRepRetVal::NoClient
}
