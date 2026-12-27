//! `TRUSTEE`s and `EXPLICIT_ACCESS` entries: what a program fills in to say
//! whom an access entry is for (M11, D794, D1281), and what they mean here.
//! Learn gives the result of each function that fills one in or reads it
//! back; none checks its arguments.

use alloc::vec::Vec;

use nt_types::Ptr;
use nt_types::abi::{ExplicitAccess, Guid, ObjectsAndName, ObjectsAndSid, Trustee};
use rtl::acl;
use rtl::secdesc::Entry;
use rtl::sid::{self, MAX_SUB_AUTHORITIES};

use crate::descriptor::{SidBytes, valid_sid};
use crate::error::{self, Win32};
use crate::handle::Handle;
use crate::imports::{self as k, ProcessHeap};
use crate::ptr::{self, GuestPtr, GuestSlice, Sid};
use crate::store::Text;

/// `TRUSTEE_FORM`.
pub const IS_SID: u32 = 0;
pub const IS_NAME: u32 = 1;
const BAD_FORM: u32 = 2;
pub const IS_OBJECTS_AND_SID: u32 = 3;
const IS_OBJECTS_AND_NAME: u32 = 4;
/// `TRUSTEE_IS_IMPERSONATE` (`MULTIPLE_TRUSTEE_OPERATION`).
const IS_IMPERSONATE: u32 = 1;
/// `ACE_OBJECT_TYPE_PRESENT`, `ACE_INHERITED_OBJECT_TYPE_PRESENT`.
const OBJECT: u32 = acl::OBJECT_TYPE_PRESENT;
const INHERITED: u32 = acl::INHERITED_OBJECT_TYPE_PRESENT;

// ---------------------------------------------------------------------------
// What a trustee means.

/// The user of the process token (D794): the prefix's user SID.
pub fn current_user() -> Option<SidBytes> {
    /// `TokenUser`, `TOKEN_QUERY`, `NtCurrentProcess()`.
    const TOKEN_USER: u32 = 1;
    const TOKEN_QUERY: u32 = 0x8;
    const CURRENT_PROCESS: Handle = Handle::from_wide(u64::MAX);
    /// A `TOKEN_USER` with room for its SID after it.
    #[repr(C)]
    struct User {
        /// `SID_AND_ATTRIBUTES`: the SID's address and the attributes.
        user: [Ptr; 2], // raw-address: two fields of one size
        sid: [u8; sid::length(MAX_SUB_AUTHORITIES)],
    }
    let mut token = Handle::NULL;
    if !k::NtOpenProcessToken(CURRENT_PROCESS, TOKEN_QUERY, GuestPtr::of(&mut token)).is_success() {
        return None;
    }
    let mut buf = User { user: [0; 2], sid: [0; sid::length(MAX_SUB_AUTHORITIES)] };
    let mut need = 0u32;
    let (at, size) = (GuestPtr::of(&mut buf).cast(), size_of::<User>() as u32);
    let status = k::NtQueryInformationToken(token, TOKEN_USER, at, size, GuestPtr::of(&mut need));
    k::NtClose(token);
    let known = status.is_success() && sid::valid_header(buf.sid.first_chunk::<8>()?);
    known.then(|| (buf.sid, sid::length(buf.sid[1])))
}

/// Whom a trustee names.
enum Who {
    Sid(GuestPtr<Sid>),
    Name(Text),
    Objects(GuestPtr<ObjectsAndSid>),
}

impl Who {
    /// Other forms are `ERROR_INVALID_PARAMETER` (native run 52146788941,
    /// D1421).
    fn new(form: u32, name: GuestPtr<u8>, ansi: bool) -> Result<Who, Win32> {
        match form {
            IS_NAME => Ok(Who::Name(Text::of(name, ansi))),
            _ if name.is_null() => Err(Win32::INVALID_PARAMETER),
            IS_SID => Ok(Who::Sid(name.cast())),
            IS_OBJECTS_AND_SID => Ok(Who::Objects(name.cast())),
            _ => Err(Win32::INVALID_PARAMETER),
        }
    }

    /// The SID: a SID trustee's own, or the one of a name ([`account`]).
    fn sid(self) -> Result<SidBytes, Win32> {
        match self {
            Who::Sid(p) => valid_sid(p),
            Who::Name(name) => account(name),
            Who::Objects(_) => Err(Win32::INVALID_PARAMETER),
        }
    }
}

