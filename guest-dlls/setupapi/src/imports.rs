//! Functions imported from our ntdll.dll (D825): the open of a device's
//! hardware key. On a host `cargo check` there is nothing to link, so the
//! wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtOpenKey(key: SPtr, access: u32, oa: Ptr) -> u32;
}
