//! ws2_32's private call (M9 Task 46, D749):
//! `MinwineSocket(Handle, Operation, Input, InputLength, Output,
//! OutputLength, ReturnLength)`, syscall 157, broker class.
//!
//! Windows' ws2_32 talks to AFD (`\Device\Afd`) with undocumented
//! `IOCTL_AFD_*` requests. minwine keeps the guest side thin instead:
//! ws2_32 checks and translates every Windows value with `crates/winsock`,
//! and passes the NT layer's `sockets` module one neutral record per
//! operation. No Windows constant or layout crosses this call, and no host
//! one either: the values here are minwine's own, and `sys::ip` maps them to
//! the host's.
//!
//! - `Handle` is the socket an operation acts on, or NULL for those that
//!   name none (create, poll, resolve, name info, interfaces).
//! - `Input` holds `InputLength` bytes (at most [`MAX_TRANSFER`]). NULL
//!   with a nonzero length is an access violation.
//! - `Output` receives at most `OutputLength` bytes (at most
//!   [`MAX_TRANSFER`]). A reply longer than that is
//!   `STATUS_BUFFER_TOO_SMALL` unless the operation says otherwise.
//! - `ReturnLength`, optional, receives a `ULONG` the operation names.
//! - A Winsock error `e` comes back as the status [`wsa_status`]`(e)`; a
//!   handle that is not a socket is `STATUS_OBJECT_TYPE_MISMATCH`.
//!
//! All integers are little-endian. The records below are `abi_struct!`s
//! read and written with [`Plain`], one definition for both sides (D688
//! rules 5 and 8).

use crate::abi::Plain;

/// The most bytes an operation's input or output carries.
pub const MAX_TRANSFER: u32 = 1 << 20;

/// The status that carries Winsock error `e`: severity error, customer
/// bit, facility `0x057` (D749 item 2).
pub const WSA_STATUS_BASE: u32 = 0xE057_0000;

/// The status that carries Winsock error `e` (below 0x10000).
pub const fn wsa_status(e: u32) -> crate::status::NtStatus {
    crate::status::NtStatus(WSA_STATUS_BASE | (e & 0xFFFF))
}

/// The Winsock error a status carries, if it is one of [`wsa_status`]'s.
pub const fn wsa_of(status: u32) -> Option<u32> {
    if status & 0xFFFF_0000 == WSA_STATUS_BASE { Some(status & 0xFFFF) } else { None }
}

/// `gethostname`'s answer, the same as kernelbase's `GetComputerNameEx`
/// (D37): the host's own name stays out of the guest (D749 item 10). A
/// lookup of it, case-insensitive, is the host's own node name, then
/// loopback.
pub const HOST_NAME: &str = "MINWINE";

