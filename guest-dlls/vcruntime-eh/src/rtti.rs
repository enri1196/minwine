//! The compiler's casts at run time (D772, D907, D1271), which vcruntime140,
//! ucrtbase and msvcrt export (D1329), over `crt::cxxeh::rtti`. RTTI records
//! are read under the guest-pointer contract (D14): a bad one ends the process.
//!
//! What Windows throws here, `std::bad_cast` and `std::bad_typeid`, cannot be
//! raised yet and ends the process visibly (`limit rtti-throw`, D772).

use crt::cxxeh::Mem;
use crt::cxxeh::rtti::{self, Arch};
use guest_common::ptr::copy;

use crate::bad;

/// The program's memory.
struct Guest;

impl Mem for Guest {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        copy(buf.as_mut_ptr() as u64, addr, buf.len() as u64);
        true
    }
}

fn throw_unsupported() -> ! {
    guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
}

/// `__RTDynamicCast(inptr, VfDelta, SrcType, TargetType, isReference)`: the
/// target sub-object, or 0; 0 for a NULL `inptr`.
pub fn dynamic_cast(inptr: u64, vf_delta: i32, src: u64, target: u64, is_reference: bool) -> u64 {
    if inptr == 0 {
        return 0;
    }
    match rtti::dynamic_cast(&Guest, Arch::OWN, inptr, vf_delta, src, target).unwrap_or_else(bad) {
        Some(p) => p,
        None if is_reference => throw_unsupported(),
        None => 0,
    }
}

/// `__RTtypeid(inptr)`: the type descriptor (`type_info`) of the complete
/// object of the polymorphic object `inptr`.
pub fn type_id(inptr: u64) -> u64 {
    if inptr == 0 {
        throw_unsupported();
    }
    rtti::type_id(&Guest, Arch::OWN, inptr).unwrap_or_else(bad)
}

/// `__RTCastToVoid(inptr)`: `dynamic_cast<void *>`, the complete object of the
/// polymorphic sub-object at `inptr`; 0 for NULL.
pub fn cast_to_void(inptr: u64) -> u64 {
    if inptr == 0 {
        return 0;
    }
    rtti::cast_to_void(&Guest, Arch::OWN, inptr).unwrap_or_else(bad)
}
