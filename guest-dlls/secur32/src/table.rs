//! The dispatch tables' layout and the functions in them. A table's
//! functions have their signatures of `sspi.h`; its character `C` is `u16`
//! in the W table and `u8` in the A one.

use core::mem::offset_of;

use guest_common::ptr::{GuestPtr, Heads};
use nt_types::abi::SecurityFunctionTable;

/// The `SECURITY_STATUS` codes that these functions answer (`winerror.h`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum SecurityStatus {
    /// `SEC_E_OK`.
    Ok = 0,
    /// `SEC_E_INVALID_HANDLE`.
    InvalidHandle = 0x8009_0301,
    /// `SEC_E_SECPKG_NOT_FOUND`.
    PackageNotFound = 0x8009_0305,
}

/// A `CredHandle`, two words that a package fills in.
pub struct CredHandle;
/// A `CtxtHandle`, of the same layout and another kind.
pub struct CtxtHandle;
/// A `SecBufferDesc`.
pub struct BufferDesc;
/// A `SecBuffer`.
pub struct Buffer;
/// A `SecPkgInfoW` or `SecPkgInfoA`.
pub struct PackageInfo<C>(C);
/// Code of the type `SEC_GET_KEY_FN`.
pub struct GetKeyFn;
/// A `TimeStamp`.
type TimeStamp = i64;
/// A `HANDLE` to a token, which no function here gives or reads.
type Token = nt_types::SPtr;

// The types of a table's functions, whose names say what they are for.

type EnumeratePackages<C> = extern "system" fn(GuestPtr<u32>, GuestPtr<GuestPtr<PackageInfo<C>>>) -> SecurityStatus;
type QueryCredentials = extern "system" fn(GuestPtr<CredHandle>, u32, GuestPtr<u8>) -> SecurityStatus;
type AcquireCredentials<C> = extern "system" fn(
    GuestPtr<C>,
    GuestPtr<C>,
    u32,
    GuestPtr<u8>,
    GuestPtr<u8>,
    GuestPtr<GetKeyFn>,
    GuestPtr<u8>,
    GuestPtr<CredHandle>,
    GuestPtr<TimeStamp>,
) -> SecurityStatus;
type FreeCredentials = extern "system" fn(GuestPtr<CredHandle>) -> SecurityStatus;
type InitializeContext<C> = extern "system" fn(
    GuestPtr<CredHandle>,
    GuestPtr<CtxtHandle>,
    GuestPtr<C>,
    u32,
    u32,
    u32,
    GuestPtr<BufferDesc>,
    u32,
    GuestPtr<CtxtHandle>,
    GuestPtr<BufferDesc>,
    GuestPtr<u32>,
    GuestPtr<TimeStamp>,
) -> SecurityStatus;
type AcceptContext = extern "system" fn(
    GuestPtr<CredHandle>,
    GuestPtr<CtxtHandle>,
    GuestPtr<BufferDesc>,
    u32,
    u32,
    GuestPtr<CtxtHandle>,
    GuestPtr<BufferDesc>,
    GuestPtr<u32>,
    GuestPtr<TimeStamp>,
) -> SecurityStatus;
type OnContext = extern "system" fn(GuestPtr<CtxtHandle>) -> SecurityStatus;
type ContextToken = extern "system" fn(GuestPtr<CtxtHandle>, GuestPtr<BufferDesc>) -> SecurityStatus;
type QueryContext = extern "system" fn(GuestPtr<CtxtHandle>, u32, GuestPtr<u8>) -> SecurityStatus;
type Protect = extern "system" fn(GuestPtr<CtxtHandle>, u32, GuestPtr<BufferDesc>, u32) -> SecurityStatus;
type Unprotect = extern "system" fn(GuestPtr<CtxtHandle>, GuestPtr<BufferDesc>, u32, GuestPtr<u32>) -> SecurityStatus;
type FreeBuffer = extern "system" fn(GuestPtr<u8>) -> SecurityStatus;
type QueryPackage<C> = extern "system" fn(GuestPtr<C>, GuestPtr<GuestPtr<PackageInfo<C>>>) -> SecurityStatus;
type ExportContext = extern "system" fn(GuestPtr<CtxtHandle>, u32, GuestPtr<Buffer>, GuestPtr<Token>) -> SecurityStatus;
type ImportContext<C> =
    extern "system" fn(GuestPtr<C>, GuestPtr<Buffer>, Token, GuestPtr<CtxtHandle>) -> SecurityStatus;
