//! `WinHttpAddRequestHeaders`, `WinHttpSetOption`, `WinHttpCheckPlatform`
//! and the two proxy queries (M11, D835), which a target program and God of
//! War target program import. Each works on the handles and host objects of
//! lib.rs; nothing here talks to the network.

use guest_common::ptr::{self, GuestPtr};
use inet::wininet::add_header;
use nt_types::abi::Plain;
use nt_types::http::{self as nh, op};
use nt_types::{Ptr, SPtr};

use crate::{
    Bytes, ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_PARAMETER, ERROR_NOT_ENOUGH_MEMORY, ERROR_NOT_SUPPORTED,
    ERROR_WINHTTP_INCORRECT_HANDLE_STATE, ERROR_WINHTTP_INCORRECT_HANDLE_TYPE, Kind, bytes, fail, outcome, utf8, with,
    with_any, with_kind,
};

/// `ERROR_WINHTTP_INVALID_OPTION`.
const ERROR_WINHTTP_INVALID_OPTION: u32 = nh::error::INVALID_OPTION;

/// Apply each header line of `text` (CRLF or LF separated; empty lines
/// skipped) to `block` with `modifiers` (`inet::wininet::add_header`,
/// D835 item 4). The first line that fails stops the rest; the lines
/// before it stay.
pub(crate) fn add_lines(block: &mut Bytes, text: &[u8], modifiers: u32) -> Result<(), u32> {
    let text = core::str::from_utf8(text).map_err(|_| nh::error::INVALID_HEADER)?;
    for line in text.split('\n').map(|l| l.trim_end_matches('\r')).filter(|l| !l.trim().is_empty()) {
        let edit = add_header(core::str::from_utf8(block).unwrap_or(""), line, modifiers)?;
        let Some(e) = edit else { continue };
        let mut next = bytes();
        next.try_reserve(block.len() + line.len() + 4).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
        next.extend_from_slice(&block[..e.start]);
        for p in e.parts {
            next.extend_from_slice(p.as_bytes());
        }
        next.extend_from_slice(&block[e.end..]);
        *block = next;
    }
    Ok(())
}

/// `BOOL WinHttpAddRequestHeaders(HINTERNET hRequest, LPCWSTR
/// lpszHeaders, DWORD dwHeadersLength, DWORD dwModifiers)` (D835 item 4):
/// the headers go with every later send of the request, before that
/// send's own.
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpAddRequestHeaders(h: SPtr, headers: Ptr, len: u32, modifiers: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let headers = nt_types::wide(headers);
    let r = (|| {
        let mut block = with_kind(h, Kind::Request, |o| {
            if o.busy {
                return Err(ERROR_WINHTTP_INCORRECT_HANDLE_STATE);
            }
            let mut v = bytes();
            v.try_reserve(o.added.len()).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
            v.extend_from_slice(&o.added);
            Ok(v)
        })??;
        if headers == 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let text = utf8(headers, if len == u32::MAX { None } else { Some(len as usize) })?;
        add_lines(&mut block, &text, modifiers & 0xFFFF_0000)?;
        with(h, |o| o.added = block)?;
        Ok(1)
    })();
    r.unwrap_or_else(fail)
}

// `WINHTTP_OPTION_*` (SDK).
const RESOLVE_TIMEOUT: u32 = 2;
const CONNECT_TIMEOUT: u32 = 3;
const SEND_TIMEOUT: u32 = 5;
const RECEIVE_TIMEOUT: u32 = 6;
const RECEIVE_RESPONSE_TIMEOUT: u32 = 7;
const SECURITY_FLAGS: u32 = 31;
const CONTEXT_VALUE: u32 = 45;
const CLIENT_CERT_CONTEXT: u32 = 47;
const DISABLE_FEATURE: u32 = 63;
const MAX_CONNS_PER_SERVER: u32 = 73;
const MAX_CONNS_PER_1_0_SERVER: u32 = 74;
const SECURE_PROTOCOLS: u32 = 84;
const REDIRECT_POLICY: u32 = 88;
const DECOMPRESSION: u32 = 118;
const ENABLE_HTTP_PROTOCOL: u32 = 133;

