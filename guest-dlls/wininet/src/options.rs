//! `InternetSetOptionA/W` and `InternetQueryOptionA` (M11, D835 item 9):
//! the options of the handles that minwine can honour. Every
//! other option is `ERROR_INTERNET_INVALID_OPTION`, so a program sees what
//! did not take.

use guest_common::sync::SpinLock;
use nt_types::http::{Timeouts, error as he};

use crate::handle::{Context, HInternet};
use crate::imports::RwLock;
use crate::object::{HANDLES, Object};
use crate::ptr::{GuestPtr, GuestSlice, Pod, VersionInfo};
use crate::text::{Char, Output};
use crate::{ERROR_INCORRECT_HANDLE_TYPE, ERROR_INVALID_PARAMETER, code, succeeded};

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

/// The options a NULL handle sets (D835 item 9): the timeouts new
/// sessions start with, and the connection limits.
pub(crate) struct Global {
    pub timeouts: Timeouts,
    max_conns: u32,
    max_conns_1_0: u32,
}

pub(crate) static GLOBAL: SpinLock<Global> =
    SpinLock::new(Global { timeouts: Timeouts::DEFAULT, max_conns: 6, max_conns_1_0: 4 });

/// Held to change a handle's timeouts, on the host and here: the two sides
/// stay the same whatever other threads change.
static CHANGING_TIMEOUTS: RwLock<()> = RwLock::new(());

fn is_timeout(option: u32) -> bool {
    matches!(option, CONNECT_TIMEOUT | SEND_TIMEOUT | RECEIVE_TIMEOUT | DATA_SEND_TIMEOUT | DATA_RECEIVE_TIMEOUT)
}

/// The buffer of an option.
#[derive(Clone, Copy, Debug)]
struct Value<C>(GuestPtr<C>, u32);

impl<C: Char> Value<C> {
    /// The `T` in it, whose size is the buffer's length in bytes:
    /// `ERROR_INTERNET_BAD_OPTION_LENGTH` when the buffer is shorter.
    fn read<T: Pod>(self) -> Result<T, u32> {
        if self.0.is_null() {
            return Err(ERROR_INVALID_PARAMETER);
        }
        if (self.1 as usize) < size_of::<T>() {
            return Err(he::BAD_OPTION_LENGTH);
        }
        Ok(self.0.cast().read())
    }

    fn dword(self) -> Result<u32, u32> {
        self.read()
    }

