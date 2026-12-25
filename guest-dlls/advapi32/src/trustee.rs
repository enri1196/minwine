//! `TRUSTEE`s (M11, D1281): what a program fills in to say whom an access
//! entry is for, and reads back. Learn gives each function's result; none
//! checks its arguments.

use guest_common::ptr::GuestPtr;
use nt_types::abi::{ExplicitAccess, ObjectsAndName, ObjectsAndSid, Trustee};
use nt_types::{Ptr, wide};

/// `TRUSTEE_FORM`.
const IS_SID: u32 = 0;
const IS_NAME: u32 = 1;
const BAD_FORM: u32 = 2;
const IS_OBJECTS_AND_SID: u32 = 3;
const IS_OBJECTS_AND_NAME: u32 = 4;
/// `TRUSTEE_IS_IMPERSONATE` (`MULTIPLE_TRUSTEE_OPERATION`).
const IS_IMPERSONATE: u32 = 1;
/// `ACE_OBJECT_TYPE_PRESENT`, `ACE_INHERITED_OBJECT_TYPE_PRESENT`.
const OBJECT: u32 = rtl::acl::OBJECT_TYPE_PRESENT;
const INHERITED: u32 = rtl::acl::INHERITED_OBJECT_TYPE_PRESENT;

fn put(trustee: Ptr, form: u32, name: Ptr) {
    let t = Trustee { trustee_form: form, name, ..Default::default() };
    GuestPtr::<Trustee>::new(wide(trustee)).write(t);
}

/// The trustee at `p`; NULL is one of the form `BAD_FORM` (inferred).
fn get(p: Ptr) -> Trustee {
    if p == 0 {
        return Trustee { trustee_form: BAD_FORM, ..Default::default() };
    }
    GuestPtr::<Trustee>::new(wide(p)).read()
}

fn form(p: Ptr) -> u32 {
    get(p).trustee_form
}

fn ty(p: Ptr) -> u32 {
    get(p).trustee_type
}

/// `ptstrName`, and NULL for a SID trustee (Learn's `GetTrusteeName`). Learn
/// says nothing of the other forms there: theirs is what its `TRUSTEE` page
/// says the member points to, an `OBJECTS_AND_SID` or `OBJECTS_AND_NAME`
/// (inferred).
fn name(p: Ptr) -> Ptr {
    let t = get(p);
    if t.trustee_form == IS_SID { 0 } else { t.name }
}

/// Learn has no page for the impersonation forms, and says of `TRUSTEE`
/// that `pMultipleTrustee` is not supported. What they store is inferred
/// from the members' names.
fn impersonate(trustee: Ptr, client: Ptr) {
    let at = GuestPtr::<Trustee>::new(wide(trustee));
    at.write(Trustee { multiple_trustee: client, multiple_trustee_operation: IS_IMPERSONATE, ..at.read() });
}

fn impersonate_access(ea: Ptr, name: Ptr, client: Ptr, permissions: u32, mode: u32, inheritance: u32) {
    GuestPtr::<ExplicitAccess>::new(wide(ea)).write(ExplicitAccess {
        access_permissions: permissions,
        access_mode: mode,
        inheritance,
        trustee_multiple_trustee: client,
        trustee_multiple_trustee_operation: IS_IMPERSONATE,
        trustee_form: IS_NAME,
        trustee_name: name,
        ..Default::default()
    });
}

fn guid(p: Ptr) -> [u8; 16] {
    if p == 0 { [0; 16] } else { GuestPtr::<[u8; 16]>::new(wide(p)).read() }
}

/// Which of the two object types were given.
fn present(object: Ptr, inherited: Ptr) -> u32 {
    (if object == 0 { 0 } else { OBJECT }) | (if inherited == 0 { 0 } else { INHERITED })
}

fn objects_and_sid(trustee: Ptr, objects: Ptr, object: Ptr, inherited: Ptr, sid: Ptr) {
    GuestPtr::<ObjectsAndSid>::new(wide(objects)).write(ObjectsAndSid {
        objects_present: present(object, inherited),
        object_type_guid: guid(object),
        inherited_object_type_guid: guid(inherited),
        sid,
        ..Default::default()
    });
    put(trustee, IS_OBJECTS_AND_SID, objects);
}

fn objects_and_name(trustee: Ptr, objects: Ptr, object_type: u32, object: Ptr, inherited: Ptr, name: Ptr) {
    GuestPtr::<ObjectsAndName>::new(wide(objects)).write(ObjectsAndName {
        objects_present: present(object, inherited),
        object_type,
        object_type_name: object,
        inherited_object_type_name: inherited,
        name,
    });
    put(trustee, IS_OBJECTS_AND_NAME, objects);
}

/// The strings are only pointed to, so the A and W forms do the same.
macro_rules! forms {
    ($($a:ident $w:ident($($p:ident: $t:ty),*) $(-> $r:ty)? = $f:ident;)*) => {$(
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
    GetTrusteeFormA GetTrusteeFormW(trustee: Ptr) -> u32 = form;
    GetTrusteeTypeA GetTrusteeTypeW(trustee: Ptr) -> u32 = ty;
    GetTrusteeNameA GetTrusteeNameW(trustee: Ptr) -> Ptr = name;
    BuildImpersonateTrusteeA BuildImpersonateTrusteeW(trustee: Ptr, client: Ptr) = impersonate;
    BuildImpersonateExplicitAccessWithNameA BuildImpersonateExplicitAccessWithNameW(ea: Ptr, name: Ptr, client: Ptr, permissions: u32, mode: u32, inheritance: u32) = impersonate_access;
    BuildTrusteeWithObjectsAndSidA BuildTrusteeWithObjectsAndSidW(trustee: Ptr, objects: Ptr, object: Ptr, inherited: Ptr, sid: Ptr) = objects_and_sid;
    BuildTrusteeWithObjectsAndNameA BuildTrusteeWithObjectsAndNameW(trustee: Ptr, objects: Ptr, object_type: u32, object: Ptr, inherited: Ptr, name: Ptr) = objects_and_name;
}

/// As `BuildTrusteeWithSidW`: the SID is not read.
#[unsafe(no_mangle)]
pub extern "system" fn BuildTrusteeWithSidA(trustee: Ptr, sid: Ptr) {
    put(trustee, IS_SID, sid);
}
