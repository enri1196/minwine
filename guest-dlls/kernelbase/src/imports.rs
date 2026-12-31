//! What guest-common's macros make the owners of heap blocks and pages out of, which takes
//! numbers, and the start and the switch of a fiber. ntdll's functions for the rest of
//! kernelbase are in [`crate::nt::imports`].

guest_common::imports! {
    "minwine_ntdll", raw;
    fn NtAllocateVirtualMemory(process: SPtr, base: Ptr, zero_bits: Ptr, size: Ptr, kind: u32, protect: u32) -> u32;
    fn NtFreeVirtualMemory(process: SPtr, base: Ptr, size: Ptr, kind: u32) -> u32;
    fn RtlAllocateHeap(heap: SPtr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: SPtr, flags: u32, ptr: Ptr) -> u8;
    fn RtlReAllocateHeap(heap: SPtr, flags: u32, ptr: Ptr, size: Ptr) -> Ptr as wide;
    fn RtlUserFiberStart() -> ();
}

guest_common::process_heap!(RtlAllocateHeap, RtlReAllocateHeap, RtlFreeHeap);
guest_common::virtual_memory!(NtAllocateVirtualMemory, NtFreeVirtualMemory);

/// The address of ntdll's `RtlUserFiberStart`, where a new fiber's first
/// switch lands (fiber.rs, D795).
pub fn user_fiber_start() -> crate::ptr::GuestPtr<u8> {
    #[cfg(windows)]
    {
        crate::ptr::GuestPtr::new(raw::RtlUserFiberStart as unsafe extern "system" fn() as usize as u64)
    }
    #[cfg(not(windows))]
    {
        crate::ptr::GuestPtr::null()
    }
}

// The register switch of fiber.rs's assembly (D795).
#[cfg(windows)]
unsafe extern "system" {
    fn minwine_fiber_switch(
        save: crate::ptr::GuestPtr<crate::fiber::FiberContext>,
        load: crate::ptr::GuestPtr<crate::fiber::FiberContext>,
    );
}

/// Save the caller's nonvolatile registers, MXCSR and the x87 control
/// word in the `FiberContext` at `save`, then load those at `load` and
/// continue where they were saved (fiber.rs, D795). Returns when another
/// switch loads `save` again.
pub fn fiber_switch(
    save: crate::ptr::GuestPtr<crate::fiber::FiberContext>,
    load: crate::ptr::GuestPtr<crate::fiber::FiberContext>,
) {
    #[cfg(windows)]
    // SAFETY: `minwine_fiber_switch` writes only the `FiberContext` at
    // `save` and reads the one at `load`, which kernelbase allocated and
    // filled (a saved switch, or a new fiber's start at
    // `RtlUserFiberStart` on its own committed stack). Every register the
    // Win64 convention keeps is as it was when this call returns, which
    // happens when a later switch loads `save`.
    unsafe {
        minwine_fiber_switch(save, load)
    }
    #[cfg(not(windows))]
    {
        let _ = (save, load);
        guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
    }
}