    /// The string in it, whose length is the buffer's in characters: it may end
    /// before, with a NUL, and nothing past it is read.
    fn string(self) -> Result<GuestSlice<C>, u32> {
        if self.0.is_null() {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let all = GuestSlice::new(self.0, self.1 as usize);
        let len = all.iter().position(|c| c.code() == 0).unwrap_or(all.len());
        Ok(GuestSlice::new(self.0, len))
    }
}

/// Set the timeout `option` in `t`: -1 and 0 are none (chosen).
fn set_timeout(t: &mut Timeouts, option: u32, v: u32) {
    let ms = if v == u32::MAX { 0 } else { v };
    match option {
        CONNECT_TIMEOUT => t.connect = ms,
        SEND_TIMEOUT | DATA_SEND_TIMEOUT => t.send = ms,
        _ => t.receive = ms,
    }
}

/// Set a timeout of `h`: a session's for the requests opened after, a
/// request's own; for both the host's too, and if that refuses, nothing.
fn change_timeout(h: HInternet, option: u32, v: u32) -> Result<(), u32> {
    let _changing = CHANGING_TIMEOUTS.write();
    let (key, mut timeouts, on_host) = {
        let mut handles = HANDLES.lock();
        let inet = handles.any(h)?;
        (inet.common.key, inet.common.timeouts, inet.on_host())
    };
    set_timeout(&mut timeouts, option, v);
    if let Some(object) = on_host {
        object.set_timeouts(timeouts).map_err(code)?;
    }
    HANDLES.lock().again(key)?.common.timeouts = timeouts;
    Ok(())
}

fn timeout_of(t: Timeouts, option: u32) -> u32 {
    let ms = match option {
        CONNECT_TIMEOUT => t.connect,
        SEND_TIMEOUT | DATA_SEND_TIMEOUT => t.send,
        _ => t.receive,
    };
    if ms == 0 { u32::MAX } else { ms }
}

/// `BOOL InternetSetOptionW(HINTERNET hInternet, DWORD dwOption, LPVOID
/// lpBuffer, DWORD dwBufferLength)` (D835 item 9).
#[unsafe(no_mangle)]
pub extern "system" fn InternetSetOptionW(h: HInternet, option: u32, buf: GuestPtr<u8>, len: u32) -> u32 {
    succeeded(set_option(h, option, Value(buf.cast::<u16>(), len)))
}

/// `InternetSetOptionA`: [`InternetSetOptionW`] with ANSI strings.
#[unsafe(no_mangle)]
pub extern "system" fn InternetSetOptionA(h: HInternet, option: u32, buf: GuestPtr<u8>, len: u32) -> u32 {
    succeeded(set_option(h, option, Value(buf, len)))
}

fn set_option<C: Char>(h: HInternet, option: u32, value: Value<C>) -> Result<(), u32> {
    if h.is_null() {
        return set_global(option, value);
    }
    HANDLES.lock().any(h)?;
    match option {
        o if is_timeout(o) => change_timeout(h, o, value.dword()?),
        CONTEXT_VALUE => {
            let context = value.read::<Context>()?;
            HANDLES.lock().any(h)?.common.context = context;
            Ok(())
        }
        USER_AGENT => {
            HANDLES.lock().session(h)?;
            let agent = C::to_utf8(value.string()?)?;
            // The old one goes once the handles are not locked.
            let _old = core::mem::replace(&mut HANDLES.lock().session(h)?.1.agent, agent);
            Ok(())
        }
        SECURITY_FLAGS => {
            HANDLES.lock().request(h)?;
            let v = value.dword()?;
            // The certificate is always checked (D835 item 9).
            if v & IGNORE_CERT != 0 {
                return Err(he::INVALID_OPTION);
            }
            HANDLES.lock().request(h)?.1.security = v;
            Ok(())
        }
        HTTP_DECODING => {
            // Off is what minwine does; on (decoding gzip and deflate
            // bodies) it cannot.
            if value.dword()? == 0 { Ok(()) } else { Err(he::INVALID_OPTION) }
        }
        // minwine is never offline.
        IGNORE_OFFLINE => Ok(()),
        HANDLE_TYPE | VERSION | CONNECTED_STATE => Err(OPTION_NOT_SETTABLE),
        REFRESH | SETTINGS_CHANGED | END_BROWSER_SESSION | MAX_CONNS_PER_SERVER | MAX_CONNS_PER_1_0_SERVER => {
            Err(ERROR_INCORRECT_HANDLE_TYPE)
        }
        _ => Err(he::INVALID_OPTION),
    }
}

/// An option of the process: of the NULL handle.
fn set_global<C: Char>(option: u32, value: Value<C>) -> Result<(), u32> {
    match option {
        // Notifications to read the settings again: minwine has none.
        REFRESH | SETTINGS_CHANGED | END_BROWSER_SESSION => Ok(()),
        MAX_CONNS_PER_SERVER | MAX_CONNS_PER_1_0_SERVER => {
            let v = value.dword()?;
            if v == 0 {
                return Err(ERROR_INVALID_PARAMETER);
            }
            let mut global = GLOBAL.lock();
            if option == MAX_CONNS_PER_SERVER {
                global.max_conns = v;
            } else {
                global.max_conns_1_0 = v;
            }
            Ok(())
        }
        o if is_timeout(o) => {
            let v = value.dword()?;
            set_timeout(&mut GLOBAL.lock().timeouts, o, v);
            Ok(())
        }
        HANDLE_TYPE | VERSION | CONNECTED_STATE => Err(OPTION_NOT_SETTABLE),
        CONTEXT_VALUE | USER_AGENT | SECURITY_FLAGS | HTTP_DECODING | IGNORE_OFFLINE => {
            Err(ERROR_INCORRECT_HANDLE_TYPE)
        }
        _ => Err(he::INVALID_OPTION),
    }
}

/// `BOOL InternetQueryOptionA(HINTERNET hInternet, DWORD dwOption, LPVOID
/// lpBuffer, LPDWORD lpdwBufferLength)` (D835 item 9).
#[unsafe(no_mangle)]
pub extern "system" fn InternetQueryOptionA(
    h: HInternet,
    option: u32,
    buffer: GuestPtr<u8>,
    size: GuestPtr<u32>,
) -> u32 {
    succeeded(query_option::<u8>(h, option, Output { buffer, size }))
}

/// `INTERNET_VERSION_INFO`'s, 1.2.
const INTERNET_VERSION: VersionInfo = VersionInfo { major: 1, minor: 2 };

fn query_option<C: Char>(h: HInternet, option: u32, out: Output) -> Result<(), u32> {
    if out.size.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    if option == VERSION {
        return out.value(INTERNET_VERSION);
    }
    if h.is_null() {
        return query_global(option, out);
    }
    let (context, timeouts, handle_type, security) = {
        let mut handles = HANDLES.lock();
        let inet = handles.any(h)?;
        let (handle_type, security) = match &inet.object {
            Object::Session(_) => (HANDLE_TYPE_INTERNET, None),
            Object::Connect(_) => (HANDLE_TYPE_CONNECT_HTTP, None),
            Object::Request(r) => {
                (HANDLE_TYPE_HTTP_REQUEST, Some(r.security | if r.secure { SECURITY_FLAG_SECURE } else { 0 }))
            }
        };
        (inet.common.context, inet.common.timeouts, handle_type, security)
    };
    match option {
        HANDLE_TYPE => out.value(handle_type),
        CONTEXT_VALUE => out.value(context),
        o if is_timeout(o) => out.value(timeout_of(timeouts, o)),
        USER_AGENT => {
            let agent = HANDLES.lock().agent_of(h)?;
            out.text::<C>(&agent)
        }
        SECURITY_FLAGS => out.value(security.ok_or(ERROR_INCORRECT_HANDLE_TYPE)?),
        _ => Err(he::INVALID_OPTION),
    }
}

/// An option of the process: of the NULL handle.
fn query_global(option: u32, out: Output) -> Result<(), u32> {
    let (timeouts, max_conns, max_conns_1_0) = {
        let global = GLOBAL.lock();
        (global.timeouts, global.max_conns, global.max_conns_1_0)
    };
    match option {
        CONNECTED_STATE => out.value(STATE_CONNECTED),
        MAX_CONNS_PER_SERVER => out.value(max_conns),
        MAX_CONNS_PER_1_0_SERVER => out.value(max_conns_1_0),
        o if is_timeout(o) => out.value(timeout_of(timeouts, o)),
        HANDLE_TYPE | CONTEXT_VALUE | USER_AGENT | SECURITY_FLAGS => Err(ERROR_INCORRECT_HANDLE_TYPE),
        _ => Err(he::INVALID_OPTION),
    }
}
