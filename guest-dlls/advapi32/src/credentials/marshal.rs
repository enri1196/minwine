//! Credentials as text: marshaled ones and protected ones. The texts are
//! minwine's own forms, which are ASCII.

use rtl::credential::{self as rules, Marshaled, Text};

use super::{not_null, stored, text, units};
use crate::engine;
use crate::error::{Win32, done};
use crate::imports::LocalBlock;
use crate::ptr::{self, CertCredential, GuestPtr};
use crate::store::{self, Bytes, Pack, Units};

const BAD: Win32 = Win32::INVALID_PARAMETER;
const NOT_CAPABLE: Win32 = Win32(775);

/// Write a text form and its NUL at `at`.
fn put(kind: Marshaled, b: &[u8], at: store::Text) {
    let mut i = 0;
    let mut unit = |u: u16| {
        at.put(i, u);
        i += 1;
    };
    rules::to_text(kind, b, &mut unit);
    unit(0);
}

/// `CertCredential`, `UsernameTargetCredential` (`CRED_MARSHAL_TYPE`).
const CERTIFICATE: u32 = 1;
const USER_TARGET: u32 = 2;
/// The size of `CERT_CREDENTIAL_INFO`.
const CERT_SIZE: u32 = size_of::<CertCredential>() as u32;

const _: () = assert!(CERT_SIZE as usize == 4 + rules::CERT_HASH);

/// `credential` is what its type `ty` says.
fn marshal<T>(ty: u32, credential: GuestPtr<u8>, out: GuestPtr<GuestPtr<T>>, ansi: bool) -> Result<(), Win32> {
    not_null(credential)?;
    not_null(out)?;
    let (kind, b) = match ty {
        CERTIFICATE => {
            let c = credential.cast::<CertCredential>().read();
            if c.size < CERT_SIZE {
                return Err(BAD);
            }
            (Marshaled::CERTIFICATE, super::copy(&c.hash)?)
        }
        // `USERNAME_TARGET_CREDENTIAL_INFO`, a string's address, has no ANSI
        // form.
        USER_TARGET => {
            let user = credential.cast::<GuestPtr<u16>>().read();
            (Marshaled::USER_TARGET, text(user.into(), rules::MAX_USER, BAD)?.ok_or(BAD)?)
        }
        _ => return Err(BAD),
    };
    if b.is_empty() {
        return Err(BAD);
    }
    let units = rules::text_len(b.len()) + 1;
    let block = LocalBlock::new(if ansi { units } else { 2 * units } as u64).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
    put(kind, &b, store::Text::of(ptr::block_at::<_, u8>(&block), ansi));
    store::hand(out, block);
    Ok(())
}

/// `BOOL CredMarshalCredentialW(CRED_MARSHAL_TYPE CredType, PVOID
/// Credential, LPWSTR *MarshaledCredential)` (Learn). The text is minwine's
/// own form; Learn does not document Windows'.
#[unsafe(no_mangle)]
pub extern "system" fn CredMarshalCredentialW(ty: u32, credential: GuestPtr<u8>, out: GuestPtr<GuestPtr<u16>>) -> u32 {
    done(marshal(ty, credential, out, false))
}

/// `BOOL CredMarshalCredentialA(CRED_MARSHAL_TYPE CredType, PVOID
/// Credential, LPSTR *MarshaledCredential)`
#[unsafe(no_mangle)]
pub extern "system" fn CredMarshalCredentialA(ty: u32, credential: GuestPtr<u8>, out: GuestPtr<GuestPtr<u8>>) -> u32 {
    done(marshal(ty, credential, out, true))
}