/// `WINHTTP_DISABLE_REDIRECTS`; the other `WINHTTP_DISABLE_*` bits
/// (cookies 1, authentication 4, keep-alive 8) name what minwine never does.
const DISABLE_REDIRECTS: u32 = 0x2;
const DISABLE_KNOWN: u32 = 0xF;
/// `WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2`, `_TLS1_3`: what rustls speaks.
const TLS1_2: u32 = 0x800;
const TLS1_3: u32 = 0x2000;

/// A `DWORD` option's value.
fn dword(buf: u64, len: u32) -> Result<u32, u32> {
    if buf == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    if len < 4 {
        return Err(ERROR_INSUFFICIENT_BUFFER);
    }
    Ok(ptr::read_u32(buf))
}

/// Set one of the four timeouts of `h` (a session or a request) on the
/// host; 0 and -1 are none, other negatives `ERROR_INVALID_PARAMETER`, as
/// `WinHttpSetTimeouts`.
fn set_timeout(h: u64, kind: Kind, option: u32, v: u32) -> Result<u32, u32> {
    if kind == Kind::Connect {
        return Err(ERROR_WINHTTP_INCORRECT_HANDLE_TYPE);
    }
    let ms = match v as i32 {
        -1 | 0 => 0,
        v if v < 0 => return Err(ERROR_INVALID_PARAMETER),
        v => v as u32,
    };
    let (host, mut t) = with(h, |o| (o.host, o.timeouts))?;
    match option {
        RESOLVE_TIMEOUT => t.resolve = ms,
        CONNECT_TIMEOUT => t.connect = ms,
        SEND_TIMEOUT => t.send = ms,
        _ => t.receive = ms,
    }
    let mut rec = [0u8; 16];
    t.write_to(&mut rec);
    let r = outcome(host, op::SET_TIMEOUTS, &rec);
    if r.error != 0 {
        return Err(r.error);
    }
    with_any(h, |o| o.timeouts = t);
    Ok(1)
}

/// A request's or a session's redirect policy: a request's goes to the
/// host now, a session's to the requests opened after (D835 item 2).
fn set_redirects(h: u64, kind: Kind, policy: u32) -> Result<u32, u32> {
    if kind == Kind::Request {
        let host = with(h, |o| o.host)?;
        let r = outcome(host, op::SET_REDIRECTS, &policy.to_le_bytes());
        if r.error != 0 {
            return Err(r.error);
        }
    }
    with(h, |o| o.redirects = policy)?;
    Ok(1)
}

/// `BOOL WinHttpSetOption(HINTERNET hInternet, DWORD dwOption, LPVOID
/// lpBuffer, DWORD dwBufferLength)` (D835 item 9).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpSetOption(h: SPtr, option: u32, buf: Ptr, len: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let buf = nt_types::wide(buf);
    set_option(h, option, buf, len).unwrap_or_else(fail)
}

