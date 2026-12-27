//! Logging a user on, processes for another token, encrypted files and the
//! hardware profile (M11, D1308). minwine never checks a password: the user
//! has none in the prefix, and the host's is not the program's. A logon fails
//! as Windows' does for an account without a password, whose use elsewhere
//! than at the console its policy forbids, and the password a program gives
//! is not even read.

use guest_common::field;
use nt_types::abi::{ProcessInformation, SecurityAttributes};
use nt_types::{Ptr, wide};

use crate::account::account_of_name;
use crate::descriptor::{SidBytes, sid};
use crate::error::{self, Win32, done, fail};
use crate::exclusive::Exclusive;
use crate::handle::{HKey, Handle, Owned};
use crate::imports as k;
use crate::ptr::{self, GuestPtr, HwProfile, Pod, PrivilegeSet, Sid};
use crate::store::{self, Key, Part, REG_SZ, Text, Units};

const LOGON_FAILURE: Win32 = Win32(1326);
const ACCOUNT_RESTRICTION: Win32 = Win32(1327);
const FILE_READ_ONLY: Win32 = Win32(6009);
const VOLUME_NOT_SUPPORT_EFS: Win32 = Win32(6014);

/// The longest name taken: a user's, a domain's (`CREDUI_MAX_USERNAME_LENGTH`
/// is 513).
const MAX_NAME: usize = 513;

// ---------------------------------------------------------------------------
// Logons.

/// The error for a logon of `user`: that the account may not log on so for
/// this prefix's user, that there is no such account for any other.
fn denied(user: Text, domain: Text) -> Result<Win32, Win32> {
    let name = |p: Text| p.copy(MAX_NAME, Win32::INVALID_PARAMETER);
    [user, domain].into_iter().for_each(|p| p.touch(MAX_NAME));
    let user = name(user)?.ok_or(Win32::INVALID_PARAMETER)?;
    let mut full = name(domain)?.filter(|d| !d.is_empty() && **d != [u16::from(b'.')]).unwrap_or(store::new_units());
    full.try_reserve(1 + user.len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    if !full.is_empty() {
        full.push(b'\\'.into());
    }
    full.extend_from_slice(&user);
    let ours = account_of_name(&full).is_some_and(|a| a.use_ == rtl::account::USE_USER);
    Ok(if ours { ACCOUNT_RESTRICTION } else { LOGON_FAILURE })
}

fn logon(user: Text, domain: Text, ty: u32, provider: u32) -> u32 {
    /// `LOGON32_PROVIDER_WINNT50`.
    const LAST_PROVIDER: u32 = 3;
    // `LOGON32_LOGON_INTERACTIVE` to `LOGON32_LOGON_NEW_CREDENTIALS`.
    if user.is_null() || provider > LAST_PROVIDER || !matches!(ty, 2..=5 | 7..=9) {
        return fail(Win32::INVALID_PARAMETER);
    }
    fail(denied(user, domain).unwrap_or_else(|e| e))
}

/// `BOOL LogonUserW(LPCWSTR lpszUsername, LPCWSTR lpszDomain, LPCWSTR
/// lpszPassword, DWORD dwLogonType, DWORD dwLogonProvider, PHANDLE phToken)`:
/// always refused. An unknown type is `ERROR_INVALID_PARAMETER` (native run
/// 52106714478, D1417). `*phToken` is NULL then, and a bad `phToken` faults
/// (native run 52152108655, D1421).
#[unsafe(no_mangle)]
pub extern "system" fn LogonUserW(
    user: GuestPtr<u16>,
    domain: GuestPtr<u16>,
    _password: GuestPtr<u16>,
    ty: u32,
    provider: u32,
    token: GuestPtr<Handle>,
) -> u32 {
    token.write(Handle::NULL);
    logon(user.into(), domain.into(), ty, provider)
}

/// `BOOL LogonUserA(LPCSTR lpszUsername, LPCSTR lpszDomain, LPCSTR
/// lpszPassword, DWORD dwLogonType, DWORD dwLogonProvider, PHANDLE phToken)`
#[unsafe(no_mangle)]
pub extern "system" fn LogonUserA(
    user: GuestPtr<u8>,
    domain: GuestPtr<u8>,
    _password: GuestPtr<u8>,
    ty: u32,
    provider: u32,
    token: GuestPtr<Handle>,
) -> u32 {
    token.write(Handle::NULL);
    logon(user.into(), domain.into(), ty, provider)
}

/// `BOOL LogonUserExW(LPCWSTR lpszUsername, LPCWSTR lpszDomain, LPCWSTR
/// lpszPassword, DWORD dwLogonType, DWORD dwLogonProvider, PHANDLE phToken,
/// PSID *ppLogonSid, PVOID *ppProfileBuffer, LPDWORD pdwProfileLength,
/// PQUOTA_LIMITS pQuotaLimits)`, whose outputs are optional. A refused logon
/// leaves `*phToken` as it was (native run 52166444813, D1421).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn LogonUserExW(
    user: GuestPtr<u16>,
    domain: GuestPtr<u16>,
    _password: GuestPtr<u16>,
    ty: u32,
    provider: u32,
    _token: GuestPtr<Handle>,
    _sid: GuestPtr<GuestPtr<Sid>>,
    _profile: Ptr, // raw-address: not read
    _profile_size: GuestPtr<u32>,
    _quotas: Ptr, // raw-address: not read
) -> u32 {
    logon(user.into(), domain.into(), ty, provider)
}

