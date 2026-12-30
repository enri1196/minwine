//! Functions imported from our msvcrt.dll, whose heap is msvcr80.dll's too.

guest_common::imports! { cdecl "minwine_msvcrt", raw_msvcrt;
    fn malloc(size: usize) -> guest_common::ptr::GuestPtr<u8>;
    fn free(block: (guest_common::ptr::GuestPtr<u8>)) -> ();
}
