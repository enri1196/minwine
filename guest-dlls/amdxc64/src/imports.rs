//! Functions imported from our ntdll.dll, for loading AMD's FSR provider
//! (D1021). On a host `cargo check` there is nothing to link, so the
//! wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn LdrLoadDll(path: u64, flags: u64, name: u64, handle: u64) -> u32;
    fn LdrGetProcedureAddress(module: u64, name: u64, ordinal: u32, address: u64) -> u32;
}
