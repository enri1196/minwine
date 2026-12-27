//! Security descriptors from text and as text (M11, D793, D951), and built from
//! trustees and access entries (D794). A descriptor or a string handed out is
//! in `LocalAlloc` memory, which the caller frees with `LocalFree` (Learn). The
//! grammar and what it leaves out are `rtl::sddl`'s. On Windows the string
//! functions are sechost's, which advapi32 forwards to; minwine has no
//! sechost.dll, so advapi32 holds them.

use nt_types::abi::{ExplicitAccess, SecurityDescriptor, Trustee};
use rtl::secdesc;

use crate::account::machine_domain;
use crate::condition::Words;
use crate::descriptor::{AclCopy, Parts, SdCopy, sid_bytes, valid_sid};
use crate::error::{self, Win32, done};
use crate::ptr::GuestPtr;
use crate::store::{self, Chars, Text};
use crate::trustee::{Entries, trustee};

/// `SDDL_REVISION_1`.
const SDDL_REVISION_1: u32 = 1;

/// The string is read once, before anything else is made of it.
fn from_string(
    s: Text,
    revision: u32,
    out: GuestPtr<GuestPtr<SecurityDescriptor>>,
    size: GuestPtr<u32>,
) -> Result<(), Win32> {
    let s = s.copy(usize::MAX, Win32::INVALID_PARAMETER)?.ok_or(Win32::INVALID_PARAMETER)?;
    if out.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    if revision != SDDL_REVISION_1 {
        return Err(error::UNKNOWN_REVISION);
    }
    let sd = store::collect(|put| rtl::sddl::convert(&|i| s[i], s.len(), put).map_err(|e| Win32(e.win32())));
    // Windows sets the size to 0 when the string is malformed, and leaves it
    // for a wrong revision (native run 48656215886, D802).
    if !size.is_null() && !matches!(sd, Err(Win32::NOT_ENOUGH_MEMORY)) {
        size.write(sd.as_ref().map_or(0, |sd| sd.len() as u32));
    }
    store::hand(out, store::local(&sd?)?);
    Ok(())
}

/// `BOOL ConvertStringSecurityDescriptorToSecurityDescriptorW(LPCWSTR
/// StringSecurityDescriptor, DWORD StringSDRevision, PSECURITY_DESCRIPTOR
/// *SecurityDescriptor, PULONG SecurityDescriptorSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
    s: GuestPtr<u16>,
    revision: u32,
    out: GuestPtr<GuestPtr<SecurityDescriptor>>,
    size: GuestPtr<u32>,
) -> u32 {
    done(from_string(s.into(), revision, out, size))
}

/// `ConvertStringSecurityDescriptorToSecurityDescriptorA`: the same over
/// an ANSI string.
#[unsafe(no_mangle)]
pub extern "system" fn ConvertStringSecurityDescriptorToSecurityDescriptorA(
    s: GuestPtr<u8>,
    revision: u32,
    out: GuestPtr<GuestPtr<SecurityDescriptor>>,
    size: GuestPtr<u32>,
) -> u32 {
    done(from_string(s.into(), revision, out, size))
}

/// The descriptor's text, and the length to report, which is the W form's: an
/// SDDL string is ASCII.
fn to_string(
    sd: GuestPtr<SecurityDescriptor>,
    revision: u32,
    info: u32,
    out: GuestPtr<GuestPtr<u8>>,
    len: GuestPtr<u32>,
    ansi: bool,
) -> Result<(), Win32> {
    if sd.is_null() || out.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    if revision != SDDL_REVISION_1 {
        return Err(error::UNKNOWN_REVISION);
    }
    let copy = SdCopy::read(sd)?;
    let domain = machine_domain();
    let mut words = Words::new(copy.bytes().len())?;
    let (text, reported) = store::collect_text(|put| {
        rtl::sddl::format(copy.bytes(), info, domain.as_ref().map(sid_bytes), &mut words, put)
            .map_err(|e| Win32(e.win32()))
    })?;
    let block = Chars::new(text, ansi)?.local()?;
    if !len.is_null() {
        len.write(reported as u32);
    }
    store::hand(out, block);
    Ok(())
}

/// `BOOL ConvertSecurityDescriptorToStringSecurityDescriptorW(
/// PSECURITY_DESCRIPTOR SecurityDescriptor, DWORD RequestedStringSDRevision,
/// SECURITY_INFORMATION SecurityInformation, LPWSTR *StringSecurityDescriptor,
/// PULONG StringSecurityDescriptorLen)` (Learn; D951): the string of the
/// parts asked for (`rtl::sddl::format`, the rules native run 50122810967
/// showed). Observed: a revision other than 1 is `ERROR_UNKNOWN_REVISION`; no
/// part asked for gives an empty string. Inferred: a NULL descriptor or out
/// pointer is `ERROR_INVALID_PARAMETER`; an absolute descriptor is read through
/// its pointers.
#[unsafe(no_mangle)]
pub extern "system" fn ConvertSecurityDescriptorToStringSecurityDescriptorW(
    sd: GuestPtr<SecurityDescriptor>,
    revision: u32,
    info: u32,
    out: GuestPtr<GuestPtr<u16>>,
    len: GuestPtr<u32>,
) -> u32 {
    done(to_string(sd, revision, info, out.cast(), len, false))
}

