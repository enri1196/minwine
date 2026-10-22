//! Functions imported from our ntdll.dll, through the import library that
//! guest-build generates from `ntdll/exports.def` (a function missing there
//! is a link error).

#[cfg(windows)]
#[link(name = "minwine_ntdll", kind = "dylib")]
unsafe extern "system" {
    #[link_name = "NtTerminateProcess"]
    fn nt_terminate_process(process: u64, exit_status: u32) -> u32;
}

/// `NtTerminateProcess`. On a host `cargo check` there is no ntdll to link,
/// so the call is compiled out.
pub fn terminate_process(process: u64, exit_status: u32) -> u32 {
    #[cfg(windows)]
    {
        // SAFETY: plain integer arguments; ntdll validates nothing and the
        // broker validates everything (plan §8).
        unsafe { nt_terminate_process(process, exit_status) }
    }
    #[cfg(not(windows))]
    {
        let _ = (process, exit_status);
        nt_types::NtStatus::NOT_IMPLEMENTED.to_raw()
    }
}
