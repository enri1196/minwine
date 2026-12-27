//! winhttp's private call (M9 Task 46, D750, D751):
//! `MinwineHttp(Handle, Operation, Input, InputLength, Output,
//! OutputLength, ReturnLength)`, syscall 158, broker class.
//!
//! winhttp.dll keeps the `HINTERNET` handles, checks every Windows value
//! and runs the status callbacks; the NT layer's `http` module keeps one
//! host object per session and per request and runs the requests over
//! `crates/http` (hyper and rustls on the reactor). The values here are
//! minwine's own; no Windows layout crosses.
//!
//! - `Handle` is a host object id ([`op::OPEN_SESSION`] and
//!   [`op::OPEN_REQUEST`] return them), or 0 where an operation names none.
//!   It is not an NT handle (D750 item 2).
//! - `Input` holds `InputLength` bytes, `Output` receives at most
//!   `OutputLength` bytes, both at most [`MAX_TRANSFER`]; `ReturnLength`,
//!   optional, receives a `ULONG` the operation names.
//! - An operation that ran answers `STATUS_SUCCESS` and starts its output
//!   with an [`Outcome`] (the operations that return an id or headers say
//!   otherwise). NT statuses mean the call itself was wrong.
//! - A request's `SEND`, `RECEIVE`, `AVAILABLE` and `READ` run as futures
//!   on the process's reactor (D751). For a synchronous request the call
//!   waits for the operation's completion and answers it. For an
//!   asynchronous one ([`request_flags::ASYNC`]) the call answers at once
//!   (error 0: accepted) and the completion goes to the process's queue,
//!   signalled through the event given to [`op::QUEUE`] and read with
//!   [`op::DRAIN`]. An asynchronous `AVAILABLE` or `READ` whose output can
//!   hold an [`Outcome`] and a [`Completion`] is polled once at the call
//!   (D1025): when it is ready then, the call answers the completion as
//!   `DRAIN` would (its outcome, the record with a non-zero operation, its
//!   data) and nothing is queued; otherwise it answers the outcome alone.
//!
//! Strings are UTF-8 without NULs, their lengths in the records. All
//! integers are little-endian.

use crate::abi::Plain;

/// The most bytes an operation's input or output carries.
pub const MAX_TRANSFER: u32 = 1 << 20;

/// The operations.
pub mod op {
    /// Handle 0. Input [`super::SessionHeader`] then the agent, proxy and
    /// bypass strings. Output `u64` session id.
    pub const OPEN_SESSION: u32 = 1;
    /// Handle a session. Input one DER certificate: a root the session's
    /// TLS trusts besides the host's bundle (D750 item 7).
    pub const ADD_ROOT: u32 = 2;
    /// Handle a session or a request. Input [`super::Timeouts`].
    pub const SET_TIMEOUTS: u32 = 3;
    /// Handle a session. Input [`super::RequestHeader`] then the host,
    /// verb, object name, referrer and accept strings. Output `u64`
    /// request id.
    pub const OPEN_REQUEST: u32 = 4;
    /// Handle a request. Input [`super::SendHeader`], the extra headers,
    /// then the body. Output [`super::Outcome`] (`value` the body bytes
    /// written). Completes when the request is sent.
    pub const SEND: u32 = 5;
    /// Handle a request. Output [`super::Outcome`] (`redirects` the
    /// redirects followed), then [`HEADERS`]' answer after its own
    /// outcome. Completes with the final response's headers.
    pub const RECEIVE: u32 = 6;
    /// Handle a request. Output [`super::HeadersHeader`] then its blocks.
    /// `ReturnLength` gets the size of the whole answer;
    /// `STATUS_BUFFER_TOO_SMALL` when the output is shorter.
    pub const HEADERS: u32 = 7;
    /// Handle a request. Output [`super::Outcome`] (`value` the bytes
    /// available, 0 at the end). Completes when bytes are buffered. An
    /// asynchronous one may complete in the call (D1025, the module's
    /// notes).
    pub const AVAILABLE: u32 = 8;
    /// Handle a request. Input `u32` most bytes. Output [`super::Outcome`]
    /// (`value` the count) then the bytes. Completes when bytes are
    /// buffered. An asynchronous one may complete in the call (D1025, the
    /// module's notes); its bytes then follow the [`super::Completion`],
    /// or it is queued when they do not fit the output.
    pub const READ: u32 = 9;
    /// Handle a request. Ends the operation in progress with
    /// `ERROR_WINHTTP_OPERATION_CANCELLED`, its completion.
    pub const CANCEL: u32 = 10;
    /// Handle a session or a request: forgotten; a request's future is
    /// dropped (its connection closes), a completion still queued for it
    /// is discarded, and a synchronous call waiting on it ends with
    /// `ERROR_WINHTTP_OPERATION_CANCELLED` (D751 item 5).
    pub const CLOSE: u32 = 11;
    /// Handle 0. Input the `u64` NT handle of an auto-reset event: the
    /// process's completion queue sets it when a completion arrives (D751
    /// item 2). Once per process; a second call replaces the event.
    pub const QUEUE: u32 = 12;
    /// Handle 0. Output [`super::Outcome`] (the operation's), a
    /// [`super::Completion`], then the operation's data (a `RECEIVE`'s
    /// headers answer, a `READ`'s bytes): the oldest completion of the
    /// queue. An empty queue answers a completion with operation 0. A
    /// completion that does not fit stays queued: `STATUS_BUFFER_TOO_SMALL`
    /// with the size in `ReturnLength`.
    pub const DRAIN: u32 = 13;
    /// Handle a request. Input `u32`, a [`super::redirect`] policy: which
    /// redirects the request's next receive follows (D835).
    pub const SET_REDIRECTS: u32 = 14;
    /// Handle a request sent with [`super::SendHeader::total`] past its
    /// body: input the next body bytes (`WinHttpWriteData`, D962). Output
    /// [`super::Outcome`] (`value` the bytes written). Completes when the
    /// host took the bytes for the connection.
    pub const WRITE: u32 = 15;
}

