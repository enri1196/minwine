//! The exports of DLLs that gdi32 does not import: found by name when they are
//! needed, as Windows' gdi32 does with `opengl32.dll`.

use nt_types::NtStatus;
use nt_types::abi::{AnsiString, BuffPtr, UnicodeString};

use crate::imports as k;
use crate::ptr::{GuestFn, GuestPtr, Signature};

/// An `HMODULE`: where the DLL is.
pub type Module = GuestPtr<u8>;

/// `name` in UTF-16.
pub const fn units<const N: usize>(name: &[u8; N]) -> [u16; N] {
    let mut w = [0u16; N];
    let mut i = 0;
    while i < N {
        w[i] = name[i] as u16;
        i += 1;
    }
    w
}

/// The DLL `name`, with a reference more.
pub fn load(name: &[u16]) -> Result<Module, NtStatus> {
    let mut us = UnicodeString::counted(BuffPtr::of(name), name.len());
    let mut module = Module::null();
    let status = k::LdrLoadDll(GuestPtr::null(), GuestPtr::null(), GuestPtr::of(&mut us), GuestPtr::of(&mut module));
    if status == 0 { Ok(module) } else { Err(NtStatus(status)) }
}

/// The export `name` of `module`, a function of signature `F`.
pub fn export<F: Signature>(module: Module, name: &str) -> Result<GuestFn<F>, NtStatus> {
    let mut a = AnsiString {
        length: name.len() as u16,
        maximum_length: name.len() as u16,
        buffer: BuffPtr::of(name.as_bytes()),
    };
    let mut at = GuestPtr::<u8>::null();
    let status = k::LdrGetProcedureAddress(module, GuestPtr::of(&mut a), 0, GuestPtr::of(&mut at));
    if status != 0 {
        return Err(NtStatus(status));
    }
    if at.is_null() { Err(NtStatus::PROCEDURE_NOT_FOUND) } else { Ok(GuestFn::new(at.addr())) }
}