/// The operations.
pub mod op {
    /// Handle NULL. Input [`super::Create`]. Output `u64` handle.
    pub const CREATE: u32 = 1;
    /// Close the socket's handle (closesocket). No input or output.
    pub const CLOSE: u32 = 2;
    /// Input [`super::Addr`].
    pub const BIND: u32 = 3;
    /// Input `i32` backlog.
    pub const LISTEN: u32 = 4;
    /// Output `u64` handle then [`super::Addr`] of the peer. Waits on a
    /// blocking socket.
    pub const ACCEPT: u32 = 5;
    /// Input [`super::Addr`]. Waits on a blocking socket.
    pub const CONNECT: u32 = 6;
    /// Input `u32`: [`super::SHUT_RECV`], `SHUT_SEND`, `SHUT_BOTH` or
    /// `SHUT_ABORT`.
    pub const SHUTDOWN: u32 = 7;
    /// Input [`super::SendHeader`] then the bytes. `ReturnLength` gets the
    /// count sent. Waits on a blocking socket.
    pub const SEND: u32 = 8;
    /// Input [`super::RecvHeader`]. The bytes go to `Output`,
    /// `ReturnLength` gets their count, and the sender's [`super::Addr`]
    /// goes to the header's `addr_out` when it is not 0. Waits on a
    /// blocking socket.
    pub const RECV: u32 = 9;
    /// Input `u32`: 0 for the local name, 1 for the peer's. Output
    /// [`super::Addr`].
    pub const NAME: u32 = 10;
    /// Input [`super::OptionHeader`] then the value: an `i32`, a
    /// [`super::LingerValue`], a [`super::MembershipV4`] or a
    /// [`super::MembershipV6`].
    pub const SET_OPTION: u32 = 11;
    /// Input [`super::OptionHeader`]. Output the value as [`SET_OPTION`]
    /// takes it.
    pub const GET_OPTION: u32 = 12;
    /// Input [`super::IoctlRequest`]. Output `u32`.
    pub const IOCTL: u32 = 13;
    /// Handle NULL. Input [`super::PollHeader`] then that many
    /// [`super::PollEntry`]. Output one `u32` of [`super::ready`] bits per
    /// entry. Waits until one is ready or the timeout.
    pub const POLL: u32 = 14;
    /// Input [`super::EventSelect`].
    pub const EVENT_SELECT: u32 = 15;
    /// Input `u64` event handle to reset, or 0. Output
    /// [`super::NetworkEvents`].
    pub const ENUM_EVENTS: u32 = 16;
    /// Handle NULL. Input [`super::ResolveHeader`] then the node and
    /// service bytes. Output the answer list ([`super::ResolveHeader`]'s
    /// docs). Runs off the NT-layer lock.
    pub const RESOLVE: u32 = 17;
    /// Handle NULL. Input [`super::NameInfoRequest`]. Output
    /// [`super::NameInfoLengths`], then the two strings without NULs. Runs
    /// off the NT-layer lock.
    pub const NAME_INFO: u32 = 18;
    /// Handle NULL. Output `u32` count then that many
    /// [`super::Interface`] records.
    pub const INTERFACES: u32 = 19;
    /// Output [`super::Info`].
    pub const INFO: u32 = 20;
}

/// [`op::SHUTDOWN`]'s directions.
pub const SHUT_RECV: u32 = 0;
pub const SHUT_SEND: u32 = 1;
pub const SHUT_BOTH: u32 = 2;
/// The connection is reset, and what it still had to send is lost (D1454).
pub const SHUT_ABORT: u32 = 3;

/// An address family: none, IPv4 or IPv6.
pub mod family {
    pub const UNSPEC: u32 = 0;
    pub const V4: u32 = 4;
    pub const V6: u32 = 6;
}

/// A socket type.
pub mod kind {
    pub const STREAM: u32 = 1;
    pub const DGRAM: u32 = 2;
}

/// A protocol.
pub mod proto {
    pub const TCP: u32 = 6;
    pub const UDP: u32 = 17;
}

crate::abi_struct! {
    #[layout(size = 32, plain)]
    /// A socket address: an IPv4 or IPv6 address and port, or none. Two
    /// bytes of padding follow `port`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Addr {
        /// [`family::V4`], [`family::V6`] or [`family::UNSPEC`] (none).
        pub family: u32 = 0,
        /// Host order.
        pub port: u16 = 4,
        /// IPv6 only.
        pub flowinfo: u32 = 8,
        /// IPv6 only.
        pub scope_id: u32 = 12,
        /// IPv4 uses the first 4 bytes.
        pub ip: [u8; 16] = 16,
    }
}

/// [`Plain::write_to`] into a new array: a record's bytes (`N` is the
/// record's `SIZE`, or more for zeros after it).
pub fn encoded<T: Plain, const N: usize>(v: &T) -> [u8; N] {
    let mut b = [0u8; N];
    v.write_to(&mut b);
    b
}

impl Addr {
    /// Its encoded size.
    pub const SIZE: usize = <Self as Plain>::SIZE;

