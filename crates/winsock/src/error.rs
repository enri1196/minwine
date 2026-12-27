//! Winsock's error codes (`winerror.h`, the SDK's values) and the tables
//! that produce them: Linux errno, glibc's `EAI_*` and the NTSTATUS a
//! `MinwineSocket` call returns (D749 item 9). Every table is explicit: no
//! host number is passed through because it happens to match.

/// The Winsock errors minwine returns.
pub const WSA_INVALID_HANDLE: u32 = 6;
pub const WSA_NOT_ENOUGH_MEMORY: u32 = 8;
pub const ERROR_NOT_SUPPORTED: u32 = 50;
pub const WSA_INVALID_PARAMETER: u32 = 87;
pub const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
pub const WSAEINTR: u32 = 10004;
pub const WSAEBADF: u32 = 10009;
pub const WSAEACCES: u32 = 10013;
pub const WSAEFAULT: u32 = 10014;
pub const WSAEINVAL: u32 = 10022;
pub const WSAEMFILE: u32 = 10024;
pub const WSAEWOULDBLOCK: u32 = 10035;
pub const WSAEINPROGRESS: u32 = 10036;
pub const WSAEALREADY: u32 = 10037;
pub const WSAENOTSOCK: u32 = 10038;
pub const WSAEDESTADDRREQ: u32 = 10039;
pub const WSAEMSGSIZE: u32 = 10040;
pub const WSAEPROTOTYPE: u32 = 10041;
pub const WSAENOPROTOOPT: u32 = 10042;
pub const WSAEPROTONOSUPPORT: u32 = 10043;
pub const WSAESOCKTNOSUPPORT: u32 = 10044;
pub const WSAEOPNOTSUPP: u32 = 10045;
pub const WSAEPFNOSUPPORT: u32 = 10046;
pub const WSAEAFNOSUPPORT: u32 = 10047;
pub const WSAEADDRINUSE: u32 = 10048;
pub const WSAEADDRNOTAVAIL: u32 = 10049;
pub const WSAENETDOWN: u32 = 10050;
pub const WSAENETUNREACH: u32 = 10051;
pub const WSAENETRESET: u32 = 10052;
pub const WSAECONNABORTED: u32 = 10053;
pub const WSAECONNRESET: u32 = 10054;
pub const WSAENOBUFS: u32 = 10055;
pub const WSAEISCONN: u32 = 10056;
pub const WSAENOTCONN: u32 = 10057;
pub const WSAESHUTDOWN: u32 = 10058;
pub const WSAETIMEDOUT: u32 = 10060;
pub const WSAECONNREFUSED: u32 = 10061;
pub const WSAEHOSTDOWN: u32 = 10064;
pub const WSAEHOSTUNREACH: u32 = 10065;
pub const WSAVERNOTSUPPORTED: u32 = 10092;
pub const WSANOTINITIALISED: u32 = 10093;
pub const WSASERVICE_NOT_FOUND: u32 = 10108;
pub const WSATYPE_NOT_FOUND: u32 = 10109;
pub const WSA_E_NO_MORE: u32 = 10110;
pub const WSA_E_CANCELLED: u32 = 10111;
pub const WSAHOST_NOT_FOUND: u32 = 11001;
pub const WSATRY_AGAIN: u32 = 11002;
pub const WSANO_RECOVERY: u32 = 11003;
pub const WSANO_DATA: u32 = 11004;

