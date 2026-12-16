//! Functions imported from our ntdll.dll and user32.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlQueryPerformanceCounter(counter: u64) -> u8;
    fn RtlQueryPerformanceFrequency(frequency: u64) -> u8;
    fn NtDelayExecution(alertable: u8, interval: u64) -> u32;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn IsWindow(hwnd: u64) -> u32;
    fn EnumDisplaySettingsW(device: u64, mode: u32, devmode: u64) -> u32;
}