type AddCredentials<C> = extern "system" fn(
    GuestPtr<CredHandle>,
    GuestPtr<C>,
    GuestPtr<C>,
    u32,
    GuestPtr<u8>,
    GuestPtr<GetKeyFn>,
    GuestPtr<u8>,
    GuestPtr<TimeStamp>,
) -> SecurityStatus;
type QueryToken = extern "system" fn(GuestPtr<CtxtHandle>, GuestPtr<Token>) -> SecurityStatus;

/// `SecurityFunctionTableW` or `A`.
#[repr(C)]
pub struct FunctionTable<C: 'static> {
    version: u32,
    enumerate_security_packages: EnumeratePackages<C>,
    query_credentials_attributes: QueryCredentials,
    acquire_credentials_handle: AcquireCredentials<C>,
    free_credentials_handle: FreeCredentials,
    reserved2: GuestPtr<()>,
    initialize_security_context: InitializeContext<C>,
    accept_security_context: AcceptContext,
    complete_auth_token: ContextToken,
    delete_security_context: OnContext,
    apply_control_token: ContextToken,
    query_context_attributes: QueryContext,
    impersonate_security_context: OnContext,
    revert_security_context: OnContext,
    make_signature: Protect,
    verify_signature: Unprotect,
    free_context_buffer: FreeBuffer,
    query_security_package_info: QueryPackage<C>,
    reserved3: Protect,
    reserved4: Unprotect,
    export_security_context: ExportContext,
    import_security_context: ImportContext<C>,
    add_credentials: AddCredentials<C>,
    reserved8: GuestPtr<()>,
    query_security_context_token: QueryToken,
    encrypt_message: Protect,
    decrypt_message: Unprotect,
    /// `SetContextAttributes` and the four after it, which a version-1 table
    /// does not have.
    later: [GuestPtr<()>; 5],
}

/// Every field lies where `sspi.h` has it.
macro_rules! same_places {
    ($($f:ident)*) => {
        const _: () = {
            assert!(size_of::<FunctionTable<u16>>() == size_of::<SecurityFunctionTable>());
            $( assert!(offset_of!(FunctionTable<u16>, $f) == offset_of!(SecurityFunctionTable, $f)); )*
            assert!(offset_of!(FunctionTable<u16>, later) == offset_of!(SecurityFunctionTable, set_context_attributes));
        };
    };
}

same_places! {
    version enumerate_security_packages query_credentials_attributes acquire_credentials_handle
    free_credentials_handle reserved2 initialize_security_context accept_security_context complete_auth_token
    delete_security_context apply_control_token query_context_attributes impersonate_security_context
    revert_security_context make_signature verify_signature free_context_buffer query_security_package_info
    reserved3 reserved4 export_security_context import_security_context add_credentials reserved8
    query_security_context_token encrypt_message decrypt_message
}

/// A table's words, which the program reads and may replace. The image holds
/// them filled in, so that no thread has to wait for another's filling.
pub static WIDE: Heads<FunctionTable<u16>> = Heads::new(FunctionTable::new());
pub static ANSI: Heads<FunctionTable<u8>> = Heads::new(FunctionTable::new());

/// `SECURITY_SUPPORT_PROVIDER_INTERFACE_VERSION`, Windows' (observed, D784).
const VERSION: u32 = 1;

impl<C> FunctionTable<C> {
    const fn new() -> FunctionTable<C> {
        FunctionTable {
            version: VERSION,
            enumerate_security_packages,
            query_credentials_attributes,
            acquire_credentials_handle,
            free_credentials_handle,
            reserved2: GuestPtr::null(),
            initialize_security_context,
            accept_security_context,
            complete_auth_token: context_token,
            delete_security_context: on_context,
            apply_control_token: context_token,
            query_context_attributes,
            impersonate_security_context: on_context,
            revert_security_context: on_context,
            make_signature: protect,
            verify_signature: unprotect,
            free_context_buffer,
            query_security_package_info,
            reserved3: protect,
            reserved4: unprotect,
            export_security_context,
            import_security_context,
            add_credentials,
            reserved8: GuestPtr::null(),
            query_security_context_token,
            encrypt_message: protect,
            decrypt_message: unprotect,
            later: [GuestPtr::null(); 5],
        }
    }
}

