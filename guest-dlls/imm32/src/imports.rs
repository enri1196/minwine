//! Functions imported from our ntdll.dll, kernelbase.dll and user32.dll,
//! through the import libraries guest-build generates from their
//! `exports.def`.
//!
//! Each import gets a safe wrapper of the same name, whose arguments and result
//! have the types of what they are (D1354). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn MultiByteToWideChar(
        cp: u32, flags: u32, src: (guest_common::ptr::GuestPtr<u8>), len: i32,
        dst: (guest_common::ptr::GuestPtr<u16>), dstlen: i32
    ) -> i32;
    fn WideCharToMultiByte(
        cp: u32, flags: u32, src: (guest_common::ptr::GuestPtr<u16>), len: i32,
        dst: (guest_common::ptr::GuestPtr<u8>), dstlen: i32, def: (guest_common::ptr::GuestPtr<u8>),
        used: (guest_common::ptr::GuestPtr<u32>)
    ) -> i32;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn SendMessageW(
        hwnd: (crate::handle::Hwnd), msg: u32, wp: (guest_common::message::WParam), lp: (guest_common::message::LParam)
    ) -> guest_common::message::LResult;
    fn GetFocus() -> crate::handle::Hwnd;
    fn IsChild(parent: (crate::handle::Hwnd), hwnd: (crate::handle::Hwnd)) -> u32;
}

// imm32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap
// (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