    pub const fn v4(ip: [u8; 4], port: u16) -> Addr {
        Addr {
            family: family::V4,
            port,
            flowinfo: 0,
            scope_id: 0,
            ip: [ip[0], ip[1], ip[2], ip[3], 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        }
    }

    pub const fn v6(ip: [u8; 16], port: u16, flowinfo: u32, scope_id: u32) -> Addr {
        Addr { family: family::V6, port, flowinfo, scope_id, ip }
    }

    pub fn v4_ip(&self) -> [u8; 4] {
        [self.ip[0], self.ip[1], self.ip[2], self.ip[3]]
    }

    pub fn encode(&self) -> [u8; Self::SIZE] {
        encoded(self)
    }

    /// The address in `b`; `None` if `b` is short or the family unknown.
    pub fn decode(b: &[u8]) -> Option<Addr> {
        Self::read_from(b).filter(|a| [family::UNSPEC, family::V4, family::V6].contains(&a.family))
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// [`op::CREATE`]'s input: [`family`], [`kind`], [`proto`] (never 0:
    /// the guest picks the type's default), and [`create_flags`].
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Create {
        pub family: u32 = 0,
        pub kind: u32 = 4,
        pub protocol: u32 = 8,
        pub flags: u32 = 12,
    }
}

/// [`Create::flags`].
pub mod create_flags {
    /// The handle is inheritable (sockets are, unless
    /// `WSA_FLAG_NO_HANDLE_INHERIT`).
    pub const INHERIT: u32 = 1;
}

impl Create {
    pub const SIZE: usize = <Self as Plain>::SIZE;

    pub fn encode(&self) -> [u8; Self::SIZE] {
        encoded(self)
    }

    pub fn decode(b: &[u8]) -> Option<Create> {
        Self::read_from(b)
    }
}

/// Send and receive flags ([`SendHeader::flags`], [`RecvHeader::flags`]).
pub mod msg {
    pub const OOB: u32 = 1;
    pub const PEEK: u32 = 2;
    pub const DONTROUTE: u32 = 4;
    pub const WAITALL: u32 = 8;
}

/// [`op::SEND`]'s header: [`msg`] flags, and the destination when
/// `has_addr` is 1 (sendto).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SendHeader {
    pub flags: u32,
    pub to: Option<Addr>,
}

crate::abi_struct! {
    #[layout(size = 40, no_padding, plain)]
    /// [`SendHeader`] as it crosses: `has_to` is 0 or 1.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    struct SendRecord {
        flags: u32 = 0,
        has_to: u32 = 4,
        to: Addr = 8,
    }
}

impl SendHeader {
    pub const SIZE: usize = <SendRecord as Plain>::SIZE;

    pub fn encode(&self) -> [u8; Self::SIZE] {
        let r = SendRecord { flags: self.flags, has_to: u32::from(self.to.is_some()), to: self.to.unwrap_or_default() };
        encoded(&r)
    }

    pub fn decode(b: &[u8]) -> Option<SendHeader> {
        let r = SendRecord::read_from(b)?;
        let to = match r.has_to {
            0 => None,
            1 => Some(Addr::decode(&r.to.encode())?),
            _ => return None,
        };
        Some(SendHeader { flags: r.flags, to })
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// [`op::RECV`]'s header: [`msg`] flags, the most bytes to take, and a
    /// guest address for the sender's [`Addr`] (0 for none).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct RecvHeader {
        pub flags: u32 = 0,
        pub len: u32 = 4,
        pub addr_out: u64 = 8,
    }
}

impl RecvHeader {
    pub const SIZE: usize = <Self as Plain>::SIZE;

    pub fn encode(&self) -> [u8; Self::SIZE] {
        encoded(self)
    }

    pub fn decode(b: &[u8]) -> Option<RecvHeader> {
        Self::read_from(b)
    }
}