/// [`op::SET_REDIRECTS`]' policies (D835).
pub mod redirect {
    /// None: a redirect response is the final response
    /// (`INTERNET_FLAG_NO_AUTO_REDIRECT`, `WINHTTP_OPTION_REDIRECT_POLICY_NEVER`).
    pub const NEVER: u32 = 0;
    /// Every one but HTTPS to HTTP, the default (D750 item 5).
    pub const NOT_TO_HTTP: u32 = 1;
    /// Every one (`INTERNET_FLAG_IGNORE_REDIRECT_TO_HTTP`,
    /// `WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS`).
    pub const ALWAYS: u32 = 2;
}

/// [`SessionHeader::proxy`]: how a session's requests find a proxy.
pub mod proxy {
    /// Direct (`WINHTTP_ACCESS_TYPE_NO_PROXY`).
    pub const DIRECT: u32 = 0;
    /// The host's `http_proxy`, `https_proxy` and `no_proxy`
    /// (`DEFAULT_PROXY` and `AUTOMATIC_PROXY`, D750 item 8).
    pub const ENVIRONMENT: u32 = 1;
    /// The session's proxy list and bypass list (`NAMED_PROXY`).
    pub const NAMED: u32 = 2;
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// Milliseconds, 0 for none (D750 item 6).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Timeouts {
        pub resolve: u32 = 0,
        pub connect: u32 = 4,
        pub send: u32 = 8,
        pub receive: u32 = 12,
    }
}

impl Timeouts {
    /// WinHTTP's defaults (Learn): resolve none, connect 60 s, send and
    /// receive 30 s.
    pub const DEFAULT: Timeouts = Timeouts { resolve: 0, connect: 60_000, send: 30_000, receive: 30_000 };
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// [`op::OPEN_SESSION`]'s input, followed by `agent_len` bytes of user
    /// agent, `proxy_len` of proxy list and `bypass_len` of bypass list.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SessionHeader {
        /// [`proxy`].
        pub proxy: u32 = 0,
        pub agent_len: u32 = 4,
        pub proxy_len: u32 = 8,
        pub bypass_len: u32 = 12,
        pub timeouts: Timeouts = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 40, no_padding, plain)]
    /// [`op::OPEN_REQUEST`]'s input, followed by the strings in field
    /// order: host, verb, object name, referrer, accept types (joined).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RequestHeader {
        /// [`request_flags`].
        pub flags: u32 = 0,
        /// The port; never 0 (the guest resolves the default).
        pub port: u32 = 4,
        /// 10 for HTTP/1.0, 11 for HTTP/1.1.
        pub version: u32 = 8,
        pub host_len: u32 = 12,
        pub verb_len: u32 = 16,
        pub object_len: u32 = 20,
        pub referrer_len: u32 = 24,
        pub accept_len: u32 = 28,
        /// The guest's own value, given back with each completion (D751).
        pub tag: u64 = 32,
    }
}

/// [`RequestHeader::flags`].
pub mod request_flags {
    /// HTTPS (`WINHTTP_FLAG_SECURE`).
    pub const SECURE: u32 = 1;
    /// `WINHTTP_FLAG_ESCAPE_PERCENT`.
    pub const ESCAPE_PERCENT: u32 = 2;
    /// `WINHTTP_FLAG_ESCAPE_DISABLE`.
    pub const ESCAPE_DISABLE: u32 = 4;
    /// `WINHTTP_FLAG_ESCAPE_DISABLE_QUERY`.
    pub const ESCAPE_DISABLE_QUERY: u32 = 8;
    /// The session is asynchronous (`WINHTTP_FLAG_ASYNC`): completions go
    /// to the process's queue (D751).
    pub const ASYNC: u32 = 0x10;
    /// A wininet request (D1417): it can be sent again before its response was
    /// read, and takes timeouts while an operation runs.
    pub const WININET: u32 = 0x20;
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// [`op::SEND`]'s input: `headers_len` bytes of extra headers (CRLF
    /// separated lines), then the body (the rest of the input).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SendHeader {
        pub headers_len: u32 = 0,
        /// The `Content-Length` the program declared: the body's own length,
        /// or more, the rest given by [`op::WRITE`] (D962).
        pub total: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// How an operation that ran ended.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Outcome {
        /// A WinHTTP (`ERROR_WINHTTP_*`) or Win32 error, 0 for success.
        pub error: u32 = 0,
        /// `WINHTTP_CALLBACK_STATUS_FLAG_*` bits of a TLS failure.
        pub secure: u32 = 4,
        /// A count: bytes written, available or read.
        pub value: u32 = 8,
        /// [`op::RECEIVE`]: redirects followed.
        pub redirects: u32 = 12,
    }
}

