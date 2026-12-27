//! `ConvertStringSecurityDescriptorToSecurityDescriptorA/W` (M11, D793):
//! a security descriptor string (SDDL) turned into a self-relative
//! security descriptor in `LocalAlloc` memory, which the caller frees with
//! `LocalFree` (Learn). a target program's crash client asks for one
//! before it creates its objects. The grammar and what it leaves out are
//! `rtl::sddl`'s. On Windows the function is sechost's, which advapi32
//! forwards to; minwine has no sechost.dll, so advapi32 holds it.

use guest_common::ptr::{GuestPtr, write_ptr, write_u32};

use crate::old::{self as k, HeapBlock, LocalBlock};
use nt_types::Ptr;

const TRUE: u32 = 1;
const FALSE: u32 = 0;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_UNKNOWN_REVISION: u32 = 1305;
/// `SDDL_REVISION_1`.
const SDDL_REVISION_1: u32 = 1;

fn fail(e: u32) -> u32 {
    k::SetLastError(e);
    FALSE
}

/// The descriptor of the `len` units `at` gives, into `*out` and its size
/// into `*size` (if given).
fn convert(at: &dyn Fn(usize) -> u16, len: usize, revision: u32, out: u64, size: u64) -> u32 {
    if out == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if revision != SDDL_REVISION_1 {
        return fail(ERROR_UNKNOWN_REVISION);
    }
    let n = match rtl::sddl::convert(at, len, &mut |_, _| {}) {
        Ok(n) => n,
        Err(e) => {
            // Windows sets the size to 0 when the string is malformed, and
            // leaves it for a wrong revision (native run 48656215886, D802).
            if size != 0 {
                write_u32(size, 0);
            }
            return fail(e.win32());
        }
    };
    let Some(block) = LocalBlock::new(n as u64) else { return fail(ERROR_NOT_ENOUGH_MEMORY) };
    let dst = GuestPtr::<u8>::new(block.addr());
    let wrote = rtl::sddl::convert(at, len, &mut |o, b| {
        for (i, &v) in b.iter().enumerate() {
            dst.add(o + i).write(v);
        }
    });
    debug_assert_eq!(wrote, Ok(n));
    write_ptr(out, block.into_raw());
    if size != 0 {
        write_u32(size, n as u32);
    }
    TRUE
}

/// `BOOL ConvertStringSecurityDescriptorToSecurityDescriptorW(LPCWSTR
/// StringSecurityDescriptor, DWORD StringSDRevision, PSECURITY_DESCRIPTOR
/// *SecurityDescriptor, PULONG SecurityDescriptorSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
    s: Ptr,
    revision: u32,
    out: Ptr,
    size: Ptr,
) -> u32 {
    let s = nt_types::wide(s);
    let out = nt_types::wide(out);
    let size = nt_types::wide(size);
    if s == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let len = guest_common::ptr::wcslen(s);
    let units = GuestPtr::<u16>::new(s);
    convert(&|i| units.add(i).read(), len, revision, out, size)
}

/// `ConvertStringSecurityDescriptorToSecurityDescriptorA`: the same over
/// an ANSI string. SDDL is ASCII, so each byte is its own unit; a byte
/// above 0x7F matches nothing and is refused as the W form refuses it.
#[unsafe(no_mangle)]
pub extern "system" fn ConvertStringSecurityDescriptorToSecurityDescriptorA(
    s: Ptr,
    revision: u32,
    out: Ptr,
    size: Ptr,
) -> u32 {
    let s = nt_types::wide(s);
    let out = nt_types::wide(out);
    let size = nt_types::wide(size);
    if s == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let len = guest_common::ptr::strlen(s);
    let bytes = GuestPtr::<u8>::new(s);
    convert(&|i| u16::from(bytes.add(i).read()), len, revision, out, size)
}