/// The options [`op::SET_OPTION`] and [`op::GET_OPTION`] take. Each value
/// is an `i32` unless it says otherwise.
pub mod opt {
    pub const REUSEADDR: u32 = 1;
    pub const KEEPALIVE: u32 = 2;
    pub const BROADCAST: u32 = 3;
    /// A [`super::Linger`].
    pub const LINGER: u32 = 4;
    pub const SNDBUF: u32 = 5;
    pub const RCVBUF: u32 = 6;
    /// Get only: the pending error, as a Winsock error, then cleared.
    pub const ERROR: u32 = 7;
    /// Get only: the [`super::kind`].
    pub const TYPE: u32 = 8;
    /// Milliseconds, 0 for none. Kept by the NT layer.
    pub const RCVTIMEO: u32 = 9;
    pub const SNDTIMEO: u32 = 10;
    /// Get only.
    pub const ACCEPTCONN: u32 = 11;
    pub const OOBINLINE: u32 = 12;
    pub const DONTROUTE: u32 = 13;
    /// Recorded, no host effect (D749 item 13).
    pub const EXCLUSIVEADDRUSE: u32 = 14;
    pub const TCP_NODELAY: u32 = 15;
    pub const IP_TTL: u32 = 16;
    pub const IP_MULTICAST_TTL: u32 = 17;
    pub const IP_MULTICAST_LOOP: u32 = 18;
    /// Set only: group then interface, 4 bytes each.
    pub const IP_ADD_MEMBERSHIP: u32 = 19;
    pub const IP_DROP_MEMBERSHIP: u32 = 20;
    /// The interface's IPv4 address, 4 bytes.
    pub const IP_MULTICAST_IF: u32 = 21;
    pub const IPV6_V6ONLY: u32 = 22;
    pub const IPV6_UNICAST_HOPS: u32 = 23;
    pub const IPV6_MULTICAST_HOPS: u32 = 24;
    pub const IPV6_MULTICAST_LOOP: u32 = 25;
    /// Set only: group (16 bytes) then `u32` interface index.
    pub const IPV6_ADD_MEMBERSHIP: u32 = 26;
    pub const IPV6_DROP_MEMBERSHIP: u32 = 27;
    /// `u32` interface index.
    pub const IPV6_MULTICAST_IF: u32 = 28;
    /// The type-of-service byte (D806).
    pub const IP_TOS: u32 = 29;
    /// Get only: the seconds a stream has been connected, `u32::MAX` for one
    /// that is not (D1657).
    pub const CONNECT_TIME: u32 = 30;
    /// Set only, a `u64`: the listening socket whose properties a connection
    /// that [`super::transfer::ACCEPT`] took gets.
    pub const UPDATE_ACCEPT_CONTEXT: u32 = 31;
}

crate::abi_struct! {
    #[layout(size = 4, no_padding, plain)]
    /// [`op::SET_OPTION`]'s header, then the value; [`op::GET_OPTION`]'s
    /// whole input.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct OptionHeader {
        /// One of [`opt`].
        pub option: u32 = 0,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// [`opt::LINGER`]'s value: `on` (0 or 1), then seconds.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LingerValue {
        pub on: u32 = 0,
        pub seconds: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// [`opt::IP_ADD_MEMBERSHIP`]'s and [`opt::IP_DROP_MEMBERSHIP`]'s
    /// value: the group and the interface's address.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MembershipV4 {
        pub group: [u8; 4] = 0,
        pub interface: [u8; 4] = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 20, no_padding, plain)]
    /// [`opt::IPV6_ADD_MEMBERSHIP`]'s and [`opt::IPV6_DROP_MEMBERSHIP`]'s
    /// value: the group and the interface index.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MembershipV6 {
        pub group: [u8; 16] = 0,
        pub interface: u32 = 16,
    }
}

/// `SO_LINGER`'s value: on, and seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Linger {
    pub on: bool,
    pub seconds: u16,
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// [`op::IOCTL`]'s input.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct IoctlRequest {
        /// One of [`ioctl`].
        pub command: u32 = 0,
        pub argument: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 16, plain)]
    /// [`op::EVENT_SELECT`]'s input: the event handle (0 with mask 0 to
    /// cancel) and the [`fd`] mask.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct EventSelect {
        pub event: u64 = 0,
        pub mask: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 44, no_padding, plain)]
    /// [`op::ENUM_EVENTS`]'s output: the recorded [`fd`] events, then the
    /// Winsock error of each, by the event's bit index.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NetworkEvents {
        pub events: u32 = 0,
        pub errors: [u32; 10] = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 36, no_padding, plain)]
    /// [`op::NAME_INFO`]'s input: [`ni`] flags and the address.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct NameInfoRequest {
        pub flags: u32 = 0,
        pub addr: Addr = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// [`op::NAME_INFO`]'s output header: the lengths of the host and
    /// service strings that follow, without NULs.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NameInfoLengths {
        pub host: u32 = 0,
        pub service: u32 = 4,
    }
}

/// [`op::IOCTL`]'s commands.
pub mod ioctl {
    /// Argument 1 for non-blocking, 0 for blocking.
    pub const NONBLOCK: u32 = 1;
    /// Output the bytes ready to read.
    pub const NREAD: u32 = 2;
    /// Output 1 when no out-of-band data is pending.
    pub const ATMARK: u32 = 3;
}

crate::abi_struct! {
    #[layout(size = 16, plain)]
    /// [`op::POLL`]'s header: the timeout in microseconds (negative for none)
    /// and the entry count.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct PollHeader {
        pub timeout_us: i64 = 0,
        pub count: u32 = 8,
    }
}

