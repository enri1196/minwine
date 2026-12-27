//! Which API sets there are (D1277): the loader's schema table, asked by
//! `ApiSetQueryApiSetPresence` and its kin.
//!
//! A contract is present when the schema gives it a host "usable in the
//! current execution environment" (Learn, `IsApiSetImplemented`): here a DLL
//! of System32, as a contract whose host minwine does not have cannot be
//! called.

use nt_types::abi::UnicodeString;
use nt_types::{NtStatus, Ptr, narrow, wide};

use crate::path::{RtlDoesFileExists_U, scratch};
use crate::ptr::{self, GuestPtr, GuestSlice, write_u8};
use crate::searchpath::RtlGetNtSystemRoot;
use crate::strings::us_units;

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
    let root = wide(RtlGetNtSystemRoot());
    let (n, dir) = (ptr::wcslen(root), r"\system32\");
    let Some(mut path) = scratch(n + dir.len() + name.len() + 1) else { return false };
    GuestSlice::new(GuestPtr::new(root), n).read_into(&mut path[..n]);
    for (o, u) in path[n..].iter_mut().zip(dir.bytes().chain(name.bytes()).chain([0])) {
        *o = u.into();
    }
    RtlDoesFileExists_U(narrow(path.as_ptr() as u64)) != 0
}

/// `NTSTATUS ApiSetQueryApiSetPresence(PCUNICODE_STRING Namespace, PBOOLEAN
/// Present)`
#[unsafe(no_mangle)]
pub extern "system" fn ApiSetQueryApiSetPresence(name: Ptr, present: Ptr) -> u32 {
    let mut known = 0u8;
    ApiSetQueryApiSetPresenceEx(name, narrow(ptr::addr_of(&mut known)), present)
}

/// `NTSTATUS ApiSetQueryApiSetPresenceEx(PCUNICODE_STRING Namespace, PBOOLEAN
/// IsInSchema, PBOOLEAN Present)`: a name that is no contract's is
/// `STATUS_INVALID_PARAMETER`, both answers FALSE (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn ApiSetQueryApiSetPresenceEx(name: Ptr, in_schema: Ptr, present: Ptr) -> u32 {
    let name = GuestPtr::<UnicodeString>::new(wide(name)).read();
    let found = presence(usize::from(name.length) / 2, us_units(name));
    let (known, here) = found.unwrap_or_default();
    write_u8(wide(in_schema), known.into());
    write_u8(wide(present), here.into());
    if found.is_some() { NtStatus::SUCCESS.to_raw() } else { NtStatus::INVALID_PARAMETER.to_raw() }
}

/// `NTSTATUS RtlIsApiSetImplemented(PCSTR ApiSetName)`: `STATUS_NOT_FOUND`
/// for a contract that is not here (inferred; phnt says only "an errant
/// status").
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsApiSetImplemented(name: Ptr) -> u32 {
    let name = wide(name);
    let n = ptr::strlen(name);
    let units = GuestSlice::new(GuestPtr::<u8>::new(name), n).iter().map(u16::from);
    match presence(n, units) {
        Some((_, true)) => NtStatus::SUCCESS.to_raw(),
        Some(_) => NtStatus::NOT_FOUND.to_raw(),
        None => NtStatus::INVALID_PARAMETER.to_raw(),
    }
}
