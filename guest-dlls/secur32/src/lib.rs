//! Our secur32.dll (M10 target program, D779): the Security Support Provider
//! Interface's dispatch tables, `InitSecurityInterfaceW` and `A`.
//!
//! a third-party DLL's a third-party DLL (schannel) loads secur32 and takes its table
//! at `curl_global_init`; without one, initialisation fails and the game
//! aborts. Windows always has security packages (Negotiate, NTLM,
//! Kerberos, Schannel and others). minwine has none: a limit of
//! minwine's, not Windows behaviour. So every function of the table fails
//! cleanly:
//!
//! - `EnumerateSecurityPackages` lists no package (`SEC_E_OK`, a count of
//!   0 and a NULL list);
//! - the calls that name a package (`AcquireCredentialsHandle`,
//!   `QuerySecurityPackageInfo`, `ImportSecurityContext`) answer
//!   `SEC_E_SECPKG_NOT_FOUND`, Learn's code
//!   for a package that is not installed;
//! - the calls on a credentials or context handle answer
//!   `SEC_E_INVALID_HANDLE`: no handle can exist;
//! - `FreeContextBuffer` has nothing to free (`SEC_E_OK`).
//!
//! The tables are Windows' version-1 tables (native runs 48553838401 and
//! 48571346960, D784, D786): `dwVersion` 1, and the slots NULL where
//! Windows' are, 5, 23 and 27 to 31 counted after `dwVersion`. Those are
//! `Reserved2`, `Reserved8` and the five functions later versions added
//! (`SetContextAttributes`, version 2; `SetCredentialsAttributes`, 3;
//! `ChangeAccountPassword`, 4; `QueryContextAttributesEx` and
//! `QueryCredentialsAttributesEx`, 5), which a version-1 table does not
//! have. Windows fills `Reserved3` and `Reserved4` (slots 18 and 19), once
//! `SealMessage` and `UnsealMessage`; here they fail on the handle as
//! `EncryptMessage` and `DecryptMessage` do (what Windows' do is
//! inferred). The A and W tables share the functions: none reads a
//! string.
//!
//! `GetComputerObjectNameW` and `A` (D1196) answer for a computer that is in
//! no domain, which minwine's always is.

#![no_std]
#![allow(non_snake_case)]

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use nt_types::{Ptr, SPtr};

use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::SecurityFunctionTable;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const SEC_E_OK: u32 = 0;
/// `SEC_E_INVALID_HANDLE`.
const SEC_E_INVALID_HANDLE: u32 = 0x8009_0301;
/// `SEC_E_SECPKG_NOT_FOUND`.
const SEC_E_SECPKG_NOT_FOUND: u32 = 0x8009_0305;
/// `SECURITY_SUPPORT_PROVIDER_INTERFACE_VERSION`, Windows' (observed, D784).
const VERSION: u32 = 1;

/// The tables' storage: `SecurityFunctionTable`'s 256 bytes each.
static TABLE_W: [AtomicU64; 32] = [const { AtomicU64::new(0) }; 32];
static TABLE_A: [AtomicU64; 32] = [const { AtomicU64::new(0) }; 32];
/// The address of one of this DLL's functions, as a table slot.
macro_rules! f {
    ($f:path) => {
        nt_types::narrow(guest_common::fn_addr!($f))
    };
}

/// 0: not filled; 1: being filled; 2: filled.
static FILLED: AtomicU32 = AtomicU32::new(0);

fn table() -> SecurityFunctionTable {
    SecurityFunctionTable {
        version: VERSION,
        version_pad: [0; nt_types::pick(4, 0)],
        enumerate_security_packages: f!(enumerate_security_packages),
        query_credentials_attributes: f!(on_handle3),
        acquire_credentials_handle: f!(acquire_credentials_handle),
        free_credentials_handle: f!(on_handle1),
        reserved2: 0,
        initialize_security_context: f!(on_handle12),
        accept_security_context: f!(on_handle9),
        complete_auth_token: f!(on_handle2),
        delete_security_context: f!(on_handle1),
        apply_control_token: f!(on_handle2),
        query_context_attributes: f!(on_handle3),
        impersonate_security_context: f!(on_handle1),
        revert_security_context: f!(on_handle1),
        make_signature: f!(on_handle4),
        verify_signature: f!(on_handle4),
        free_context_buffer: f!(free_context_buffer),
        query_security_package_info: f!(query_security_package_info),
        reserved3: f!(on_handle4),
        reserved4: f!(on_handle4),
        export_security_context: f!(on_handle4),
        import_security_context: f!(import_security_context),
        add_credentials: f!(on_handle8),
        reserved8: 0,
        query_security_context_token: f!(on_handle2),
        encrypt_message: f!(on_handle4),
        decrypt_message: f!(on_handle4),
        set_context_attributes: 0,
        set_credentials_attributes: 0,
        change_account_password: 0,
        query_context_attributes_ex: 0,
        query_credentials_attributes_ex: 0,
    }
}

/// The address of `slots`, filled with [`table`] once for the process.
fn filled(slots: &'static [AtomicU64; 32]) -> u64 {
    let _whole = guest_common::sync::NoStop::new();
    loop {
        match FILLED.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => {
                for t in [&TABLE_W, &TABLE_A] {
                    GuestPtr::<SecurityFunctionTable>::new(t.as_ptr() as u64).write(table());
                }
                FILLED.store(2, Ordering::Release);
                break;
            }
            Err(2) => break,
            Err(_) => core::hint::spin_loop(),
        }
    }
    slots.as_ptr() as u64
}

/// `PSecurityFunctionTableW InitSecurityInterfaceW(void)`.
#[unsafe(no_mangle)]
pub extern "system" fn InitSecurityInterfaceW() -> u64 {
    filled(&TABLE_W)
}