/// The bytes that the text form `kind` in `s` stands for.
fn bytes_of(kind: Marshaled, s: &[u8]) -> Result<Option<Bytes>, Win32> {
    let mut b = store::new_bytes();
    b.try_reserve_exact(s.len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    Ok(rules::from_text(kind, Text(s), &mut |v| b.push(v)).map(|()| b))
}

/// The program's marshaled credential, `None` for any other text.
fn marshaled(p: store::Text) -> Result<Option<(Marshaled, Bytes)>, Win32> {
    let s = text(p, rules::text_len(2 * rules::MAX_USER), BAD)?.ok_or(BAD)?;
    let Some(kind) = rules::unmarshal(Text(&s)) else { return Ok(None) };
    Ok(bytes_of(kind, &s)?.map(|b| (kind, b)))
}

fn unmarshal(p: store::Text, ty: GuestPtr<u32>, out: GuestPtr<GuestPtr<u8>>) -> Result<(), Win32> {
    not_null(ty)?;
    not_null(out)?;
    let (kind, b) = marshaled(p)?.ok_or(BAD)?;
    let mut pack = Pack::new(false);
    let which = if kind == Marshaled::CERTIFICATE {
        pack.u32(CERT_SIZE).raw(&b);
        CERTIFICATE
    } else {
        pack.string(&units(Text(&b))?);
        USER_TARGET
    };
    store::hand(out, pack.give()?);
    ty.write(which);
    Ok(())
}

/// `BOOL CredUnmarshalCredentialW(LPCWSTR MarshaledCredential,
/// PCRED_MARSHAL_TYPE CredType, PVOID *Credential)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CredUnmarshalCredentialW(
    p: GuestPtr<u16>,
    ty: GuestPtr<u32>,
    out: GuestPtr<GuestPtr<u8>>,
) -> u32 {
    done(unmarshal(p.into(), ty, out))
}

/// `BOOL CredUnmarshalCredentialA(LPCSTR MarshaledCredential,
/// PCRED_MARSHAL_TYPE CredType, PVOID *Credential)`
#[unsafe(no_mangle)]
pub extern "system" fn CredUnmarshalCredentialA(
    p: GuestPtr<u8>,
    ty: GuestPtr<u32>,
    out: GuestPtr<GuestPtr<u8>>,
) -> u32 {
    done(unmarshal(p.into(), ty, out))
}

fn is_marshaled(p: store::Text) -> u32 {
    marshaled(p).is_ok_and(|m| m.is_some()).into()
}

/// `BOOL CredIsMarshaledCredentialW(LPCWSTR MarshaledCredential)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CredIsMarshaledCredentialW(p: GuestPtr<u16>) -> u32 {
    is_marshaled(p.into())
}

/// `BOOL CredIsMarshaledCredentialA(LPCSTR MarshaledCredential)`
#[unsafe(no_mangle)]
pub extern "system" fn CredIsMarshaledCredentialA(p: GuestPtr<u8>) -> u32 {
    is_marshaled(p.into())
}

/// `CredUnprotected`, `CredUserProtection` (`CRED_PROTECTION_TYPE`).
const UNPROTECTED: u32 = 0;
const USER_PROTECTION: u32 = 1;

/// A buffer of the program's for `*size` characters.
#[derive(Clone, Copy)]
struct Room {
    buf: store::Text,
    size: GuestPtr<u32>,
}

impl Room {
    /// Does it hold `need` characters? `*size` becomes `need` either way
    /// (native run 52146788941, D1421).
    fn take(self, need: usize) -> Result<store::Text, Win32> {
        let has = self.size.read_once() as usize;
        self.size.write(need as u32);
        if self.buf.is_null() || has < need { Err(Win32::INSUFFICIENT_BUFFER) } else { Ok(self.buf) }
    }
}

/// `text` has `count` characters, as many as the program likes (70000 are no
/// error in native run 52146788941, D1421).
fn protect(plain: store::Text, count: u32, out: Room, ty: GuestPtr<u32>) -> Result<(), Win32> {
    /// What is longer has no protected form whose length a `DWORD` holds.
    const MAX: u32 = 1 << 28;
    if plain.is_null() || out.size.is_null() || count == 0 || count > MAX {
        return Err(BAD);
    }
    let plain = plain.secret(count as usize)?;
    let closed = engine::protect(&plain, false, false).ok_or(Win32::INVALID_DATA)?;
    put(Marshaled::PROTECTED, &closed, out.take(rules::text_len(closed.len()) + 1)?);
    if !ty.is_null() {
        ty.write(USER_PROTECTION);
    }
    Ok(())
}