/// Linux x86-64 errno values (`asm-generic/errno*.h`), named for the table.
pub mod errno {
    pub const EPERM: i32 = 1;
    pub const EINTR: i32 = 4;
    pub const EBADF: i32 = 9;
    pub const EAGAIN: i32 = 11;
    pub const ENOMEM: i32 = 12;
    pub const EACCES: i32 = 13;
    pub const EFAULT: i32 = 14;
    pub const EINVAL: i32 = 22;
    pub const ENFILE: i32 = 23;
    pub const EMFILE: i32 = 24;
    pub const EPIPE: i32 = 32;
    pub const ENOTSOCK: i32 = 88;
    pub const EDESTADDRREQ: i32 = 89;
    pub const EMSGSIZE: i32 = 90;
    pub const EPROTOTYPE: i32 = 91;
    pub const ENOPROTOOPT: i32 = 92;
    pub const EPROTONOSUPPORT: i32 = 93;
    pub const ESOCKTNOSUPPORT: i32 = 94;
    pub const EOPNOTSUPP: i32 = 95;
    pub const EPFNOSUPPORT: i32 = 96;
    pub const EAFNOSUPPORT: i32 = 97;
    pub const EADDRINUSE: i32 = 98;
    pub const EADDRNOTAVAIL: i32 = 99;
    pub const ENETDOWN: i32 = 100;
    pub const ENETUNREACH: i32 = 101;
    pub const ENETRESET: i32 = 102;
    pub const ECONNABORTED: i32 = 103;
    pub const ECONNRESET: i32 = 104;
    pub const ENOBUFS: i32 = 105;
    pub const EISCONN: i32 = 106;
    pub const ENOTCONN: i32 = 107;
    pub const ESHUTDOWN: i32 = 108;
    pub const ETIMEDOUT: i32 = 110;
    pub const ECONNREFUSED: i32 = 111;
    pub const EHOSTDOWN: i32 = 112;
    pub const EHOSTUNREACH: i32 = 113;
    pub const EALREADY: i32 = 114;
    pub const EINPROGRESS: i32 = 115;
}

/// The Winsock error for a Linux errno. `EINPROGRESS` (a non-blocking
/// connect that started) is `WSAEWOULDBLOCK`, as Windows reports it; an
/// errno not in the table is `WSAEINVAL`.
pub fn from_errno(e: i32) -> u32 {
    use errno::*;
    match e {
        EINTR => WSAEINTR,
        EBADF | ENOTSOCK => WSAENOTSOCK,
        EAGAIN | EINPROGRESS => WSAEWOULDBLOCK,
        ENOMEM | ENOBUFS => WSAENOBUFS,
        EPERM | EACCES => WSAEACCES,
        EFAULT => WSAEFAULT,
        EINVAL => WSAEINVAL,
        ENFILE | EMFILE => WSAEMFILE,
        EPIPE | ECONNRESET => WSAECONNRESET,
        EDESTADDRREQ => WSAEDESTADDRREQ,
        EMSGSIZE => WSAEMSGSIZE,
        EPROTOTYPE => WSAEPROTOTYPE,
        ENOPROTOOPT => WSAENOPROTOOPT,
        EPROTONOSUPPORT => WSAEPROTONOSUPPORT,
        ESOCKTNOSUPPORT => WSAESOCKTNOSUPPORT,
        EOPNOTSUPP => WSAEOPNOTSUPP,
        EPFNOSUPPORT => WSAEPFNOSUPPORT,
        EAFNOSUPPORT => WSAEAFNOSUPPORT,
        EADDRINUSE => WSAEADDRINUSE,
        EADDRNOTAVAIL => WSAEADDRNOTAVAIL,
        ENETDOWN => WSAENETDOWN,
        ENETUNREACH => WSAENETUNREACH,
        ENETRESET => WSAENETRESET,
        ECONNABORTED => WSAECONNABORTED,
        EISCONN => WSAEISCONN,
        ENOTCONN => WSAENOTCONN,
        ESHUTDOWN => WSAESHUTDOWN,
        ETIMEDOUT => WSAETIMEDOUT,
        ECONNREFUSED => WSAECONNREFUSED,
        EHOSTDOWN => WSAEHOSTDOWN,
        EHOSTUNREACH => WSAEHOSTUNREACH,
        EALREADY => WSAEALREADY,
        _ => WSAEINVAL,
    }
}

/// glibc's `EAI_*` values (`netdb.h`).
pub mod eai {
    pub const BADFLAGS: i32 = -1;
    pub const NONAME: i32 = -2;
    pub const AGAIN: i32 = -3;
    pub const FAIL: i32 = -4;
    pub const NODATA: i32 = -5;
    pub const FAMILY: i32 = -6;
    pub const SOCKTYPE: i32 = -7;
    pub const SERVICE: i32 = -8;
    pub const ADDRFAMILY: i32 = -9;
    pub const MEMORY: i32 = -10;
    pub const SYSTEM: i32 = -11;
    pub const OVERFLOW: i32 = -12;
}