/// The SID of a trustee's name: `CURRENT_USER`'s (Learn's special name for the
/// calling thread's user), one of the well-known accounts' (`rtl::account`,
/// D844), or that of the user's own account name (`GetUserNameW`'s, ASCII case
/// ignored, with or without a domain). Other names are `ERROR_NONE_MAPPED`
/// (`limit trustee-names`: minwine has no account database to look names up
/// in). No name is the domain `BUILTIN` (native run 52152108655, D1421).
fn account(name: Text) -> Result<SidBytes, Win32> {
    const LONGEST: usize = 255;
    let Some(name) = name.copy(LONGEST, error::NONE_MAPPED)? else {
        /// `SECURITY_NT_AUTHORITY`, `SECURITY_BUILTIN_DOMAIN_RID`.
        const BUILTIN: ([u8; 6], u32) = ([0, 0, 0, 0, 0, 5], 32);
        return Ok(sid::encode(BUILTIN.0, &[BUILTIN.1]));
    };
    let same = |a: &[u16], b: &mut dyn ExactSizeIterator<Item = u16>| {
        let fold = |c: u16| if (u16::from(b'a')..=u16::from(b'z')).contains(&c) { c - 32 } else { c };
        a.len() == b.len() && a.iter().zip(b).all(|(&a, b)| fold(a) == fold(b))
    };
    let user = || current_user().ok_or(error::NONE_MAPPED);
    if same(&name, &mut b"CURRENT_USER".iter().map(|&b| b.into())) {
        return user();
    }
    if let Some(s) = rtl::account::well_known(&name) {
        return Ok(s);
    }
    // The user's own name, alone or after a domain.
    let account = name.rsplit(|&c| c == u16::from(b'\\')).next().unwrap_or(&name);
    let mut own = [0u16; crate::user::UNLEN + 1];
    let len = crate::user::name(&mut own).ok_or(error::NONE_MAPPED)?;
    if same(account, &mut own[..len].iter().copied()) { user() } else { Err(error::NONE_MAPPED) }
}

/// A trustee with a client (`TRUSTEE_IS_IMPERSONATE`). Another operation leaves
/// `pMultipleTrustee` alone. With it Windows makes a compound entry of the two
/// SIDs, of a type that Learn calls reserved: that is
/// `ERROR_CALL_NOT_IMPLEMENTED` here (`limit trustee-client`). No client is
/// `ERROR_INVALID_PARAMETER`, and one without a SID that error (native run
/// 52150693778, D1421).
fn client(operation: u32, multiple: GuestPtr<Trustee>, ansi: bool) -> Result<(), Win32> {
    if operation != IS_IMPERSONATE {
        return Ok(());
    }
    if multiple.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let t = multiple.read();
    Who::new(t.trustee_form, ptr::field_at(t.name), ansi)?.sid()?;
    guest_common::log::log(&[b"SetEntriesInAcl: minwine has no compound access entries"]);
    Err(Win32::CALL_NOT_IMPLEMENTED)
}

/// The SID of the trustee at `p`, `None` for NULL.
pub fn trustee(p: GuestPtr<Trustee>, ansi: bool) -> Result<Option<SidBytes>, Win32> {
    if p.is_null() {
        return Ok(None);
    }
    let t = p.read();
    client(t.multiple_trustee_operation, ptr::field_at(t.multiple_trustee), ansi)?;
    Who::new(t.trustee_form, ptr::field_at(t.name), ansi)?.sid().map(Some)
}

/// The entries a program gives, whose trustees' names are of one width.
pub struct Entries {
    pub count: u32,
    pub list: GuestPtr<ExplicitAccess>,
    pub ansi: bool,
}

impl Entries {
    /// A count without a list?
    pub fn missing(&self) -> bool {
        self.count != 0 && self.list.is_null()
    }

    /// Those entries, each read once. With `skip`, a `NOT_USED_ACCESS` one is
    /// left out.
    pub fn read(&self, skip: bool) -> Result<Vec<Entry, ProcessHeap>, Win32> {
        /// The most access entries one call takes (minwine's bound, `limit
        /// build-sd-entries`, and `SetEntriesInAclW`'s, D844).
        const MAX: usize = 32;
        const NOT_USED_ACCESS: u32 = 0;
        let mut v = Vec::new_in(ProcessHeap::new());
        for e in GuestSlice::new(self.list, self.count as usize).iter() {
            if skip && e.access_mode == NOT_USED_ACCESS {
                continue;
            }
            let e = entry(&e, self.ansi)?;
            if v.len() == MAX || v.try_reserve(1).is_err() {
                return Err(Win32::NOT_ENOUGH_MEMORY);
            }
            v.push(e);
        }
        Ok(v)
    }
}