/// `BOOL ConvertSecurityDescriptorToStringSecurityDescriptorW(
/// PSECURITY_DESCRIPTOR SecurityDescriptor, DWORD RequestedStringSDRevision,
/// SECURITY_INFORMATION SecurityInformation, LPWSTR *StringSecurityDescriptor,
/// PULONG StringSecurityDescriptorLen)` (Learn; D951): the string of the
/// parts asked for (`rtl::sddl::format`, the rules native run 50122810967
/// showed) in `LocalAlloc` memory. Observed: a revision other than 1 is
/// `ERROR_UNKNOWN_REVISION`; no part asked for gives an empty string.
/// Inferred: a NULL descriptor or out pointer is `ERROR_INVALID_PARAMETER`;
/// an absolute descriptor is read through its pointers.
#[unsafe(no_mangle)]
pub extern "system" fn ConvertSecurityDescriptorToStringSecurityDescriptorW(
    sd: Ptr,
    revision: u32,
    info: u32,
    out: Ptr,
    len_out: Ptr,
) -> u32 {
    let sd = nt_types::wide(sd);
    let out = nt_types::wide(out);
    let len_out = nt_types::wide(len_out);
    if sd == 0 || out == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if revision != SDDL_REVISION_1 {
        return fail(ERROR_UNKNOWN_REVISION);
    }
    let Some(copy) = relative_copy(sd) else { return fail(ERROR_NOT_ENOUGH_MEMORY) };
    let bytes = guest_common::ptr::bytes(copy.addr(), copy.size());
    let domain = crate::account::machine_domain();
    let domain = domain.as_ref().map(|d| &d.0[..d.1]);
    let mut units = 0usize;
    let Some(mut words) = crate::condition::Words::new(bytes.len()) else { return fail(ERROR_NOT_ENOUGH_MEMORY) };
    let reported = match rtl::sddl::format(bytes, info, domain, &mut words, &mut |_| units += 1) {
        Ok(n) => n,
        Err(e) => return fail(e.win32()),
    };
    let Some(block) = LocalBlock::new(2 * (units as u64 + 1)) else { return fail(ERROR_NOT_ENOUGH_MEMORY) };
    let dst = GuestPtr::<u16>::new(block.addr());
    let mut at = 0;
    let _ = rtl::sddl::format(bytes, info, domain, &mut words, &mut |u| {
        dst.add(at).write(u);
        at += 1;
    });
    dst.add(at).write(0);
    write_ptr(out, block.into_raw());
    if len_out != 0 {
        write_u32(len_out, reported as u32);
    }
    TRUE
}

/// A self-relative copy of descriptor `sd` (self-relative or absolute) in a
/// process-heap block: the header, then the owner, group, SACL and DACL.
pub(crate) fn relative_copy(sd: u64) -> Option<RelCopy> {
    let head = GuestPtr::<SecurityDescriptorRelative>::new(sd).read();
    let control = head.control;
    let parts = if control & secdesc::SE_SELF_RELATIVE != 0 {
        let at = |o: u32| if o == 0 { 0 } else { sd + u64::from(o) };
        [at(head.owner), at(head.group), at(head.sacl), at(head.dacl)]
    } else {
        let abs = GuestPtr::<SecurityDescriptor>::new(sd).read();
        [abs.owner, abs.group, abs.sacl, abs.dacl].map(nt_types::wide)
    };
    let sid_len = |p: u64| if p == 0 { 0 } else { sid::length(GuestPtr::<u8>::new(p).add(1).read().min(15)) };
    let acl_len = |p: u64| {
        if p == 0 {
            0
        } else {
            AclHeader::read_from(guest_common::ptr::bytes(p, AclHeader::SIZE)).map_or(0, |h| usize::from(h.acl_size))
        }
    };
    let lens = [sid_len(parts[0]), sid_len(parts[1]), acl_len(parts[2]), acl_len(parts[3])];
    const HEADER: usize = 20;
    let size = HEADER + lens.iter().sum::<usize>();
    let block = HeapBlock::new(size as u64)?;
    let dst = GuestPtr::<u8>::new(block.addr());
    let mut offsets = [0u32; 4];
    let mut at = HEADER;
    for i in 0..4 {
        if parts[i] == 0 {
            continue;
        }
        offsets[i] = at as u32;
        guest_common::ptr::copy(block.addr() + at as u64, parts[i], lens[i] as u64);
        at += lens[i];
    }
    dst.write(head.revision);
    dst.add(1).write(0);
    let control = control | secdesc::SE_SELF_RELATIVE;
    for (i, b) in control.to_le_bytes().into_iter().enumerate() {
        dst.add(2 + i).write(b);
    }
    // `SECURITY_DESCRIPTOR_RELATIVE`: owner, group, SACL, DACL offsets.
    for (i, o) in offsets.into_iter().enumerate() {
        for (j, b) in o.to_le_bytes().into_iter().enumerate() {
            dst.add(4 + 4 * i + j).write(b);
        }
    }
    Some(RelCopy { block, size })
}