/// `BOOL LogonUserExA(LPCSTR lpszUsername, LPCSTR lpszDomain, LPCSTR
/// lpszPassword, DWORD dwLogonType, DWORD dwLogonProvider, PHANDLE phToken,
/// PSID *ppLogonSid, PVOID *ppProfileBuffer, LPDWORD pdwProfileLength,
/// PQUOTA_LIMITS pQuotaLimits)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn LogonUserExA(
    user: GuestPtr<u8>,
    domain: GuestPtr<u8>,
    _password: GuestPtr<u8>,
    ty: u32,
    provider: u32,
    _token: GuestPtr<Handle>,
    _sid: GuestPtr<GuestPtr<Sid>>,
    _profile: Ptr, // raw-address: not read
    _profile_size: GuestPtr<u32>,
    _quotas: Ptr, // raw-address: not read
) -> u32 {
    logon(user.into(), domain.into(), ty, provider)
}

/// `BOOL LogonUserExExW(LPCWSTR lpszUsername, LPCWSTR lpszDomain, LPCWSTR
/// lpszPassword, DWORD dwLogonType, DWORD dwLogonProvider, PTOKEN_GROUPS
/// pTokenGroups, PHANDLE phToken, PSID *ppLogonSid, PVOID *ppProfileBuffer,
/// LPDWORD pdwProfileLength, PQUOTA_LIMITS pQuotaLimits)`. Unlike the two
/// above, this one clears `*phToken` (the same run); that it may be NULL is
/// inferred.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn LogonUserExExW(
    user: GuestPtr<u16>,
    domain: GuestPtr<u16>,
    _password: GuestPtr<u16>,
    ty: u32,
    provider: u32,
    _groups: Ptr, // raw-address: not read
    token: GuestPtr<Handle>,
    _sid: GuestPtr<GuestPtr<Sid>>,
    _profile: Ptr, // raw-address: not read
    _profile_size: GuestPtr<u32>,
    _quotas: Ptr, // raw-address: not read
) -> u32 {
    if !token.is_null() {
        token.write(Handle::NULL);
    }
    logon(user.into(), domain.into(), ty, provider)
}