/// The Winsock error for a glibc resolver error. On Windows the `EAI_*`
/// names are these Winsock codes (`ws2def.h`: `EAI_NONAME` is
/// `WSAHOST_NOT_FOUND`), so `getaddrinfo` returns the code itself.
pub fn from_eai(e: i32) -> u32 {
    match e {
        eai::BADFLAGS => WSAEINVAL,
        eai::NONAME => WSAHOST_NOT_FOUND,
        eai::AGAIN => WSATRY_AGAIN,
        eai::FAIL | eai::SYSTEM => WSANO_RECOVERY,
        eai::NODATA | eai::ADDRFAMILY => WSANO_DATA,
        eai::FAMILY => WSAEAFNOSUPPORT,
        eai::SOCKTYPE => WSAESOCKTNOSUPPORT,
        eai::SERVICE => WSATYPE_NOT_FOUND,
        eai::MEMORY => WSA_NOT_ENOUGH_MEMORY,
        eai::OVERFLOW => WSAEFAULT,
        _ => WSANO_RECOVERY,
    }
}

/// The Winsock error for a `MinwineSocket` status (D749 item 2): the code
/// it carries, or the mapping of the few NT statuses a socket call can
/// return.
pub fn from_status(status: u32) -> u32 {
    if let Some(e) = nt_types::socket::wsa_of(status) {
        return e;
    }
    match status {
        // STATUS_INVALID_HANDLE, STATUS_OBJECT_TYPE_MISMATCH
        0xC000_0008 | 0xC000_0024 => WSAENOTSOCK,
        // STATUS_ACCESS_VIOLATION, STATUS_BUFFER_TOO_SMALL
        0xC000_0005 | 0xC000_0023 => WSAEFAULT,
        // STATUS_NO_MEMORY, STATUS_INSUFFICIENT_RESOURCES
        0xC000_0017 | 0xC000_009A => WSAENOBUFS,
        _ => WSAEINVAL,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errno_table() {
        assert_eq!(from_errno(errno::EAGAIN), 10035);
        assert_eq!(from_errno(errno::EINPROGRESS), 10035);
        assert_eq!(from_errno(errno::ECONNREFUSED), 10061);
        assert_eq!(from_errno(errno::ECONNRESET), 10054);
        assert_eq!(from_errno(errno::EPIPE), 10054);
        assert_eq!(from_errno(errno::EADDRINUSE), 10048);
        assert_eq!(from_errno(errno::ETIMEDOUT), 10060);
        assert_eq!(from_errno(errno::EBADF), 10038);
        assert_eq!(from_errno(errno::EALREADY), 10037);
        assert_eq!(from_errno(errno::EISCONN), 10056);
        assert_eq!(from_errno(errno::ENOTCONN), 10057);
        assert_eq!(from_errno(9999), WSAEINVAL);
    }

    #[test]
    fn resolver_and_status_tables() {
        assert_eq!(from_eai(eai::NONAME), 11001);
        assert_eq!(from_eai(eai::AGAIN), 11002);
        assert_eq!(from_eai(eai::FAIL), 11003);
        assert_eq!(from_eai(eai::NODATA), 11004);
        assert_eq!(from_eai(eai::SERVICE), 10109);
        assert_eq!(from_eai(eai::FAMILY), 10047);
        assert_eq!(from_status(nt_types::socket::wsa_status(10061).0), 10061);
        assert_eq!(from_status(0xC000_0008), WSAENOTSOCK);
        assert_eq!(from_status(0xC000_0024), WSAENOTSOCK);
        assert_eq!(from_status(0xC000_0005), WSAEFAULT);
        assert_eq!(from_status(0xC000_009A), WSAENOBUFS);
        assert_eq!(from_status(0xC000_0001), WSAEINVAL);
    }
}
