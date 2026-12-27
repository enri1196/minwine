//! Domain credentials, and what is known of the servers they are for.

use nt_types::abi::{Credential as Raw, CredentialTargetInformation as TargetInfo};
use rtl::credential::{self as rules, Server, Text};

use super::vault::{Vault, all, save};
use super::{Given, INVALID_FLAGS, List, ListOut, maybe, not_null, record, text, view};
use crate::error::{Win32, done};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::store::{self, Bytes, Pack};

/// A `CREDENTIAL_TARGET_INFORMATION` of the program, as [`Server::put`]
/// writes it.
fn server(p: GuestPtr<TargetInfo>, ansi: bool) -> Result<Bytes, Win32> {
    const BAD: Win32 = Win32::INVALID_PARAMETER;
    not_null(p)?;
    let raw = p.read();
    let names = [
        raw.target_name,
        raw.netbios_server,
        raw.dns_server,
        raw.netbios_domain,
        raw.dns_domain,
        raw.dns_tree,
        raw.package,
    ];
    let string = |p| store::Text::of(ptr::field_at::<u8>(p), ansi);
    names.into_iter().for_each(|p| string(p).touch(rules::MAX_DOMAIN_TARGET));
    if raw.type_count as usize <= rules::MAX_TYPES {
        store::touch(GuestSlice::new(ptr::field_at::<u8>(raw.types), 4 * raw.type_count as usize));
    }
    let mut strings = [const { None }; 7];
    for (s, p) in strings.iter_mut().zip(names) {
        *s = text(string(p), rules::MAX_DOMAIN_TARGET, BAD)?;
    }
    let types = ptr::field_at::<u8>(raw.types);
    if raw.type_count as usize > rules::MAX_TYPES || (raw.type_count != 0 && types.is_null()) {
        return Err(BAD);
    }
    let types = store::bytes(GuestSlice::new(types, 4 * raw.type_count as usize))?;
    let s = Server::new(strings.each_ref().map(view), raw.flags, &types);
    if s.is_named() { record(|out| s.put(out)) } else { Err(BAD) }
}

fn write(info: GuestPtr<TargetInfo>, p: GuestPtr<Raw>, flags: u32, ansi: bool) -> Result<(), Win32> {
    Given::touch(p, ansi);
    let b = server(info, ansi)?;
    let g = Given::read(p, ansi)?;
    let password_or_certificate = matches!(g.raw.ty, rules::ty::DOMAIN_PASSWORD | rules::ty::DOMAIN_CERTIFICATE);
    let fits = Server::parse(&b).is_some_and(|s| s.fit(Text(&g.target)).is_some());
    if password_or_certificate && fits { save(&g, flags) } else { Err(Win32::INVALID_PARAMETER) }
}

/// `BOOL CredWriteDomainCredentialsW(PCREDENTIAL_TARGET_INFORMATIONW
/// TargetInfo, PCREDENTIALW Credential, DWORD Flags)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CredWriteDomainCredentialsW(info: GuestPtr<TargetInfo>, p: GuestPtr<Raw>, flags: u32) -> u32 {
    done(write(info, p, flags, false))
}

/// `BOOL CredWriteDomainCredentialsA(PCREDENTIAL_TARGET_INFORMATIONA
/// TargetInfo, PCREDENTIALA Credential, DWORD Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn CredWriteDomainCredentialsA(info: GuestPtr<TargetInfo>, p: GuestPtr<Raw>, flags: u32) -> u32 {
    done(write(info, p, flags, true))
}

