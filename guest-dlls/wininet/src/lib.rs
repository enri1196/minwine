//! Our wininet.dll (M9 Task 46, D737): `InternetCrackUrlA` and
//! `InternetCrackUrlW`, pure parsing over `crates/inet`. Notepad++ imports
//! `InternetCrackUrlW`; SumatraPDF delay-loads wininet and gets NULL for
//! the rest. Nothing here touches the network.
//!
//! The URL is read in place, one unit at a time, through guest memory
//! ([`Url`]); `URL_COMPONENTS` is read whole, each requested component is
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
//! over winhttp's host path, `MinwineHttp` and `crates/http`; [`query`]
//! (`HttpQueryInfo`); [`options`] (`InternetSetOption`,
//! `InternetQueryOption`); `InternetCreateUrlW` and
//! `InternetTimeToSystemTimeW` here, over `inet::wininet`.

#![no_std]
#![allow(non_snake_case)]

use nt_types::Ptr;
extern crate alloc;

mod client;
mod imports;
mod options;
mod query;
mod text;

use alloc::vec::Vec;

use guest_common::ptr::{self, GuestPtr};
use imports::ProcessHeap;
use inet::{Part, Text, Unit, Want};
use nt_types::abi::{Plain, UrlComponents};
use nt_types::{NtStatus, RawCall, Sysno, window as op};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

guest_common::explicit_allocators_only!();

pub(crate) type Bytes = Vec<u8, ProcessHeap>;

pub(crate) fn bytes() -> Bytes {
    Vec::new_in(ProcessHeap::new())
}

// Win32 and wininet errors (Learn, wininet.h).
pub(crate) const ERROR_INVALID_HANDLE: u32 = 6;
pub(crate) const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
pub(crate) const ERROR_NOT_SUPPORTED: u32 = 50;
pub(crate) const ERROR_INVALID_PARAMETER: u32 = 87;
pub(crate) const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
pub(crate) const ERROR_INTERNAL_ERROR: u32 = nt_types::http::error::INTERNAL_ERROR;
pub(crate) const ERROR_INCORRECT_HANDLE_TYPE: u32 = nt_types::http::error::INCORRECT_HANDLE_TYPE;
pub(crate) const ERROR_INCORRECT_HANDLE_STATE: u32 = nt_types::http::error::INCORRECT_HANDLE_STATE;

/// Set the last error; FALSE.
pub(crate) fn fail(e: u32) -> u32 {
    ptr::set_last_error(e);
    0
}

/// NULL with the last error set.
pub(crate) fn fail_null(e: u32) -> u64 {
    ptr::set_last_error(e);
    0
}
/// `ICU_DECODE`, `ICU_ESCAPE`.
const ICU_DECODE: u32 = 0x1000_0000;
const ICU_ESCAPE: u32 = 0x8000_0000;

/// A URL in guest memory: `len` units of `U` from `at`.
struct Url<U> {
    at: u64,
    len: usize,
    _unit: core::marker::PhantomData<U>,
}

impl<U: Unit + guest_common::ptr::Pod> Text for Url<U> {
    type U = U;
    fn len(&self) -> usize {
        self.len
    }
    fn at(&self, i: usize) -> U {
        GuestPtr::<U>::new(self.at).add(i).read()
    }
}

/// One component: `(pointer, length)` fields of the structure.
fn component<U: Unit + guest_common::ptr::Pod>(
    url: &Url<U>,
    part: Part,
    decode: bool,
    pointer: &mut nt_types::Ptr,
    length: &mut u32,
) -> bool {
    match inet::want(*pointer == 0, *length) {
        Want::Nothing => true,
        Want::Pointer => {
            *pointer = nt_types::narrow(url.at + (part.start * size_of::<U>()) as u64);
            *length = part.len as u32;
            true
        }
        Want::Copy(cap) => {
            let n = if decode { inet::decode(url, part, |_| {}) } else { part.len };
            if let Err(need) = inet::fit(cap, n) {
                *length = need;
                return false;
            }
            let out = GuestPtr::<U>::new(nt_types::wide(*pointer));
            let mut i = 0;
            if decode {
                inet::decode(url, part, |c| {
                    out.add(i).write(c);
                    i += 1;
                });
            } else {
                for k in 0..part.len {
                    out.add(k).write(url.at(part.start + k));
                }
                i = part.len;
            }
            out.add(i).write(U::from_byte(0));
            *length = i as u32;
            true
        }
    }
}

