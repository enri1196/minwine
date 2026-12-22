//! Winsock's structures (`winsock2.h`, `ws2def.h`, `ws2ipdef.h`,
//! `ws2tcpip.h`), Win64 layouts (M9 Task 46, D749 item 8). ws2_32.dll
//! reads and writes them whole.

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

crate::abi_struct! {
    #[layout(size = 32, plain)]
    /// `hostent`: `h_addrtype` and `h_length` are `short`, and
    /// `h_addr_list` is aligned to 8.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct HostEnt {
        pub name: u64 = 0,
        pub aliases: u64 = 8,
        pub addrtype: i16 = 16,
        pub length: i16 = 18,
        pub addr_list: u64 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 24, plain)]
    /// `protoent`: `p_proto` is a `short` in host order.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ProtoEnt {
        pub name: u64 = 0,
        pub aliases: u64 = 8,
        pub proto: i16 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 32, plain)]
    /// `servent` on Win64: `s_proto` comes before `s_port`, the reverse of
    /// the 32-bit order. The port is in network order.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ServEnt {
        pub name: u64 = 0,
        pub aliases: u64 = 8,
        pub proto: u64 = 16,
        pub port: [u8; 2] = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 48, plain)]
    /// `ADDRINFOA` and `ADDRINFOW`: `ai_addrlen` is a `size_t`, and
    /// `ai_canonname` comes before `ai_addr` (glibc has the reverse).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AddrInfo {
        pub flags: i32 = 0,
        pub family: i32 = 4,
        pub socktype: i32 = 8,
        pub protocol: i32 = 12,
        pub addrlen: u64 = 16,
        pub canonname: u64 = 24,
        pub addr: u64 = 32,
        pub next: u64 = 40,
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
    #[layout(size = 16, plain)]
    /// `WSAPOLLFD`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WsaPollFd {
        pub fd: u64 = 0,
        pub events: i16 = 8,
        pub revents: i16 = 10,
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
    #[layout(size = 520, plain)]
    /// `fd_set` on Win64: `u_int fd_count` (padded to 8), then
    /// `SOCKET fd_array[FD_SETSIZE]`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct FdSet {
        pub count: u32 = 0,
        pub array: [u64; FD_SETSIZE] = 8,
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
