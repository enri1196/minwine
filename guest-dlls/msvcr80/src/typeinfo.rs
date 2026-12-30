//! The undecorated names of `type_info` objects. Visual C++ 2005 makes one when
//! a program first asks `type_info::name`, keeps it in the object and lists the
//! block in the module's `__type_info_root_node`. `name` is not exported yet, so
//! no list has a block unless the program made it.

use guest_common::field;
use guest_common::ptr::GuestPtr;

use crate::imports::free;

nt_types::abi_struct! {
    #[layout(size = 16, x86 = 8)]
    /// `class type_info`, without the decorated name that follows (`typeinfo.h`).
    #[repr(C)]
    pub struct TypeInfo {
        vfptr: GuestPtr<u8> = 0 | 0,
        /// `_m_data`: the undecorated name, once made.
        name: GuestPtr<u8> = 8 | 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 16, x86 = 8)]
    /// `struct __type_info_node` (`typeinfo.h`).
    #[repr(C)]
    pub struct Node {
        block: GuestPtr<u8> = 0 | 0,
        next: GuestPtr<Node> = 8 | 4,
    }
}

/// `void type_info::_type_info_dtor_internal_method()`: what `~type_info` does,
/// give back the name.
pub extern "C" fn forget(this: GuestPtr<TypeInfo>) {
    let name = field!(this, TypeInfo.name).read();
    if !name.is_null() {
        field!(this, TypeInfo.name).write(GuestPtr::null());
        free(name);
    }
}

/// `void __clean_type_info_names_internal(__type_info_node *root)`: the module
/// ends; give back every listed name and the list.
#[unsafe(no_mangle)]
pub extern "C" fn __clean_type_info_names_internal(root: GuestPtr<Node>) {
    let mut node = field!(root, Node.next).read();
    field!(root, Node.next).write(GuestPtr::null());
    while !node.is_null() {
        let next = field!(node, Node.next).read();
        free(field!(node, Node.block).read());
        free(node.cast());
        node = next;
    }
}
