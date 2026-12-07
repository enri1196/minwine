//! Winsock's structures (`winsock2.h`, `ws2def.h`, `ws2ipdef.h`,
//! `ws2tcpip.h`), Win64 layouts (M9 Task 46, D738 item 8). ws2_32.dll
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

/// `fd_set`'s size on Win64: `u_int fd_count` (padded to 8) then
/// `SOCKET fd_array[FD_SETSIZE]`.
pub const FD_SET_SIZE: usize = 8 + 64 * 8;
/// `FD_SETSIZE`.
pub const FD_SETSIZE: usize = 64;
/// `fd_array`'s offset in `fd_set`.
pub const FD_ARRAY_OFFSET: usize = 8;
/// `WSAPROTOCOL_INFOW`'s size, and the offsets ws2_32 fills: the
/// catalog entry, `iVersion`, `iAddressFamily`, `iMaxSockAddr`,
/// `iMinSockAddr`, `iSocketType`, `iProtocol`, `iNetworkByteOrder`,
/// `dwMessageSize`, `dwProviderReserved` and `szProtocol[256]`.
pub const WSAPROTOCOL_INFOW_SIZE: usize = 628;
pub mod protocol_info {
    pub const SERVICE_FLAGS1: usize = 0;
    pub const PROVIDER_FLAGS: usize = 16;
    pub const PROVIDER_ID: usize = 20;
    pub const CATALOG_ENTRY_ID: usize = 36;
    pub const CHAIN_LEN: usize = 40;
    pub const VERSION: usize = 72;
    pub const ADDRESS_FAMILY: usize = 76;
    pub const MAX_SOCKADDR: usize = 80;
    pub const MIN_SOCKADDR: usize = 84;
    pub const SOCKET_TYPE: usize = 88;
    pub const PROTOCOL: usize = 92;
    pub const PROTOCOL_MAX_OFFSET: usize = 96;
    pub const NETWORK_BYTE_ORDER: usize = 100;
    pub const SECURITY_SCHEME: usize = 104;
    pub const MESSAGE_SIZE: usize = 108;
    pub const PROVIDER_RESERVED: usize = 112;
    pub const PROTOCOL_NAME: usize = 116;
}
/// `WSAPROTOCOL_INFOA`'s size.
pub const WSAPROTOCOL_INFOA_SIZE: usize = 372;
