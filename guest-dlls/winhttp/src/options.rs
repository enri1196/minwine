//! `WinHttpAddRequestHeaders`, `WinHttpSetOption`, `WinHttpCheckPlatform`
//! and the two proxy queries (M11, D835), which a target program and God of
//! War target program import. Each works on the handles and host objects of
//! lib.rs; nothing here talks to the network.

use http_host::headers::add_lines;
use http_host::host::HostObject;
use http_host::text::{copy, utf8};
use nt_types::http::{self as nh, Timeouts};

use crate::handle::{Context, HInternet};
use crate::object::{HANDLES, Object, RequestKey, SETTINGS};
use crate::ptr::{self, GuestPtr, GuestSlice, IeProxyConfig, ProxyInfo};
use crate::{
    ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, ERROR_WINHTTP_INCORRECT_HANDLE_TYPE, code,
    succeeded,
};

/// `ERROR_WINHTTP_INVALID_OPTION`.
const ERROR_WINHTTP_INVALID_OPTION: u32 = nh::error::INVALID_OPTION;

/// `BOOL WinHttpAddRequestHeaders(HINTERNET hRequest, LPCWSTR
/// lpszHeaders, DWORD dwHeadersLength, DWORD dwModifiers)` (D835 item 4):
/// the headers go with every later send of the request, before that
/// send's own.
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpAddRequestHeaders(h: HInternet, headers: GuestPtr<u16>, len: u32, modifiers: u32) -> u32 {
    succeeded(add_request_headers(h, headers, len, modifiers))
}

fn add_request_headers(h: HInternet, headers: GuestPtr<u16>, len: u32, modifiers: u32) -> Result<(), u32> {
    let request = {
        let mut handles = HANDLES.lock();
        let (_, request) = handles.request(h)?;
        request.idle()?;
        RequestKey { handle: h, id: request.id }
    };
    if headers.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let text = utf8(if len == u32::MAX { ptr::wide_str(headers) } else { GuestSlice::new(headers, len as usize) })?;
    // The headers there are and the new ones in one step: another thread may
    // be adding some too.
    let mut handles = HANDLES.lock();
    let (_, request) = handles.again(request)?;
    request.idle()?;
    let mut added = copy(&request.added)?;
    add_lines(&mut added, &text, modifiers & 0xFFFF_0000)?;
    request.added = added;
    Ok(())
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

/// What kind of handle an option is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Session,
    Connect,
    Request,
}

/// The buffer of an option.
#[derive(Clone, Copy, Debug)]
struct Value(GuestSlice<u8>);

impl Value {
    fn is_null(self) -> bool {
        self.0.is_null()
    }

    /// The `T` in it.
    fn read<T: ptr::Pod>(self) -> Result<T, u32> {
        if self.is_null() {
            return Err(ERROR_INVALID_PARAMETER);
        }
        if self.0.len() < size_of::<T>() {
            return Err(ERROR_INSUFFICIENT_BUFFER);
        }
        Ok(self.0.ptr().cast::<T>().read())
    }

    fn dword(self) -> Result<u32, u32> {
        self.read()
    }
}

/// A timeout the program gives, in the host's terms: 0 and -1 are none, other
/// negatives `ERROR_INVALID_PARAMETER`.
pub(crate) fn milliseconds(ms: i32) -> Result<u32, u32> {
    match ms {
        -1 => Ok(0),
        ms => u32::try_from(ms).map_err(|_| ERROR_INVALID_PARAMETER),
    }
}

/// Change the timeouts of `h`, a session or a request, on the host and here.
pub(crate) fn change_timeouts(h: HInternet, change: impl FnOnce(&mut Timeouts) -> Result<(), u32>) -> Result<(), u32> {
    let _changing = SETTINGS.write();
    let (object, mut timeouts) = {
        let mut handles = HANDLES.lock();
        let (object, settings) = handles.open(h)?.settings()?;
        (object, settings.timeouts)
    };
    change(&mut timeouts)?;
    object.set_timeouts(timeouts).map_err(code)?;
    let mut handles = HANDLES.lock();
    if let Some(Ok((same, settings))) = handles.any(h).map(|inet| inet.settings())
        && same == object
    {
        settings.timeouts = timeouts;
    }
    Ok(())
}

