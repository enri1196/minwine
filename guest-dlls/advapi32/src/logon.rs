//! Logging a user on, processes for another token, encrypted files and the
//! hardware profile (M11, D1308). minwine never checks a password: the user
//! has none in the prefix, and the host's is not the program's. A logon fails
//! as Windows' does for an account without a password, whose use elsewhere
//! than at the console its policy forbids, and the password a program gives
//! is not even read.

use guest_common::ptr::{self, GuestPtr, addr_of};
use nt_types::{Ptr, SPtr, wide, wide_s};

use crate::account::account_of_name;
use crate::old as k;
use crate::old::security;
use crate::old::store::Part;
use crate::old::store::{self, HKLM, Key, NO_MEMORY, Units, done};

type R<T> = Result<T, u32>;

const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_PRIVILEGE_NOT_HELD: u32 = 1314;
const ERROR_LOGON_FAILURE: u32 = 1326;
const ERROR_ACCOUNT_RESTRICTION: u32 = 1327;
const ERROR_FILE_READ_ONLY: u32 = 6009;
const ERROR_VOLUME_NOT_SUPPORT_EFS: u32 = 6014;

/// The longest name taken: a user's, a domain's (`CREDUI_MAX_USERNAME_LENGTH`
/// is 513).
const MAX_NAME: usize = 513;

// ---------------------------------------------------------------------------
// Logons.

/// The error for a logon of `user`: that the account may not log on so for
/// this prefix's user, that there is no such account for any other.
fn denied(user: Ptr, domain: Ptr, ansi: bool) -> R<u32> {
    let name = |p: Ptr| store::text(wide(p), ansi, MAX_NAME, ERROR_INVALID_PARAMETER);
    let user = name(user)?.ok_or(ERROR_INVALID_PARAMETER)?;
    let mut full = name(domain)?.filter(|d| !d.is_empty() && **d != [u16::from(b'.')]).unwrap_or(store::new_units());
    full.try_reserve(1 + user.len()).map_err(|_| NO_MEMORY)?;
    if !full.is_empty() {
        full.push(b'\\'.into());
    }
    full.extend_from_slice(&user);
    let ours = account_of_name(&full).is_some_and(|a| a.use_ == rtl::account::USE_USER);
    Ok(if ours { ERROR_ACCOUNT_RESTRICTION } else { ERROR_LOGON_FAILURE })
}

fn logon(user: Ptr, domain: Ptr, ty: u32, provider: u32, ansi: bool) -> u32 {
    done((|| {
        /// `LOGON32_PROVIDER_WINNT50`.
        const LAST_PROVIDER: u32 = 3;
        if user == 0 || provider > LAST_PROVIDER {
            return Err(ERROR_INVALID_PARAMETER);
        }
        // `LOGON32_LOGON_INTERACTIVE` to `LOGON32_LOGON_NEW_CREDENTIALS`.
        if !matches!(ty, 2..=5 | 7..=9) {
            return Err(ERROR_INVALID_PARAMETER);
        }
        Err(denied(user, domain, ansi)?)
    })())
}

/// `BOOL LogonUserW(LPCWSTR lpszUsername, LPCWSTR lpszDomain, LPCWSTR
/// lpszPassword, DWORD dwLogonType, DWORD dwLogonProvider, PHANDLE phToken)`:
/// always refused. An unknown type is `ERROR_INVALID_PARAMETER` (native run
/// 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn LogonUserW(user: Ptr, domain: Ptr, _password: Ptr, ty: u32, provider: u32, token: Ptr) -> u32 {
    if token == 0 { store::fail(ERROR_INVALID_PARAMETER) } else { logon(user, domain, ty, provider, false) }
}

/// `BOOL LogonUserA(LPCSTR lpszUsername, LPCSTR lpszDomain, LPCSTR
/// lpszPassword, DWORD dwLogonType, DWORD dwLogonProvider, PHANDLE phToken)`
#[unsafe(no_mangle)]
pub extern "system" fn LogonUserA(user: Ptr, domain: Ptr, _password: Ptr, ty: u32, provider: u32, token: Ptr) -> u32 {
    if token == 0 { store::fail(ERROR_INVALID_PARAMETER) } else { logon(user, domain, ty, provider, true) }
}

