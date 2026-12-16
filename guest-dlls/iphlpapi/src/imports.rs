//! Functions imported from our ntdll.dll (D907): the object behind an ICMP
//! handle. On a host `cargo check` there is nothing to link, so the
//! wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtCreateEvent(handle: u64, access: u32, oa: u64, kind: u32, initial: u8) -> u32;
    fn NtClose(handle: u64) -> u32;
    fn RtlNtStatusToDosError(status: u32) -> u32;
}
