//! Functions imported from our ws2_32.dll, through the import library
//! guest-build generates from its `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers, sockets and guest pointers. On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ws2_32", raw_ws2_32;
    fn getsockopt(
        s: (crate::handle::Socket), level: i32, name: i32, val: (crate::ptr::GuestPtr<u8>),
        len: (crate::ptr::GuestPtr<i32>),
    ) -> i32;
    fn setsockopt(
        s: (crate::handle::Socket), level: i32, name: i32, val: (crate::ptr::GuestPtr<u8>), len: i32,
    ) -> i32;
    fn recv(s: (crate::handle::Socket), buf: (crate::ptr::GuestPtr<u8>), len: i32, flags: i32) -> i32;
    fn recvfrom(
        s: (crate::handle::Socket), buf: (crate::ptr::GuestPtr<u8>), len: i32, flags: i32,
        from: (crate::ptr::GuestPtr<u8>), from_len: (crate::ptr::GuestPtr<i32>),
    ) -> i32;
}
