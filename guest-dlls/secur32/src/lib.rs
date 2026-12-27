//! Our secur32.dll (M10 target program, D779, D1420): the Security Support
//! Provider Interface's dispatch tables, `InitSecurityInterfaceW` and `A`.
//!
//! A game's network library (over schannel) loads secur32 and takes its table
//! when it starts; without one, that fails and the game aborts. Windows
//! always has security packages (Negotiate, NTLM, Kerberos, Schannel and
//! others). minwine has none: a limit of minwine's, not Windows behaviour. So
//! every function of the [`table`] fails cleanly:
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
//! inferred). The tables lie in the DLL's writable data, for a program that
//! puts functions of its own in them (that Windows' are writable is
//! inferred).
//!
//! `GetComputerObjectNameW` and `A` (D1196) answer for a computer that is in
//! no domain, which minwine's always is.

#![no_std]
#![allow(non_snake_case)]

mod table;

use guest_common::ptr::{self, GuestPtr, Heads};

use crate::table::FunctionTable;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

/// The program's pointer to a table.
fn given<C>(table: &'static Heads<FunctionTable<C>>) -> GuestPtr<FunctionTable<C>> {
    ptr::start_of(core::slice::from_ref(table)).cast()
}

/// `PSecurityFunctionTableW InitSecurityInterfaceW(void)`.
#[unsafe(no_mangle)]
pub extern "system" fn InitSecurityInterfaceW() -> GuestPtr<FunctionTable<u16>> {
    given(&table::WIDE)
}

/// `PSecurityFunctionTableA InitSecurityInterfaceA(void)`.
#[unsafe(no_mangle)]
pub extern "system" fn InitSecurityInterfaceA() -> GuestPtr<FunctionTable<u8>> {
    given(&table::ANSI)
}

/// The computer's name in its domain. It is in none: FALSE with
/// `ERROR_CANT_ACCESS_DOMAIN_INFO` (the error Learn lists for a domain that
/// cannot be asked; that a computer without one gives it is inferred).
fn no_domain() -> u32 {
    const ERROR_CANT_ACCESS_DOMAIN_INFO: u32 = 1351;
    ptr::set_last_error(ERROR_CANT_ACCESS_DOMAIN_INFO);
    0
}

/// `BOOLEAN GetComputerObjectNameW(EXTENDED_NAME_FORMAT NameFormat, LPWSTR
/// lpNameBuffer, PULONG nSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetComputerObjectNameW(_format: u32, _name: GuestPtr<u16>, _size: GuestPtr<u32>) -> u32 {
    no_domain()
}

/// `BOOLEAN GetComputerObjectNameA(EXTENDED_NAME_FORMAT NameFormat, LPSTR
/// lpNameBuffer, PULONG nSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetComputerObjectNameA(_format: u32, _name: GuestPtr<u8>, _size: GuestPtr<u32>) -> u32 {
    no_domain()
}