/// `BOOL CreateProcessWithLogonW(LPCWSTR lpUsername, LPCWSTR lpDomain,
/// LPCWSTR lpPassword, DWORD dwLogonFlags, LPCWSTR lpApplicationName, LPWSTR
/// lpCommandLine, DWORD dwCreationFlags, LPVOID lpEnvironment, LPCWSTR
/// lpCurrentDirectory, LPSTARTUPINFOW lpStartupInfo, LPPROCESS_INFORMATION
/// lpProcessInformation)`: refused as the logon is, whatever the last two are
/// (native run 52150693778, D1421).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateProcessWithLogonW(
    user: GuestPtr<u16>,
    domain: GuestPtr<u16>,
    _password: GuestPtr<u16>,
    logon_flags: u32,
    app: GuestPtr<u16>,
    command: GuestPtr<u16>,
    _flags: u32,
    _env: Ptr, // raw-address: not read
    _dir: GuestPtr<u16>,
    _startup: Ptr, // raw-address: not read
    _info: GuestPtr<ProcessInformation>,
) -> u32 {
    if logon_flags > MAX_LOGON_FLAGS || (app.is_null() && command.is_null()) {
        return fail(Win32::INVALID_PARAMETER);
    }
    // Without a name too (the same run).
    let name = if user.is_null() { ptr::start_of(&[0u16]) } else { user };
    fail(denied(name.into(), domain.into()).unwrap_or_else(|e| e))
}

/// `LOGON_WITH_PROFILE` and `LOGON_NETCREDENTIALS_ONLY`.
const MAX_LOGON_FLAGS: u32 = 3;

// ---------------------------------------------------------------------------
// Processes for a token.

const CURRENT_PROCESS: Handle = Handle::from_wide(u64::MAX);
const TOKEN_QUERY: u32 = 8;
const TOKEN_USER: u32 = 1;
const TOKEN_TYPE: u32 = 8;
const TOKEN_INTEGRITY_LEVEL: u32 = 25;

/// A token's information, as long as a SID with its pointer needs.
type Info = [u64; 16];

/// Read a token's information into `info`, which its pointers point into: it
/// must stay where it is while they are used.
fn query(token: Handle, class: u32, info: &mut Info) -> Result<(), Win32> {
    let mut n = 0u32;
    let (at, size) = (GuestPtr::of(info).cast(), size_of::<Info>() as u32);
    let status = k::NtQueryInformationToken(token, class, at, size, GuestPtr::of(&mut n));
    if status.is_success() { Ok(()) } else { Err(k::RtlNtStatusToDosError(status)) }
}

/// Do both tokens have the same SID as `class`?
fn same_sid(a: Handle, b: Handle, class: u32) -> Result<bool, Win32> {
    let of = |t: Handle| -> Result<SidBytes, Win32> {
        let mut info = [0; 16];
        query(t, class, &mut info)?;
        // `SID_AND_ATTRIBUTES`: the SID's address first.
        let at = GuestPtr::of(&mut info).cast::<GuestPtr<Sid>>().read();
        sid(at).ok_or(Win32::INVALID_HANDLE)
    };
    Ok(of(a)? == of(b)?)
}

/// Can minwine start a process for `token`? Every process has the prefix's
/// user and integrity level, so only for a primary token with those; else
/// `ERROR_PRIVILEGE_NOT_HELD` (Learn).
fn usable(token: Handle) -> Result<(), Win32> {
    /// `TokenPrimary`.
    const PRIMARY: u64 = 1;
    let mut kind = [0; 16];
    query(token, TOKEN_TYPE, &mut kind)?;
    let mut own = Handle::NULL;
    let status = k::NtOpenProcessToken(CURRENT_PROCESS, TOKEN_QUERY, GuestPtr::of(&mut own));
    if !status.is_success() {
        return Err(k::RtlNtStatusToDosError(status));
    }
    let own = Owned::new(own)?;
    let same = |class| same_sid(token, own.handle(), class);
    if kind[0] == PRIMARY && same(TOKEN_USER)? && same(TOKEN_INTEGRITY_LEVEL)? {
        Ok(())
    } else {
        Err(error::PRIVILEGE_NOT_HELD)
    }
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
    token: Handle,
    app: GuestPtr<u16>,
    command: GuestPtr<u16>,
    process: GuestPtr<SecurityAttributes>,
    thread: GuestPtr<SecurityAttributes>,
    inherit: u32,
    flags: u32,
    env: Ptr, // raw-address: a block without a layout, passed on
    dir: GuestPtr<u16>,
    startup: Ptr, // raw-address: STARTUPINFO or its longer form, passed on
    info: GuestPtr<ProcessInformation>,
) -> u32 {
    if !token.is_null()
        && let Err(e) = usable(token)
    {
        return fail(e);
    }
    k::CreateProcessW(app, command, process, thread, inherit, flags, wide(env), dir, wide(startup), info)
}

