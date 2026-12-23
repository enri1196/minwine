//! `InternetSetOptionA/W` and `InternetQueryOptionA` (M11, D835 item 9):
//! the options of the handles in client.rs that minwine can honour. Every
//! other option is `ERROR_INTERNET_INVALID_OPTION`, so a program sees what
//! did not take.

use guest_common::ptr;
use nt_types::Ptr;
use nt_types::http::error as he;

use crate::client::{GLOBAL, Kind, apply_timeouts, copy, session_of, with};
use crate::text::{Cs, arg, put_fixed, put_string};
use crate::{ERROR_INCORRECT_HANDLE_TYPE, ERROR_INVALID_PARAMETER, bytes};

// `INTERNET_OPTION_*` (wininet.h).
const CONNECT_TIMEOUT: u32 = 2;
const SEND_TIMEOUT: u32 = 5;
const RECEIVE_TIMEOUT: u32 = 6;
const DATA_SEND_TIMEOUT: u32 = 7;
const DATA_RECEIVE_TIMEOUT: u32 = 8;
const HANDLE_TYPE: u32 = 9;
const SECURITY_FLAGS: u32 = 31;
const REFRESH: u32 = 37;
const SETTINGS_CHANGED: u32 = 39;
const VERSION: u32 = 40;
const USER_AGENT: u32 = 41;
const END_BROWSER_SESSION: u32 = 42;
const CONTEXT_VALUE: u32 = 45;
const CONNECTED_STATE: u32 = 50;
const HTTP_DECODING: u32 = 65;
const MAX_CONNS_PER_SERVER: u32 = 73;
const MAX_CONNS_PER_1_0_SERVER: u32 = 74;
const IGNORE_OFFLINE: u32 = 77;

/// `ERROR_INTERNET_OPTION_NOT_SETTABLE`.
const OPTION_NOT_SETTABLE: u32 = 12011;
/// `INTERNET_HANDLE_TYPE_INTERNET`, `_CONNECT_HTTP`, `_HTTP_REQUEST`.
const HANDLE_TYPE_INTERNET: u32 = 1;
const HANDLE_TYPE_CONNECT_HTTP: u32 = 4;
const HANDLE_TYPE_HTTP_REQUEST: u32 = 13;
/// `INTERNET_STATE_CONNECTED`.
const STATE_CONNECTED: u32 = 1;
/// `SECURITY_FLAG_SECURE`.
const SECURITY_FLAG_SECURE: u32 = 0x1;
/// `SECURITY_FLAG_IGNORE_UNKNOWN_CA`, `_WRONG_USAGE`, `_CERT_CN_INVALID`,
/// `_CERT_DATE_INVALID`: certificate checks minwine always makes.
const IGNORE_CERT: u32 = 0x100 | 0x200 | 0x1000 | 0x2000;
/// `INTERNET_FLAG_SECURE`.
const FLAG_SECURE: u32 = 0x0080_0000;

fn is_timeout(option: u32) -> bool {
    matches!(option, CONNECT_TIMEOUT | SEND_TIMEOUT | RECEIVE_TIMEOUT | DATA_SEND_TIMEOUT | DATA_RECEIVE_TIMEOUT)
}

/// A `DWORD` option's value: `ERROR_INTERNET_BAD_OPTION_LENGTH` when the
/// buffer is shorter.
fn dword(buf: u64, len: u32) -> Result<u32, u32> {
    if buf == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    if len < 4 {
        return Err(he::BAD_OPTION_LENGTH);
    }
    Ok(ptr::read_u32(buf))
}

/// `t` with a timeout option set: -1 and 0 are none (chosen).
fn with_timeout(mut t: nt_types::http::Timeouts, option: u32, v: u32) -> nt_types::http::Timeouts {
    let ms = if v == u32::MAX { 0 } else { v };
    match option {
        CONNECT_TIMEOUT => t.connect = ms,
        SEND_TIMEOUT | DATA_SEND_TIMEOUT => t.send = ms,
        _ => t.receive = ms,
    }
    t
}

