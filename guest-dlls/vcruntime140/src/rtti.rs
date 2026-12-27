//! RTTI at run time (D772): `__std_type_info_hash`, `__std_type_info_compare`,
//! `__std_type_info_destroy_list`, `__std_type_info_name` (D897),
//! `__RTDynamicCast` and `__AdjustPointer` (D1178), over `vcruntime_eh::rtti`.
//! RTTI records are read under the guest-pointer
//! contract (D14): a bad record faults in the caller, as on Windows.

use core::ffi::c_void;

use crt::abi::{Pmd, TypeDescriptor};
use guest_common::field;
use guest_common::ptr::GuestPtr;
use vcruntime_eh::rtti::{self, TypeInfoData};

use crate::imports;

/// The list of a module's undecorated names (`__type_info_node`,
/// `vcruntime_typeinfo.h`): an `SLIST_HEADER`, which only ntdll looks into.
pub enum NameList {}

/// One undecorated name, a `malloc` block on the [`NameList`]: the `SLIST_ENTRY`, then the text.
#[repr(C)]
pub struct NameNode {
    next: GuestPtr<NameNode>,
}

/// `size_t __std_type_info_hash(const __std_type_info_data *data)`.
#[unsafe(no_mangle)]
pub extern "C" fn __std_type_info_hash(data: GuestPtr<TypeInfoData>) -> usize {
    rtti::hash(data)
}

/// `int __std_type_info_compare(const __std_type_info_data *lhs, const
/// __std_type_info_data *rhs)`.
#[unsafe(no_mangle)]
pub extern "C" fn __std_type_info_compare(lhs: GuestPtr<TypeInfoData>, rhs: GuestPtr<TypeInfoData>) -> i32 {
    rtti::compare(lhs, rhs)
}

/// `void __std_type_info_destroy_list(__type_info_node *root)`: free the
/// cached names on the list, an `SLIST_HEADER` flushed at once. The nodes
/// are `malloc`'s (`__std_type_info_name` allocates them).
#[unsafe(no_mangle)]
pub extern "C" fn __std_type_info_destroy_list(root: GuestPtr<NameList>) {
    let mut node = imports::RtlInterlockedFlushSList(root);
    while !node.is_null() {
        let next = field!(node, NameNode.next).read();
        imports::free(node.cast());
        node = next;
    }
}

/// `const char *__std_type_info_name(__std_type_info_data *data,
/// __type_info_node *root)` (D897): guest-common's core with `malloc`'s
/// nodes, as ucrtbase's export.
#[unsafe(no_mangle)]
pub extern "C" fn __std_type_info_name(data: GuestPtr<TypeInfoData>, root: GuestPtr<NameList>) -> GuestPtr<u8> {
    let name = guest_common::typeinfo::name(
        data.addr(),
        root.addr(),
        |size| imports::malloc(size as usize).addr(),
        |node| imports::free(GuestPtr::new(node)),
        |head, node| {
            imports::RtlInterlockedPushEntrySList(GuestPtr::new(head), GuestPtr::new(node));
        },
    );
    GuestPtr::new(name)
}

/// `PVOID __RTDynamicCast(PVOID inptr, LONG VfDelta, PVOID SrcType, PVOID
/// TargetType, BOOL isReference)`: the target sub-object, or NULL. A
/// failed reference cast would throw `std::bad_cast`, which minwine's
/// vcruntime140 cannot raise yet: it ends the process visibly
/// (`STATUS_NOT_IMPLEMENTED`).
#[unsafe(no_mangle)]
pub extern "C" fn __RTDynamicCast(
    object: GuestPtr<c_void>,
    vf_delta: i32,
    source: GuestPtr<TypeDescriptor>,
    target: GuestPtr<TypeDescriptor>,
    is_reference: i32,
) -> GuestPtr<c_void> {
    rtti::dynamic_cast(object, vf_delta, source, target, is_reference != 0)
}

/// `void *__AdjustPointer(void *this, const PMD &pmd)` (D1178): the base
/// sub-object `pmd` places in `this`. msvcp140's `exception_ptr` calls it to
/// copy a thrown object.
#[unsafe(no_mangle)]
pub extern "C" fn __AdjustPointer(this: GuestPtr<c_void>, pmd: GuestPtr<Pmd>) -> GuestPtr<c_void> {
    rtti::adjust_pointer(this, pmd)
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
pub extern "C" fn __RTtypeid(object: GuestPtr<c_void>) -> GuestPtr<TypeDescriptor> {
    rtti::type_id(object)
}