fn set_option(h: u64, option: u32, buf: u64, len: u32) -> Result<u32, u32> {
    if h == 0 {
        // No option minwine knows is global.
        return Err(ERROR_WINHTTP_INCORRECT_HANDLE_TYPE);
    }
    let kind = with(h, |o| o.kind)?;
    let request_only = |k: Kind| if k == Kind::Request { Ok(()) } else { Err(ERROR_WINHTTP_INCORRECT_HANDLE_TYPE) };
    let session_only = |k: Kind| if k == Kind::Session { Ok(()) } else { Err(ERROR_WINHTTP_INCORRECT_HANDLE_TYPE) };
    match option {
        RESOLVE_TIMEOUT | CONNECT_TIMEOUT | SEND_TIMEOUT | RECEIVE_TIMEOUT | RECEIVE_RESPONSE_TIMEOUT => {
            set_timeout(h, kind, option, dword(buf, len)?)
        }
        CONTEXT_VALUE => {
            if buf == 0 {
                return Err(ERROR_INVALID_PARAMETER);
            }
            if (len as usize) < size_of::<Ptr>() {
                return Err(ERROR_INSUFFICIENT_BUFFER);
            }
            let v = ptr::load_ptr(buf);
            with(h, |o| o.cb.context = v)?;
            Ok(1)
        }
        REDIRECT_POLICY => {
            if kind == Kind::Connect {
                return Err(ERROR_WINHTTP_INCORRECT_HANDLE_TYPE);
            }
            let policy = match dword(buf, len)? {
                0 => nh::redirect::NEVER,
                1 => nh::redirect::NOT_TO_HTTP,
                2 => nh::redirect::ALWAYS,
                _ => return Err(ERROR_INVALID_PARAMETER),
            };
            set_redirects(h, kind, policy)
        }
        DISABLE_FEATURE => {
            request_only(kind)?;
            let v = dword(buf, len)?;
            if v & !DISABLE_KNOWN != 0 {
                return Err(ERROR_INVALID_PARAMETER);
            }
            if v & DISABLE_REDIRECTS != 0 {
                return set_redirects(h, kind, nh::redirect::NEVER);
            }
            // Cookies, authentication and keep-alive: minwine keeps no
            // cookies, answers no challenge and opens a connection per
            // request, so they are off already.
            Ok(1)
        }
        SECURE_PROTOCOLS => {
            session_only(kind)?;
            let v = dword(buf, len)?;
            // rustls speaks TLS 1.2 and 1.3; a set without either cannot be met.
            if v & (TLS1_2 | TLS1_3) == 0 { Err(ERROR_NOT_SUPPORTED) } else { Ok(1) }
        }
        MAX_CONNS_PER_SERVER | MAX_CONNS_PER_1_0_SERVER => {
            session_only(kind)?;
            // Each request has its own connection: no pool to bound.
            if dword(buf, len)? == 0 { Err(ERROR_INVALID_PARAMETER) } else { Ok(1) }
        }
        DECOMPRESSION | ENABLE_HTTP_PROTOCOL => {
            if kind == Kind::Connect {
                return Err(ERROR_WINHTTP_INCORRECT_HANDLE_TYPE);
            }
            // Asked for, not required: minwine sends no Accept-Encoding
            // (so a server sends the body as is) and speaks HTTP/1.1, which
            // a server without HTTP/2 answers on Windows too.
            dword(buf, len)?;
            Ok(1)
        }
        CLIENT_CERT_CONTEXT => {
            request_only(kind)?;
            // WINHTTP_NO_CLIENT_CERT_CONTEXT: none, what minwine sends.
            if buf == 0 { Ok(1) } else { Err(ERROR_WINHTTP_INVALID_OPTION) }
        }
        SECURITY_FLAGS => {
            request_only(kind)?;
            // The certificate is always checked: no SECURITY_FLAG_IGNORE_*.
            if dword(buf, len)? == 0 { Ok(1) } else { Err(ERROR_WINHTTP_INVALID_OPTION) }
        }
        _ => Err(ERROR_WINHTTP_INVALID_OPTION),
    }
}

/// `BOOL WinHttpCheckPlatform(void)`: TRUE, WinHTTP is supported (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpCheckPlatform() -> u32 {
    1
}

/// `WINHTTP_ACCESS_TYPE_NO_PROXY`.
const ACCESS_TYPE_NO_PROXY: u32 = 1;

/// `BOOL WinHttpGetDefaultProxyConfiguration(WINHTTP_PROXY_INFO
/// *pProxyInfo)` (D835 item 10): no proxy, minwine reaches the network
/// directly. `WINHTTP_PROXY_INFO` is `{ DWORD dwAccessType; LPWSTR
/// lpszProxy; LPWSTR lpszProxyBypass; }` (24 bytes); both strings NULL,
/// so there is nothing for `GlobalFree`.
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpGetDefaultProxyConfiguration(info: Ptr) -> u32 {
    let info = nt_types::wide(info);
    if info == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let p = GuestPtr::<Ptr>::new(info);
    p.write(nt_types::narrow(u64::from(ACCESS_TYPE_NO_PROXY)));
    p.add(1).write(0);
    p.add(2).write(0);
    1
}

/// `BOOL WinHttpGetIEProxyConfigForCurrentUser(
/// WINHTTP_CURRENT_USER_IE_PROXY_CONFIG *pProxyConfig)` (D835 item 10):
/// `{ BOOL fAutoDetect; LPWSTR lpszAutoConfigUrl; LPWSTR lpszProxy; LPWSTR
/// lpszProxyBypass; }` (32 bytes) with no auto-detection and no strings:
/// direct.
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpGetIEProxyConfigForCurrentUser(config: Ptr) -> u32 {
    let config = nt_types::wide(config);
    if config == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let p = GuestPtr::<Ptr>::new(config);
    for i in 0..4 {
        p.add(i).write(0);
    }
    1
}
