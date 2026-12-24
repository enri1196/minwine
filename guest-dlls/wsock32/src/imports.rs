//! Functions imported from our ws2_32.dll, through the import library
//! guest-build generates from its `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ws2_32", raw_ws2_32;
    fn getsockopt(s: SPtr, level: i32, name: i32, val: Ptr, lenp: Ptr) -> i32;
    fn setsockopt(s: SPtr, level: i32, name: i32, val: Ptr, len: i32) -> i32;
    fn recv(s: SPtr, buf: Ptr, len: i32, flags: i32) -> i32;
    fn recvfrom(s: SPtr, buf: Ptr, len: i32, flags: i32, from: Ptr, fromlen: Ptr) -> i32;
}