#[unsafe(no_mangle)]
pub extern "system" fn ConvertSecurityDescriptorToStringSecurityDescriptorA(
    sd: GuestPtr<SecurityDescriptor>,
    revision: u32,
    info: u32,
    out: GuestPtr<GuestPtr<u8>>,
    len: GuestPtr<u32>,
) -> u32 {
    done(to_string(sd, revision, info, out, len, true))
}

// ---------------------------------------------------------------------------
// BuildSecurityDescriptor (D794): what a crash client does with the descriptor
// above. It grants GENERIC_ALL to CURRENT_USER, the token's user, which is the
// prefix's own user SID (`S-1-5-21-a-b-c-1001`, the registry store's).

struct Build {
    owner: GuestPtr<Trustee>,
    group: GuestPtr<Trustee>,
    entries: Entries,
    audit_count: u32,
    old: GuestPtr<SecurityDescriptor>,
    size: GuestPtr<u32>,
    out: GuestPtr<GuestPtr<SecurityDescriptor>>,
}

/// An ACL of the old descriptor, copied.
fn old_acl(p: GuestPtr<crate::ptr::Acl>) -> Result<Option<AclCopy>, Win32> {
    if p.is_null() { Ok(None) } else { AclCopy::read(p).map(Some) }
}

impl Build {
    fn run(self) -> Result<(), Win32> {
        if self.out.is_null() || self.size.is_null() || self.entries.missing() {
            return Err(Win32::INVALID_PARAMETER);
        }
        if self.audit_count != 0 {
            // `limit build-sd-audit`: audit entries are not merged.
            return Err(Win32::CALL_NOT_IMPLEMENTED);
        }
        let owner = trustee(self.owner, self.entries.ansi)?;
        let group = trustee(self.group, self.entries.ansi)?;
        let entries = self.entries.read(true)?;
        let parts = (!self.old.is_null()).then(|| Parts::of(self.old));
        if parts.as_ref().is_some_and(|p| p.control & secdesc::SE_SELF_RELATIVE == 0) {
            return Err(error::INVALID_SECURITY_DESCR);
        }
        let copied = match &parts {
            Some(p) => {
                let sid = |p: GuestPtr<_>| if p.is_null() { Ok(None) } else { valid_sid(p).map(Some) };
                Some((p.control, sid(p.owner)?, sid(p.group)?, old_acl(p.sacl)?, old_acl(p.dacl)?))
            }
            None => None,
        };
        let sd = store::collect(|put| {
            let mut make = |old: Option<&secdesc::Old>| {
                secdesc::build(old, owner.as_ref(), group.as_ref(), &entries, put).map_err(|e| Win32(e.win32()))
            };
            let Some((control, owner, group, sacl, dacl)) = &copied else { return make(None) };
            let (sacl_at, dacl_at) = (sacl.as_ref().map(AclCopy::at), dacl.as_ref().map(AclCopy::at));
            make(Some(&secdesc::Old {
                control: *control,
                owner: *owner,
                group: *group,
                sacl: sacl_at.as_ref().map(|at| secdesc::Acl { at }),
                dacl: dacl_at.as_ref().map(|at| secdesc::Acl { at }),
            }))
        })?;
        let block = store::local(&sd)?;
        self.size.write(sd.len() as u32);
        store::hand(self.out, block);
        Ok(())
    }
}

/// `DWORD BuildSecurityDescriptorW(PTRUSTEE_W pOwner, PTRUSTEE_W pGroup,
/// ULONG cCountOfAccessEntries, PEXPLICIT_ACCESS_W pListOfAccessEntries,
/// ULONG cCountOfAuditEntries, PEXPLICIT_ACCESS_W pListOfAuditEntries,
/// PSECURITY_DESCRIPTOR pOldSD, PULONG pSizeNewSD, PSECURITY_DESCRIPTOR
/// *pNewSD)` (Learn): a self-relative descriptor, the access entries merged into
/// the old DACL (`rtl::secdesc`), the owner and group the trustees' or else the
/// old ones'. The old one must be self-relative too: `ERROR_INVALID_SECURITY_DESCR`
/// (native run 52150693778, D1421).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn BuildSecurityDescriptorW(
    owner: GuestPtr<Trustee>,
    group: GuestPtr<Trustee>,
    count: u32,
    list: GuestPtr<ExplicitAccess>,
    audit_count: u32,
    _audit_list: GuestPtr<ExplicitAccess>,
    old: GuestPtr<SecurityDescriptor>,
    size: GuestPtr<u32>,
    out: GuestPtr<GuestPtr<SecurityDescriptor>>,
) -> Win32 {
    Build { owner, group, entries: Entries { count, list, ansi: false }, audit_count, old, size, out }.run().into()
}

/// `BuildSecurityDescriptorA`: as the W form, trustee names in ANSI.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn BuildSecurityDescriptorA(
    owner: GuestPtr<Trustee>,
    group: GuestPtr<Trustee>,
    count: u32,
    list: GuestPtr<ExplicitAccess>,
    audit_count: u32,
    _audit_list: GuestPtr<ExplicitAccess>,
    old: GuestPtr<SecurityDescriptor>,
    size: GuestPtr<u32>,
    out: GuestPtr<GuestPtr<SecurityDescriptor>>,
) -> Win32 {
    Build { owner, group, entries: Entries { count, list, ansi: true }, audit_count, old, size, out }.run().into()
}