/// `EnumerateSecurityPackages(pcPackages, ppPackageInfo)`: no package.
extern "system" fn enumerate_security_packages<C>(
    count: GuestPtr<u32>,
    info: GuestPtr<GuestPtr<PackageInfo<C>>>,
) -> SecurityStatus {
    if !count.is_null() {
        count.write(0);
    }
    if !info.is_null() {
        info.write(GuestPtr::null());
    }
    SecurityStatus::Ok
}

/// `QuerySecurityPackageInfo(pszPackageName, ppPackageInfo)`: no package of
/// that name.
extern "system" fn query_security_package_info<C>(
    _name: GuestPtr<C>,
    info: GuestPtr<GuestPtr<PackageInfo<C>>>,
) -> SecurityStatus {
    if !info.is_null() {
        info.write(GuestPtr::null());
    }
    SecurityStatus::PackageNotFound
}

/// `AcquireCredentialsHandle(pszPrincipal, pszPackage, fCredentialUse,
/// pvLogonId, pAuthData, pGetKeyFn, pvGetKeyArgument, phCredential,
/// ptsExpiry)`: no package of that name.
#[allow(clippy::too_many_arguments)]
extern "system" fn acquire_credentials_handle<C>(
    _principal: GuestPtr<C>,
    _package: GuestPtr<C>,
    _use: u32,
    _logon_id: GuestPtr<u8>,
    _auth_data: GuestPtr<u8>,
    _get_key: GuestPtr<GetKeyFn>,
    _get_key_argument: GuestPtr<u8>,
    _credential: GuestPtr<CredHandle>,
    _expiry: GuestPtr<TimeStamp>,
) -> SecurityStatus {
    SecurityStatus::PackageNotFound
}

/// `ImportSecurityContext(pszPackage, pPackedContext, Token, phContext)`.
extern "system" fn import_security_context<C>(
    _package: GuestPtr<C>,
    _packed: GuestPtr<Buffer>,
    _token: Token,
    _context: GuestPtr<CtxtHandle>,
) -> SecurityStatus {
    SecurityStatus::PackageNotFound
}

/// `FreeContextBuffer(pvContextBuffer)`: nothing was handed out.
extern "system" fn free_context_buffer(_buffer: GuestPtr<u8>) -> SecurityStatus {
    SecurityStatus::Ok
}

// The calls on a credentials or context handle: none exists.

/// `QueryCredentialsAttributes(phCredential, ulAttribute, pBuffer)`.
extern "system" fn query_credentials_attributes(
    _credential: GuestPtr<CredHandle>,
    _attribute: u32,
    _buffer: GuestPtr<u8>,
) -> SecurityStatus {
    SecurityStatus::InvalidHandle
}

/// `FreeCredentialsHandle(phCredential)`.
extern "system" fn free_credentials_handle(_credential: GuestPtr<CredHandle>) -> SecurityStatus {
    SecurityStatus::InvalidHandle
}

/// `AddCredentials(hCredentials, pszPrincipal, pszPackage, fCredentialUse,
/// pAuthData, pGetKeyFn, pvGetKeyArgument, ptsExpiry)`.
#[allow(clippy::too_many_arguments)]
extern "system" fn add_credentials<C>(
    _credentials: GuestPtr<CredHandle>,
    _principal: GuestPtr<C>,
    _package: GuestPtr<C>,
    _use: u32,
    _auth_data: GuestPtr<u8>,
    _get_key: GuestPtr<GetKeyFn>,
    _get_key_argument: GuestPtr<u8>,
    _expiry: GuestPtr<TimeStamp>,
) -> SecurityStatus {
    SecurityStatus::InvalidHandle
}