/// `PSecurityFunctionTableA InitSecurityInterfaceA(void)`.
#[unsafe(no_mangle)]
pub extern "system" fn InitSecurityInterfaceA() -> u64 {
    filled(&TABLE_A)
}

/// `BOOLEAN GetComputerObjectNameW(EXTENDED_NAME_FORMAT NameFormat, LPWSTR
/// lpNameBuffer, PULONG nSize)`: the computer's name in its domain. It is in
/// none: FALSE with `ERROR_CANT_ACCESS_DOMAIN_INFO` (the error Learn lists
/// for a domain that cannot be asked; that a computer without one gives it is
/// inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetComputerObjectNameW(_format: u32, _name: Ptr, _size: Ptr) -> u32 {
    const ERROR_CANT_ACCESS_DOMAIN_INFO: u32 = 1351;
    ptr::set_last_error(ERROR_CANT_ACCESS_DOMAIN_INFO);
    0
}

/// `GetComputerObjectNameA`: as [`GetComputerObjectNameW`].
#[unsafe(no_mangle)]
pub extern "system" fn GetComputerObjectNameA(format: u32, name: Ptr, size: Ptr) -> u32 {
    GetComputerObjectNameW(format, name, size)
}

/// `EnumerateSecurityPackages(unsigned long *pcPackages, PSecPkgInfo
/// *ppPackageInfo)`: no package.
extern "system" fn enumerate_security_packages(count: Ptr, info: Ptr) -> u32 {
    let count = nt_types::wide(count);
    let info = nt_types::wide(info);
    if count != 0 {
        ptr::write_u32(count, 0);
    }
    if info != 0 {
        ptr::write_ptr(info, 0);
    }
    SEC_E_OK
}

/// `QuerySecurityPackageInfo(SEC_CHAR *pszPackageName, PSecPkgInfo
/// *ppPackageInfo)`: no package of that name.
extern "system" fn query_security_package_info(_name: Ptr, info: Ptr) -> u32 {
    let info = nt_types::wide(info);
    if info != 0 {
        ptr::write_ptr(info, 0);
    }
    SEC_E_SECPKG_NOT_FOUND
}

/// `AcquireCredentialsHandle(pszPrincipal, pszPackage, fCredentialUse,
/// pvLogonId, pAuthData, pGetKeyFn, pvGetKeyArgument, phCredential,
/// ptsExpiry)`: no package of that name.
extern "system" fn acquire_credentials_handle(
    _principal: Ptr,
    _package: Ptr,
    _usage: u32,
    _logon_id: Ptr,
    _auth: Ptr,
    _get_key: Ptr,
    _get_key_arg: Ptr,
    _credential: Ptr,
    _expiry: Ptr,
) -> u32 {
    SEC_E_SECPKG_NOT_FOUND
}

/// `ImportSecurityContext(pszPackage, pPackedContext, Token, phContext)`.
extern "system" fn import_security_context(_package: Ptr, _packed: Ptr, _token: SPtr, _context: Ptr) -> u32 {
    SEC_E_SECPKG_NOT_FOUND
}

/// `FreeContextBuffer(PVOID pvContextBuffer)`: nothing was handed out.
extern "system" fn free_context_buffer(_buffer: Ptr) -> u32 {
    SEC_E_OK
}

// The calls on a credentials or context handle, by their number of
// arguments, which x86's callee pops: no handle exists.

/// `FreeCredentialsHandle`, `DeleteSecurityContext`,
/// `ImpersonateSecurityContext`, `RevertSecurityContext`.
extern "system" fn on_handle1(_handle: SPtr) -> u32 {
    SEC_E_INVALID_HANDLE
}

/// `CompleteAuthToken`, `ApplyControlToken`, `QuerySecurityContextToken`.
extern "system" fn on_handle2(_handle: SPtr, _b: Ptr) -> u32 {
    SEC_E_INVALID_HANDLE
}

/// `QueryCredentialsAttributes`, `QueryContextAttributes`.
extern "system" fn on_handle3(_handle: SPtr, _attribute: u32, _buffer: Ptr) -> u32 {
    SEC_E_INVALID_HANDLE
}

/// `MakeSignature`, `VerifySignature`, `EncryptMessage`, `DecryptMessage`,
/// `ExportSecurityContext`, and `Reserved3` and `Reserved4` (D786).
extern "system" fn on_handle4(_handle: SPtr, _b: Ptr, _c: Ptr, _d: Ptr) -> u32 {
    SEC_E_INVALID_HANDLE
}

/// `AddCredentials`.
#[allow(clippy::too_many_arguments)]
extern "system" fn on_handle8(_h: SPtr, _b: Ptr, _c: Ptr, _d: u32, _e: Ptr, _f: Ptr, _g: Ptr, _i: Ptr) -> u32 {
    SEC_E_INVALID_HANDLE
}

/// `AcceptSecurityContext`.
#[allow(clippy::too_many_arguments)]
extern "system" fn on_handle9(_h: SPtr, _b: Ptr, _c: Ptr, _d: u32, _e: u32, _f: Ptr, _g: Ptr, _i: Ptr, _j: Ptr) -> u32 {
    SEC_E_INVALID_HANDLE
}

/// `InitializeSecurityContext`.
#[allow(clippy::too_many_arguments)]
extern "system" fn on_handle12(
    _h: SPtr,
    _b: Ptr,
    _c: Ptr,
    _d: u32,
    _e: u32,
    _f: u32,
    _g: Ptr,
    _i: u32,
    _j: Ptr,
    _k: Ptr,
    _l: Ptr,
    _m: Ptr,
) -> u32 {
    SEC_E_INVALID_HANDLE
}
