//! Winsock's error as a type of its own (D1441), and the shapes in which the
//! exports hand one back. The numbers are `winsock::error`'s.

use nt_types::NtStatus;
use winsock::error as we;
use winsock::overlapped as ov;

use crate::ptr::{self, GuestPtr};

/// A Winsock error: what `WSAGetLastError` gives, and what the resolver's
/// functions and `WSAStartup` return. The program may set any number, so it is
/// no enum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct WsaError(u32);

#[cfg(target_arch = "x86")]
impl ptr::Arg32 for WsaError {}

impl WsaError {
    /// No error.
    pub const NONE: WsaError = WsaError(0);

    pub const fn new(code: u32) -> WsaError {
        WsaError(code)
    }

    pub const fn code(self) -> u32 {
        self.0
    }

    /// The error of a failed `MinwineSocket` call (D749 item 2).
    pub fn of(status: NtStatus) -> WsaError {
        WsaError(we::from_status(status.to_raw()))
    }

    /// Make it the thread's last error.
    pub fn set(self) {
        ptr::set_last_error(self.0);
    }
}

/// What the host crate's functions fail with.
impl From<u32> for WsaError {
    fn from(code: u32) -> WsaError {
        WsaError(code)
    }
}

macro_rules! errors {
    ($($from:ident: $($name:ident)*;)*) => { $($(
        pub const $name: WsaError = WsaError($from::$name);
    )*)* };
}

errors! {
    we: WSA_INVALID_HANDLE WSA_NOT_ENOUGH_MEMORY ERROR_NOT_SUPPORTED WSA_INVALID_PARAMETER ERROR_INSUFFICIENT_BUFFER
        WSAEFAULT WSAEINVAL WSAEWOULDBLOCK WSAEINPROGRESS WSAEALREADY WSAENOTSOCK WSAEMSGSIZE WSAEPROTOTYPE WSAEOPNOTSUPP
        WSAEAFNOSUPPORT WSAENOBUFS WSAENOTCONN WSAETIMEDOUT WSAESHUTDOWN WSAECONNRESET WSAECONNREFUSED WSAEHOSTUNREACH WSANOTINITIALISED
        WSASERVICE_NOT_FOUND WSATYPE_NOT_FOUND WSA_E_NO_MORE WSA_E_CANCELLED WSAHOST_NOT_FOUND WSATRY_AGAIN
        WSANO_RECOVERY WSANO_DATA;
    ov: WSA_IO_INCOMPLETE WSA_IO_PENDING;
}

/// A Winsock result: the value, or the error.
pub type R<T> = Result<T, WsaError>;

/// `Ok` for a success status, else its Winsock error.
pub fn check(status: NtStatus) -> R<()> {
    if status.is_success() { Ok(()) } else { Err(WsaError::of(status)) }
}

/// `SOCKET_ERROR`.
const SOCKET_ERROR: i32 = -1;

/// An `int` result: the value, or `SOCKET_ERROR` with the error set.
pub fn int(r: R<i32>) -> i32 {
    r.unwrap_or_else(|e| {
        e.set();
        SOCKET_ERROR
    })
}

/// The result of an `int` function that has no value to give: 0.
pub fn done(r: R<()>) -> i32 {
    int(r.map(|()| 0))
}

/// A `BOOL` result: FALSE with the error set.
pub fn boolean(r: R<()>) -> i32 {
    r.map_or_else(
        |e| {
            e.set();
            0
        },
        |()| 1,
    )
}

/// The return value of a resolver call: no error, or the error, also set
/// (Learn).
pub fn resolver_result(r: R<()>) -> WsaError {
    r.map_or_else(
        |e| {
            e.set();
            e
        },
        |()| WsaError::NONE,
    )
}

/// A pointer result: NULL with the error set.
pub fn pointer<T>(r: R<GuestPtr<T>>) -> GuestPtr<T> {
    r.unwrap_or_else(|e| {
        e.set();
        GuestPtr::null()
    })
}