/// `BOOL CredProtectW(BOOL fAsSelf, LPWSTR pszCredentials, DWORD
/// cchCredentials, LPWSTR pszProtectedCredentials, DWORD *pcchMaxChars,
/// CRED_PROTECTION_TYPE *ProtectionType)` (Learn): encrypted by the
/// prefix's own DPAPI, for the user either way.
#[unsafe(no_mangle)]
pub extern "system" fn CredProtectW(
    _as_self: u32,
    p: GuestPtr<u16>,
    count: u32,
    out: GuestPtr<u16>,
    size: GuestPtr<u32>,
    ty: GuestPtr<u32>,
) -> u32 {
    done(protect(p.into(), count, Room { buf: out.into(), size }, ty))
}

/// `BOOL CredProtectA(BOOL fAsSelf, LPSTR pszCredentials, DWORD
/// cchCredentials, LPSTR pszProtectedCredentials, DWORD *pcchMaxChars,
/// CRED_PROTECTION_TYPE *ProtectionType)`
#[unsafe(no_mangle)]
pub extern "system" fn CredProtectA(
    _as_self: u32,
    p: GuestPtr<u8>,
    count: u32,
    out: GuestPtr<u8>,
    size: GuestPtr<u32>,
    ty: GuestPtr<u32>,
) -> u32 {
    done(protect(p.into(), count, Room { buf: out.into(), size }, ty))
}

/// The bytes a protected text holds, `None` for any other text.
fn protected(s: &Units) -> Result<Option<Bytes>, Win32> {
    Ok(bytes_of(Marshaled::PROTECTED, &stored(s)?)?.filter(|b| !b.is_empty()))
}

fn unprotect(closed: store::Text, count: u32, out: Room) -> Result<(), Win32> {
    if closed.is_null() || out.size.is_null() {
        return Err(BAD);
    }
    let closed = protected(&closed.up_to(count as usize)?)?.ok_or(BAD)?;
    let plain = engine::protect(&closed, false, true).ok_or(NOT_CAPABLE)?;
    let s = Text(&plain);
    let buf = out.take(s.units().len())?;
    s.units().enumerate().for_each(|(i, u)| buf.put(i, u));
    Ok(())
}

/// `BOOL CredUnprotectW(BOOL fAsSelf, LPWSTR pszProtectedCredentials, DWORD
/// cchProtectedCredentials, LPWSTR pszCredentials, DWORD *pcchMaxChars)`
/// (Learn). The characters are those that were protected: a NUL only if one
/// was.
#[unsafe(no_mangle)]
pub extern "system" fn CredUnprotectW(
    _as_self: u32,
    p: GuestPtr<u16>,
    count: u32,
    out: GuestPtr<u16>,
    size: GuestPtr<u32>,
) -> u32 {
    done(unprotect(p.into(), count, Room { buf: out.into(), size }))
}

/// `BOOL CredUnprotectA(BOOL fAsSelf, LPSTR pszProtectedCredentials, DWORD
/// cchProtectedCredentials, LPSTR pszCredentials, DWORD *pcchMaxChars)`
#[unsafe(no_mangle)]
pub extern "system" fn CredUnprotectA(
    _as_self: u32,
    p: GuestPtr<u8>,
    count: u32,
    out: GuestPtr<u8>,
    size: GuestPtr<u32>,
) -> u32 {
    done(unprotect(p.into(), count, Room { buf: out.into(), size }))
}

fn is_protected(p: store::Text, ty: GuestPtr<u32>) -> Result<(), Win32> {
    not_null(ty)?;
    let is = protected(&p.copy(usize::MAX, BAD)?.ok_or(BAD)?)?.is_some();
    ty.write(if is { USER_PROTECTION } else { UNPROTECTED });
    Ok(())
}

/// `BOOL CredIsProtectedW(LPWSTR pszProtectedCredentials,
/// CRED_PROTECTION_TYPE *pProtectionType)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CredIsProtectedW(p: GuestPtr<u16>, ty: GuestPtr<u32>) -> u32 {
    done(is_protected(p.into(), ty))
}

/// `BOOL CredIsProtectedA(LPSTR pszProtectedCredentials,
/// CRED_PROTECTION_TYPE *pProtectionType)`
#[unsafe(no_mangle)]
pub extern "system" fn CredIsProtectedA(p: GuestPtr<u8>, ty: GuestPtr<u32>) -> u32 {
    done(is_protected(p.into(), ty))
}
