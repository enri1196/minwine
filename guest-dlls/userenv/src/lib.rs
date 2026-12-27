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

use guest_common::handle::{self, Handle};
use guest_common::ptr::{self, GuestPtr, start_of_mut};
use imports as k;
use nt_types::NtStatus;
use nt_types::abi::KeyNameInformation;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const HKEY_LOCAL_MACHINE: Handle = Handle::from_wide(0xFFFF_FFFF_8000_0002);
const KEY_READ: u32 = 0x2_0019;
const RRF_RT_REG_SZ: u32 = 0x02;
const RRF_RT_REG_EXPAND_SZ: u32 = 0x04;
const KEY_NAME_INFORMATION: u32 = 3;
const TOKEN_INTEGRITY_LEVEL: u32 = 25;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const BACKSLASH: u16 = b'\\' as u16;
const PROFILE_LIST: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\ProfileList\\";
/// The units of a key name [`Sid::of_user`] asks for.
const KEY_NAME_UNITS: usize = 510;

/// The pseudo-handles of the current process' token and of the one that the
/// current thread acts with. The thread's own (-5) is none while it does not
/// impersonate (observed, D1442).
const PSEUDO_TOKENS: [Handle; 2] = [Handle::from_wide(-4i64 as u64), Handle::from_wide(-6i64 as u64)];

/// Room for a token's `TOKEN_MANDATORY_LABEL` and its SID.
type IntegrityLevel = [u64; 4];

nt_types::abi_struct! {
    #[layout(size = 1024, no_padding)]
    /// The `KEY_NAME_INFORMATION` buffer of [`Sid::of_user`]: the fixed part,
    /// then room for a name of [`KEY_NAME_UNITS`] units.
    #[repr(C)]
    struct KeyName {
        info: KeyNameInformation = 0,
        name: [u16; KEY_NAME_UNITS] = 4,
    }
}

/// An open registry key, closed when dropped.
struct Key(Handle);

impl Drop for Key {
    fn drop(&mut self) {
        k::RegCloseKey(self.0);
    }
}

/// Text of at most `N` units, without its NUL.
struct Text<const N: usize> {
    units: [u16; N],
    len: usize,
}

impl<const N: usize> Text<N> {
    fn as_slice(&self) -> &[u16] {
        &self.units[..self.len]
    }
}

/// A user's SID, as text.
type Sid = Text<128>;

impl Sid {
    /// The SID that the current user's hive is mounted under: the last
    /// component of its key name.
    fn of_user() -> Option<Sid> {
        let mut key = Handle::NULL;
        if k::RegOpenCurrentUser(KEY_READ, GuestPtr::of(&mut key)) != 0 {
            return None;
        }
        let key = Key(key);
        let mut info = KeyName { info: KeyNameInformation::default(), name: [0; KEY_NAME_UNITS] };
        let mut len = 0u32;
        let (room, buffer) = (size_of::<KeyName>() as u32, GuestPtr::of(&mut info));
        if !k::NtQueryKey(key.0, KEY_NAME_INFORMATION, buffer, room, GuestPtr::of(&mut len)).is_success() {
            return None;
        }
        let units = (info.info.name_length as usize / 2).min(KEY_NAME_UNITS);
        let sid = info.name[..units].rsplit(|&c| c == BACKSLASH).next().filter(|s| !s.is_empty())?;
        let mut out = Sid { units: [0; _], len: sid.len() };
        // No SID is longer; a name that is, is none.
        out.units.get_mut(..sid.len())?.copy_from_slice(sid);
        Some(out)
    }
}

/// A profile's directory (`MAX_PATH` is 260; the registry's value may be
/// longer, up to this).
type Directory = Text<1024>;

impl Directory {
    /// The prefix user's, or the Win32 error.
    fn of_user() -> Result<Directory, u32> {
        let sid = Sid::of_user().ok_or(ERROR_INVALID_HANDLE)?;
        // Longer than both parts, so a NUL ends it.
        let mut key = [0u16; 256];
        for (k, c) in key.iter_mut().zip(PROFILE_LIST.encode_utf16().chain(sid.as_slice().iter().copied())) {
            *k = c;
        }
        let mut value = [0u16; 17];
        for (v, c) in value.iter_mut().zip("ProfileImagePath".encode_utf16()) {
            *v = c;
        }
        let mut out = Directory { units: [0; _], len: 0 };
        let mut size = size_of_val(&out.units) as u32;
        let mut ty = 0u32;
        let error = k::RegGetValueW(
            HKEY_LOCAL_MACHINE,
            start_of_mut(&mut key),
            start_of_mut(&mut value),
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
            GuestPtr::of(&mut ty),
            start_of_mut(&mut out.units),
            GuestPtr::of(&mut size),
        );
        if error != 0 {
            return Err(error);
        }
        let units = (size as usize / 2).min(out.units.len());
        out.len = out.units[..units].iter().position(|&c| c == 0).unwrap_or(units);
        Ok(out)
    }
}

/// The token argument (D737): a pseudo-handle of the current token, or a token
/// handle with TOKEN_QUERY, which answers for its integrity level; anything else
/// is ERROR_INVALID_HANDLE (observed, D1442).
fn check_token(token: Handle) -> Result<(), u32> {
    if token.is_null() {
        return Err(ERROR_INVALID_HANDLE);
    }
    if PSEUDO_TOKENS.contains(&token) {
        return Ok(());
    }
    let mut level: IntegrityLevel = [0; _];
    let (room, mut len) = (size_of::<IntegrityLevel>() as u32, 0u32);
    let level = GuestPtr::of(&mut level);
    match k::NtQueryInformationToken(token, TOKEN_INTEGRITY_LEVEL, level, room, GuestPtr::of(&mut len)) {
        NtStatus::SUCCESS | NtStatus::BUFFER_TOO_SMALL => Ok(()),
        _ => Err(ERROR_INVALID_HANDLE),
    }
}

/// `BOOL GetUserProfileDirectoryW(HANDLE hToken, LPWSTR lpProfileDir,
/// LPDWORD lpcchSize)` (D737). A NULL `lpcchSize` is
/// ERROR_INVALID_PARAMETER, after the token (observed, D1442).
#[unsafe(no_mangle)]
pub extern "system" fn GetUserProfileDirectoryW(token: Handle, buffer: GuestPtr<u16>, size: GuestPtr<u32>) -> u32 {
    let fail = |e: u32| {
        ptr::set_last_error(e);
        0
    };
    if let Err(e) = check_token(token) {
        return fail(e);
    }
    if size.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let path = match Directory::of_user() {
        Ok(path) => path,
        Err(e) => return fail(e),
    };
    let given = size.read();
    match shell::userenv::profile_fit(buffer.is_null(), given, path.len) {
        Ok(units) => {
            for (i, &c) in path.as_slice().iter().chain(&[0]).enumerate() {
                buffer.add(i).write(c);
            }
            size.write(units);
            1
        }
        Err(need) => {
            // As much as there is room for, with its NUL (observed, D1442).
            if let Some(room) = given.checked_sub(1).filter(|_| !buffer.is_null()) {
                let part = path.as_slice().iter().take(room as usize);
                for (i, &c) in part.chain(&[0]).enumerate() {
                    buffer.add(i).write(c);
                }
            }
            size.write(need);
            fail(ERROR_INSUFFICIENT_BUFFER)
        }
    }
}
