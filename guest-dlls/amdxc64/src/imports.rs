//! Functions imported from our ntdll.dll, for loading AMD's FSR provider
//! (D1021). On a host `cargo check` there is nothing to link, so the
//! wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn LdrLoadDll(
        path: (crate::GuestPtr<u16>), flags: (crate::GuestPtr<u32>), name: (crate::GuestPtr<crate::UnicodeString>),
        module: (crate::GuestPtr<crate::HModule>),
    ) -> u32;
    fn LdrGetProcedureAddress(
        module: (crate::HModule), name: (crate::GuestPtr<crate::AnsiString>), ordinal: u32,
        address: (crate::GuestPtr<crate::Provider>),
    ) -> u32;
}