/// `BOOL CreateProcessAsUserA(HANDLE hToken, LPCSTR lpApplicationName, LPSTR
/// lpCommandLine, LPSECURITY_ATTRIBUTES lpProcessAttributes,
/// LPSECURITY_ATTRIBUTES lpThreadAttributes, BOOL bInheritHandles, DWORD
/// dwCreationFlags, LPVOID lpEnvironment, LPCSTR lpCurrentDirectory,
/// LPSTARTUPINFOA lpStartupInfo, LPPROCESS_INFORMATION lpProcessInformation)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateProcessAsUserA(
    token: Handle,
    app: GuestPtr<u8>,
    command: GuestPtr<u8>,
    process: GuestPtr<SecurityAttributes>,
    thread: GuestPtr<SecurityAttributes>,
    inherit: u32,
    flags: u32,
    env: Ptr, // raw-address: a block without a layout, passed on
    dir: GuestPtr<u8>,
    startup: Ptr, // raw-address: STARTUPINFO or its longer form, passed on
    info: GuestPtr<ProcessInformation>,
) -> u32 {
    if !token.is_null()
        && let Err(e) = usable(token)
    {
        return fail(e);
    }
    k::CreateProcessA(app, command, process, thread, inherit, flags, wide(env), dir, wide(startup), info)
}

/// `BOOL CreateProcessWithTokenW(HANDLE hToken, DWORD dwLogonFlags, LPCWSTR
/// lpApplicationName, LPWSTR lpCommandLine, DWORD dwCreationFlags, LPVOID
/// lpEnvironment, LPCWSTR lpCurrentDirectory, LPSTARTUPINFOW lpStartupInfo,
/// LPPROCESS_INFORMATION lpProcessInformation)`: the same, with the creation
/// flags Learn says are on by default. No handle is inherited.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateProcessWithTokenW(
    token: Handle,
    logon_flags: u32,
    app: GuestPtr<u16>,
    command: GuestPtr<u16>,
    flags: u32,
    env: Ptr, // raw-address: a block without a layout, passed on
    dir: GuestPtr<u16>,
    startup: Ptr, // raw-address: STARTUPINFO or its longer form, passed on
    info: GuestPtr<ProcessInformation>,
) -> u32 {
    /// `CREATE_DEFAULT_ERROR_MODE | CREATE_NEW_PROCESS_GROUP`.
    const DEFAULT: u32 = 0x0400_0200;
    const NEW_CONSOLE: u32 = 0x10;
    /// `DETACHED_PROCESS | CREATE_NO_WINDOW`: no new console either.
    const NO_CONSOLE: u32 = 0x0800_0008;
    if logon_flags > MAX_LOGON_FLAGS {
        return fail(Win32::INVALID_PARAMETER);
    }
    if token.is_null() {
        // Native run 52150693778, D1421.
        return fail(LOGON_FAILURE);
    }
    if let Err(e) = usable(token) {
        return fail(e);
    }
    let console = if flags & NO_CONSOLE == 0 { NEW_CONSOLE } else { 0 };
    let same = GuestPtr::null();
    k::CreateProcessW(app, command, same, same, 0, flags | DEFAULT | console, wide(env), dir, wide(startup), info)
}

// ---------------------------------------------------------------------------
// Encrypted files: the volume's file system has no encryption, as
// `GetVolumeInformation` says, so no file is encrypted and none can be.

/// The attributes of the file a program names.
fn attributes(name: Text) -> Result<u32, Win32> {
    const LONGEST: usize = 32767;
    let mut name = name.copy(LONGEST, Win32::INVALID_PARAMETER)?.ok_or(Win32::INVALID_PARAMETER)?;
    name.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    name.push(0);
    match k::GetFileAttributesW(ptr::start_of(&name)) {
        u32::MAX => Err(k::GetLastError()),
        a => Ok(a),
    }
}

