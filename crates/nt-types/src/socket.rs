//! ws2_32's private call (M9 Task 46, D738):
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
//! All integers are little-endian. The records below are encoded and
//! decoded by hand, field by field, so both sides read the same bytes.

/// The most bytes an operation's input or output carries.
pub const MAX_TRANSFER: u32 = 1 << 20;

/// The status that carries Winsock error `e`: severity error, customer
/// bit, facility `0x057` (D738 item 2).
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
/// (D37): the host's own name stays out of the guest (D738 item 10). A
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
    /// Input `u32`: [`super::SHUT_RECV`], `SHUT_SEND` or `SHUT_BOTH`.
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
    /// Input `u32` option ([`super::opt`]) then its value: an `i32`, a
    /// [`super::Linger`] or a membership record ([`super::opt`]).
    pub const SET_OPTION: u32 = 11;
    /// Input `u32` option. Output its value as [`SET_OPTION`] takes it.
    pub const GET_OPTION: u32 = 12;
    /// Input `u32` command ([`super::ioctl`]) and `u32` argument. Output
    /// `u32`.
    pub const IOCTL: u32 = 13;
    /// Handle NULL. Input [`super::PollHeader`] then that many
    /// [`super::PollEntry`]. Output one `u32` of [`super::ready`] bits per
    /// entry. Waits until one is ready or the timeout.
    pub const POLL: u32 = 14;
    /// Input `u64` event handle (0 with mask 0 to cancel) and `u32` mask
    /// of [`super::fd`] bits.
    pub const EVENT_SELECT: u32 = 15;
    /// Input `u64` event handle to reset, or 0. Output
    /// [`super::NETWORK_EVENTS_SIZE`] bytes: `u32` events then ten `i32`
    /// Winsock errors.
    pub const ENUM_EVENTS: u32 = 16;
    /// Handle NULL. Input [`super::ResolveHeader`] then the node and
    /// service bytes. Output the answer list ([`super::ResolveHeader`]'s
    /// docs). Runs off the NT-layer lock.
    pub const RESOLVE: u32 = 17;
    /// Handle NULL. Input `u32` [`super::ni`] flags then [`super::Addr`].
    /// Output `u32` host length, `u32` service length, then the two
    /// strings without NULs. Runs off the NT-layer lock.
    pub const NAME_INFO: u32 = 18;
    /// Handle NULL. Output `u32` count then that many
    /// [`super::INTERFACE_SIZE`]-byte records: `u32` [`super::iff`] flags,
    /// then the IPv4 address, broadcast address and netmask, 4 bytes each.
    pub const INTERFACES: u32 = 19;
    /// Output [`super::Info`].
    pub const INFO: u32 = 20;
}

/// [`op::SHUTDOWN`]'s directions.
pub const SHUT_RECV: u32 = 0;
pub const SHUT_SEND: u32 = 1;
pub const SHUT_BOTH: u32 = 2;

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

/// A socket address: an IPv4 or IPv6 address and port, or none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Addr {
    /// [`family::V4`], [`family::V6`] or [`family::UNSPEC`] (none).
    pub family: u32,
    /// Host order.
    pub port: u16,
    /// IPv6 only.
    pub flowinfo: u32,
    /// IPv6 only.
    pub scope_id: u32,
    /// IPv4 uses the first 4 bytes.
    pub ip: [u8; 16],
}

impl Addr {
    /// Its encoded size.
    pub const SIZE: usize = 32;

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

    /// `u32` family, `u16` port, `u16` 0, `u32` flowinfo, `u32` scope,
    /// 16 address bytes.
    pub fn encode(&self) -> [u8; Self::SIZE] {
        let mut b = [0u8; Self::SIZE];
        b[0..4].copy_from_slice(&self.family.to_le_bytes());
        b[4..6].copy_from_slice(&self.port.to_le_bytes());
        b[8..12].copy_from_slice(&self.flowinfo.to_le_bytes());
        b[12..16].copy_from_slice(&self.scope_id.to_le_bytes());
        b[16..32].copy_from_slice(&self.ip);
        b
    }