impl Outcome {
    pub const SIZE: usize = <Self as Plain>::SIZE;

    pub fn ok(value: u32) -> Outcome {
        Outcome { value, ..Outcome::default() }
    }

    pub fn error(error: u32) -> Outcome {
        Outcome { error, ..Outcome::default() }
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// [`op::DRAIN`]'s record, after the operation's [`Outcome`].
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Completion {
        /// The request's [`RequestHeader::tag`].
        pub tag: u64 = 0,
        /// The request's host id.
        pub id: u64 = 8,
        /// The [`op`] that completed; 0 when the queue is empty.
        pub operation: u32 = 16,
        /// With an empty queue: wait at most this many milliseconds before
        /// draining again, 0 for until the event is set (D751 item 1).
        pub wait_ms: u32 = 20,
    }
}

impl Completion {
    pub const SIZE: usize = <Self as Plain>::SIZE;
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// [`op::HEADERS`]' answer, followed by `reason_len` bytes of reason
    /// phrase, `response_len` bytes of response headers (`name: value`
    /// lines, each ended by CRLF, without the status line),
    /// `request_len` bytes of the request as sent (its request line and
    /// header lines, each ended by CRLF), and `redirects_len` bytes of the
    /// redirect URLs (each ended by LF).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct HeadersHeader {
        pub status: u32 = 0,
        pub major: u16 = 4,
        pub minor: u16 = 6,
        pub reason_len: u32 = 8,
        pub response_len: u32 = 12,
        pub request_len: u32 = 16,
        pub redirects_len: u32 = 20,
    }
}

/// The WinHTTP and Win32 errors the host gives (Learn, "Error Messages
/// (Winhttp.h)"; D750 item 13).
pub mod error {
    pub const NOT_SUPPORTED: u32 = 50;
    pub const INVALID_PARAMETER: u32 = 87;
    pub const NOT_ENOUGH_MEMORY: u32 = 8;
    pub const TIMEOUT: u32 = 12002;
    pub const INTERNAL_ERROR: u32 = 12004;
    pub const INVALID_URL: u32 = 12005;
    pub const UNRECOGNIZED_SCHEME: u32 = 12006;
    pub const NAME_NOT_RESOLVED: u32 = 12007;
    pub const OPERATION_CANCELLED: u32 = 12017;
    pub const INCORRECT_HANDLE_TYPE: u32 = 12018;
    pub const INCORRECT_HANDLE_STATE: u32 = 12019;
    pub const CANNOT_CONNECT: u32 = 12029;
    pub const CONNECTION_ERROR: u32 = 12030;
    pub const INVALID_OPTION: u32 = 12009;
    pub const BAD_OPTION_LENGTH: u32 = 12010;
    pub const HEADER_NOT_FOUND: u32 = 12150;
    pub const INVALID_HEADER: u32 = 12153;
    pub const INVALID_QUERY_REQUEST: u32 = 12154;
    pub const HEADER_ALREADY_EXISTS: u32 = 12155;
    pub const INVALID_SERVER_RESPONSE: u32 = 12152;
    pub const REDIRECT_FAILED: u32 = 12156;
    pub const SECURE_FAILURE: u32 = 12175;
}

/// `WINHTTP_CALLBACK_STATUS_FLAG_*` (SDK), [`Outcome::secure`]'s bits.
pub mod secure {
    pub const CERT_REV_FAILED: u32 = 0x1;
    pub const INVALID_CERT: u32 = 0x2;
    pub const CERT_REVOKED: u32 = 0x4;
    pub const INVALID_CA: u32 = 0x8;
    pub const CERT_CN_INVALID: u32 = 0x10;
    pub const CERT_DATE_INVALID: u32 = 0x20;
    pub const CERT_WRONG_USAGE: u32 = 0x40;
    pub const SECURITY_CHANNEL_ERROR: u32 = 0x8000_0000;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_round_trip() {
        let s = SessionHeader {
            proxy: proxy::NAMED,
            agent_len: 3,
            proxy_len: 4,
            bypass_len: 5,
            timeouts: Timeouts::DEFAULT,
        };
        let mut b = [0u8; 32];
        s.write_to(&mut b);
        assert_eq!(SessionHeader::read_from(&b), Some(s));
        let o = Outcome { error: error::SECURE_FAILURE, secure: secure::INVALID_CA, value: 7, redirects: 2 };
        let mut b = [0u8; Outcome::SIZE];
        o.write_to(&mut b);
        assert_eq!(Outcome::read_from(&b), Some(o));
        assert_eq!(b[0..4], 12175u32.to_le_bytes());
    }
}