impl PollHeader {
    pub const SIZE: usize = <Self as Plain>::SIZE;

    pub fn encode(&self) -> [u8; Self::SIZE] {
        encoded(self)
    }

    pub fn decode(b: &[u8]) -> Option<PollHeader> {
        Self::read_from(b)
    }
}

crate::abi_struct! {
    #[layout(size = 16, plain)]
    /// One socket of [`op::POLL`]: its handle and the [`ready`] bits asked
    /// for ([`ready::READ`], [`ready::WRITE`], [`ready::OOB`]).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct PollEntry {
        pub handle: u64 = 0,
        pub events: u32 = 8,
    }
}

impl PollEntry {
    pub const SIZE: usize = <Self as Plain>::SIZE;

    pub fn encode(&self) -> [u8; Self::SIZE] {
        encoded(self)
    }

    pub fn decode(b: &[u8]) -> Option<PollEntry> {
        Self::read_from(b)
    }
}

/// Readiness, as [`op::POLL`] answers it. `READ`, `WRITE` and `OOB` are
/// reported only when asked for; the others always.
pub mod ready {
    /// Data, end of stream, a reset, or a pending connection.
    pub const READ: u32 = 1;
    /// Writable, or a non-blocking connect that has completed.
    pub const WRITE: u32 = 2;
    /// Out-of-band data.
    pub const OOB: u32 = 4;
    /// The host reported an error condition.
    pub const ERR: u32 = 8;
    /// The host reported a hang-up.
    pub const HUP: u32 = 0x10;
    /// Not a socket when the call began.
    pub const NVAL: u32 = 0x20;
    /// A non-blocking connect failed (select's exceptfds).
    pub const CONNECT_FAILED: u32 = 0x40;
    /// The socket's last handle was closed during the wait.
    pub const CLOSED: u32 = 0x80;
}

/// The network events of `WSAEventSelect` (`FD_*`, the SDK's values and
/// bit order: the bit's index is the error slot's).
pub mod fd {
    pub const READ: u32 = 1;
    pub const WRITE: u32 = 2;
    pub const OOB: u32 = 4;
    pub const ACCEPT: u32 = 8;
    pub const CONNECT: u32 = 0x10;
    pub const CLOSE: u32 = 0x20;
    /// Every event minwine posts.
    pub const ALL: u32 = 0x3F;
    /// `FD_MAX_EVENTS`: the error slots.
    pub const MAX_EVENTS: usize = 10;
}

/// [`op::ENUM_EVENTS`]'s output size: a [`NetworkEvents`].
pub const NETWORK_EVENTS_SIZE: usize = <NetworkEvents as Plain>::SIZE;

/// `getaddrinfo` flags [`ResolveHeader::flags`] takes (the SDK's bit
/// values, named here so `sys` maps each to glibc's).
pub mod ai {
    pub const PASSIVE: u32 = 1;
    pub const CANONNAME: u32 = 2;
    pub const NUMERICHOST: u32 = 4;
    pub const NUMERICSERV: u32 = 8;
    pub const ALL: u32 = 0x100;
    pub const ADDRCONFIG: u32 = 0x400;
    pub const V4MAPPED: u32 = 0x800;
}

/// `getnameinfo` flags (the SDK's bit values).
pub mod ni {
    pub const NOFQDN: u32 = 1;
    pub const NUMERICHOST: u32 = 2;
    pub const NAMEREQD: u32 = 4;
    pub const NUMERICSERV: u32 = 8;
    pub const DGRAM: u32 = 0x10;
}

/// Interface flags [`op::INTERFACES`] reports (`IFF_*`, the SDK's values
/// for `INTERFACE_INFO`).
pub mod iff {
    pub const UP: u32 = 1;
    pub const BROADCAST: u32 = 2;
    pub const LOOPBACK: u32 = 4;
    pub const POINTTOPOINT: u32 = 8;
    pub const MULTICAST: u32 = 0x10;
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// One [`op::INTERFACES`] record: [`iff`] flags, then the IPv4
    /// address, broadcast address and netmask.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Interface {
        pub flags: u32 = 0,
        pub address: [u8; 4] = 4,
        pub broadcast: [u8; 4] = 8,
        pub netmask: [u8; 4] = 12,
    }
}