pub(crate) struct RelCopy {
    block: HeapBlock,
    size: usize,
}

impl RelCopy {
    pub(crate) fn addr(&self) -> u64 {
        self.block.addr()
    }

    pub(crate) fn size(&self) -> usize {
        self.size
    }
}

// ---------------------------------------------------------------------------
// Trustees, explicit access entries and BuildSecurityDescriptor (D794): what
// the crash client does with the descriptor above. It grants GENERIC_ALL to
// CURRENT_USER, the token's user, which is the prefix's own user SID
// (`S-1-5-21-a-b-c-1001`, the registry store's).

use nt_types::abi::{
    Acl as AclHeader, ExplicitAccess, ObjectsAndSid, Plain, SecurityDescriptor, SecurityDescriptorRelative, Trustee,
};
use rtl::secdesc::{self, Entry, Sid};
use rtl::{acl, sid};

const ERROR_CALL_NOT_IMPLEMENTED: u32 = 120;
const ERROR_INVALID_SID: u32 = 1337;
const ERROR_NONE_MAPPED: u32 = 1332;
/// `TRUSTEE_IS_SID`, `TRUSTEE_IS_NAME`, `TRUSTEE_IS_OBJECTS_AND_SID`.
const TRUSTEE_IS_SID: u32 = 0;
const TRUSTEE_IS_NAME: u32 = 1;
const TRUSTEE_IS_OBJECTS_AND_SID: u32 = 3;
/// `NOT_USED_ACCESS`.
const NOT_USED_ACCESS: u32 = 0;
/// The most access entries one call takes (minwine's bound, `limit
/// build-sd-entries`, and `SetEntriesInAclW`'s, D844): they are kept on the
/// stack.
pub(crate) const MAX_ENTRIES: usize = 32;
/// `TokenUser`, `TOKEN_QUERY`, `NtCurrentProcess()`.
const TOKEN_USER: u32 = 1;
const TOKEN_QUERY: u32 = 0x8;
const CURRENT_PROCESS: u64 = u64::MAX;

/// `VOID BuildTrusteeWithNameW(PTRUSTEE_W pTrustee, LPWSTR pName)`
/// (Learn): a trustee of form `TRUSTEE_IS_NAME`, type
/// `TRUSTEE_IS_UNKNOWN`, no multiple trustee.
#[unsafe(no_mangle)]
pub extern "system" fn BuildTrusteeWithNameW(trustee: Ptr, name: Ptr) {
    let trustee = nt_types::wide(trustee);
    let name = nt_types::wide(name);
    let t = Trustee { trustee_form: TRUSTEE_IS_NAME, name: nt_types::narrow(name), ..Default::default() };
    GuestPtr::<Trustee>::new(trustee).write(t);
}

