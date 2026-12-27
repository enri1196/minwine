//! Our wininet.dll (M9 Task 46, D737): `InternetCrackUrlA` and
//! `InternetCrackUrlW`, pure parsing over `crates/inet`. Notepad++ imports
//! `InternetCrackUrlW`; SumatraPDF delay-loads wininet and gets NULL for
//! the rest. Nothing here touches the network.
//!
//! The URL is read in place, one unit at a time, through guest memory
//! ([`http_host::url`]); `URL_COMPONENTS` is read whole, each requested component is
//! returned as Learn describes (a pointer into the URL, or a copy into the
//! caller's buffer, `%xx`-decoded with `ICU_DECODE` or `ICU_ESCAPE`), and
//! the structure is written back whole.
//!
//! `InternetGetConnectedState` (M10, D780), which the program's executable and
//! a third-party DLL import, asks the same question as sensapi's
//! `IsNetworkAlive` (D737): window-bridge operation 116 judges the host's
//! network interfaces. Nothing is sent on the network.
//!
//! The HTTP client a target program Part I and a target program import (M11,
//! D835): [`client`] (handles, open, connect, request, send, read, close)
//! over winhttp's host path, `MinwineHttp` and `crates/http`, through the
//! `http-host` crate that the two share (D1352); [`object`]: what a handle
//! names, and the table that finds it; [`handle`], [`ptr`] and [`text`]: the
//! types of what the program passes; [`query`]
//! (`HttpQueryInfo`); [`options`] (`InternetSetOption`,
//! `InternetQueryOption`); `InternetCreateUrlW` and
//! `InternetTimeToSystemTimeW` here, over `inet::wininet`.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod client;
mod handle;
mod imports;
mod object;
mod options;
mod ptr;
mod query;
mod text;

use alloc::vec::Vec;

use http_host::host::Failure;
use http_host::url::{Url, components};
use nt_types::abi::UrlComponents;
use nt_types::http::error as he;
use nt_types::{NtStatus, RawCall, Sysno, window as op};

use handle::HInternet;
use imports::ProcessHeap;
use ptr::{GuestPtr, GuestSlice, SystemTime};
use text::Char;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

guest_common::explicit_allocators_only!();

// Win32 and wininet errors (Learn, wininet.h).
pub(crate) const ERROR_INVALID_HANDLE: u32 = 6;
pub(crate) const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
pub(crate) const ERROR_NOT_SUPPORTED: u32 = 50;
pub(crate) const ERROR_INVALID_PARAMETER: u32 = 87;
pub(crate) const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
pub(crate) const ERROR_INTERNAL_ERROR: u32 = he::INTERNAL_ERROR;
pub(crate) const ERROR_INCORRECT_HANDLE_TYPE: u32 = he::INCORRECT_HANDLE_TYPE;
pub(crate) const ERROR_INCORRECT_HANDLE_STATE: u32 = he::INCORRECT_HANDLE_STATE;

/// `INTERNET_FLAG_SECURE`.
pub(crate) const FLAG_SECURE: u32 = 0x0080_0000;

/// The `BOOL` of a call, its error in the last error.
pub(crate) fn succeeded(r: Result<(), u32>) -> u32 {
    match r {
        Ok(()) => 1,
        Err(e) => {
            ptr::set_last_error(e);
            0
        }
    }
}

/// The handle of a call, or NULL with its error in the last error.
pub(crate) fn opened(r: Result<HInternet, u32>) -> HInternet {
    r.unwrap_or_else(|e| {
        ptr::set_last_error(e);
        HInternet::NULL
    })
}

/// The host's error as wininet's, which has one for each fault of a
/// certificate (D835 item 6).
pub(crate) fn code(failure: Failure) -> u32 {
    inet::wininet::error(failure.error, failure.secure)
}

/// `ICU_DECODE`, `ICU_ESCAPE`.
const ICU_DECODE: u32 = 0x1000_0000;
const ICU_ESCAPE: u32 = 0x8000_0000;

/// `BOOL InternetCrackUrlA(LPCSTR lpszUrl, DWORD dwUrlLength, DWORD
/// dwFlags, LPURL_COMPONENTSA lpUrlComponents)` (D737).
#[unsafe(no_mangle)]
pub extern "system" fn InternetCrackUrlA(
    url: GuestPtr<u8>,
    len: u32,
    flags: u32,
    components: GuestPtr<UrlComponents>,
) -> u32 {
    succeeded(crack(url, len, flags, components))
}

/// `BOOL InternetCrackUrlW(LPCWSTR lpszUrl, DWORD dwUrlLength, DWORD
/// dwFlags, LPURL_COMPONENTSW lpUrlComponents)` (D737).
#[unsafe(no_mangle)]
pub extern "system" fn InternetCrackUrlW(
    url: GuestPtr<u16>,
    len: u32,
    flags: u32,
    components: GuestPtr<UrlComponents>,
) -> u32 {
    succeeded(crack(url, len, flags, components))
}

/// A `len` of 0 is up to the NUL.
fn crack<C: Char>(url: GuestPtr<C>, len: u32, flags: u32, uc: GuestPtr<UrlComponents>) -> Result<(), u32> {
    if url.is_null() || uc.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let wanted = components(uc)?;
    let url = Url(if len == 0 { C::string(url) } else { GuestSlice::new(url, len as usize) });
    url.fill(&inet::crack(&url)?, flags & (ICU_DECODE | ICU_ESCAPE) != 0, wanted, uc)
}