/// What an `EXPLICIT_ACCESS` asks for. The entry of an `OBJECTS_AND_SID` is for
/// the object types it has; one without any is a plain entry (Learn: the types
/// are ignored then). An `OBJECTS_AND_NAME` names its types from a directory's
/// schema, which minwine has none of, and is refused (D1282, `limit
/// trustee-objects`).
fn entry(e: &ExplicitAccess, ansi: bool) -> Result<Entry, Win32> {
    client(e.trustee_multiple_trustee_operation, ptr::field_at(e.trustee_multiple_trustee), ansi)?;
    let who = Who::new(e.trustee_form, ptr::field_at(e.trustee_name), ansi)?;
    let (sid, objects) = match who {
        Who::Objects(p) => {
            let o = p.read();
            let present = o.objects_present & (OBJECT | INHERITED);
            let objects = (present != 0).then_some((present, o.object_type_guid, o.inherited_object_type_guid));
            (Who::new(IS_SID, ptr::field_at(o.sid), ansi)?.sid()?, objects)
        }
        who => (who.sid()?, None),
    };
    let inherit = u8::try_from(e.inheritance).unwrap_or(u8::MAX);
    Ok(Entry { mode: e.access_mode, mask: e.access_permissions, inherit, objects, sid })
}

// ---------------------------------------------------------------------------
// The structures.

/// What `TRUSTEE.ptstrName` points to: a string of either width, a SID, an
/// `OBJECTS_AND_SID` or an `OBJECTS_AND_NAME`. Only its address is stored.
type Named = GuestPtr<u8>;

/// A trustee of type `TRUSTEE_IS_UNKNOWN`, no multiple trustee.
fn put(trustee: GuestPtr<Trustee>, form: u32, name: Named) {
    trustee.write(Trustee { trustee_form: form, name: name.arg(), ..Default::default() });
}

/// The trustee at `p`; NULL is one of the form `BAD_FORM` (native run
/// 52146788941, D1421).
fn get(p: GuestPtr<Trustee>) -> Trustee {
    if p.is_null() { Trustee { trustee_form: BAD_FORM, ..Default::default() } } else { p.read() }
}

fn form(p: GuestPtr<Trustee>) -> u32 {
    get(p).trustee_form
}

fn ty(p: GuestPtr<Trustee>) -> u32 {
    get(p).trustee_type
}

/// `ptstrName`, whatever the form. Learn's `GetTrusteeName` says NULL for a SID
/// trustee; Windows gives the SID's address (native run 52146788941, D1421).
fn name(p: GuestPtr<Trustee>) -> Named {
    ptr::field_at(get(p).name)
}

/// The SID is not read (Learn, D880).
fn with_sid(trustee: GuestPtr<Trustee>, sid: GuestPtr<Sid>) {
    put(trustee, IS_SID, sid.cast());
}

fn with_name(trustee: GuestPtr<Trustee>, name: Named) {
    put(trustee, IS_NAME, name);
}

fn access_with_name(ea: GuestPtr<ExplicitAccess>, name: Named, permissions: u32, mode: u32, inheritance: u32) {
    ea.write(ExplicitAccess {
        access_permissions: permissions,
        access_mode: mode,
        inheritance,
        trustee_form: IS_NAME,
        trustee_name: name.arg(),
        ..Default::default()
    });
}

/// Learn has no page for the impersonation forms, and says of `TRUSTEE`
/// that `pMultipleTrustee` is not supported. What they store is what native
/// run 52146788941 shows (D1421).
fn impersonate(trustee: GuestPtr<Trustee>, client: GuestPtr<Trustee>) {
    let own = trustee.read();
    let client = client.arg();
    trustee.write(Trustee { multiple_trustee: client, multiple_trustee_operation: IS_IMPERSONATE, ..own });
}