/// `BuildTrusteeWithNameA`: as the W form, the name an ANSI string.
#[unsafe(no_mangle)]
pub extern "system" fn BuildTrusteeWithNameA(trustee: Ptr, name: Ptr) {
    let trustee = nt_types::wide(trustee);
    let name = nt_types::wide(name);
    BuildTrusteeWithNameW(nt_types::narrow(trustee), nt_types::narrow(name));
}

/// `VOID BuildTrusteeWithSidW(PTRUSTEE_W pTrustee, PSID pSid)` (Learn,
/// M11, D880): a trustee of form `TRUSTEE_IS_SID`, type
/// `TRUSTEE_IS_UNKNOWN`, no multiple trustee, the SID's address in
/// `ptstrName`. The SID is not read.
#[unsafe(no_mangle)]
pub extern "system" fn BuildTrusteeWithSidW(trustee: Ptr, sid: Ptr) {
    let trustee = nt_types::wide(trustee);
    let sid = nt_types::wide(sid);
    let t = Trustee { trustee_form: TRUSTEE_IS_SID, name: nt_types::narrow(sid), ..Default::default() };
    GuestPtr::<Trustee>::new(trustee).write(t);
}

/// `VOID BuildExplicitAccessWithNameW(PEXPLICIT_ACCESS_W pExplicitAccess,
/// LPWSTR pTrusteeName, DWORD AccessPermissions, ACCESS_MODE AccessMode,
/// DWORD Inheritance)` (Learn): the entry with a name trustee as
/// `BuildTrusteeWithNameW` makes it.
#[unsafe(no_mangle)]
pub extern "system" fn BuildExplicitAccessWithNameW(ea: Ptr, name: Ptr, permissions: u32, mode: u32, inheritance: u32) {
    let ea = nt_types::wide(ea);
    let name = nt_types::wide(name);
    let e = ExplicitAccess {
        access_permissions: permissions,
        access_mode: mode,
        inheritance,
        trustee_form: TRUSTEE_IS_NAME,
        trustee_name: nt_types::narrow(name),
        ..Default::default()
    };
    GuestPtr::<ExplicitAccess>::new(ea).write(e);
}

/// `BuildExplicitAccessWithNameA`: as the W form.
#[unsafe(no_mangle)]
pub extern "system" fn BuildExplicitAccessWithNameA(ea: Ptr, name: Ptr, permissions: u32, mode: u32, inheritance: u32) {
    let ea = nt_types::wide(ea);
    let name = nt_types::wide(name);
    BuildExplicitAccessWithNameW(nt_types::narrow(ea), nt_types::narrow(name), permissions, mode, inheritance);
}

/// The SID at guest address `p`, if its header is valid.
pub(crate) fn read_sid(p: u64) -> Option<Sid> {
    let src = GuestPtr::<u8>::new(p);
    let mut out: Sid = ([0; sid::length(sid::MAX_SUB_AUTHORITIES)], 0);
    let mut header = [0u8; 8];
    for (i, b) in header.iter_mut().enumerate() {
        *b = src.add(i).read();
    }
    if !sid::valid_header(&header) {
        return None;
    }
    out.1 = sid::length(header[1]);
    for (i, b) in out.0[..out.1].iter_mut().enumerate() {
        *b = src.add(i).read();
    }
    Some(out)
}

/// A `TOKEN_USER` with room for its SID after it.
#[repr(C)]
struct TokenUserBuf {
    /// `SID_AND_ATTRIBUTES`: the SID's address and the attributes.
    user: [nt_types::Ptr; 2],
    sid: [u8; sid::length(sid::MAX_SUB_AUTHORITIES)],
}

