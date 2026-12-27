//! The compiler's casts at run time (D772, D907, D1271), which vcruntime140,
//! ucrtbase and msvcrt export (D1329), over `crt::cxxeh::rtti`. RTTI records
//! are read under the guest-pointer contract (D14): a bad one ends the process.
//!
//! What Windows throws here, `std::bad_cast` and `std::bad_typeid`, cannot be
//! raised yet and ends the process visibly (`limit rtti-throw`, D772).

use core::ffi::c_void;

use crt::abi::{Pmd, TypeDescriptor};
use crt::cxxeh::rtti::{self, Arch};
use guest_common::ptr::GuestPtr;

use crate::{Program, bad};

/// `__std_type_info_data` (`vcruntime_typeinfo.h`), the part of a `type_info`
/// after its vftable.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct TypeInfoData {
    /// The cached text of `__std_type_info_name`, NULL until it is asked for.
    pub undecorated_name: GuestPtr<u8>,
    /// NUL-terminated; its first byte stands for them all.
    pub decorated_name: [u8; 1],
}

fn throw_unsupported() -> ! {
    guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
}

/// `__RTDynamicCast(inptr, VfDelta, SrcType, TargetType, isReference)`: the
/// sub-object of type `target`, or NULL; NULL for a NULL `object`.
pub fn dynamic_cast(
    object: GuestPtr<c_void>,
    vf_delta: i32,
    source: GuestPtr<TypeDescriptor>,
    target: GuestPtr<TypeDescriptor>,
    is_reference: bool,
) -> GuestPtr<c_void> {
    if object.is_null() {
        return GuestPtr::null();
    }
    match rtti::dynamic_cast(&Program, Arch::OWN, object.addr(), vf_delta, source.addr(), target.addr())
        .unwrap_or_else(bad)
    {
        Some(p) => GuestPtr::new(p),
        None if is_reference => throw_unsupported(),
        None => GuestPtr::null(),
    }
}

/// `__RTtypeid(inptr)`: the type descriptor (`type_info`) of the complete
/// object of the polymorphic object `object`.
pub fn type_id(object: GuestPtr<c_void>) -> GuestPtr<TypeDescriptor> {
    if object.is_null() {
        throw_unsupported();
    }
    GuestPtr::new(rtti::type_id(&Program, Arch::OWN, object.addr()).unwrap_or_else(bad))
}

/// `__std_type_info_hash(data)` (D772): of the decorated name.
pub fn hash(data: GuestPtr<TypeInfoData>) -> usize {
    rtti::type_info_hash(&Program, Arch::OWN, data.addr()).unwrap_or_else(bad) as usize
}

/// `__std_type_info_compare(lhs, rhs)` (D772): of the decorated names.
pub fn compare(lhs: GuestPtr<TypeInfoData>, rhs: GuestPtr<TypeInfoData>) -> i32 {
    rtti::type_info_compare(&Program, Arch::OWN, lhs.addr(), rhs.addr()).unwrap_or_else(bad)
}

/// `__AdjustPointer(this, pmd)` (D1178): the base sub-object `pmd` places in
/// `object`.
pub fn adjust_pointer(object: GuestPtr<c_void>, pmd: GuestPtr<Pmd>) -> GuestPtr<c_void> {
    GuestPtr::new(rtti::adjust_pointer(&Program, Arch::OWN, object.addr(), pmd.addr()).unwrap_or_else(bad))
}

/// `__RTCastToVoid(inptr)`: `dynamic_cast<void *>`, the complete object of the
/// polymorphic sub-object at `object`; NULL for NULL.
pub fn cast_to_void(object: GuestPtr<c_void>) -> GuestPtr<c_void> {
    if object.is_null() {
        return GuestPtr::null();
    }
    GuestPtr::new(rtti::cast_to_void(&Program, Arch::OWN, object.addr()).unwrap_or_else(bad))
}