/// One [`op::INTERFACES`] record's size.
pub const INTERFACE_SIZE: usize = <Interface as Plain>::SIZE;

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// [`op::RESOLVE`]'s header. A length of `u32::MAX` is a NULL string.
    ///
    /// The output is a [`ResolvedHeader`], the canonical name (no NUL),
    /// then `count` [`Resolved`] entries.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct ResolveHeader {
        pub flags: u32 = 0,
        pub family: u32 = 4,
        pub kind: u32 = 8,
        pub protocol: u32 = 12,
        pub node_len: u32 = 16,
        pub service_len: u32 = 20,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// [`op::RESOLVE`]'s output header: the entry count and the canonical
    /// name's length.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ResolvedHeader {
        pub count: u32 = 0,
        pub canon_len: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 44, no_padding, plain)]
    /// One [`op::RESOLVE`] answer: [`family`], [`kind`], [`proto`] and the
    /// address.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Resolved {
        pub family: u32 = 0,
        pub kind: u32 = 4,
        pub protocol: u32 = 8,
        pub addr: Addr = 12,
    }
}

/// One resolved entry's size.
pub const RESOLVED_SIZE: usize = <Resolved as Plain>::SIZE;

/// The control code of an overlapped call (D1657): `NtDeviceIoControlFile` on a
/// socket, with a [`Transfer`] and its [`Part`]s as the input. Its
/// `IO_STATUS_BLOCK`, event, APC and completion packet are those of any request.
/// The number is minwine's own, of a customer's device type.
pub const TRANSFER: u32 = 0xE057_2003;

/// [`Transfer::kind`]: what the call does, and its `flags`.
pub mod transfer {
    /// Nothing: it ends at once, for a call that is done already.
    pub const NOTHING: u32 = 0;
    /// Take data into the parts. Flags [`super::msg`].
    pub const RECEIVE: u32 = 1;
    /// Send the parts, to `address` unless it is none. Flags [`super::msg`].
    pub const SEND: u32 = 2;
    /// Take a connection for the socket `other`. The one part is the program's
    /// buffer: room for `length` bytes of the first data, then `own` bytes for
    /// the connection's own address and the rest for the peer's.
    pub const ACCEPT: u32 = 3;
    /// Connect to `address`, then send the parts.
    pub const CONNECT: u32 = 4;
    /// End the connection. Flags [`REUSE`].
    pub const DISCONNECT: u32 = 5;
    /// Send the parts before `head`, `length` bytes of the file `other` from
    /// `offset` (0: up to its end), then the other parts. Flags [`REUSE`] and
    /// [`THEN_DISCONNECT`].
    pub const FILE: u32 = 6;

    /// The socket is as one that never was connected afterwards.
    pub const REUSE: u32 = 1;
    pub const THEN_DISCONNECT: u32 = 2;
    /// [`super::Transfer::offset`]: where the file's position is.
    pub const AT_POSITION: u64 = u64::MAX;
}

crate::abi_struct! {
    #[layout(size = 112, no_padding, plain)]
    /// [`TRANSFER`]'s input, before its [`Part`]s. Addresses are the program's,
    /// 0 for none; they are written when the call has ended, before its status.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Transfer {
        /// One of [`transfer`].
        pub kind: u32 = 0,
        pub flags: u32 = 4,
        pub address: Addr = 8,
        /// How many parts follow.
        pub parts: u32 = 40,
        pub head: u32 = 44,
        pub other: u64 = 48,
        pub offset: u64 = 56,
        /// Where a datagram's sender goes, as a `sockaddr`, and its length.
        pub from: u64 = 64,
        pub from_length: u64 = 72,
        /// Where a receive's flags go: `MSG_TRUNC` for a datagram cut short.
        pub received: u64 = 80,
        pub length: u32 = 88,
        pub own: u32 = 92,
        /// The room at `from`.
        pub from_room: u32 = 96,
        pub zero: u32 = 100,
        /// Where the count of bytes goes, a `u32`, if the call ends in itself:
        /// the program may have its `OVERLAPPED` back before the call returns.
        pub moved: u64 = 104,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// A piece of the program's memory.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Part {
        pub at: u64 = 0,
        pub len: u64 = 8,
    }
}

impl Transfer {
    pub const SIZE: usize = <Self as Plain>::SIZE;