/// A request's or a session's redirect policy: a request's goes to the
/// host now, a session's to the requests opened after (D835 item 2).
fn change_redirects(h: HInternet, policy: u32) -> Result<(), u32> {
    let _changing = SETTINGS.write();
    let object = HANDLES.lock().open(h)?.settings()?.0;
    if let HostObject::Request(request) = object {
        request.set_redirects(policy).map_err(code)?;
    }
    let mut handles = HANDLES.lock();
    let (same, settings) = handles.open(h)?.settings()?;
    if same == object {
        settings.redirects = policy;
    }
    Ok(())
}

/// `BOOL WinHttpSetOption(HINTERNET hInternet, DWORD dwOption, LPVOID
/// lpBuffer, DWORD dwBufferLength)` (D835 item 9).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpSetOption(h: HInternet, option: u32, buf: GuestPtr<u8>, len: u32) -> u32 {
    succeeded(set_option(h, option, Value(GuestSlice::new(buf, len as usize))))
}

fn set_option(h: HInternet, option: u32, value: Value) -> Result<(), u32> {
    if h.is_null() {
        // No option minwine knows is global.
        return Err(ERROR_WINHTTP_INCORRECT_HANDLE_TYPE);
    }
    let kind = match HANDLES.lock().open(h)?.object {
        Object::Session(_) => Kind::Session,
        Object::Connect(_) => Kind::Connect,
        Object::Request(_) => Kind::Request,
    };
    let only = |k: Kind| if kind == k { Ok(()) } else { Err(ERROR_WINHTTP_INCORRECT_HANDLE_TYPE) };
    let not_connect = || if kind == Kind::Connect { Err(ERROR_WINHTTP_INCORRECT_HANDLE_TYPE) } else { Ok(()) };
    match option {
        RESOLVE_TIMEOUT | CONNECT_TIMEOUT | SEND_TIMEOUT | RECEIVE_TIMEOUT | RECEIVE_RESPONSE_TIMEOUT => {
            let ms = value.dword()? as i32;
            change_timeouts(h, |t| {
                let ms = milliseconds(ms)?;
                match option {
                    RESOLVE_TIMEOUT => t.resolve = ms,
                    CONNECT_TIMEOUT => t.connect = ms,
                    SEND_TIMEOUT => t.send = ms,
                    _ => t.receive = ms,
                }
                Ok(())
            })
        }
        CONTEXT_VALUE => {
            let context = value.read::<Context>()?;
            HANDLES.lock().open(h)?.common.callback.context = context;
            Ok(())
        }
        REDIRECT_POLICY => {
            not_connect()?;
            let policy = match value.dword()? {
                0 => nh::redirect::NEVER,
                1 => nh::redirect::NOT_TO_HTTP,
                2 => nh::redirect::ALWAYS,
                _ => return Err(ERROR_INVALID_PARAMETER),
            };
            change_redirects(h, policy)
        }
        DISABLE_FEATURE => {
            only(Kind::Request)?;
            let v = value.dword()?;
            if v & !DISABLE_KNOWN != 0 {
                return Err(ERROR_INVALID_PARAMETER);
            }
            if v & DISABLE_REDIRECTS != 0 {
                return change_redirects(h, nh::redirect::NEVER);
            }
            // Cookies, authentication and keep-alive: minwine keeps no
            // cookies, answers no challenge and opens a connection per
            // request, so they are off already.
            Ok(())
        }
        SECURE_PROTOCOLS => {
            only(Kind::Session)?;
            let v = value.dword()?;
            // rustls speaks TLS 1.2 and 1.3; a set without either cannot be met.
            if v & (TLS1_2 | TLS1_3) == 0 { Err(ERROR_NOT_SUPPORTED) } else { Ok(()) }
        }
        MAX_CONNS_PER_SERVER | MAX_CONNS_PER_1_0_SERVER => {
            only(Kind::Session)?;
            // Each request has its own connection: no pool to bound.
            if value.dword()? == 0 { Err(ERROR_INVALID_PARAMETER) } else { Ok(()) }
        }
        DECOMPRESSION | ENABLE_HTTP_PROTOCOL => {
            not_connect()?;
            // Asked for, not required: minwine sends no Accept-Encoding
            // (so a server sends the body as is) and speaks HTTP/1.1, which
            // a server without HTTP/2 answers on Windows too.
            value.dword().map(|_| ())
        }
        CLIENT_CERT_CONTEXT => {
            only(Kind::Request)?;
            // WINHTTP_NO_CLIENT_CERT_CONTEXT: none, what minwine sends.
            if value.is_null() { Ok(()) } else { Err(ERROR_WINHTTP_INVALID_OPTION) }
        }
        SECURITY_FLAGS => {
            only(Kind::Request)?;
            // The certificate is always checked: no SECURITY_FLAG_IGNORE_*.
            if value.dword()? == 0 { Ok(()) } else { Err(ERROR_WINHTTP_INVALID_OPTION) }
        }
        _ => Err(ERROR_WINHTTP_INVALID_OPTION),
    }
}