/// The process token's user (D794): the prefix's user SID.
pub(crate) fn current_user() -> Option<Sid> {
    let mut token = 0u64;
    if k::NtOpenProcessToken(CURRENT_PROCESS, TOKEN_QUERY, guest_common::ptr::addr_of(&mut token)) != 0 {
        return None;
    }
    let mut buf = TokenUserBuf { user: [0; 2], sid: [0; sid::length(sid::MAX_SUB_AUTHORITIES)] };
    let mut need = 0u32;
    let size = size_of::<TokenUserBuf>() as u32;
    let st = k::NtQueryInformationToken(
        token,
        TOKEN_USER,
        guest_common::ptr::addr_of(&mut buf),
        size,
        guest_common::ptr::addr_of(&mut need),
    );
    k::NtClose(token);
    if st != 0 {
        return None;
    }
    let mut header = [0u8; 8];
    header.copy_from_slice(buf.sid.first_chunk::<8>()?);
    sid::valid_header(&header).then(|| (buf.sid, sid::length(header[1])))
}

/// Does the NUL-terminated name at `p` (UTF-16 when `wide`) equal `text`,
/// ASCII case ignored?
fn name_is(p: u64, wide: bool, text: &str) -> bool {
    let unit = |i: usize| -> u16 {
        if wide { GuestPtr::<u16>::new(p).add(i).read() } else { u16::from(GuestPtr::<u8>::new(p).add(i).read()) }
    };
    text.bytes().enumerate().all(|(i, b)| unit(i) < 0x80 && (unit(i) as u8).eq_ignore_ascii_case(&b))
        && unit(text.len()) == 0
}

/// A trustee's SID: a SID trustee's own, or `CURRENT_USER`'s (Learn's
/// special name for the calling thread's user). A name is also one of the
/// well-known accounts (`rtl::account`, D844) or the user's own account
/// name (`GetUserNameW`'s, ASCII case ignored, with or without a domain);
/// other names are `ERROR_NONE_MAPPED` (`limit trustee-names`: minwine has
/// no account database to look names up in); other forms and multiple
/// trustees are `ERROR_INVALID_PARAMETER` (inferred).
pub(crate) fn trustee_sid(multiple: u64, form: u32, name: u64, wide: bool) -> Result<Sid, u32> {
    if multiple != 0 || name == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    match form {
        TRUSTEE_IS_SID => read_sid(name).ok_or(ERROR_INVALID_SID),
        TRUSTEE_IS_NAME if name_is(name, wide, "CURRENT_USER") => current_user().ok_or(ERROR_NONE_MAPPED),
        TRUSTEE_IS_NAME => account_sid(name, wide).ok_or(ERROR_NONE_MAPPED),
        _ => Err(ERROR_INVALID_PARAMETER),
    }
}

/// What an `EXPLICIT_ACCESS` asks for, its trustee a SID ([`trustee_sid`]).
/// The entry of an `OBJECTS_AND_SID` is for the object types it has; one
/// without any is a plain entry (Learn: the types are ignored then). An
/// `OBJECTS_AND_NAME` names its types from a directory's schema, which
/// minwine has none of, and is refused (D1282, `limit trustee-objects`).
pub(crate) fn explicit_entry(e: &ExplicitAccess, wide: bool) -> Result<Entry, u32> {
    let (mut form, mut name, mut objects) = (e.trustee_form, nt_types::wide(e.trustee_name), None);
    if form == TRUSTEE_IS_OBJECTS_AND_SID && name != 0 {
        let o = GuestPtr::<ObjectsAndSid>::new(name).read();
        let present = o.objects_present & (acl::OBJECT_TYPE_PRESENT | acl::INHERITED_OBJECT_TYPE_PRESENT);
        objects = (present != 0).then_some((present, o.object_type_guid, o.inherited_object_type_guid));
        (form, name) = (TRUSTEE_IS_SID, nt_types::wide(o.sid));
    }
    let sid = trustee_sid(nt_types::wide(e.trustee_multiple_trustee), form, name, wide)?;
    let inherit = u8::try_from(e.inheritance).unwrap_or(u8::MAX);
    Ok(Entry { mode: e.access_mode, mask: e.access_permissions, inherit, objects, sid })
}

