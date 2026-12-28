//! Which API sets there are (D1277): the loader's schema table, asked by
//! `ApiSetQueryApiSetPresence` and its kin.
//!
//! A contract is present when the schema gives it a host "usable in the
//! current execution environment" (Learn, `IsApiSetImplemented`): here a DLL
//! of System32, as a contract whose host minwine does not have cannot be
//! called.

use nt_types::NtStatus;
use nt_types::abi::UnicodeString;

use crate::path;
use crate::ptr::{GuestPtr, GuestSlice, strlen};
use crate::searchpath::system_root;
use crate::text::{collected, counted};

/// The longest contract name looked at; none in the schema comes near.
const MAX_NAME: usize = 256;

/// Whether the schema has the contract of `n` units `name`, and whether its
/// host is here; `None` for what is no contract name.
fn presence(n: usize, name: impl Iterator<Item = u16>) -> Option<(bool, bool)> {
    let mut text = [0u8; MAX_NAME];
    let text = text.get_mut(..n)?;
    for (t, u) in text.iter_mut().zip(name) {
        *t = u8::try_from(u).ok().filter(u8::is_ascii_graphic)?;
    }
    let text = str::from_utf8(text).ok().filter(|t| rtl::apiset::is_api_set_name(t))?;
    let entry = rtl::apiset::lookup(text);
    Some((entry.is_some(), entry.and_then(|e| e.host).is_some_and(in_system32)))
}

/// Is there a DLL `name` in System32?
fn in_system32(name: &str) -> bool {
    let units = system_root().iter().chain(r"\system32\".encode_utf16()).chain(name.encode_utf16());
    collected(units).is_ok_and(|path| path::exists(&path))
}

/// `NTSTATUS ApiSetQueryApiSetPresence(PCUNICODE_STRING Namespace, PBOOLEAN
/// Present)`
#[unsafe(no_mangle)]
pub extern "system" fn ApiSetQueryApiSetPresence(name: GuestPtr<UnicodeString>, present: GuestPtr<u8>) -> NtStatus {
    let mut known = 0u8;
    ApiSetQueryApiSetPresenceEx(name, GuestPtr::of(&mut known), present)
}

/// `NTSTATUS ApiSetQueryApiSetPresenceEx(PCUNICODE_STRING Namespace, PBOOLEAN
/// IsInSchema, PBOOLEAN Present)`: a name that is no contract's is
/// `STATUS_INVALID_PARAMETER`, both answers FALSE (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn ApiSetQueryApiSetPresenceEx(
    name: GuestPtr<UnicodeString>,
    in_schema: GuestPtr<u8>,
    present: GuestPtr<u8>,
) -> NtStatus {
    let name = counted(name.read());
    let found = presence(name.len(), name.iter());
    let (known, here) = found.unwrap_or_default();
    in_schema.write(known.into());
    present.write(here.into());
    if found.is_some() { NtStatus::SUCCESS } else { NtStatus::INVALID_PARAMETER }
}

/// `NTSTATUS RtlIsApiSetImplemented(PCSTR ApiSetName)`: `STATUS_NOT_FOUND`
/// for a contract that is not here, `STATUS_INVALID_PARAMETER` for what is no
/// contract's name, which one with `.dll` is not (native run 52290304004).
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsApiSetImplemented(name: GuestPtr<u8>) -> NtStatus {
    let n = strlen(name.addr()); // raw-address: `strlen` has numbers
    let units = GuestSlice::new(name, n).iter().map(u16::from);
    if units.clone().any(|u| u == u16::from(b'.')) {
        return NtStatus::INVALID_PARAMETER;
    }
    match presence(n, units) {
        Some((_, true)) => NtStatus::SUCCESS,
        Some(_) => NtStatus::NOT_FOUND,
        None => NtStatus::INVALID_PARAMETER,
    }
}