fn timeout_of(t: nt_types::http::Timeouts, option: u32) -> u32 {
    let ms = match option {
        CONNECT_TIMEOUT => t.connect,
        SEND_TIMEOUT | DATA_SEND_TIMEOUT => t.send,
        _ => t.receive,
    };
    if ms == 0 { u32::MAX } else { ms }
}

fn set_option(cs: Cs, h: u64, option: u32, buf: u64, len: u32) -> Result<u32, u32> {
    if h == 0 {
        return match option {
            // Notifications to read the settings again: minwine has none.
            REFRESH | SETTINGS_CHANGED | END_BROWSER_SESSION => Ok(1),
            MAX_CONNS_PER_SERVER | MAX_CONNS_PER_1_0_SERVER => {
                let v = dword(buf, len)?;
                if v == 0 {
                    return Err(ERROR_INVALID_PARAMETER);
                }
                GLOBAL.with(|g| {
                    if option == MAX_CONNS_PER_SERVER {
                        g.max_conns = v;
                    } else {
                        g.max_conns_1_0 = v;
                    }
                });
                Ok(1)
            }
            o if is_timeout(o) => {
                let v = dword(buf, len)?;
                GLOBAL.with(|g| g.timeouts = with_timeout(g.timeouts, o, v));
                Ok(1)
            }
            HANDLE_TYPE | VERSION | CONNECTED_STATE => Err(OPTION_NOT_SETTABLE),
            CONTEXT_VALUE | USER_AGENT | SECURITY_FLAGS | HTTP_DECODING | IGNORE_OFFLINE => {
                Err(ERROR_INCORRECT_HANDLE_TYPE)
            }
            _ => Err(he::INVALID_OPTION),
        };
    }
    let (kind, timeouts) = with(h, |o| (o.kind, o.timeouts))?;
    match option {
        o if is_timeout(o) => {
            let v = dword(buf, len)?;
            apply_timeouts(h, with_timeout(timeouts, o, v))?;
            Ok(1)
        }
        CONTEXT_VALUE => {
            if buf == 0 {
                return Err(ERROR_INVALID_PARAMETER);
            }
            if u64::from(len) < ptr::PTR_BYTES {
                return Err(he::BAD_OPTION_LENGTH);
            }
            let v = ptr::read_ptr(buf);
            with(h, |o| o.context = v)?;
            Ok(1)
        }
        USER_AGENT => {
            if kind != Kind::Session {
                return Err(ERROR_INCORRECT_HANDLE_TYPE);
            }
            if buf == 0 {
                return Err(ERROR_INVALID_PARAMETER);
            }
            // The length is in characters; the string may end before it.
            let n = match cs {
                Cs::W => ptr::wcslen(buf),
                Cs::A => ptr::strlen(buf),
            };
            let agent = arg(buf, Some(n.min(len as usize)), cs)?;
            with(h, |o| o.agent = agent)?;
            Ok(1)
        }
        SECURITY_FLAGS => {
            if kind != Kind::Request {
                return Err(ERROR_INCORRECT_HANDLE_TYPE);
            }
            let v = dword(buf, len)?;
            // The certificate is always checked (D835 item 9).
            if v & IGNORE_CERT != 0 {
                return Err(he::INVALID_OPTION);
            }
            with(h, |o| o.security = v)?;
            Ok(1)
        }
        HTTP_DECODING => {
            // Off is what minwine does; on (decoding gzip and deflate
            // bodies) it cannot.
            if dword(buf, len)? == 0 { Ok(1) } else { Err(he::INVALID_OPTION) }
        }
        // minwine is never offline.
        IGNORE_OFFLINE => Ok(1),
        HANDLE_TYPE | VERSION | CONNECTED_STATE => Err(OPTION_NOT_SETTABLE),
        REFRESH | SETTINGS_CHANGED | END_BROWSER_SESSION | MAX_CONNS_PER_SERVER | MAX_CONNS_PER_1_0_SERVER => {
            Err(ERROR_INCORRECT_HANDLE_TYPE)
        }
        _ => Err(he::INVALID_OPTION),
    }
}