/// The SID of account name `p` (UTF-16 when `wide`, else each byte a unit:
/// `limit trustee-names-ansi`), a well-known one or the user's (D844).
fn account_sid(p: u64, wide: bool) -> Option<Sid> {
    const MAX: usize = 256;
    let mut units = [0u16; MAX];
    let unit = |i: usize| -> u16 {
        if wide { GuestPtr::<u16>::new(p).add(i).read() } else { u16::from(GuestPtr::<u8>::new(p).add(i).read()) }
    };
    let mut n = 0;
    while n < MAX && unit(n) != 0 {
        units[n] = unit(n);
        n += 1;
    }
    if n == MAX {
        return None;
    }
    let name = &units[..n];
    if let Some(s) = rtl::account::well_known(name) {
        return Some(s);
    }
    // The user's own name, alone or after a domain.
    let account = name.rsplit(|&c| c == u16::from(b'\\')).next().unwrap_or(name);
    let mut user = [0u16; crate::user::UNLEN + 1];
    let len = crate::user::name(&mut user)?;
    let fold = |c: u16| if (u16::from(b'a')..=u16::from(b'z')).contains(&c) { c - 32 } else { c };
    let same = account.len() == len && account.iter().zip(&user[..len]).all(|(&a, &b)| fold(a) == fold(b));
    if same { current_user() } else { None }
}

fn trustee_at(p: u64, wide: bool) -> Result<Option<Sid>, u32> {
    if p == 0 {
        return Ok(None);
    }
    let t = GuestPtr::<Trustee>::new(p).read();
    trustee_sid(nt_types::wide(t.multiple_trustee), t.trustee_form, nt_types::wide(t.name), wide).map(Some)
}

#[allow(clippy::too_many_arguments)]
fn build_sd(
    owner: u64,
    group: u64,
    count: u32,
    list: u64,
    audit_count: u32,
    old: u64,
    size_out: u64,
    sd_out: u64,
    wide: bool,
) -> u32 {
    if sd_out == 0 || size_out == 0 || (count != 0 && list == 0) {
        return ERROR_INVALID_PARAMETER;
    }
    if audit_count != 0 {
        // `limit build-sd-audit`: audit entries are not merged.
        return ERROR_CALL_NOT_IMPLEMENTED;
    }
    let (owner, group) = match (trustee_at(owner, wide), trustee_at(group, wide)) {
        (Ok(o), Ok(g)) => (o, g),
        (Err(e), _) | (_, Err(e)) => return e,
    };
    let none: Sid = ([0; sid::length(sid::MAX_SUB_AUTHORITIES)], 0);
    let mut entries = [Entry { mode: 0, mask: 0, inherit: 0, objects: None, sid: none }; MAX_ENTRIES];
    let mut n = 0;
    for i in 0..count as usize {
        let e = GuestPtr::<ExplicitAccess>::new(list).add(i).read();
        if e.access_mode == NOT_USED_ACCESS {
            continue;
        }
        let entry = match explicit_entry(&e, wide) {
            Ok(entry) => entry,
            Err(err) => return err,
        };
        let Some(slot) = entries.get_mut(n) else { return ERROR_NOT_ENOUGH_MEMORY };
        *slot = entry;
        n += 1;
    }
    // The old descriptor's parts: self-relative offsets or absolute pointers.
    let mut parts = [0u64; 4]; // owner, group, sacl, dacl addresses
    let mut control = 0;
    if old != 0 {
        let head = GuestPtr::<SecurityDescriptorRelative>::new(old).read();
        control = head.control;
        if control & secdesc::SE_SELF_RELATIVE != 0 {
            let at = |o: u32| if o == 0 { 0 } else { old + u64::from(o) };
            parts = [at(head.owner), at(head.group), at(head.sacl), at(head.dacl)];
        } else {
            let abs = GuestPtr::<SecurityDescriptor>::new(old).read();
            parts = [
                nt_types::wide(abs.owner),
                nt_types::wide(abs.group),
                nt_types::wide(abs.sacl),
                nt_types::wide(abs.dacl),
            ];
        }
    }
    let sid_part = |p: u64| if p == 0 { Ok(None) } else { read_sid(p).map(Some).ok_or(ERROR_INVALID_SID) };
    let (old_owner, old_group) = match (sid_part(parts[0]), sid_part(parts[1])) {
        (Ok(o), Ok(g)) => (o, g),
        (Err(e), _) | (_, Err(e)) => return e,
    };
    let (sacl_at, dacl_at) = (parts[2], parts[3]);
    let read_sacl = move |i: usize| GuestPtr::<u8>::new(sacl_at).add(i).read();
    let read_dacl = move |i: usize| GuestPtr::<u8>::new(dacl_at).add(i).read();
    let old_sd = (old != 0).then(|| secdesc::Old {
        control,
        owner: old_owner,
        group: old_group,
        sacl: (sacl_at != 0).then_some(secdesc::Acl { at: &read_sacl }),
        dacl: (dacl_at != 0).then_some(secdesc::Acl { at: &read_dacl }),
    });
    let entries = &entries[..n];
    let size = match secdesc::build(old_sd.as_ref(), owner.as_ref(), group.as_ref(), entries, &mut |_, _| {}) {
        Ok(s) => s,
        Err(e) => return e.win32(),
    };
    let Some(block) = LocalBlock::new(size as u64) else { return ERROR_NOT_ENOUGH_MEMORY };
    let dst = GuestPtr::<u8>::new(block.addr());
    let wrote = secdesc::build(old_sd.as_ref(), owner.as_ref(), group.as_ref(), entries, &mut |o, b| {
        for (i, &v) in b.iter().enumerate() {
            dst.add(o + i).write(v);
        }
    });
    debug_assert_eq!(wrote, Ok(size));
    write_u32(size_out, size as u32);
    write_ptr(sd_out, block.into_raw());
    0
}

