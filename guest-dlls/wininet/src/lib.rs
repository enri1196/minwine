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
//! `InternetGetConnectedState` (M10, D780), which witcher3.exe and
//! REDGalaxy64.dll import, asks the same question as sensapi's
//! `IsNetworkAlive` (D737): window-bridge operation 116 judges the host's
//! network interfaces. Nothing is sent on the network.

#![no_std]
#![allow(non_snake_case)]

use guest_common::ptr::{self, GuestPtr};
use inet::{Part, Text, Unit, Want};
use nt_types::abi::{Plain, UrlComponents};
use nt_types::{NtStatus, RawCall, Sysno, window as op};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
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
    pointer: &mut u64,
    length: &mut u32,
) -> bool {
    match inet::want(*pointer == 0, *length) {
        Want::Nothing => true,
        Want::Pointer => {
            *pointer = url.at + (part.start * size_of::<U>()) as u64;
            *length = part.len as u32;
            true
        }
        Want::Copy(cap) => {
            let n = if decode { inet::decode(url, part, |_| {}) } else { part.len };
            if let Err(need) = inet::fit(cap, n) {
                *length = need;
                return false;
            }
            let out = GuestPtr::<U>::new(*pointer);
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
pub extern "system" fn InternetCrackUrlA(url: u64, len: u32, flags: u32, uc: u64) -> u32 {
    crack::<u8>(url, len, flags, uc, ptr::strlen)
}

/// `BOOL InternetCrackUrlW(LPCWSTR lpszUrl, DWORD dwUrlLength, DWORD
/// dwFlags, LPURL_COMPONENTSW lpUrlComponents)` (D737).
#[unsafe(no_mangle)]
pub extern "system" fn InternetCrackUrlW(url: u64, len: u32, flags: u32, uc: u64) -> u32 {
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
pub extern "system" fn InternetGetConnectedState(flags: u64, _reserved: u32) -> u32 {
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