/// `BOOL LogonUserExW(LPCWSTR lpszUsername, LPCWSTR lpszDomain, LPCWSTR
/// lpszPassword, DWORD dwLogonType, DWORD dwLogonProvider, PHANDLE phToken,
/// PSID *ppLogonSid, PVOID *ppProfileBuffer, LPDWORD pdwProfileLength,
/// PQUOTA_LIMITS pQuotaLimits)`, whose outputs are optional.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn LogonUserExW(
    user: Ptr,
    domain: Ptr,
    _password: Ptr,
    ty: u32,
    provider: u32,
    _token: Ptr,
    _sid: Ptr,
    _profile: Ptr,
    _profile_size: Ptr,
    _quotas: Ptr,
) -> u32 {
    logon(user, domain, ty, provider, false)
}

/// `BOOL LogonUserExA(LPCSTR lpszUsername, LPCSTR lpszDomain, LPCSTR
/// lpszPassword, DWORD dwLogonType, DWORD dwLogonProvider, PHANDLE phToken,
/// PSID *ppLogonSid, PVOID *ppProfileBuffer, LPDWORD pdwProfileLength,
/// PQUOTA_LIMITS pQuotaLimits)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn LogonUserExA(
    user: Ptr,
    domain: Ptr,
    _password: Ptr,
    ty: u32,
    provider: u32,
    _token: Ptr,
    _sid: Ptr,
    _profile: Ptr,
    _profile_size: Ptr,
    _quotas: Ptr,
) -> u32 {
    logon(user, domain, ty, provider, true)
}

/// `BOOL LogonUserExExW(LPCWSTR lpszUsername, LPCWSTR lpszDomain, LPCWSTR
/// lpszPassword, DWORD dwLogonType, DWORD dwLogonProvider, PTOKEN_GROUPS
/// pTokenGroups, PHANDLE phToken, PSID *ppLogonSid, PVOID *ppProfileBuffer,
/// LPDWORD pdwProfileLength, PQUOTA_LIMITS pQuotaLimits)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn LogonUserExExW(
    user: Ptr,
    domain: Ptr,
    _password: Ptr,
    ty: u32,
    provider: u32,
    _groups: Ptr,
    _token: Ptr,
    _sid: Ptr,
    _profile: Ptr,
    _profile_size: Ptr,
    _quotas: Ptr,
) -> u32 {
    logon(user, domain, ty, provider, false)
}

/// `BOOL CreateProcessWithLogonW(LPCWSTR lpUsername, LPCWSTR lpDomain,
/// LPCWSTR lpPassword, DWORD dwLogonFlags, LPCWSTR lpApplicationName, LPWSTR
/// lpCommandLine, DWORD dwCreationFlags, LPVOID lpEnvironment, LPCWSTR
/// lpCurrentDirectory, LPSTARTUPINFOW lpStartupInfo, LPPROCESS_INFORMATION
/// lpProcessInformation)`: refused as the logon is.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateProcessWithLogonW(
    user: Ptr,
    domain: Ptr,
    _password: Ptr,
    logon_flags: u32,
    app: Ptr,
    command: Ptr,
    _flags: u32,
    _env: Ptr,
    _dir: Ptr,
    startup: Ptr,
    info: Ptr,
) -> u32 {
    done((|| {
        if logon_flags > MAX_LOGON_FLAGS || (app == 0 && command == 0) || startup == 0 || info == 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        Err(denied(user, domain, false)?)
    })())
}

/// `LOGON_WITH_PROFILE` or `LOGON_NETCREDENTIALS_ONLY`.
const MAX_LOGON_FLAGS: u32 = 2;

// ---------------------------------------------------------------------------
// Processes for a token.

const CURRENT_PROCESS: u64 = u64::MAX;
const TOKEN_QUERY: u32 = 8;
const TOKEN_USER: u32 = 1;
const TOKEN_TYPE: u32 = 8;
const TOKEN_INTEGRITY_LEVEL: u32 = 25;

/// A token's information, as long as a SID with its pointer needs.
type Info = [u64; 16];

/// Read a token's information into `info`, which its pointers point into: it
/// must stay where it is while they are used.
fn query(token: u64, class: u32, info: &mut Info) -> R<()> {
    let mut n = 0u32;
    match k::NtQueryInformationToken(token, class, addr_of(info), size_of::<Info>() as u32, addr_of(&mut n)) {
        0 => Ok(()),
        e => Err(k::RtlNtStatusToDosError(e)),
    }
}

/// Do both tokens have the same SID as `class`?
fn same_sid(a: u64, b: u64, class: u32) -> R<bool> {
    let sid = |t: u64| -> R<rtl::secdesc::Sid> {
        let mut info = [0; 16];
        query(t, class, &mut info)?;
        security::read_sid(ptr::read_ptr(addr_of(&mut info))).ok_or(ERROR_INVALID_HANDLE)
    };
    Ok(sid(a)? == sid(b)?)
}