/// `DWORD BuildSecurityDescriptorW(PTRUSTEE_W pOwner, PTRUSTEE_W pGroup,
/// ULONG cCountOfAccessEntries, PEXPLICIT_ACCESS_W pListOfAccessEntries,
/// ULONG cCountOfAuditEntries, PEXPLICIT_ACCESS_W pListOfAuditEntries,
/// PSECURITY_DESCRIPTOR pOldSD, PULONG pSizeNewSD, PSECURITY_DESCRIPTOR
/// *pNewSD)` (Learn): a self-relative descriptor in `LocalAlloc` memory,
/// the access entries merged into the old DACL (`rtl::secdesc`), the
/// owner and group the trustees' or else the old ones'. Returns a Win32
/// error, `ERROR_SUCCESS` on success.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn BuildSecurityDescriptorW(
    owner: Ptr,
    group: Ptr,
    count: u32,
    list: Ptr,
    audit_count: u32,
    _audit_list: Ptr,
    old: Ptr,
    size_out: Ptr,
    sd_out: Ptr,
) -> u32 {
    let owner = nt_types::wide(owner);
    let group = nt_types::wide(group);
    let list = nt_types::wide(list);
    let _audit_list = nt_types::wide(_audit_list);
    let old = nt_types::wide(old);
    let size_out = nt_types::wide(size_out);
    let sd_out = nt_types::wide(sd_out);
    build_sd(owner, group, count, list, audit_count, old, size_out, sd_out, true)
}

/// `BuildSecurityDescriptorA`: as the W form, trustee names in ANSI.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn BuildSecurityDescriptorA(
    owner: Ptr,
    group: Ptr,
    count: u32,
    list: Ptr,
    audit_count: u32,
    _audit_list: Ptr,
    old: Ptr,
    size_out: Ptr,
    sd_out: Ptr,
) -> u32 {
    let owner = nt_types::wide(owner);
    let group = nt_types::wide(group);
    let list = nt_types::wide(list);
    let _audit_list = nt_types::wide(_audit_list);
    let old = nt_types::wide(old);
    let size_out = nt_types::wide(size_out);
    let sd_out = nt_types::wide(sd_out);
    build_sd(owner, group, count, list, audit_count, old, size_out, sd_out, false)
}

