//! Functions imported from our ws2_32.dll, through the import library
//! guest-build generates from its `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ws2_32", raw_ws2_32;
    fn getsockopt(s: u64, level: i32, name: i32, val: u64, lenp: u64) -> i32;
    fn setsockopt(s: u64, level: i32, name: i32, val: u64, len: i32) -> i32;
    fn recv(s: u64, buf: u64, len: i32, flags: i32) -> i32;
    fn recvfrom(s: u64, buf: u64, len: i32, flags: i32, from: u64, fromlen: u64) -> i32;
}