/// Can minwine start a process for `token`? Every process has the prefix's
/// user and integrity level, so only for a primary token with those; else
/// `ERROR_PRIVILEGE_NOT_HELD` (Learn).
fn usable(token: u64) -> R<()> {
    /// `TokenPrimary`.
    const PRIMARY: u64 = 1;
    let mut kind = [0; 16];
    query(token, TOKEN_TYPE, &mut kind)?;
    let mut own = 0u64;
    match k::NtOpenProcessToken(CURRENT_PROCESS, TOKEN_QUERY, addr_of(&mut own)) {
        0 => {}
        e => return Err(k::RtlNtStatusToDosError(e)),
    }
    let same =
        same_sid(token, own, TOKEN_USER).and_then(|user| Ok(user && same_sid(token, own, TOKEN_INTEGRITY_LEVEL)?));
    k::NtClose(own);
    if kind[0] == PRIMARY && same? { Ok(()) } else { Err(ERROR_PRIVILEGE_NOT_HELD) }
}

/// `BOOL CreateProcessAsUserW(HANDLE hToken, LPCWSTR lpApplicationName, LPWSTR
/// lpCommandLine, LPSECURITY_ATTRIBUTES lpProcessAttributes,
/// LPSECURITY_ATTRIBUTES lpThreadAttributes, BOOL bInheritHandles, DWORD
/// dwCreationFlags, LPVOID lpEnvironment, LPCWSTR lpCurrentDirectory,
/// LPSTARTUPINFOW lpStartupInfo, LPPROCESS_INFORMATION lpProcessInformation)`:
/// `CreateProcessW` for the user's own token, or for none
/// (`limit process-token`: groups and privileges taken from it are there
/// again in the new process).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateProcessAsUserW(
    token: SPtr,
    app: Ptr,
    command: Ptr,
    process: Ptr,
    thread: Ptr,
    inherit: u32,
    flags: u32,
    env: Ptr,
    dir: Ptr,
    startup: Ptr,
    info: Ptr,
) -> u32 {
    if let Err(e) = if token == 0 { Ok(()) } else { usable(wide_s(token)) } {
        return store::fail(e);
    }
    let [app, command, process, thread] = [app, command, process, thread].map(wide);
    let [env, dir, startup, info] = [env, dir, startup, info].map(wide);
    k::CreateProcessW(app, command, process, thread, inherit, flags, env, dir, startup, info)
}

/// `BOOL CreateProcessAsUserA(HANDLE hToken, LPCSTR lpApplicationName, LPSTR
/// lpCommandLine, LPSECURITY_ATTRIBUTES lpProcessAttributes,
/// LPSECURITY_ATTRIBUTES lpThreadAttributes, BOOL bInheritHandles, DWORD
/// dwCreationFlags, LPVOID lpEnvironment, LPCSTR lpCurrentDirectory,
/// LPSTARTUPINFOA lpStartupInfo, LPPROCESS_INFORMATION lpProcessInformation)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateProcessAsUserA(
    token: SPtr,
    app: Ptr,
    command: Ptr,
    process: Ptr,
    thread: Ptr,
    inherit: u32,
    flags: u32,
    env: Ptr,
    dir: Ptr,
    startup: Ptr,
    info: Ptr,
) -> u32 {
    if let Err(e) = if token == 0 { Ok(()) } else { usable(wide_s(token)) } {
        return store::fail(e);
    }
    let [app, command, process, thread] = [app, command, process, thread].map(wide);
    let [env, dir, startup, info] = [env, dir, startup, info].map(wide);
    k::CreateProcessA(app, command, process, thread, inherit, flags, env, dir, startup, info)
}

/// `BOOL CreateProcessWithTokenW(HANDLE hToken, DWORD dwLogonFlags, LPCWSTR
/// lpApplicationName, LPWSTR lpCommandLine, DWORD dwCreationFlags, LPVOID
/// lpEnvironment, LPCWSTR lpCurrentDirectory, LPSTARTUPINFOW lpStartupInfo,
/// LPPROCESS_INFORMATION lpProcessInformation)`: the same, with the creation
/// flags Learn says are on by default. No handle is inherited.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateProcessWithTokenW(
    token: SPtr,
    logon_flags: u32,
    app: Ptr,
    command: Ptr,
    flags: u32,
    env: Ptr,
    dir: Ptr,
    startup: Ptr,
    info: Ptr,
) -> u32 {
    /// `CREATE_DEFAULT_ERROR_MODE | CREATE_NEW_PROCESS_GROUP`.
    const DEFAULT: u32 = 0x0400_0200;
    const NEW_CONSOLE: u32 = 0x10;
    /// `DETACHED_PROCESS | CREATE_NO_WINDOW`: no new console either.
    const NO_CONSOLE: u32 = 0x0800_0008;
    if logon_flags > MAX_LOGON_FLAGS {
        return store::fail(ERROR_INVALID_PARAMETER);
    }
    if let Err(e) = usable(wide_s(token)) {
        return store::fail(e);
    }
    let console = if flags & NO_CONSOLE == 0 { NEW_CONSOLE } else { 0 };
    let [app, command, env, dir, startup, info] = [app, command, env, dir, startup, info].map(wide);
    k::CreateProcessW(app, command, 0, 0, 0, flags | DEFAULT | console, env, dir, startup, info)
}