/// Are these a read-only file's? A directory's attribute means another thing.
fn read_only_file(attributes: u32) -> bool {
    const READ_ONLY: u32 = 1;
    const DIRECTORY: u32 = 0x10;
    attributes & (READ_ONLY | DIRECTORY) == READ_ONLY
}

/// `EncryptFile`. A read-only file cannot be encrypted (Learn).
fn encrypt(name: Text) -> Result<(), Win32> {
    Err(if read_only_file(attributes(name)?) { FILE_READ_ONLY } else { VOLUME_NOT_SUPPORT_EFS })
}

/// `BOOL EncryptFileW(LPCWSTR lpFileName)`: `ERROR_VOLUME_NOT_SUPPORT_EFS`.
#[unsafe(no_mangle)]
pub extern "system" fn EncryptFileW(name: GuestPtr<u16>) -> u32 {
    done(encrypt(name.into()))
}

/// `BOOL EncryptFileA(LPCSTR lpFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn EncryptFileA(name: GuestPtr<u8>) -> u32 {
    done(encrypt(name.into()))
}

/// `BOOL DecryptFileW(LPCWSTR lpFileName, DWORD dwReserved)`: a file that is
/// not encrypted is a success (Learn), a read-only one too, and the second
/// argument is not looked at (native run 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn DecryptFileW(name: GuestPtr<u16>, _reserved: u32) -> u32 {
    done(attributes(name.into()).map(drop))
}

/// `BOOL DecryptFileA(LPCSTR lpFileName, DWORD dwReserved)`
#[unsafe(no_mangle)]
pub extern "system" fn DecryptFileA(name: GuestPtr<u8>, _reserved: u32) -> u32 {
    done(attributes(name.into()).map(drop))
}

fn encryption_status(name: Text, status: GuestPtr<u32>) -> Result<(), Win32> {
    /// `FILE_SYSTEM_NOT_SUPPORT`.
    const NOT_SUPPORTED: u32 = 6;
    /// `FILE_READ_ONLY`, which comes first (native run 52150693778, D1421).
    const READ_ONLY: u32 = 8;
    if status.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    status.write(if read_only_file(attributes(name)?) { READ_ONLY } else { NOT_SUPPORTED });
    Ok(())
}

/// `BOOL FileEncryptionStatusW(LPCWSTR lpFileName, LPDWORD lpStatus)`: the
/// file system has no encryption, for whatever file (Learn). Native run
/// 52106714478 says `FILE_READ_ONLY` of a read-only file, on a volume that has
/// encryption.
#[unsafe(no_mangle)]
pub extern "system" fn FileEncryptionStatusW(name: GuestPtr<u16>, status: GuestPtr<u32>) -> u32 {
    done(encryption_status(name.into(), status))
}

/// `BOOL FileEncryptionStatusA(LPCSTR lpFileName, LPDWORD lpStatus)`
#[unsafe(no_mangle)]
pub extern "system" fn FileEncryptionStatusA(name: GuestPtr<u8>, status: GuestPtr<u32>) -> u32 {
    done(encryption_status(name.into(), status))
}

// ---------------------------------------------------------------------------
// The hardware profile.

/// The first and only profile's key, which Windows' setup makes.
const PROFILE: &str = "SYSTEM\\CurrentControlSet\\Control\\IDConfigDB\\Hardware Profiles\\0001";

/// A new GUID's text, in braces.
fn new_guid() -> [u16; HwProfile::<u16>::GUID - 1] {
    let mut b = [0u8; 16];
    k::ProcessPrng(ptr::start_of_mut(&mut b), b.len() as u64);
    // RFC 9562: version 4, its variant.
    b[6] = b[6] & 0x0F | 0x40;
    b[8] = b[8] & 0x3F | 0x80;
    let mut text = [b'{'.into(); _];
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
    text
}

