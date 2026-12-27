//! The security descriptors of the policy and the accounts, and private data.

use nt_types::NtStatus;
use nt_types::abi::{SecurityDescriptor, UnicodeString};
use rtl::lsa as rules;

use super::accounts::{Accounts, at_account};
use super::{HKLM, INTERNAL_DB_CORRUPTION, ROOT, done, give, not_null, status, string};
use crate::descriptor::{SdCopy, SidBytes};
use crate::engine;
use crate::exclusive::Exclusive;
use crate::handle::LsaHandle;
use crate::objsec::{self, Secured};
use crate::ptr::{GuestPtr, GuestSlice};
use crate::store::{self, Key, Pack, Part, Units};

/// The first descriptors (native run 52144912557, D1421).
const POLICY_SDDL: &str = "O:BAG:SYD:(D;;0x800;;;AN)(A;;0xf1fff;;;BA)(A;;0x20801;;;WD)(A;;0x801;;;AN)\
    (A;;0x1000;;;LS)(A;;0x1000;;;NS)(A;;0x1000;;;S-1-5-17)(A;;0x801;;;AC)(A;;0x801;;;S-1-15-2-2)";
const ACCOUNT_SDDL: &str = "O:BAG:SYD:(A;;0xf000f;;;BA)(A;;0x20000;;;WD)";

fn secured<T>(s: Option<&SidBytes>, f: impl FnOnce(&Secured) -> T) -> Result<T, NtStatus> {
    match s {
        Some(s) => at_account(s, |key| f(&Secured { key, default: ACCOUNT_SDDL, mapping: &rules::ACCOUNT_MAPPING })),
        None => {
            let key = &[Part::Text(ROOT), Part::Text("\\Policy")];
            Ok(f(&Secured { key, default: POLICY_SDDL, mapping: &rules::POLICY_MAPPING }))
        }
    }
}

/// `NTSTATUS LsaQuerySecurityObject(LSA_HANDLE ObjectHandle,
/// SECURITY_INFORMATION SecurityInformation, PSECURITY_DESCRIPTOR
/// *SecurityDescriptor)` (`ntlsa.h`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaQuerySecurityObject(
    h: LsaHandle,
    info: u32,
    out: GuestPtr<GuestPtr<SecurityDescriptor>>,
) -> NtStatus {
    done((|| {
        let info = info & objsec::PARTS;
        let s = h.object(rtl::descriptor::query_access(info))?;
        not_null(out)?;
        let accounts = Accounts::lock()?;
        if let Some(s) = &s {
            accounts.held(s)?;
        }
        let b = secured(s.as_ref(), |o| o.query(info))?.map_err(status)?;
        drop(accounts);
        let mut p = Pack::new(false);
        p.raw(&b);
        give(&p, out)
    })())
}

/// `NTSTATUS LsaSetSecurityObject(LSA_HANDLE ObjectHandle,
/// SECURITY_INFORMATION SecurityInformation, PSECURITY_DESCRIPTOR
/// SecurityDescriptor)` (`ntlsa.h`): stored; nothing is checked against it.
#[unsafe(no_mangle)]
pub extern "system" fn LsaSetSecurityObject(h: LsaHandle, info: u32, sd: GuestPtr<SecurityDescriptor>) -> NtStatus {
    done((|| {
        let info = info & objsec::PARTS;
        let s = h.object(rtl::descriptor::set_access(info))?;
        not_null(sd)?;
        if info == 0 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let given = SdCopy::read(sd);
        let accounts = Accounts::lock()?;
        // A deleted account comes before a bad descriptor.
        if let Some(s) = &s {
            accounts.held(s)?;
        }
        let given = given.map_err(status)?;
        secured(s.as_ref(), |o| o.change(info, &given))?.map_err(status)
    })())
}

// ---------------------------------------------------------------------------
// Private data.