/// `BOOL WinHttpSetCredentials(HINTERNET hRequest, DWORD AuthTargets, DWORD
/// AuthScheme, LPCWSTR pwszUserName, LPCWSTR pwszPassword, LPVOID pAuthParams)`
/// (D1640): minwine answers no challenge of a server or a proxy, so there is no
/// scheme that it can take a name and a password for: `ERROR_NOT_SUPPORTED`, once
/// the arguments are right. The program sees the failure here, and the 401 or 407
/// if it sends the request all the same.
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpSetCredentials(
    h: HInternet,
    target: u32,
    scheme: u32,
    user: GuestPtr<u16>,
    _password: GuestPtr<u16>,
    parameters: GuestPtr<u8>,
) -> u32 {
    /// `WINHTTP_AUTH_TARGET_PROXY`; the server is 0.
    const TARGET_PROXY: u32 = 1;
    /// `WINHTTP_AUTH_SCHEME_BASIC`, `_NTLM`, `_PASSPORT`, `_DIGEST`, `_NEGOTIATE`.
    const SCHEMES: u32 = 0x1F;
    let set = || {
        HANDLES.lock().request(h)?.1.idle()?;
        let is_scheme = scheme.count_ones() == 1 && scheme & !SCHEMES == 0;
        if target > TARGET_PROXY || !is_scheme || user.is_null() || !parameters.is_null() {
            return Err(ERROR_INVALID_PARAMETER);
        }
        Err(ERROR_NOT_SUPPORTED)
    };
    succeeded(set())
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
/// directly. Both strings are NULL, so there is nothing for `GlobalFree`.
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpGetDefaultProxyConfiguration(info: GuestPtr<ProxyInfo>) -> u32 {
    if info.is_null() {
        return succeeded(Err(ERROR_INVALID_PARAMETER));
    }
    info.write(ProxyInfo { access_type: ACCESS_TYPE_NO_PROXY, proxy: GuestPtr::null(), bypass: GuestPtr::null() });
    1
}

/// `BOOL WinHttpGetIEProxyConfigForCurrentUser(
/// WINHTTP_CURRENT_USER_IE_PROXY_CONFIG *pProxyConfig)` (D835 item 10): no
/// auto-detection and no strings, which is direct.
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpGetIEProxyConfigForCurrentUser(config: GuestPtr<IeProxyConfig>) -> u32 {
    if config.is_null() {
        return succeeded(Err(ERROR_INVALID_PARAMETER));
    }
    config.write(IeProxyConfig {
        auto_detect: 0,
        auto_config_url: GuestPtr::null(),
        proxy: GuestPtr::null(),
        bypass: GuestPtr::null(),
    });
    1
}
