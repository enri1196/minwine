//! Our secur32.dll (M10 Witcher 3, D779): the Security Support Provider
//! Interface's dispatch tables, `InitSecurityInterfaceW` and `A`.
//!
//! REDGalaxy64.dll's libcurl (schannel) loads secur32 and takes its table
//! at `curl_global_init`; without one, initialisation fails and the game
//! aborts. Windows always has security packages (Negotiate, NTLM,
//! Kerberos, Schannel and others). minwine has none: a limit of
//! minwine's, not Windows behaviour. So every entry of the table is a
//! function that fails cleanly, and none is NULL but the four Learn calls
//! reserved:
//!
//! - `EnumerateSecurityPackages` lists no package (`SEC_E_OK`, a count of
//!   0 and a NULL list);
//! - the calls that name a package (`AcquireCredentialsHandle`,
//!   `QuerySecurityPackageInfo`, `ImportSecurityContext`,
//!   `ChangeAccountPassword`) answer `SEC_E_SECPKG_NOT_FOUND`, Learn's code
//!   for a package that is not installed;
//! - the calls on a credentials or context handle answer
//!   `SEC_E_INVALID_HANDLE`: no handle can exist;
//! - `FreeContextBuffer` has nothing to free (`SEC_E_OK`).
//!
//! The tables' `dwVersion` is 1, as Windows' W and A tables have (native
//! run 48553838401, D784); minwine's slots run to the version-5 layout.
//! Windows leaves two of the named function slots NULL; which two is not
//! yet observed (m10_witcher_imports prints them), so minwine fills every
//! slot but the four reserved ones (inferred). The A and W tables share
//! the functions: none reads a string.

#![no_std]
#![allow(non_snake_case)]

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use guest_common::fn_addr as f;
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
/// 0: not filled; 1: being filled; 2: filled.
static FILLED: AtomicU32 = AtomicU32::new(0);

fn table() -> SecurityFunctionTable {
    SecurityFunctionTable {
        version: VERSION,
        version_pad: 0,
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
        reserved3: 0,
        reserved4: 0,
        export_security_context: f!(on_handle4),
        import_security_context: f!(import_security_context),
        add_credentials: f!(on_handle8),
        reserved8: 0,
        query_security_context_token: f!(on_handle2),
        encrypt_message: f!(on_handle4),
        decrypt_message: f!(on_handle4),
        set_context_attributes: f!(on_handle4),
        set_credentials_attributes: f!(on_handle4),
        change_account_password: f!(change_account_password),
        query_context_attributes_ex: f!(on_handle4),
        query_credentials_attributes_ex: f!(on_handle4),
    }
}

/// The address of `slots`, filled with [`table`] once for the process.
fn filled(slots: &'static [AtomicU64; 32]) -> u64 {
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

/// `EnumerateSecurityPackages(unsigned long *pcPackages, PSecPkgInfo
/// *ppPackageInfo)`: no package.
extern "system" fn enumerate_security_packages(count: u64, info: u64) -> u32 {
    if count != 0 {
        ptr::write_u32(count, 0);
    }
    if info != 0 {
        GuestPtr::<u64>::new(info).write(0);
    }
    SEC_E_OK
}

/// `QuerySecurityPackageInfo(SEC_CHAR *pszPackageName, PSecPkgInfo
/// *ppPackageInfo)`: no package of that name.
extern "system" fn query_security_package_info(_name: u64, info: u64) -> u32 {
    if info != 0 {
        GuestPtr::<u64>::new(info).write(0);
    }
    SEC_E_SECPKG_NOT_FOUND
}

/// `AcquireCredentialsHandle(pszPrincipal, pszPackage, fCredentialUse,
/// pvLogonId, pAuthData, pGetKeyFn, pvGetKeyArgument, phCredential,
/// ptsExpiry)`: no package of that name.
extern "system" fn acquire_credentials_handle(
    _principal: u64,
    _package: u64,
    _usage: u32,
    _logon_id: u64,
    _auth: u64,
    _get_key: u64,
    _get_key_arg: u64,
    _credential: u64,
    _expiry: u64,
) -> u32 {
    SEC_E_SECPKG_NOT_FOUND
}

/// `ImportSecurityContext(pszPackage, pPackedContext, Token, phContext)`.
extern "system" fn import_security_context(_package: u64, _packed: u64, _token: u64, _context: u64) -> u32 {
    SEC_E_SECPKG_NOT_FOUND
}

/// `ChangeAccountPassword(pszPackageName, pszDomainName, pszAccountName,
/// pszOldPassword, pszNewPassword, bImpersonating, dwReserved, pOutput)`.
#[allow(clippy::too_many_arguments)]
extern "system" fn change_account_password(
    _package: u64,
    _domain: u64,
    _account: u64,
    _old: u64,
    _new: u64,
    _impersonating: u32,
    _reserved: u32,
    _output: u64,
) -> u32 {
    SEC_E_SECPKG_NOT_FOUND
}

/// `FreeContextBuffer(PVOID pvContextBuffer)`: nothing was handed out.
extern "system" fn free_context_buffer(_buffer: u64) -> u32 {
    SEC_E_OK
}

// The calls on a credentials or context handle, by their number of
// arguments (x64's convention lets the callee ignore the ones it does not
// name): no handle exists.

/// `FreeCredentialsHandle`, `DeleteSecurityContext`,
/// `ImpersonateSecurityContext`, `RevertSecurityContext`.
extern "system" fn on_handle1(_handle: u64) -> u32 {
    SEC_E_INVALID_HANDLE
}

/// `CompleteAuthToken`, `ApplyControlToken`, `QuerySecurityContextToken`.
extern "system" fn on_handle2(_handle: u64, _b: u64) -> u32 {
    SEC_E_INVALID_HANDLE
}

/// `QueryCredentialsAttributes`, `QueryContextAttributes`.
extern "system" fn on_handle3(_handle: u64, _attribute: u32, _buffer: u64) -> u32 {
    SEC_E_INVALID_HANDLE
}

/// `MakeSignature`, `VerifySignature`, `EncryptMessage`, `DecryptMessage`,
/// `ExportSecurityContext`, `SetContextAttributes`,
/// `SetCredentialsAttributes`, `QueryContextAttributesEx`,
/// `QueryCredentialsAttributesEx`.
extern "system" fn on_handle4(_handle: u64, _b: u64, _c: u64, _d: u64) -> u32 {
    SEC_E_INVALID_HANDLE
}

/// `AddCredentials`.
#[allow(clippy::too_many_arguments)]
extern "system" fn on_handle8(_h: u64, _b: u64, _c: u64, _d: u32, _e: u64, _f: u64, _g: u64, _i: u64) -> u32 {
    SEC_E_INVALID_HANDLE
}

/// `AcceptSecurityContext`.
#[allow(clippy::too_many_arguments)]
extern "system" fn on_handle9(_h: u64, _b: u64, _c: u64, _d: u32, _e: u32, _f: u64, _g: u64, _i: u64, _j: u64) -> u32 {
    SEC_E_INVALID_HANDLE
}

/// `InitializeSecurityContext`.
#[allow(clippy::too_many_arguments)]
extern "system" fn on_handle12(
    _h: u64,
    _b: u64,
    _c: u64,
    _d: u32,
    _e: u32,
    _f: u32,
    _g: u64,
    _i: u32,
    _j: u64,
    _k: u64,
    _l: u64,
    _m: u64,
) -> u32 {
    SEC_E_INVALID_HANDLE
}