fn read(info: GuestPtr<TargetInfo>, flags: u32, out: ListOut, ansi: bool) -> Result<(), Win32> {
    /// `CRED_CACHE_TARGET_INFORMATION`.
    const CACHE: u32 = 1;
    use rules::ty::{DOMAIN_CERTIFICATE, DOMAIN_EXTENDED, DOMAIN_PASSWORD};
    if flags & !CACHE != 0 {
        return Err(INVALID_FLAGS);
    }
    let b = server(info, ansi)?;
    let s = Server::parse(&b).ok_or(Win32::INVALID_PARAMETER)?;
    out.check()?;
    if s.types().any(|t| t == DOMAIN_EXTENDED) && s.types().any(|t| t != DOMAIN_EXTENDED) {
        return Err(Win32::INVALID_PARAMETER);
    }
    let records = {
        let vault = Vault::lock()?;
        if flags & CACHE != 0 {
            vault.cache(&b, &s)?;
        }
        vault.records()?
    };
    let any = [DOMAIN_CERTIFICATE, DOMAIN_PASSWORD];
    let any = any.into_iter().filter(|_| s.types.is_empty());
    let best = s.types().chain(any).filter_map(|t| {
        let of_type = all(&records).filter(|c| c.ty == t && matches!(t, DOMAIN_CERTIFICATE | DOMAIN_PASSWORD));
        of_type.filter_map(|c| Some((s.fit(c.target)?, c))).min_by_key(|c| c.0).map(|c| c.1)
    });
    out.give(best, ansi, false)
}

/// `BOOL CredReadDomainCredentialsW(PCREDENTIAL_TARGET_INFORMATIONW
/// TargetInfo, DWORD Flags, DWORD *Count, PCREDENTIALW **Credential)`
/// (Learn): the best credential of each type for the server. Extended ones
/// are not looked for (`limit credentials-extended`).
#[unsafe(no_mangle)]
pub extern "system" fn CredReadDomainCredentialsW(
    info: GuestPtr<TargetInfo>,
    flags: u32,
    count: GuestPtr<u32>,
    list: GuestPtr<List>,
) -> u32 {
    done(read(info, flags, ListOut { count, list }, false))
}

/// `BOOL CredReadDomainCredentialsA(PCREDENTIAL_TARGET_INFORMATIONA
/// TargetInfo, DWORD Flags, DWORD *Count, PCREDENTIALA **Credential)`
#[unsafe(no_mangle)]
pub extern "system" fn CredReadDomainCredentialsA(
    info: GuestPtr<TargetInfo>,
    flags: u32,
    count: GuestPtr<u32>,
    list: GuestPtr<List>,
) -> u32 {
    done(read(info, flags, ListOut { count, list }, true))
}

fn target_info(target: store::Text, flags: u32, out: GuestPtr<GuestPtr<TargetInfo>>, ansi: bool) -> Result<(), Win32> {
    /// `CRED_ALLOW_NAME_RESOLUTION`.
    const RESOLVE: u32 = 1;
    const BAD: Win32 = Win32::INVALID_PARAMETER;
    if flags & !RESOLVE != 0 {
        return Err(INVALID_FLAGS);
    }
    let name = text(target, rules::MAX_DOMAIN_TARGET, BAD)?.ok_or(BAD)?;
    not_null(out)?;
    let b = Vault::lock()?.cached(Text(&name))?;
    let s = Server::parse(&b).ok_or(Win32::INVALID_DATA)?;
    let mut p = Pack::new(ansi);
    for name in s.strings() {
        maybe(&mut p, name)?;
    }
    p.u32(s.flags).u32(s.types().count() as u32);
    if s.types.is_empty() {
        p.null()
    } else {
        p.data(s.types, 4)
    };
    store::hand(out, p.give()?);
    Ok(())
}

/// `BOOL CredGetTargetInfoW(LPCWSTR TargetName, DWORD Flags,
/// PCREDENTIAL_TARGET_INFORMATIONW *TargetInfo)` (Learn): what a
/// `CredReadDomainCredentials` cached. No name is resolved (`limit
/// credentials-resolve`), and no authentication package caches any.
#[unsafe(no_mangle)]
pub extern "system" fn CredGetTargetInfoW(
    target: GuestPtr<u16>,
    flags: u32,
    out: GuestPtr<GuestPtr<TargetInfo>>,
) -> u32 {
    done(target_info(target.into(), flags, out, false))
}

/// `BOOL CredGetTargetInfoA(LPCSTR TargetName, DWORD Flags,
/// PCREDENTIAL_TARGET_INFORMATIONA *TargetInfo)`
#[unsafe(no_mangle)]
pub extern "system" fn CredGetTargetInfoA(
    target: GuestPtr<u8>,
    flags: u32,
    out: GuestPtr<GuestPtr<TargetInfo>>,
) -> u32 {
    done(target_info(target.into(), flags, out, true))
}