fn crack<U: Unit + guest_common::ptr::Pod>(url: u64, len: u32, flags: u32, uc: u64, units: fn(u64) -> usize) -> u32 {
    if url == 0 || uc == 0 {
        ptr::set_last_error(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let p = GuestPtr::<UrlComponents>::new(uc);
    let mut c = p.read();
    if c.struct_size as usize != UrlComponents::SIZE {
        ptr::set_last_error(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let text =
        Url::<U> { at: url, len: if len == 0 { units(url) } else { len as usize }, _unit: core::marker::PhantomData };
    let parts = match inet::crack(&text) {
        Ok(parts) => parts,
        Err(e) => {
            ptr::set_last_error(e);
            return 0;
        }
    };
    let decode = flags & (ICU_DECODE | ICU_ESCAPE) != 0;
    let mut ok = component(&text, parts.scheme, false, &mut c.scheme, &mut c.scheme_length);
    ok &= component(&text, parts.host, decode, &mut c.host_name, &mut c.host_name_length);
    ok &= component(&text, parts.user, decode, &mut c.user_name, &mut c.user_name_length);
    ok &= component(&text, parts.password, decode, &mut c.password, &mut c.password_length);
    ok &= component(&text, parts.path, decode, &mut c.url_path, &mut c.url_path_length);
    ok &= component(&text, parts.extra, decode, &mut c.extra_info, &mut c.extra_info_length);
    c.n_scheme = parts.scheme_id;
    c.port = parts.port;
    p.write(c);
    if !ok {
        ptr::set_last_error(ERROR_INSUFFICIENT_BUFFER);
        return 0;
    }
    1
}

/// `BOOL InternetCrackUrlA(LPCSTR lpszUrl, DWORD dwUrlLength, DWORD
/// dwFlags, LPURL_COMPONENTSA lpUrlComponents)` (D737).
#[unsafe(no_mangle)]
pub extern "system" fn InternetCrackUrlA(url: Ptr, len: u32, flags: u32, uc: Ptr) -> u32 {
    let url = nt_types::wide(url);
    let uc = nt_types::wide(uc);
    crack::<u8>(url, len, flags, uc, ptr::strlen)
}

/// `BOOL InternetCrackUrlW(LPCWSTR lpszUrl, DWORD dwUrlLength, DWORD
/// dwFlags, LPURL_COMPONENTSW lpUrlComponents)` (D737).
#[unsafe(no_mangle)]
pub extern "system" fn InternetCrackUrlW(url: Ptr, len: u32, flags: u32, uc: Ptr) -> u32 {
    let url = nt_types::wide(url);
    let uc = nt_types::wide(uc);
    crack::<u16>(url, len, flags, uc, ptr::wcslen)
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
pub extern "system" fn InternetGetConnectedState(flags: Ptr, _reserved: u32) -> u32 {
    let flags = nt_types::wide(flags);
    let mut request = op::WindowCall { args: [op::network::ALIVE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] };
    let mut result = op::WindowResult::default();
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(op::NETWORK), ptr::addr_of(&mut request), ptr::addr_of(&mut result)],
    ));
    let connected = status == NtStatus::SUCCESS && result.error == 0 && result.value != 0;
    if flags != 0 {
        let lan = if connected { INTERNET_CONNECTION_LAN } else { 0 };
        GuestPtr::<u32>::new(flags).write(lan | INTERNET_RAS_INSTALLED);
    }
    u32::from(connected)
}

/// Write `t` as a `SYSTEMTIME` (eight `WORD`s) at `at`.
pub(crate) fn write_systemtime(at: u64, t: inet::wininet::SystemTime) {
    let p = GuestPtr::<u16>::new(at);
    for (i, v) in
        [t.year, t.month, t.day_of_week, t.day, t.hour, t.minute, t.second, t.milliseconds].into_iter().enumerate()
    {
        p.add(i).write(v);
    }
}

/// `BOOL InternetTimeToSystemTimeW(LPCWSTR lpszTime, SYSTEMTIME *pst, DWORD
/// dwReserved)` (D835 item 7): an HTTP date (`inet::wininet::parse_time`);
/// FALSE with `ERROR_INVALID_PARAMETER` for NULL or a string that is not
/// one (chosen).
#[unsafe(no_mangle)]
pub extern "system" fn InternetTimeToSystemTimeW(time: Ptr, st: Ptr, _reserved: u32) -> u32 {
    let time = nt_types::wide(time);
    let st = nt_types::wide(st);
    if time == 0 || st == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let text = Url::<u16> { at: time, len: ptr::wcslen(time), _unit: core::marker::PhantomData };
    match inet::wininet::parse_time(&text) {
        Some(t) => {
            write_systemtime(st, t);
            1
        }
        None => fail(ERROR_INVALID_PARAMETER),
    }
}

/// A component of `URL_COMPONENTSW` for `InternetCreateUrlW`: NULL is
/// none; a length of 0 means up to the NUL (Learn).
fn component_in(p: u64, len: u32) -> Result<Vec<u16, ProcessHeap>, u32> {
    let mut v = Vec::new_in(ProcessHeap::new());
    if p == 0 {
        return Ok(v);
    }
    let n = if len == 0 { ptr::wcslen(p) } else { len as usize };
    v.try_reserve_exact(n).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
    v.extend((0..n).map(|i| GuestPtr::<u16>::new(p).add(i).read()));
    Ok(v)
}

fn create_url(uc: u64, flags: u32, buf: u64, len: u64) -> Result<u32, u32> {
    if uc == 0 || len == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let c = GuestPtr::<UrlComponents>::new(uc).read();
    if c.struct_size as usize != UrlComponents::SIZE {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let scheme = component_in(nt_types::wide(c.scheme), c.scheme_length)?;
    let host = component_in(nt_types::wide(c.host_name), c.host_name_length)?;
    let user = component_in(nt_types::wide(c.user_name), c.user_name_length)?;
    let password = component_in(nt_types::wide(c.password), c.password_length)?;
    let path = component_in(nt_types::wide(c.url_path), c.url_path_length)?;
    let extra = component_in(nt_types::wide(c.extra_info), c.extra_info_length)?;
    let parts = inet::wininet::UrlParts {
        scheme: &scheme,
        scheme_id: c.n_scheme,
        host: &host,
        port: c.port,
        user: &user,
        password: &password,
        path: &path,
        extra: &extra,
    };
    let mut url: Vec<u16, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    let mut oom = false;
    let n = inet::wininet::create_url(&parts, flags & ICU_ESCAPE != 0, |u| {
        if url.try_reserve(1).is_ok() {
            url.push(u);
        } else {
            oom = true;
        }
    })?;
    if oom {
        return Err(ERROR_NOT_ENOUGH_MEMORY);
    }
    if buf == 0 || (ptr::read_u32(len) as usize) <= n {
        // Learn: the size needed in bytes, the NUL included.
        ptr::write_u32(len, ((n + 1) * 2) as u32);
        return Err(ERROR_INSUFFICIENT_BUFFER);
    }
    let out = GuestPtr::<u16>::new(buf);
    for (i, &u) in url.iter().enumerate() {
        out.add(i).write(u);
    }
    out.add(n).write(0);
    ptr::write_u32(len, n as u32);
    Ok(1)
}

/// `BOOL InternetCreateUrlW(LPURL_COMPONENTSW lpUrlComponents, DWORD
/// dwFlags, LPWSTR lpszUrl, LPDWORD lpdwUrlLength)` (D835 item 8):
/// `lpdwUrlLength` is the buffer's size in characters; it gets the URL's
/// length without the NUL, or with `ERROR_INSUFFICIENT_BUFFER` the bytes
/// needed (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn InternetCreateUrlW(uc: Ptr, flags: u32, buf: Ptr, len: Ptr) -> u32 {
    let uc = nt_types::wide(uc);
    let buf = nt_types::wide(buf);
    let len = nt_types::wide(len);
    create_url(uc, flags, buf, len).unwrap_or_else(fail)
}