// ---------------------------------------------------------------------------
// Encrypted files: the volume's file system has no encryption, as
// `GetVolumeInformation` says, so no file is encrypted and none can be.

/// The attributes of the file a program names.
fn attributes(name: Ptr, ansi: bool) -> R<u32> {
    let mut name = store::text(wide(name), ansi, 32767, ERROR_INVALID_PARAMETER)?.ok_or(ERROR_INVALID_PARAMETER)?;
    name.try_reserve(1).map_err(|_| NO_MEMORY)?;
    name.push(0);
    match k::GetFileAttributesW(name.as_ptr() as u64) {
        u32::MAX => Err(k::GetLastError()),
        a => Ok(a),
    }
}

/// A read-only file cannot be encrypted (Learn); a directory's attribute means
/// another thing.
fn writable(name: Ptr, ansi: bool) -> R<()> {
    const READ_ONLY: u32 = 1;
    const DIRECTORY: u32 = 0x10;
    if attributes(name, ansi)? & (READ_ONLY | DIRECTORY) == READ_ONLY { Err(ERROR_FILE_READ_ONLY) } else { Ok(()) }
}

/// `BOOL EncryptFileW(LPCWSTR lpFileName)`: `ERROR_VOLUME_NOT_SUPPORT_EFS`.
#[unsafe(no_mangle)]
pub extern "system" fn EncryptFileW(name: Ptr) -> u32 {
    done(writable(name, false).and(Err(ERROR_VOLUME_NOT_SUPPORT_EFS)))
}

/// `BOOL EncryptFileA(LPCSTR lpFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn EncryptFileA(name: Ptr) -> u32 {
    done(writable(name, true).and(Err(ERROR_VOLUME_NOT_SUPPORT_EFS)))
}

/// `BOOL DecryptFileW(LPCWSTR lpFileName, DWORD dwReserved)`: a file that is
/// not encrypted is a success (Learn), a read-only one too, and the second
/// argument is not looked at (native run 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn DecryptFileW(name: Ptr, _reserved: u32) -> u32 {
    done(attributes(name, false).map(drop))
}

/// `BOOL DecryptFileA(LPCSTR lpFileName, DWORD dwReserved)`
#[unsafe(no_mangle)]
pub extern "system" fn DecryptFileA(name: Ptr, _reserved: u32) -> u32 {
    done(attributes(name, true).map(drop))
}

fn encryption_status(name: Ptr, status: Ptr, ansi: bool) -> R<()> {
    /// `FILE_SYSTEM_NOT_SUPPORT`.
    const NOT_SUPPORTED: u32 = 6;
    if status == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    attributes(name, ansi)?;
    ptr::write_u32(wide(status), NOT_SUPPORTED);
    Ok(())
}

/// `BOOL FileEncryptionStatusW(LPCWSTR lpFileName, LPDWORD lpStatus)`: the
/// file system has no encryption, for whatever file (Learn). Native run
/// 52106714478 says `FILE_READ_ONLY` of a read-only file, on a volume that has
/// encryption.
#[unsafe(no_mangle)]
pub extern "system" fn FileEncryptionStatusW(name: Ptr, status: Ptr) -> u32 {
    done(encryption_status(name, status, false))
}

/// `BOOL FileEncryptionStatusA(LPCSTR lpFileName, LPDWORD lpStatus)`
#[unsafe(no_mangle)]
pub extern "system" fn FileEncryptionStatusA(name: Ptr, status: Ptr) -> u32 {
    done(encryption_status(name, status, true))
}

// ---------------------------------------------------------------------------
// The hardware profile.