/// The text `name` of the profile, of less than `room` units; `make`'s the first
/// time one asks. Of several that ask at once one makes it, and all get that
/// one (D1421).
fn text(key: &Key, name: &str, room: usize, make: impl FnOnce() -> Result<Units, Win32>) -> Result<Units, Win32> {
    let read = || key.string(name).map(|s| s.filter(|s| !s.is_empty() && s.len() < room));
    if let Some(s) = read()? {
        return Ok(s);
    }
    let _stores = Exclusive::lock()?;
    if let Some(s) = read()? {
        return Ok(s);
    }
    let s = make()?;
    key.set_text(name, REG_SZ, &s)?;
    Ok(s)
}

/// The profile's GUID and name; the GUID is made at random the first time
/// one asks ("the system generates a GUID for each hardware profile and
/// stores it", Learn).
fn hardware_profile<T: Pod + Default + TryFrom<u16>>(out: GuestPtr<HwProfile<T>>) -> Result<(), Win32>
where
    HwProfile<T>: Pod,
{
    /// `DOCKINFO_UNDOCKED`: "always set for desktop systems" (Learn).
    const UNDOCKED: u32 = 1;
    if out.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let (key, _) = Key::create(HKey::LOCAL_MACHINE, &[Part::Text(PROFILE)])?;
    let guid = text(&key, "HwProfileGuid", HwProfile::<T>::GUID, || store::copy_units(&new_guid()))?;
    let name = text(&key, "FriendlyName", HwProfile::<T>::NAME, || {
        let mut name = store::new_units();
        name.try_reserve(16).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        name.extend("Undocked Profile".encode_utf16());
        Ok(name)
    })?;
    field!(out, HwProfile<T>.dock).write(UNDOCKED);
    put(field!(out, HwProfile<T>.guid).cast::<T>(), &guid);
    put(field!(out, HwProfile<T>.name).cast::<T>(), &name);
    Ok(())
}

/// Write `text` in characters of the width that `T` has, and a NUL. What follows
/// stays the program's (native run 52152108655, D1421).
fn put<T: Pod + Default + TryFrom<u16>>(out: GuestPtr<T>, text: &[u16]) {
    for (i, &u) in text.iter().chain(&[0]).enumerate() {
        let narrow = || rtl::cp1252::from_unicode(u).unwrap_or(rtl::cp1252::DEFAULT_CHAR);
        out.add(i).write(T::try_from(if size_of::<T>() == 1 { narrow().into() } else { u }).unwrap_or_default());
    }
}

/// `BOOL GetCurrentHwProfileW(LPHW_PROFILE_INFOW lpHwProfileInfo)` (Learn).
/// The name is Windows' (native run 52146788941, D1421).
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentHwProfileW(out: GuestPtr<HwProfile<u16>>) -> u32 {
    done(hardware_profile(out))
}

/// `BOOL GetCurrentHwProfileA(LPHW_PROFILE_INFOA lpHwProfileInfo)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentHwProfileA(out: GuestPtr<HwProfile<u8>>) -> u32 {
    done(hardware_profile(out))
}

// ---------------------------------------------------------------------------

/// `BOOL PrivilegedServiceAuditAlarmW(LPCWSTR SubsystemName, LPCWSTR
/// ServiceName, HANDLE ClientToken, PPRIVILEGE_SET Privileges, BOOL
/// AccessGranted)`: no token has the audit privilege it takes, as for
/// kernelbase's audits (D1281).
#[unsafe(no_mangle)]
pub extern "system" fn PrivilegedServiceAuditAlarmW(
    _subsystem: GuestPtr<u16>,
    _service: GuestPtr<u16>,
    _token: Handle,
    _privileges: GuestPtr<PrivilegeSet>,
    _granted: u32,
) -> u32 {
    fail(error::PRIVILEGE_NOT_HELD)
}

/// `BOOL PrivilegedServiceAuditAlarmA(...)`.
#[unsafe(no_mangle)]
pub extern "system" fn PrivilegedServiceAuditAlarmA(
    _subsystem: GuestPtr<u8>,
    _service: GuestPtr<u8>,
    _token: Handle,
    _privileges: GuestPtr<PrivilegeSet>,
    _granted: u32,
) -> u32 {
    fail(error::PRIVILEGE_NOT_HELD)
}