/// The key of private data: names may be longer than a registry key's and
/// hold any character, so it is the SHA-256 of the name in upper case
/// (the case is ignored: native run 52144912557, D1421).
fn at_private<T>(name: &[u16], f: impl FnOnce(&[Part]) -> T) -> Result<T, NtStatus> {
    let hash = store::hashed(name).ok_or(NtStatus::NO_MEMORY)?;
    Ok(f(&[Part::Text(ROOT), Part::Text("\\Secrets\\"), Part::Units(&hash)]))
}

fn private_name(h: LsaHandle, access: u32, name: GuestPtr<UnicodeString>) -> Result<Units, NtStatus> {
    h.policy(access)?;
    let name = string(name)?;
    if name.is_empty() {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if rules::private_data_is_ours(&name) { Ok(name) } else { Err(NtStatus::ACCESS_DENIED) }
}

/// The bytes of private data.
fn content(d: &UnicodeString) -> GuestSlice<u8> {
    GuestSlice::new(GuestPtr::new(d.buffer.addr()), d.length.into())
}

/// `NTSTATUS LsaStorePrivateData(LSA_HANDLE PolicyHandle,
/// PLSA_UNICODE_STRING KeyName, PLSA_UNICODE_STRING PrivateData)` (Learn):
/// NULL data deletes the key.
#[unsafe(no_mangle)]
pub extern "system" fn LsaStorePrivateData(
    h: LsaHandle,
    name: GuestPtr<UnicodeString>,
    data: GuestPtr<UnicodeString>,
) -> NtStatus {
    done((|| {
        h.policy(rules::CREATE_SECRET)?;
        if !data.is_null() {
            store::touch(content(&data.read_once()));
        }
        let name = private_name(h, rules::CREATE_SECRET, name)?;
        if data.is_null() {
            let _stores = Exclusive::lock().map_err(status)?;
            return at_private(&name, |path| store::delete_tree(HKLM, path))?.map_err(status);
        }
        let d = data.read_once();
        if d.buffer.is_null() && d.length != 0 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        // One byte more than the data: DPAPI takes no empty blob.
        let mut plain = engine::secret(usize::from(d.length) + 1).ok_or(NtStatus::NO_MEMORY)?;
        if d.length != 0 {
            content(&d).read_into(&mut plain[..d.length.into()]);
        }
        let closed = engine::protect(&plain, true, false).ok_or(NtStatus::INSUFFICIENT_RESOURCES)?;
        let _stores = Exclusive::lock().map_err(status)?;
        at_private(&name, |path| Key::create(HKLM, path)?.0.set("Data", store::REG_BINARY, &closed))?.map_err(status)
    })())
}

/// `NTSTATUS LsaRetrievePrivateData(LSA_HANDLE PolicyHandle,
/// PLSA_UNICODE_STRING KeyName, PLSA_UNICODE_STRING *PrivateData)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LsaRetrievePrivateData(
    h: LsaHandle,
    name: GuestPtr<UnicodeString>,
    out: GuestPtr<GuestPtr<UnicodeString>>,
) -> NtStatus {
    done((|| {
        let name = private_name(h, rules::GET_PRIVATE_INFORMATION, name)?;
        not_null(out)?;
        let closed = {
            let _stores = Exclusive::lock().map_err(status)?;
            let k = at_private(&name, |path| Key::open(HKLM, path, false))?.map_err(status)?;
            k.binary("Data").map_err(status)?
        };
        let closed = closed.ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)?;
        let plain = engine::protect(&closed, true, true).ok_or(INTERNAL_DB_CORRUPTION)?;
        let data = plain.split_last().ok_or(INTERNAL_DB_CORRUPTION)?.1;
        let len = u16::try_from(data.len()).map_err(|_| INTERNAL_DB_CORRUPTION)?;
        let mut p = Pack::new(false);
        p.u16(len).u16(len).data(data, 2);
        give(&p, out)
    })())
}