/// The first and only profile's key, which Windows' setup makes.
const PROFILE: &str = "SYSTEM\\CurrentControlSet\\Control\\IDConfigDB\\Hardware Profiles\\0001";
/// `HW_PROFILE_GUIDLEN` and `MAX_PROFILE_LEN`, NULs included.
const GUID_LEN: usize = 39;
const NAME_LEN: usize = 80;

/// The profile's GUID and name; the GUID is made at random the first time
/// one asks ("the system generates a GUID for each hardware profile and
/// stores it", Learn).
fn profile() -> R<(Units, Units)> {
    let (key, _) = Key::create(HKLM, &[Part::Text(PROFILE)])?;
    let read = |name, room: usize| key.string(name).filter(|s| !s.is_empty() && s.len() < room);
    if read("HwProfileGuid", GUID_LEN).is_none() {
        let mut b = [0u8; 16];
        k::ProcessPrng(b.as_mut_ptr() as u64, 16);
        // RFC 9562: version 4, its variant.
        b[6] = b[6] & 0x0F | 0x40;
        b[8] = b[8] & 0x3F | 0x80;
        let mut text = [0u16; GUID_LEN - 1];
        text[0] = b'{'.into();
        let mut at = 1;
        for (i, b) in b.iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                text[at] = b'-'.into();
                at += 1;
            }
            for d in [b >> 4, b & 15] {
                text[at] = b"0123456789abcdef"[usize::from(d)].into();
                at += 1;
            }
        }
        text[at] = b'}'.into();
        key.set_text("HwProfileGuid", store::REG_SZ, &text)?;
    }
    if read("FriendlyName", NAME_LEN).is_none() {
        let mut name = store::new_units();
        name.try_reserve(16).map_err(|_| NO_MEMORY)?;
        name.extend("Undocked Profile".encode_utf16());
        key.set_text("FriendlyName", store::REG_SZ, &name)?;
    }
    let get = |name, room| read(name, room).ok_or(NO_MEMORY);
    Ok((get("HwProfileGuid", GUID_LEN)?, get("FriendlyName", NAME_LEN)?))
}

fn hardware_profile(out: Ptr, ansi: bool) -> R<()> {
    /// `DOCKINFO_UNDOCKED`: "always set for desktop systems" (Learn).
    const UNDOCKED: u32 = 1;
    if out == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let (guid, name) = profile()?;
    let out = wide(out);
    ptr::write_u32(out, UNDOCKED);
    // Two arrays of characters after it, filled up with NULs.
    let text = guid.iter().chain(&[0; GUID_LEN]).take(GUID_LEN).chain(name.iter().chain(&[0; NAME_LEN]).take(NAME_LEN));
    if ansi {
        let to = GuestPtr::<u8>::new(out).add(4);
        let byte = |u| rtl::cp1252::from_unicode(u).unwrap_or(rtl::cp1252::DEFAULT_CHAR);
        text.enumerate().for_each(|(i, &u)| to.add(i).write(byte(u)));
    } else {
        let to = GuestPtr::<u16>::new(out).add(2);
        text.enumerate().for_each(|(i, &u)| to.add(i).write(u));
    }
    Ok(())
}

/// `BOOL GetCurrentHwProfileW(LPHW_PROFILE_INFOW lpHwProfileInfo)` (Learn).
/// The name is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentHwProfileW(out: Ptr) -> u32 {
    done(hardware_profile(out, false))
}

/// `BOOL GetCurrentHwProfileA(LPHW_PROFILE_INFOA lpHwProfileInfo)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentHwProfileA(out: Ptr) -> u32 {
    done(hardware_profile(out, true))
}

// ---------------------------------------------------------------------------

/// `BOOL PrivilegedServiceAuditAlarmW(LPCWSTR SubsystemName, LPCWSTR
/// ServiceName, HANDLE ClientToken, PPRIVILEGE_SET Privileges, BOOL
/// AccessGranted)`: no token has the audit privilege it takes, as for
/// kernelbase's audits (D1281).
#[unsafe(no_mangle)]
pub extern "system" fn PrivilegedServiceAuditAlarmW(
    _subsystem: Ptr,
    _service: Ptr,
    _token: SPtr,
    _privileges: Ptr,
    _granted: u32,
) -> u32 {
    store::fail(ERROR_PRIVILEGE_NOT_HELD)
}

/// `BOOL PrivilegedServiceAuditAlarmA(...)`.
#[unsafe(no_mangle)]
pub extern "system" fn PrivilegedServiceAuditAlarmA(
    _subsystem: Ptr,
    _service: Ptr,
    _token: SPtr,
    _privileges: Ptr,
    _granted: u32,
) -> u32 {
    store::fail(ERROR_PRIVILEGE_NOT_HELD)
}