    pub fn decode(b: &[u8]) -> Option<Addr> {
        if b.len() < Self::SIZE {
            return None;
        }
        let family = u32_at(b, 0)?;
        if ![family::UNSPEC, family::V4, family::V6].contains(&family) {
            return None;
        }
        let mut ip = [0u8; 16];
        ip.copy_from_slice(&b[16..32]);
        Some(Addr {
            family,
            port: u16::from_le_bytes([b[4], b[5]]),
            flowinfo: u32_at(b, 8)?,
            scope_id: u32_at(b, 12)?,
            ip,
        })
    }
}

/// The little-endian `u32` at `at`.
pub fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// The little-endian `u64` at `at`.
pub fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// The little-endian `i64` at `at`.
pub fn i64_at(b: &[u8], at: usize) -> Option<i64> {
    Some(i64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// [`op::CREATE`]'s input: [`family`], [`kind`], [`proto`] (never 0: the
/// guest picks the type's default), and [`create_flags`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Create {
    pub family: u32,
    pub kind: u32,
    pub protocol: u32,
    pub flags: u32,
}

/// [`Create::flags`].
pub mod create_flags {
    /// The handle is inheritable (sockets are, unless
    /// `WSA_FLAG_NO_HANDLE_INHERIT`).
    pub const INHERIT: u32 = 1;
}

impl Create {
    pub const SIZE: usize = 16;

    pub fn encode(&self) -> [u8; Self::SIZE] {
        let mut b = [0u8; Self::SIZE];
        for (i, v) in [self.family, self.kind, self.protocol, self.flags].iter().enumerate() {
            b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        b
    }

    pub fn decode(b: &[u8]) -> Option<Create> {
        Some(Create { family: u32_at(b, 0)?, kind: u32_at(b, 4)?, protocol: u32_at(b, 8)?, flags: u32_at(b, 12)? })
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

impl SendHeader {
    pub const SIZE: usize = 8 + Addr::SIZE;

    pub fn encode(&self) -> [u8; Self::SIZE] {
        let mut b = [0u8; Self::SIZE];
        b[0..4].copy_from_slice(&self.flags.to_le_bytes());
        if let Some(a) = self.to {
            b[4..8].copy_from_slice(&1u32.to_le_bytes());
            b[8..].copy_from_slice(&a.encode());
        }
        b
    }

    pub fn decode(b: &[u8]) -> Option<SendHeader> {
        let to = match u32_at(b, 4)? {
            0 => None,
            1 => Some(Addr::decode(b.get(8..)?)?),
            _ => return None,
        };
        Some(SendHeader { flags: u32_at(b, 0)?, to })
    }
}

/// [`op::RECV`]'s header: [`msg`] flags, the most bytes to take, and a
/// guest address for the sender's [`Addr`] (0 for none).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecvHeader {
    pub flags: u32,
    pub len: u32,
    pub addr_out: u64,
}

impl RecvHeader {
    pub const SIZE: usize = 16;

    pub fn encode(&self) -> [u8; Self::SIZE] {
        let mut b = [0u8; Self::SIZE];
        b[0..4].copy_from_slice(&self.flags.to_le_bytes());
        b[4..8].copy_from_slice(&self.len.to_le_bytes());
        b[8..16].copy_from_slice(&self.addr_out.to_le_bytes());
        b
    }

    pub fn decode(b: &[u8]) -> Option<RecvHeader> {
        Some(RecvHeader { flags: u32_at(b, 0)?, len: u32_at(b, 4)?, addr_out: u64_at(b, 8)? })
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
    /// Recorded, no host effect (D738 item 13).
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
}

/// `SO_LINGER`'s value: on, and seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Linger {
    pub on: bool,
    pub seconds: u16,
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

/// [`op::POLL`]'s header: the timeout in microseconds (negative for none)
/// and the entry count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PollHeader {
    pub timeout_us: i64,
    pub count: u32,
}

impl PollHeader {
    pub const SIZE: usize = 16;

    pub fn encode(&self) -> [u8; Self::SIZE] {
        let mut b = [0u8; Self::SIZE];
        b[0..8].copy_from_slice(&self.timeout_us.to_le_bytes());
        b[8..12].copy_from_slice(&self.count.to_le_bytes());
        b
    }

    pub fn decode(b: &[u8]) -> Option<PollHeader> {
        Some(PollHeader { timeout_us: i64_at(b, 0)?, count: u32_at(b, 8)? })
    }
}

/// One socket of [`op::POLL`]: its handle and the [`ready`] bits asked
/// for ([`ready::READ`], [`ready::WRITE`], [`ready::OOB`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PollEntry {
    pub handle: u64,
    pub events: u32,
}

impl PollEntry {
    pub const SIZE: usize = 16;

    pub fn encode(&self) -> [u8; Self::SIZE] {
        let mut b = [0u8; Self::SIZE];
        b[0..8].copy_from_slice(&self.handle.to_le_bytes());
        b[8..12].copy_from_slice(&self.events.to_le_bytes());
        b
    }

    pub fn decode(b: &[u8]) -> Option<PollEntry> {
        Some(PollEntry { handle: u64_at(b, 0)?, events: u32_at(b, 8)? })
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

/// [`op::ENUM_EVENTS`]'s output size: `u32` then ten `i32`.
pub const NETWORK_EVENTS_SIZE: usize = 44;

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

/// One [`op::INTERFACES`] record's size.
pub const INTERFACE_SIZE: usize = 16;

/// [`op::RESOLVE`]'s header. A length of `u32::MAX` is a NULL string.
///
/// The output is `u32` count, `u32` canonical name length, the canonical
/// name (no NUL), then `count` entries of [`RESOLVED_SIZE`] bytes:
/// `u32` [`family`], `u32` [`kind`], `u32` [`proto`], then an [`Addr`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolveHeader {
    pub flags: u32,
    pub family: u32,
    pub kind: u32,
    pub protocol: u32,
    pub node_len: u32,
    pub service_len: u32,
}

/// One resolved entry's size.
pub const RESOLVED_SIZE: usize = 12 + Addr::SIZE;

/// A NULL string's length in [`ResolveHeader`].
pub const NO_STRING: u32 = u32::MAX;

impl ResolveHeader {
    pub const SIZE: usize = 24;

    pub fn encode(&self) -> [u8; Self::SIZE] {
        let mut b = [0u8; Self::SIZE];
        let v = [self.flags, self.family, self.kind, self.protocol, self.node_len, self.service_len];
        for (i, v) in v.iter().enumerate() {
            b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        b
    }

    pub fn decode(b: &[u8]) -> Option<ResolveHeader> {
        Some(ResolveHeader {
            flags: u32_at(b, 0)?,
            family: u32_at(b, 4)?,
            kind: u32_at(b, 8)?,
            protocol: u32_at(b, 12)?,
            node_len: u32_at(b, 16)?,
            service_len: u32_at(b, 20)?,
        })
    }
}

/// [`op::INFO`]'s output: [`family`], [`kind`], [`proto`] and
/// [`info_flags`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Info {
    pub family: u32,
    pub kind: u32,
    pub protocol: u32,
    pub flags: u32,
}

/// [`Info::flags`].
pub mod info_flags {
    pub const NONBLOCKING: u32 = 1;
    pub const LISTENING: u32 = 2;
    pub const INHERIT: u32 = 4;
}

impl Info {
    pub const SIZE: usize = 16;

    pub fn encode(&self) -> [u8; Self::SIZE] {
        Create { family: self.family, kind: self.kind, protocol: self.protocol, flags: self.flags }.encode()
    }

    pub fn decode(b: &[u8]) -> Option<Info> {
        let c = Create::decode(b)?;
        Some(Info { family: c.family, kind: c.kind, protocol: c.protocol, flags: c.flags })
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
