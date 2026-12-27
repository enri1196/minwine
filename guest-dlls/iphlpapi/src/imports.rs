//! Functions imported from our ntdll.dll (D907): the object behind an ICMP
//! handle; the process heap a MIB table lives in (D958). On a host
//! `cargo check` there is nothing to link, so the wrappers are compiled to a
//! fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtCreateEvent(
        handle: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, oa: Ptr, kind: u32, initial: u8,
    ) -> (nt_types::NtStatus);
    fn NtQueryEvent(
        handle: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<nt_types::abi::EventBasicInformation>),
        length: u32, returned: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn NtClose(handle: (crate::handle::Handle)) -> (nt_types::NtStatus);
    fn RtlNtStatusToDosError(status: (nt_types::NtStatus)) -> u32;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, block: Ptr) -> u32;
}

// The process heap's blocks: a MIB table this DLL hands out (D958).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