// ---------------------------------------------------------------------------
// Privilege names (D798 item 5).

/// `ERROR_NO_SUCH_PRIVILEGE`, `RPC_S_SERVER_UNAVAILABLE`.
const ERROR_NO_SUCH_PRIVILEGE: u32 = 1313;
const RPC_S_SERVER_UNAVAILABLE: u32 = 1722;
/// The longest name either form reads: a longer one names no privilege.
const MAX_NAME: usize = 64;

/// The LUID of the privilege whose name `unit` gives (NUL-terminated), on
/// this computer, into `*luid` as {`LowPart`, `HighPart` 0}. A name not in
/// the SDK's list is `ERROR_NO_SUCH_PRIVILEGE` (Learn: the function fails
/// for a name it does not find; the code is inferred).
fn lookup_privilege(remote: bool, unit: &dyn Fn(usize) -> u16, luid: u64) -> u32 {
    if remote {
        return fail(RPC_S_SERVER_UNAVAILABLE);
    }
    let mut name = [0u16; MAX_NAME + 1];
    let mut n = 0;
    while n <= MAX_NAME && unit(n) != 0 {
        name[n] = unit(n);
        n += 1;
    }
    let found = if n > MAX_NAME { None } else { rtl::privilege::lookup(name[..n].iter().copied()) };
    let Some(low) = found else { return fail(ERROR_NO_SUCH_PRIVILEGE) };
    if luid == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let out = GuestPtr::<u32>::new(luid);
    out.write(low);
    out.add(1).write(0);
    TRUE
}

/// `BOOL LookupPrivilegeValueW(LPCWSTR lpSystemName, LPCWSTR lpName, PLUID
/// lpLuid)` (D798 item 5): the LUID the SDK gives the privilege
/// (`rtl::privilege`, ASCII case ignored, inferred). `lpSystemName` NULL,
/// empty or this computer's name is the local system (Learn); another
/// computer is `RPC_S_SERVER_UNAVAILABLE` (inferred: minwine reaches no
/// other computer's LSA). A NULL name is `ERROR_INVALID_PARAMETER`
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn LookupPrivilegeValueW(system: Ptr, name: Ptr, luid: Ptr) -> u32 {
    let system = nt_types::wide(system);
    let name = nt_types::wide(name);
    let luid = nt_types::wide(luid);
    if name == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let unit = |i: usize| GuestPtr::<u16>::new(name).add(i).read();
    lookup_privilege(!crate::old::local(system), &unit, luid)
}

/// `BOOL LookupPrivilegeValueA(LPCSTR lpSystemName, LPCSTR lpName, PLUID
/// lpLuid)`: the W form's answer for the ANSI names. Privilege names are
/// ASCII, so each byte is taken as its unit; so is the computer name's
/// (`limit lookup-privilege-ansi`: a non-ASCII computer name is not
/// converted through the code page).
#[unsafe(no_mangle)]
pub extern "system" fn LookupPrivilegeValueA(system: Ptr, name: Ptr, luid: Ptr) -> u32 {
    let system = nt_types::wide(system);
    let name = nt_types::wide(name);
    let luid = nt_types::wide(luid);
    if name == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut wide = [0u16; MAX_NAME + 1];
    let remote = if system == 0 {
        false
    } else {
        let mut n = 0;
        while n < MAX_NAME && GuestPtr::<u8>::new(system).add(n).read() != 0 {
            wide[n] = u16::from(GuestPtr::<u8>::new(system).add(n).read());
            n += 1;
        }
        !crate::old::local(guest_common::ptr::addr_of(&mut wide))
    };
    let unit = |i: usize| u16::from(GuestPtr::<u8>::new(name).add(i).read());
    lookup_privilege(remote, &unit, luid)
}