/// `BOOL InternetSetOptionW(HINTERNET hInternet, DWORD dwOption, LPVOID
/// lpBuffer, DWORD dwBufferLength)` (D835 item 9).
#[unsafe(no_mangle)]
pub extern "system" fn InternetSetOptionW(h: Ptr, option: u32, buf: Ptr, len: u32) -> u32 {
    let h = nt_types::wide(h);
    let buf = nt_types::wide(buf);
    set_option(Cs::W, h, option, buf, len).unwrap_or_else(crate::fail)
}

/// `InternetSetOptionA`: [`InternetSetOptionW`] with ANSI strings.
#[unsafe(no_mangle)]
pub extern "system" fn InternetSetOptionA(h: Ptr, option: u32, buf: Ptr, len: u32) -> u32 {
    let h = nt_types::wide(h);
    let buf = nt_types::wide(buf);
    set_option(Cs::A, h, option, buf, len).unwrap_or_else(crate::fail)
}

fn put_dword(v: u32, buf: u64, len: u64) -> Result<u32, u32> {
    put_fixed(4, buf, len, |b| ptr::write_u32(b, v))
}

fn query_option(cs: Cs, h: u64, option: u32, buf: u64, len: u64) -> Result<u32, u32> {
    if len == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    match option {
        // INTERNET_VERSION_INFO { DWORD dwMajorVersion, dwMinorVersion; }: 1.2.
        VERSION => return put_fixed(8, buf, len, |b| ptr::write_u64(b, 1 | (2 << 32))),
        CONNECTED_STATE if h == 0 => return put_dword(STATE_CONNECTED, buf, len),
        MAX_CONNS_PER_SERVER if h == 0 => return put_dword(GLOBAL.with(|g| g.max_conns), buf, len),
        MAX_CONNS_PER_1_0_SERVER if h == 0 => return put_dword(GLOBAL.with(|g| g.max_conns_1_0), buf, len),
        o if h == 0 && is_timeout(o) => return put_dword(timeout_of(GLOBAL.with(|g| g.timeouts), o), buf, len),
        _ if h == 0 => {
            return Err(if matches!(option, HANDLE_TYPE | CONTEXT_VALUE | USER_AGENT | SECURITY_FLAGS) {
                ERROR_INCORRECT_HANDLE_TYPE
            } else {
                he::INVALID_OPTION
            });
        }
        _ => {}
    }
    let (kind, context, timeouts, flags, security) = with(h, |o| (o.kind, o.context, o.timeouts, o.flags, o.security))?;
    match option {
        HANDLE_TYPE => put_dword(
            match kind {
                Kind::Session => HANDLE_TYPE_INTERNET,
                Kind::Connect => HANDLE_TYPE_CONNECT_HTTP,
                Kind::Request => HANDLE_TYPE_HTTP_REQUEST,
            },
            buf,
            len,
        ),
        CONTEXT_VALUE => put_fixed(ptr::PTR_BYTES as u32, buf, len, |b| ptr::write_ptr(b, context)),
        o if is_timeout(o) => put_dword(timeout_of(timeouts, o), buf, len),
        USER_AGENT => {
            let agent = with(session_of(h), |o| copy(&o.agent)).unwrap_or_else(|_| Ok(bytes()))?;
            put_string(&agent, cs, buf, len)
        }
        SECURITY_FLAGS if kind == Kind::Request => {
            let secure = if flags & FLAG_SECURE != 0 { SECURITY_FLAG_SECURE } else { 0 };
            put_dword(security | secure, buf, len)
        }
        SECURITY_FLAGS => Err(ERROR_INCORRECT_HANDLE_TYPE),
        _ => Err(he::INVALID_OPTION),
    }
}

/// `BOOL InternetQueryOptionA(HINTERNET hInternet, DWORD dwOption, LPVOID
/// lpBuffer, LPDWORD lpdwBufferLength)` (D835 item 9).
#[unsafe(no_mangle)]
pub extern "system" fn InternetQueryOptionA(h: Ptr, option: u32, buf: Ptr, len: Ptr) -> u32 {
    let h = nt_types::wide(h);
    let buf = nt_types::wide(buf);
    let len = nt_types::wide(len);
    query_option(Cs::A, h, option, buf, len).unwrap_or_else(crate::fail)
}