fn impersonate_access(
    ea: GuestPtr<ExplicitAccess>,
    name: Named,
    client: GuestPtr<Trustee>,
    permissions: u32,
    mode: u32,
    inheritance: u32,
) {
    ea.write(ExplicitAccess {
        access_permissions: permissions,
        access_mode: mode,
        inheritance,
        trustee_multiple_trustee: client.arg(),
        trustee_multiple_trustee_operation: IS_IMPERSONATE,
        trustee_form: IS_NAME,
        trustee_name: name.arg(),
        ..Default::default()
    });
}

fn guid(p: GuestPtr<Guid>) -> [u8; 16] {
    if p.is_null() { [0; 16] } else { p.cast::<[u8; 16]>().read() }
}

/// Which of the two object types were given.
fn present<T>(object: GuestPtr<T>, inherited: GuestPtr<T>) -> u32 {
    (if object.is_null() { 0 } else { OBJECT }) | (if inherited.is_null() { 0 } else { INHERITED })
}

fn objects_and_sid(
    trustee: GuestPtr<Trustee>,
    objects: GuestPtr<ObjectsAndSid>,
    object: GuestPtr<Guid>,
    inherited: GuestPtr<Guid>,
    sid: GuestPtr<Sid>,
) {
    objects.write(ObjectsAndSid {
        objects_present: present(object, inherited),
        object_type_guid: guid(object),
        inherited_object_type_guid: guid(inherited),
        sid: sid.arg(),
        ..Default::default()
    });
    put(trustee, IS_OBJECTS_AND_SID, objects.cast());
}

fn objects_and_name(
    trustee: GuestPtr<Trustee>,
    objects: GuestPtr<ObjectsAndName>,
    object_type: u32,
    object: Named,
    inherited: Named,
    name: Named,
) {
    objects.write(ObjectsAndName {
        objects_present: present(object, inherited),
        object_type,
        object_type_name: object.arg(),
        inherited_object_type_name: inherited.arg(),
        name: name.arg(),
    });
    put(trustee, IS_OBJECTS_AND_NAME, objects.cast());
}

/// The strings are only pointed to, so the A and W forms do the same.
macro_rules! forms {
    ($($a:ident $w:ident($($p:ident: $t:ty),* $(,)?) $(-> $r:ty)? = $f:ident;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "system" fn $a($($p: $t),*) $(-> $r)? {
            $f($($p),*)
        }

        #[unsafe(no_mangle)]
        pub extern "system" fn $w($($p: $t),*) $(-> $r)? {
            $f($($p),*)
        }
    )*};
}

forms! {
    GetTrusteeFormA GetTrusteeFormW(trustee: GuestPtr<Trustee>) -> u32 = form;
    GetTrusteeTypeA GetTrusteeTypeW(trustee: GuestPtr<Trustee>) -> u32 = ty;
    GetTrusteeNameA GetTrusteeNameW(trustee: GuestPtr<Trustee>) -> Named = name;
    BuildTrusteeWithNameA BuildTrusteeWithNameW(trustee: GuestPtr<Trustee>, name: Named) = with_name;
    BuildTrusteeWithSidA BuildTrusteeWithSidW(trustee: GuestPtr<Trustee>, sid: GuestPtr<Sid>) = with_sid;
    BuildExplicitAccessWithNameA BuildExplicitAccessWithNameW(
        ea: GuestPtr<ExplicitAccess>, name: Named, permissions: u32, mode: u32, inheritance: u32,
    ) = access_with_name;
    BuildImpersonateTrusteeA BuildImpersonateTrusteeW(
        trustee: GuestPtr<Trustee>, client: GuestPtr<Trustee>,
    ) = impersonate;
    BuildImpersonateExplicitAccessWithNameA BuildImpersonateExplicitAccessWithNameW(
        ea: GuestPtr<ExplicitAccess>, name: Named, client: GuestPtr<Trustee>, permissions: u32, mode: u32,
        inheritance: u32,
    ) = impersonate_access;
    BuildTrusteeWithObjectsAndSidA BuildTrusteeWithObjectsAndSidW(
        trustee: GuestPtr<Trustee>, objects: GuestPtr<ObjectsAndSid>, object: GuestPtr<Guid>,
        inherited: GuestPtr<Guid>, sid: GuestPtr<Sid>,
    ) = objects_and_sid;
    BuildTrusteeWithObjectsAndNameA BuildTrusteeWithObjectsAndNameW(
        trustee: GuestPtr<Trustee>, objects: GuestPtr<ObjectsAndName>, object_type: u32, object: Named,
        inherited: Named, name: Named,
    ) = objects_and_name;
}