    /// The record at the start of `input`.
    pub fn decode(input: &[u8]) -> Option<Transfer> {
        Self::read_from(input).filter(|t| Addr::decode(&t.address.encode()).is_some())
    }

    /// Its parts; `None` if they are not all there.
    pub fn parts<'a>(&self, input: &'a [u8]) -> Option<impl Iterator<Item = Part> + Clone + use<'a>> {
        let all = input.get(Self::SIZE..)?.get(..(self.parts as usize).checked_mul(<Part as Plain>::SIZE)?)?;
        Some(all.as_chunks::<{ <Part as Plain>::SIZE }>().0.iter().filter_map(|b| Part::read_from(b)))
    }

    /// Do the parts hold what it sends?
    pub fn sends(&self) -> bool {
        matches!(self.kind, transfer::SEND | transfer::CONNECT | transfer::FILE)
    }
}

/// A NULL string's length in [`ResolveHeader`].
pub const NO_STRING: u32 = u32::MAX;

impl ResolveHeader {
    pub const SIZE: usize = <Self as Plain>::SIZE;

    pub fn encode(&self) -> [u8; Self::SIZE] {
        encoded(self)
    }

    pub fn decode(b: &[u8]) -> Option<ResolveHeader> {
        Self::read_from(b)
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// [`op::INFO`]'s output: [`family`], [`kind`], [`proto`] and
    /// [`info_flags`].
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Info {
        pub family: u32 = 0,
        pub kind: u32 = 4,
        pub protocol: u32 = 8,
        pub flags: u32 = 12,
    }
}

/// [`Info::flags`].
pub mod info_flags {
    pub const NONBLOCKING: u32 = 1;
    pub const LISTENING: u32 = 2;
    pub const INHERIT: u32 = 4;
}

impl Info {
    pub const SIZE: usize = <Self as Plain>::SIZE;

    pub fn encode(&self) -> [u8; Self::SIZE] {
        encoded(self)
    }

    pub fn decode(b: &[u8]) -> Option<Info> {
        Self::read_from(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wsa_errors_round_trip_through_a_status() {
        assert_eq!(wsa_status(10035).0, 0xE057_2733);
        assert_eq!(wsa_of(0xE057_2733), Some(10035));
        assert_eq!(wsa_of(0xC000_0008), None);
        assert_eq!(wsa_of(0), None);
    }

    #[test]
    fn records_round_trip() {
        let a = Addr::v6([0xfe, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1], 8080, 7, 3);
        let b = a.encode();
        assert_eq!(b.len(), 32);
        assert_eq!(Addr::decode(&b), Some(a));
        let v4 = Addr::v4([127, 0, 0, 1], 80);
        assert_eq!(Addr::decode(&v4.encode()).unwrap().v4_ip(), [127, 0, 0, 1]);
        let mut bad = v4.encode();
        bad[0] = 9;
        assert_eq!(Addr::decode(&bad), None);
        assert_eq!(Addr::decode(&b[..31]), None);
        let s = SendHeader { flags: msg::OOB, to: Some(v4) };
        assert_eq!(SendHeader::decode(&s.encode()), Some(s));
        assert_eq!(
            SendHeader::decode(&SendHeader { flags: 0, to: None }.encode()),
            Some(SendHeader { flags: 0, to: None })
        );
        let r = RecvHeader { flags: msg::PEEK, len: 99, addr_out: 0x1234_5678_9abc };
        assert_eq!(RecvHeader::decode(&r.encode()), Some(r));
        let p = PollHeader { timeout_us: -1, count: 3 };
        assert_eq!(PollHeader::decode(&p.encode()), Some(p));
        let e = PollEntry { handle: 0x44, events: ready::READ | ready::WRITE };
        assert_eq!(PollEntry::decode(&e.encode()), Some(e));
        let h = ResolveHeader {
            flags: ai::CANONNAME,
            family: family::V4,
            kind: kind::STREAM,
            protocol: 0,
            node_len: 9,
            service_len: NO_STRING,
        };
        assert_eq!(ResolveHeader::decode(&h.encode()), Some(h));
        let c = Create { family: family::V6, kind: kind::DGRAM, protocol: proto::UDP, flags: create_flags::INHERIT };
        assert_eq!(Create::decode(&c.encode()), Some(c));
    }
}
