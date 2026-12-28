//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def` (each DLL that links this
//! crate lists ntdll in its `build.rs`).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers, handles and guest pointers. On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: SPtr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: SPtr, flags: u32, ptr: Ptr) -> u8;
    fn NtClose(handle: (guest_common::handle::Handle)) -> nt_types::NtStatus;
    fn NtOpenKey(
        key: (guest_common::ptr::GuestPtr<guest_common::handle::Handle>), access: u32,
        oa: (guest_common::ptr::GuestPtr<nt_types::abi::ObjectAttributes>),
    ) -> nt_types::NtStatus;
    fn NtEnumerateKey(
        key: (guest_common::handle::Handle), index: u32, class: u32, info: (guest_common::ptr::GuestPtr<u8>),
        length: u32, result: (guest_common::ptr::GuestPtr<u32>),
    ) -> nt_types::NtStatus;
    fn NtQueryValueKey(
        key: (guest_common::handle::Handle), name: (guest_common::ptr::GuestPtr<nt_types::abi::UnicodeString>),
        class: u32, info: (guest_common::ptr::GuestPtr<u8>), length: u32,
        result: (guest_common::ptr::GuestPtr<u32>),
    ) -> nt_types::NtStatus;
}

// The ProcessHeap of this crate's scratch buffers (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
