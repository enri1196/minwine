//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def` (each DLL that links this
//! crate lists ntdll in its `build.rs`). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtClose(handle: u64) -> u32;
    fn NtOpenKey(key: u64, access: u32, oa: u64) -> u32;
    fn NtQueryValueKey(key: u64, name: u64, class: u32, info: u64, length: u32, result: u64) -> u32;
}
