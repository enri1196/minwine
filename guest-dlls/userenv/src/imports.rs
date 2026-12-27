//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers, handles and guest pointers. On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtQueryKey(
        key: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<crate::KeyName>), len: u32,
        result: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn NtQueryInformationToken(
        token: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<crate::IntegrityLevel>), length: u32,
        ret: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn RtlNtStatusToDosError(status: (nt_types::NtStatus)) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn RegOpenCurrentUser(sam: u32, out: (crate::ptr::GuestPtr<crate::handle::Handle>)) -> u32;
    fn RegCloseKey(key: (crate::handle::Handle)) -> u32;
    fn RegGetValueW(
        key: (crate::handle::Handle), sub: (crate::ptr::GuestPtr<u16>), name: (crate::ptr::GuestPtr<u16>), flags: u32,
        ty: (crate::ptr::GuestPtr<u32>), data: (crate::ptr::GuestPtr<u16>), size: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
}
