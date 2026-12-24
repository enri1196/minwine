//! Our userenv.dll (M9 Task 46, D737): `GetUserProfileDirectoryW`, which
//! the Rust standard library's `home_dir` calls with the current-process
//! token pseudo-handle (fd, bat and rg import it).
//!
//! Every token of a prefix is the prefix user's (D543), so the profile is
//! `ProfileList\<SID>\ProfileImagePath` (expanded) for the SID the current
//! user's hive is mounted under, as shell32 finds it (D326). Windows looks
//! up the token's own SID (inferred). The buffer rule is
//! `shell::userenv::profile_fit` (Learn).

#![no_std]
#![allow(non_snake_case)]

mod imports;

use core::mem::size_of;
use guest_common::ptr::{self, GuestPtr, addr_of};
use imports as k;
use nt_types::abi::KeyNameInformation;
use nt_types::{Ptr, SPtr};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const HKLM: u64 = 0xFFFF_FFFF_8000_0002;
const KEY_READ: u32 = 0x2_0019;
const RRF_RT_REG_SZ: u32 = 0x02;
const RRF_RT_REG_EXPAND_SZ: u32 = 0x04;
const KEY_NAME_INFORMATION: u32 = 3;
const TOKEN_INTEGRITY_LEVEL: u32 = 25;
const STATUS_BUFFER_TOO_SMALL: u32 = 0xC000_0023;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const BACKSLASH: u16 = b'\\' as u16;
const PROFILE_LIST: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\ProfileList\\";
/// The units of a key name [`sid`] asks for.
const KEY_NAME_UNITS: usize = 510;
/// The longest profile path read (`MAX_PATH` is 260; the registry value may
/// be longer, up to this).
const PATH_UNITS: usize = 1024;

nt_types::abi_struct! {
    #[layout(size = 1024, no_padding)]
    /// [`sid`]'s `KEY_NAME_INFORMATION` buffer: the fixed part, then room
    /// for a name of [`KEY_NAME_UNITS`] units.
    #[repr(C)]
    struct KeyName {
        info: KeyNameInformation = 0,
        name: [u16; KEY_NAME_UNITS] = 4,
    }
}

/// The SID the current user's hive is mounted under (the last component
/// of its key name), into `out`; its length in units, 0 if unknown.
fn sid(out: &mut [u16; 128]) -> usize {
    let mut h = 0u64;
    if k::RegOpenCurrentUser(KEY_READ, addr_of(&mut h)) != 0 {
        return 0;
    }
    let mut info = KeyName { info: KeyNameInformation::default(), name: [0; KEY_NAME_UNITS] };
    let mut rl = 0u32;
    let s = k::NtQueryKey(h, KEY_NAME_INFORMATION, addr_of(&mut info), size_of::<KeyName>() as u32, addr_of(&mut rl));
    k::RegCloseKey(h);
    if s != 0 {
        return 0;
    }
    let n = (info.info.name_length as usize / 2).min(KEY_NAME_UNITS);
    let name = &info.name[..n];
    let last = name.iter().rposition(|&c| c == BACKSLASH).map_or(0, |p| p + 1);
    let s = &name[last..];
    let m = s.len().min(out.len());
    out[..m].copy_from_slice(&s[..m]);
    m
}

/// The prefix user's profile directory into `out` (no NUL); its length in
/// units, or the Win32 error.
fn profile(out: &mut [u16; PATH_UNITS]) -> Result<usize, u32> {
    let mut s = [0u16; 128];
    let n = sid(&mut s);
    if n == 0 {
        return Err(ERROR_INVALID_HANDLE);
    }
    let mut key = [0u16; 256];
    for (k, c) in key.iter_mut().zip(PROFILE_LIST.encode_utf16().chain(s[..n].iter().copied())) {
        *k = c;
    }
    let mut value = [0u16; 17];
    for (v, c) in value.iter_mut().zip("ProfileImagePath".encode_utf16()) {
        *v = c;
    }
    let mut size = (2 * PATH_UNITS) as u32;
    let mut ty = 0u32;
    let r = k::RegGetValueW(
        HKLM,
        addr_of(&mut key),
        addr_of(&mut value),
        RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
        addr_of(&mut ty),
        addr_of(out),
        addr_of(&mut size),
    );
    if r != 0 {
        return Err(r);
    }
    let units = (size as usize / 2).min(PATH_UNITS);
    Ok(out[..units].iter().position(|&c| c == 0).unwrap_or(units))
}

/// The token argument (D737): the current-token pseudo-handles -4, -5 and
/// -6, or a token handle with TOKEN_QUERY, which answers for its integrity
/// level; NULL is ERROR_INVALID_HANDLE (inferred).
fn check_token(token: u64) -> Result<(), u32> {
    match token {
        0 => Err(ERROR_INVALID_HANDLE),
        t if (u64::MAX - 5..=u64::MAX - 3).contains(&t) => Ok(()),
        t => {
            let mut buf = [0u64; 4];
            let mut rl = 0u32;
            let s = k::NtQueryInformationToken(t, TOKEN_INTEGRITY_LEVEL, addr_of(&mut buf), 32, addr_of(&mut rl));
            if s == 0 || s == STATUS_BUFFER_TOO_SMALL { Ok(()) } else { Err(k::RtlNtStatusToDosError(s)) }
        }
    }
}

/// `BOOL GetUserProfileDirectoryW(HANDLE hToken, LPWSTR lpProfileDir,
/// LPDWORD lpcchSize)` (D737). A NULL `lpcchSize` is
/// ERROR_INVALID_PARAMETER (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetUserProfileDirectoryW(token: SPtr, buffer: Ptr, cch: Ptr) -> u32 {
    let token = nt_types::wide_s(token);
    let buffer = nt_types::wide(buffer);
    let cch = nt_types::wide(cch);
    let fail = |e: u32| {
        ptr::set_last_error(e);
        0
    };
    if cch == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if let Err(e) = check_token(token) {
        return fail(e);
    }
    let mut path = [0u16; PATH_UNITS];
    let len = match profile(&mut path) {
        Ok(n) => n,
        Err(e) => return fail(e),
    };
    let size = GuestPtr::<u32>::new(cch);
    match shell::userenv::profile_fit(buffer == 0, size.read(), len) {
        Ok(units) => {
            let out = GuestPtr::<u16>::new(buffer);
            for (i, &c) in path[..len].iter().enumerate() {
                out.add(i).write(c);
            }
            out.add(len).write(0);
            size.write(units);
            1
        }
        Err(need) => {
            size.write(need);
            fail(ERROR_INSUFFICIENT_BUFFER)
        }
    }
}
