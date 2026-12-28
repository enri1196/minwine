//! Functions imported from our ntdll.dll and user32.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name. On a host `cargo check`
//! there is nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlQueryPerformanceCounter(counter: (crate::GuestPtr<i64>)) -> u8;
    fn RtlQueryPerformanceFrequency(frequency: (crate::GuestPtr<i64>)) -> u8;
    fn NtDelayExecution(alertable: u8, interval: (crate::GuestPtr<i64>)) -> u32;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn IsWindow(window: (crate::Hwnd)) -> u32;
    fn EnumDisplaySettingsW(
        device: (crate::GuestPtr<u16>), mode: u32, settings: (crate::GuestPtr<crate::DevModeW>),
    ) -> u32;
}
