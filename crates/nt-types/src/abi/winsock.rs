//! Winsock's structures (`winsock2.h`, `ws2def.h`, `ws2ipdef.h`,
//! `ws2tcpip.h`), Win64 layouts (M9 Task 46, D749 item 8). ws2_32.dll
//! reads and writes them whole.

#[cfg(target_pointer_width = "64")]
crate::abi_struct! {
    #[layout(size = 408)]
    /// `WSADATA` on Win64: the two `unsigned short` counts and the vendor
    /// pointer come before the strings, the reverse of the 32-bit order.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct WsaData {
        pub version: u16 = 0,
        pub high_version: u16 = 2,
        /// `iMaxSockets`: 0 for version 2.
        pub max_sockets: u16 = 4,
        /// `iMaxUdpDg`: 0 for version 2.
        pub max_udp_dg: u16 = 6,
        /// `lpVendorInfo`.
        pub vendor_info: u64 = 8,
        /// `szDescription[WSADESCRIPTION_LEN + 1]`.
        pub description: [u8; 257] = 16,
        /// `szSystemStatus[WSASYS_STATUS_LEN + 1]`.
        pub system_status: [u8; 129] = 273,
    }
}

#[cfg(target_pointer_width = "32")]
crate::abi_struct! {
    #[layout(size = 400)]
    /// `WSADATA` as 32-bit programs have it: the texts before the counts.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct WsaData {
        pub version: u16 = 0,
        pub high_version: u16 = 2,
        pub description: [u8; 257] = 4,
        pub system_status: [u8; 129] = 261,
        pub max_sockets: u16 = 390,
        pub max_udp_dg: u16 = 392,
        pub vendor_info: u32 = 396,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x10, plain)]
    /// `hostent`: `h_addrtype` and `h_length` are `short`, and
    /// `h_addr_list` is aligned to 8.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct HostEnt {
        pub name: crate::Ptr = 0 | 0x0,
        pub aliases: crate::Ptr = 8 | 0x4,
        pub addrtype: i16 = 16 | 0x8,
        pub length: i16 = 18 | 0xA,
        pub addr_list: crate::Ptr = 24 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0xC, plain)]
    /// `protoent`: `p_proto` is a `short` in host order.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ProtoEnt {
        pub name: crate::Ptr = 0 | 0x0,
        pub aliases: crate::Ptr = 8 | 0x4,
        pub proto: i16 = 16 | 0x8,
    }
}

#[cfg(target_pointer_width = "64")]
crate::abi_struct! {
    #[layout(size = 32, plain)]
    /// `servent` on Win64: `s_proto` comes before `s_port`, the reverse of
    /// the 32-bit order. The port is in network order.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ServEnt {
        pub name: crate::Ptr = 0,
        pub aliases: crate::Ptr = 8,
        pub proto: crate::Ptr = 16,
        pub port: [u8; 2] = 24,
    }
}

#[cfg(target_pointer_width = "32")]
crate::abi_struct! {
    #[layout(size = 16, plain)]
    /// `SERVENT` as 32-bit programs have it: the port before the protocol.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ServEnt {
        pub name: crate::Ptr = 0,
        pub aliases: crate::Ptr = 4,
        pub port: [u8; 2] = 8,
        pub proto: crate::Ptr = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x20, plain)]
    /// `ADDRINFOA` and `ADDRINFOW`: `ai_addrlen` is a `size_t`, and
    /// `ai_canonname` comes before `ai_addr` (glibc has the reverse).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AddrInfo {
        pub flags: i32 = 0 | 0x0,
        pub family: i32 = 4 | 0x4,
        pub socktype: i32 = 8 | 0x8,
        pub protocol: i32 = 12 | 0xC,
        pub addrlen: crate::Ptr = 16 | 0x10,
        pub canonname: crate::Ptr = 24 | 0x14,
        pub addr: crate::Ptr = 32 | 0x18,
        pub next: crate::Ptr = 40 | 0x1C,
    }
}

