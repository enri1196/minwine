//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def` (each DLL that links this
//! crate lists ntdll in its `build.rs`). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtClose(handle: (crate::Handle)) -> u32;
    fn NtOpenKey(key: (crate::GuestPtr<crate::HKey>), access: u32, oa: (crate::GuestPtr<crate::ObjectAttributes>)) -> u32;
    fn NtQueryValueKey(
        key: (crate::HKey), name: (crate::GuestPtr<crate::UnicodeString>), class: u32, info: (crate::GuestPtr<u8>),
        length: u32, result: (crate::GuestPtr<u32>),
    ) -> u32;
}
