//! RTTI at run time (D772): `__std_type_info_hash`, `__std_type_info_compare`,
//! `__std_type_info_destroy_list`, `__std_type_info_name` (D897),
//! `__RTDynamicCast` and `__AdjustPointer` (D1178), over `crt::cxxeh::rtti`. RTTI records are read under the guest-pointer
//! contract (D14): a bad record faults in the caller, as on Windows.

use crt::cxxeh::rtti::Arch;
use crt::cxxeh::{Mem, rtti};
use guest_common::ptr::{copy, read_ptr};
use nt_types::Ptr;

use crate::imports;

/// The program's memory.
struct Guest;

impl Mem for Guest {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        copy(buf.as_mut_ptr() as u64, addr, buf.len() as u64);
        true
    }
}

/// `size_t __std_type_info_hash(const __std_type_info_data *data)`.
#[unsafe(no_mangle)]
pub extern "C" fn __std_type_info_hash(data: Ptr) -> u64 {
    let data = nt_types::wide(data);
    rtti::type_info_hash(&Guest, Arch::OWN, data).unwrap_or_else(vcruntime_eh::bad)
}

/// `int __std_type_info_compare(const __std_type_info_data *lhs, const
/// __std_type_info_data *rhs)`.
#[unsafe(no_mangle)]
pub extern "C" fn __std_type_info_compare(lhs: Ptr, rhs: Ptr) -> i32 {
    let lhs = nt_types::wide(lhs);
    let rhs = nt_types::wide(rhs);
    rtti::type_info_compare(&Guest, Arch::OWN, lhs, rhs).unwrap_or_else(vcruntime_eh::bad)
}

/// `void __std_type_info_destroy_list(__type_info_node *root)`: free the
/// cached names on the list, an `SLIST_HEADER` flushed at once. The nodes
/// are `malloc`'s (`__std_type_info_name` allocates them).
#[unsafe(no_mangle)]
pub extern "C" fn __std_type_info_destroy_list(root: Ptr) {
    let root = nt_types::wide(root);
    let mut node = imports::RtlInterlockedFlushSList(root);
    while node != 0 {
        let next = read_ptr(node);
        imports::free(node);
        node = next;
    }
}

/// `const char *__std_type_info_name(__std_type_info_data *data,
/// __type_info_node *root)` (D897): guest-common's core with `malloc`'s
/// nodes, as ucrtbase's export.
#[unsafe(no_mangle)]
pub extern "C" fn __std_type_info_name(data: Ptr, root: Ptr) -> u64 {
    let data = nt_types::wide(data);
    let root = nt_types::wide(root);
    guest_common::typeinfo::name(data, root, imports::malloc, imports::free, |h, e| {
        imports::RtlInterlockedPushEntrySList(h, e);
    })
}

/// `PVOID __RTDynamicCast(PVOID inptr, LONG VfDelta, PVOID SrcType, PVOID
/// TargetType, BOOL isReference)`: the target sub-object, or NULL. A
/// failed reference cast would throw `std::bad_cast`, which minwine's
/// vcruntime140 cannot raise yet: it ends the process visibly
/// (`STATUS_NOT_IMPLEMENTED`).
#[unsafe(no_mangle)]
pub extern "C" fn __RTDynamicCast(inptr: Ptr, vf_delta: i32, src: Ptr, target: Ptr, is_reference: i32) -> u64 {
    let inptr = nt_types::wide(inptr);
    let src = nt_types::wide(src);
    let target = nt_types::wide(target);
    if inptr == 0 {
        return 0;
    }
    match rtti::dynamic_cast(&Guest, Arch::OWN, inptr, vf_delta, src, target).unwrap_or_else(vcruntime_eh::bad) {
        Some(p) => p,
        None if is_reference != 0 => guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED),
        None => 0,
    }
}

/// `void *__AdjustPointer(void *this, const PMD &pmd)` (D1178): the base
/// sub-object `pmd` places in `this`. msvcp140's `exception_ptr` calls it to
/// copy a thrown object.
#[unsafe(no_mangle)]
pub extern "C" fn __AdjustPointer(this: Ptr, pmd: Ptr) -> u64 {
    let this = nt_types::wide(this);
    let pmd = nt_types::wide(pmd);
    rtti::adjust_pointer(&Guest, Arch::OWN, this, pmd).unwrap_or_else(vcruntime_eh::bad)
}

/// `PVOID __RTtypeid(PVOID inptr)` (D907): `typeid` of a polymorphic
/// object, the type descriptor (`type_info`) of its complete object, read
/// from its complete object locator. Windows throws `std::bad_typeid` for
/// NULL and `std::__non_rtti_object` for an object without a locator;
/// minwine's vcruntime140 cannot raise those yet, so NULL ends the process
/// visibly (`STATUS_NOT_IMPLEMENTED`, as `__RTDynamicCast`'s failed
/// reference cast) and a bad locator as `__RTDynamicCast`'s does (`limit
/// rtti-throw`).
#[unsafe(no_mangle)]
pub extern "C" fn __RTtypeid(inptr: Ptr) -> u64 {
    let inptr = nt_types::wide(inptr);
    if inptr == 0 {
        guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED);
    }
    rtti::type_id(&Guest, Arch::OWN, inptr).unwrap_or_else(vcruntime_eh::bad)
}