crate::abi_struct! {
    #[layout(size = 16, plain)]
    /// `SOCKADDR_IN`: the port and address in network order.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SockAddrIn {
        pub family: u16 = 0,
        pub port: [u8; 2] = 2,
        pub addr: [u8; 4] = 4,
        pub zero: [u8; 8] = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 28, plain)]
    /// `SOCKADDR_IN6`: the port and flow information in network order,
    /// the scope ID in host order.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SockAddrIn6 {
        pub family: u16 = 0,
        pub port: [u8; 2] = 2,
        pub flowinfo: [u8; 4] = 4,
        pub addr: [u8; 16] = 8,
        pub scope_id: u32 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, plain)]
    /// `WSAPOLLFD`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WsaPollFd {
        pub fd: crate::SPtr = 0 | 0x0,
        pub events: i16 = 8 | 0x4,
        pub revents: i16 = 10 | 0x6,
    }
}

crate::abi_struct! {
    #[layout(size = 8, plain)]
    /// `struct timeval`: two 32-bit `long`s on Win64.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TimeVal {
        pub sec: i32 = 0,
        pub usec: i32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 44, plain)]
    /// `WSANETWORKEVENTS`: `lNetworkEvents` then `iErrorCode[FD_MAX_EVENTS]`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WsaNetworkEvents {
        pub network_events: i32 = 0,
        pub error_code: [i32; 10] = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 76, plain)]
    /// `INTERFACE_INFO` (`ws2ipdef.h`): `iiFlags`, then three 24-byte
    /// `sockaddr_gen` unions holding a `SOCKADDR_IN` each.
    #[repr(C, packed(4))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct InterfaceInfo {
        pub flags: u32 = 0,
        pub address: [u8; 24] = 4,
        pub broadcast: [u8; 24] = 28,
        pub netmask: [u8; 24] = 52,
    }
}

/// `FD_SETSIZE`.
pub const FD_SETSIZE: usize = 64;

crate::abi_struct! {
    #[layout(size = 520, x86 = 0x104, plain)]
    /// `fd_set` on Win64: `u_int fd_count` (padded to 8), then
    /// `SOCKET fd_array[FD_SETSIZE]`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct FdSet {
        pub count: u32 = 0 | 0x0,
        pub array: [crate::SPtr; FD_SETSIZE] = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 4, no_padding, plain)]
    /// `LINGER` (`l_onoff`, `l_linger`): two `u_short`s.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Linger {
        pub onoff: u16 = 0,
        pub linger: u16 = 2,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `ip_mreq`: the group and the interface's address.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IpMreq {
        pub multiaddr: [u8; 4] = 0,
        pub interface: [u8; 4] = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 20, no_padding, plain)]
    /// `ipv6_mreq`: the group and the interface index (host order).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Ipv6Mreq {
        pub multiaddr: [u8; 16] = 0,
        pub interface: u32 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 628, no_padding, plain)]
    /// `WSAPROTOCOL_INFOW`. `WSAPROTOCOL_INFOA` is the same up to
    /// `szProtocol`, which holds 256 `CHAR`s there (372 bytes in all), so
    /// the fields before it are read through this struct for both forms.
    /// `ProtocolChain` is `ChainLen` then `ChainEntries[MAX_PROTOCOL_CHAIN]`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct WsaProtocolInfoW {
        pub service_flags1: u32 = 0,
        pub service_flags2: u32 = 4,
        pub service_flags3: u32 = 8,
        pub service_flags4: u32 = 12,
        pub provider_flags: u32 = 16,
        pub provider_id: super::Guid = 20,
        pub catalog_entry_id: u32 = 36,
        pub chain_len: i32 = 40,
        pub chain_entries: [u32; 7] = 44,
        pub version: i32 = 72,
        pub address_family: i32 = 76,
        pub max_sockaddr: i32 = 80,
        pub min_sockaddr: i32 = 84,
        pub socket_type: i32 = 88,
        pub protocol: i32 = 92,
        pub protocol_max_offset: i32 = 96,
        pub network_byte_order: i32 = 100,
        pub security_scheme: i32 = 104,
        pub message_size: u32 = 108,
        pub provider_reserved: u32 = 112,
        pub protocol_name: [u16; 256] = 116,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
    /// `WSABUF`: a buffer of `WSARecv` and `WSASend`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WsaBuf {
        pub len: u32 = 0 | 0x0,
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub buf: crate::Ptr = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x10, plain)]
    /// `TRANSMIT_FILE_BUFFERS` (`mswsock.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TransmitFileBuffers {
        pub head: crate::Ptr = 0 | 0x0,
        pub head_length: u32 = 8 | 0x4,
        pub tail: crate::Ptr = 16 | 0x8,
        pub tail_length: u32 = 24 | 0xC,
    }
}

