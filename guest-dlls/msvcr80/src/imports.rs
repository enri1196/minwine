//! Functions imported from our ntdll.dll and msvcrt.dll.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlEncodePointer(pointer: (guest_common::ptr::GuestPtr<core::ffi::c_void>)) -> guest_common::ptr::GuestPtr<core::ffi::c_void>;
    fn RtlDecodePointer(pointer: (guest_common::ptr::GuestPtr<core::ffi::c_void>)) -> guest_common::ptr::GuestPtr<core::ffi::c_void>;
}

guest_common::imports! { cdecl "minwine_msvcrt", raw_msvcrt;
    fn malloc(size: usize) -> guest_common::ptr::GuestPtr<u8>;
    fn free(block: (guest_common::ptr::GuestPtr<u8>)) -> ();
}
