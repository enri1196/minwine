//! Our wsock32.dll (M11, D801): the Windows Sockets 1.1 DLL, which God of
//! War (2018) imports by ordinal. Its functions forward to ws2_32's
//! (`exports.def`), except `getsockopt`, `setsockopt`, `recv` and
//! `recvfrom`, which are wsock32's own code on Windows (native run
//! 48735496584, D806). `recv` and `recvfrom` take `MSG_PARTIAL`, which ws2_32's
//! do not (native run L1, D1442). For
//! `getsockopt` and `setsockopt`, a program built
//! with `winsock.h` passes the Windows Sockets 1.1 numbers of the
//! `IPPROTO_IP` options, which differ from `ws2ipdef.h`'s that ws2_32
//! takes (both are the Windows SDK's header constants). These two map the
//! number and call ws2_32's, as Windows' wsock32 does (L1).

#![no_std]
#![allow(non_snake_case)]

mod imports;

use guest_common::handle::{self, Socket};
use guest_common::ptr::{self, GuestPtr};
use imports as ws2;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

// Labels `w32_getsockopt` and `w32_setsockopt`, exported as `getsockopt`
// and `setsockopt` at their ordinals (`exports.def`): a Rust function of
// either name would be the ws2_32 import's own symbol.
guest_common::own_entry! {
    w32_getsockopt => getsockopt_1_1,
    w32_setsockopt => setsockopt_1_1,
    w32_recv => recv_1_1,
    w32_recvfrom => recvfrom_1_1,
}

/// `IPPROTO_IP`.
const IPPROTO_IP: i32 = 0;

/// An `IPPROTO_IP` option's number in `winsock.h` (Windows Sockets 1.1) as
/// `ws2ipdef.h` numbers it: `IP_OPTIONS` 1, `IP_MULTICAST_IF` 2 → 9,
/// `IP_MULTICAST_TTL` 3 → 10, `IP_MULTICAST_LOOP` 4 → 11,
/// `IP_ADD_MEMBERSHIP` 5 → 12, `IP_DROP_MEMBERSHIP` 6 → 13, `IP_TTL` 7 →
/// 4, `IP_TOS` 8 → 3, `IP_DONTFRAGMENT` 9 → 14. A number `winsock.h` does
/// not define passes unchanged (inferred). Other levels are the same in
/// both headers.
fn ws2_option(level: i32, name: i32) -> i32 {
    if level != IPPROTO_IP {
        return name;
    }
    match name {
        2 => 9,
        3 => 10,
        4 => 11,
        5 => 12,
        6 => 13,
        7 => 4,
        8 => 3,
        9 => 14,
        n => n,
    }
}

/// `int getsockopt(SOCKET s, int level, int optname, char *optval, int *optlen)`
/// with the Windows Sockets 1.1 option numbers.
pub extern "system" fn getsockopt_1_1(s: Socket, level: i32, name: i32, val: GuestPtr<u8>, len: GuestPtr<i32>) -> i32 {
    ws2::getsockopt(s, level, ws2_option(level, name), val, len)
}

/// `int setsockopt(SOCKET s, int level, int optname, const char *optval, int optlen)`
/// with the Windows Sockets 1.1 option numbers.
pub extern "system" fn setsockopt_1_1(s: Socket, level: i32, name: i32, val: GuestPtr<u8>, len: i32) -> i32 {
    ws2::setsockopt(s, level, ws2_option(level, name), val, len)
}

const MSG_PARTIAL: i32 = 0x8000;

/// `int recv(SOCKET s, char *buf, int len, int flags)`: ws2_32's (D806).
/// `MSG_PARTIAL` changes nothing: a datagram that is too long is `WSAEMSGSIZE`
/// all the same.
pub extern "system" fn recv_1_1(s: Socket, buf: GuestPtr<u8>, len: i32, flags: i32) -> i32 {
    ws2::recv(s, buf, len, flags & !MSG_PARTIAL)
}

/// `int recvfrom(SOCKET s, char *buf, int len, int flags, sockaddr *from,
/// int *fromlen)`: ws2_32's (D806). `from` is an address of any family, of
/// `*fromlen` bytes.
pub extern "system" fn recvfrom_1_1(
    s: Socket,
    buf: GuestPtr<u8>,
    len: i32,
    flags: i32,
    from: GuestPtr<u8>,
    from_len: GuestPtr<i32>,
) -> i32 {
    ws2::recvfrom(s, buf, len, flags & !MSG_PARTIAL, from, from_len)
}