/// `INTERNET_CONNECTION_LAN`, `INTERNET_RAS_INSTALLED` (Learn's names).
const INTERNET_CONNECTION_LAN: u32 = 0x02;
const INTERNET_RAS_INSTALLED: u32 = 0x10;

/// `BOOL InternetGetConnectedState(LPDWORD lpdwFlags, DWORD dwReserved)`
/// (D780): TRUE with `INTERNET_CONNECTION_LAN` when the host has an
/// interface that is up, running and not a loopback (the test
/// `IsNetworkAlive` makes, D737); else FALSE. `INTERNET_RAS_INSTALLED` is
/// set either way: RAS is part of every Windows, and native runs
/// 48553838401 and 48571346960 answered 0x12 online (D786); offline is
/// inferred. Learn names no error. `lpdwFlags` may be NULL (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn InternetGetConnectedState(flags: GuestPtr<u32>, _reserved: u32) -> u32 {
    let mut request = op::WindowCall { args: [op::network::ALIVE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] };
    let mut result = op::WindowResult::default();
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(op::NETWORK), ptr::addr_of(&mut request), ptr::addr_of(&mut result)],
    ));
    let connected = status == NtStatus::SUCCESS && result.error == 0 && result.value != 0;
    if !flags.is_null() {
        let lan = if connected { INTERNET_CONNECTION_LAN } else { 0 };
        flags.write(lan | INTERNET_RAS_INSTALLED);
    }
    u32::from(connected)
}

/// `BOOL InternetTimeToSystemTimeW(LPCWSTR lpszTime, SYSTEMTIME *pst, DWORD
/// dwReserved)` (D835 item 7): an HTTP date (`inet::wininet::parse_time`);
/// FALSE with `ERROR_INVALID_PARAMETER` for NULL or a string that is not
/// one (chosen).
#[unsafe(no_mangle)]
pub extern "system" fn InternetTimeToSystemTimeW(
    time: GuestPtr<u16>,
    system_time: GuestPtr<SystemTime>,
    _reserved: u32,
) -> u32 {
    let parse = || {
        if time.is_null() || system_time.is_null() {
            return None;
        }
        inet::wininet::parse_time(&Url(ptr::wide_str(time)))
    };
    succeeded(parse().map(|t| system_time.write(t.into())).ok_or(ERROR_INVALID_PARAMETER))
}

/// `BOOL InternetCreateUrlW(LPURL_COMPONENTSW lpUrlComponents, DWORD
/// dwFlags, LPWSTR lpszUrl, LPDWORD lpdwUrlLength)` (D835 item 8):
/// `lpdwUrlLength` is the buffer's size in characters; it gets the URL's
/// length without the NUL, or with `ERROR_INSUFFICIENT_BUFFER` the bytes
/// needed (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn InternetCreateUrlW(
    components: GuestPtr<UrlComponents>,
    flags: u32,
    buffer: GuestPtr<u16>,
    len: GuestPtr<u32>,
) -> u32 {
    succeeded(create_url(components, flags, buffer, len))
}

/// A component of `URL_COMPONENTSW`: NULL is none; a length of 0 means up to
/// the NUL (Learn).
fn component_in(at: nt_types::Ptr, len: u32) -> Result<Vec<u16, ProcessHeap>, u32> {
    let at = GuestPtr::<u16>::new(nt_types::wide(at));
    let part = if at.is_null() {
        GuestSlice::new(at, 0)
    } else if len == 0 {
        ptr::wide_str(at)
    } else {
        GuestSlice::new(at, len as usize)
    };
    guest_common::to_vec_in!(part, ProcessHeap::new()).ok_or(ERROR_NOT_ENOUGH_MEMORY)
}

fn create_url(uc: GuestPtr<UrlComponents>, flags: u32, buffer: GuestPtr<u16>, len: GuestPtr<u32>) -> Result<(), u32> {
    if uc.is_null() || len.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let c = components(uc)?;
    let parts = inet::wininet::UrlParts {
        scheme: &component_in(c.scheme, c.scheme_length)?,
        scheme_id: c.n_scheme,
        host: &component_in(c.host_name, c.host_name_length)?,
        port: c.port,
        user: &component_in(c.user_name, c.user_name_length)?,
        password: &component_in(c.password, c.password_length)?,
        path: &component_in(c.url_path, c.url_path_length)?,
        extra: &component_in(c.extra_info, c.extra_info_length)?,
    };
    let mut url: Vec<u16, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    let mut memory = true;
    let mut put = |u| {
        memory &= url.try_reserve(1).is_ok();
        if memory {
            url.push(u);
        }
    };
    let n = inet::wininet::create_url(&parts, flags & ICU_ESCAPE != 0, &mut put)?;
    put(0);
    if !memory {
        return Err(ERROR_NOT_ENOUGH_MEMORY);
    }
    if buffer.is_null() || (len.read() as usize) < url.len() {
        // Learn: the size needed in bytes, the NUL included.
        len.write(size_of_val(&url[..]) as u32);
        return Err(ERROR_INSUFFICIENT_BUFFER);
    }
    GuestSlice::new(buffer, url.len()).copy_from(&url);
    len.write(n as u32);
    Ok(())
}