// P17 (D1325).

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x2C, plain)]
    /// `ADDRINFOEXA` and `ADDRINFOEXW` (`ws2tcpip.h`): [`AddrInfo`] with a
    /// blob and the name-space provider before `ai_next`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AddrInfoEx {
        pub flags: i32 = 0 | 0x0,
        pub family: i32 = 4 | 0x4,
        pub socktype: i32 = 8 | 0x8,
        pub protocol: i32 = 12 | 0xC,
        pub addrlen: crate::Ptr = 16 | 0x10,
        pub canonname: crate::Ptr = 24 | 0x14,
        pub addr: crate::Ptr = 32 | 0x18,
        pub blob: crate::Ptr = 40 | 0x1C,
        pub bloblen: crate::Ptr = 48 | 0x20,
        pub provider: crate::Ptr = 56 | 0x24,
        pub next: crate::Ptr = 64 | 0x28,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, plain)]
    /// `SOCKET_ADDRESS`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SocketAddress {
        pub sockaddr: crate::Ptr = 0 | 0x0,
        pub length: i32 = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0xC, plain)]
    /// `SOCKET_ADDRESS_LIST` with its first entry.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SocketAddressList {
        pub count: i32 = 0 | 0x0,
        pub first: SocketAddress = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x18, plain)]
    /// `CSADDR_INFO`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CsAddrInfo {
        pub local: SocketAddress = 0 | 0x0,
        pub remote: SocketAddress = 16 | 0x8,
        pub socket_type: i32 = 32 | 0x10,
        pub protocol: i32 = 36 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x1C, plain)]
    /// `WSAMSG`: `Control` is a `WSABUF`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WsaMsg {
        pub name: crate::Ptr = 0 | 0x0,
        pub namelen: i32 = 8 | 0x4,
        pub buffers: crate::Ptr = 16 | 0x8,
        pub buffer_count: u32 = 24 | 0xC,
        pub control: WsaBuf = 32 | 0x10,
        pub flags: u32 = 48 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 120, x86 = 0x3C, plain)]
    /// `WSAQUERYSETA` and `WSAQUERYSETW`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WsaQuerySet {
        pub size: u32 = 0 | 0x0,
        pub instance_name: crate::Ptr = 8 | 0x4,
        pub class_id: crate::Ptr = 16 | 0x8,
        pub version: crate::Ptr = 24 | 0xC,
        pub comment: crate::Ptr = 32 | 0x10,
        pub name_space: u32 = 40 | 0x14,
        pub provider: crate::Ptr = 48 | 0x18,
        pub context: crate::Ptr = 56 | 0x1C,
        pub protocol_count: u32 = 64 | 0x20,
        /// `lpafpProtocols`: `AFPROTOCOLS`, two `INT`s each.
        pub protocols: crate::Ptr = 72 | 0x24,
        pub query_string: crate::Ptr = 80 | 0x28,
        pub address_count: u32 = 88 | 0x2C,
        /// `lpcsaBuffer`: [`CsAddrInfo`]s.
        pub addresses: crate::Ptr = 96 | 0x30,
        pub output_flags: u32 = 104 | 0x34,
        pub blob: crate::Ptr = 112 | 0x38,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x20, plain)]
    /// `WSANAMESPACE_INFOA` and `WSANAMESPACE_INFOW`. The `EX` forms add a
    /// `BLOB` ([`WsaNamespaceInfoEx`]).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WsaNamespaceInfo {
        pub provider: super::Guid = 0 | 0x0,
        pub name_space: u32 = 16 | 0x10,
        pub active: i32 = 20 | 0x14,
        pub version: u32 = 24 | 0x18,
        pub identifier: crate::Ptr = 32 | 0x1C,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x28, plain)]
    /// `WSANAMESPACE_INFOEXA` and `WSANAMESPACE_INFOEXW`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WsaNamespaceInfoEx {
        pub info: WsaNamespaceInfo = 0 | 0x0,
        /// `ProviderSpecific`, a `BLOB`.
        pub blob_size: u32 = 40 | 0x20,
        pub blob: crate::Ptr = 48 | 0x24,
    }
}