/// `InitializeSecurityContext(phCredential, phContext, pszTargetName,
/// fContextReq, Reserved1, TargetDataRep, pInput, Reserved2, phNewContext,
/// pOutput, pfContextAttr, ptsExpiry)`.
#[allow(clippy::too_many_arguments)]
extern "system" fn initialize_security_context<C>(
    _credential: GuestPtr<CredHandle>,
    _context: GuestPtr<CtxtHandle>,
    _target_name: GuestPtr<C>,
    _requirements: u32,
    _reserved1: u32,
    _data_representation: u32,
    _input: GuestPtr<BufferDesc>,
    _reserved2: u32,
    _new_context: GuestPtr<CtxtHandle>,
    _output: GuestPtr<BufferDesc>,
    _attributes: GuestPtr<u32>,
    _expiry: GuestPtr<TimeStamp>,
) -> SecurityStatus {
    SecurityStatus::InvalidHandle
}

/// `AcceptSecurityContext(phCredential, phContext, pInput, fContextReq,
/// TargetDataRep, phNewContext, pOutput, pfContextAttr, ptsExpiry)`.
#[allow(clippy::too_many_arguments)]
extern "system" fn accept_security_context(
    _credential: GuestPtr<CredHandle>,
    _context: GuestPtr<CtxtHandle>,
    _input: GuestPtr<BufferDesc>,
    _requirements: u32,
    _data_representation: u32,
    _new_context: GuestPtr<CtxtHandle>,
    _output: GuestPtr<BufferDesc>,
    _attributes: GuestPtr<u32>,
    _expiry: GuestPtr<TimeStamp>,
) -> SecurityStatus {
    SecurityStatus::InvalidHandle
}

/// `DeleteSecurityContext`, `ImpersonateSecurityContext` and
/// `RevertSecurityContext` `(phContext)`.
extern "system" fn on_context(_context: GuestPtr<CtxtHandle>) -> SecurityStatus {
    SecurityStatus::InvalidHandle
}

/// `CompleteAuthToken(phContext, pToken)` and `ApplyControlToken(phContext,
/// pInput)`.
extern "system" fn context_token(_context: GuestPtr<CtxtHandle>, _token: GuestPtr<BufferDesc>) -> SecurityStatus {
    SecurityStatus::InvalidHandle
}

/// `QueryContextAttributes(phContext, ulAttribute, pBuffer)`.
extern "system" fn query_context_attributes(
    _context: GuestPtr<CtxtHandle>,
    _attribute: u32,
    _buffer: GuestPtr<u8>,
) -> SecurityStatus {
    SecurityStatus::InvalidHandle
}

/// `MakeSignature` and `EncryptMessage` `(phContext, fQOP, pMessage,
/// MessageSeqNo)`, and `Reserved3` (D786).
extern "system" fn protect(
    _context: GuestPtr<CtxtHandle>,
    _quality: u32,
    _message: GuestPtr<BufferDesc>,
    _sequence: u32,
) -> SecurityStatus {
    SecurityStatus::InvalidHandle
}

/// `VerifySignature` and `DecryptMessage` `(phContext, pMessage,
/// MessageSeqNo, pfQOP)`, and `Reserved4` (D786).
extern "system" fn unprotect(
    _context: GuestPtr<CtxtHandle>,
    _message: GuestPtr<BufferDesc>,
    _sequence: u32,
    _quality: GuestPtr<u32>,
) -> SecurityStatus {
    SecurityStatus::InvalidHandle
}

/// `ExportSecurityContext(phContext, fFlags, pPackedContext, pToken)`.
extern "system" fn export_security_context(
    _context: GuestPtr<CtxtHandle>,
    _flags: u32,
    _packed: GuestPtr<Buffer>,
    _token: GuestPtr<Token>,
) -> SecurityStatus {
    SecurityStatus::InvalidHandle
}

/// `QuerySecurityContextToken(phContext, Token)`.
extern "system" fn query_security_context_token(
    _context: GuestPtr<CtxtHandle>,
    _token: GuestPtr<Token>,
) -> SecurityStatus {
    SecurityStatus::InvalidHandle
}
