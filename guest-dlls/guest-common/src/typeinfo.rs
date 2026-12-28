//! `__std_type_info_name` and `__std_type_info_destroy_list`: one core for
//! vcruntime140's exports and ucrtbase's (D897), each DLL passing its
//! allocator and its interlocked list functions.

use crt::cxxeh::undname;

use crate::field;
use crate::ptr::{self, GuestPtr};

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

/// The list of a module's undecorated names (`__type_info_node`,
/// `vcruntime_typeinfo.h`): an `SLIST_HEADER`, which only ntdll looks into.
#[derive(Debug)]
pub enum NameList {}

/// One undecorated name, a `malloc` block on the [`NameList`]: its
/// `SLIST_ENTRY` (D897, r3 `typeinfo-*-node-offset=16`), one pointer on x86
/// (D1150), then the text.
#[repr(C)]
#[cfg_attr(not(target_arch = "x86"), repr(align(16)))]
#[derive(Debug)]
pub struct NameNode {
    next: GuestPtr<NameNode>,
}

/// `const char *__std_type_info_name(__std_type_info_data *data,
/// __type_info_node *root)` (D897): `data->_UndecoratedName` when it is
/// set (r3 `typeinfo-*-preset-field returned=field depth-change=0`); else
/// the undecorated name ([`undname::type_info_name`]) in a node `alloc`
/// gives, the text after its [`NameNode`], stored in `_UndecoratedName` and the node
/// pushed on `root` (r3 `filled=yes field=same depth-change=1`). A thread
/// that loses the race for the field frees its node and returns the
/// winner's (inferred). NULL when the node cannot be allocated (inferred).
pub fn name(
    data: GuestPtr<TypeInfoData>,
    root: GuestPtr<NameList>,
    alloc: impl FnOnce(usize) -> GuestPtr<NameNode>,
    free: impl FnOnce(GuestPtr<NameNode>),
    push: impl FnOnce(GuestPtr<NameList>, GuestPtr<NameNode>),
) -> GuestPtr<u8> {
    let cached = field!(data, TypeInfoData.undecorated_name);
    let have = cached.load();
    if !have.is_null() {
        return have;
    }
    let decorated: GuestPtr<u8> = field!(data, TypeInfoData.decorated_name).cast();
    let len = ptr::strlen(decorated.addr());
    let node = alloc(size_of::<NameNode>() + undname::type_info_name_room(len) + 1);
    if node.is_null() {
        return GuestPtr::null();
    }
    let text: GuestPtr<u8> = node.add(1).cast();
    let mut name = [0u8; 512];
    let n = if len <= name.len() {
        let mut dec = [0u8; 512];
        for (i, b) in dec[..len].iter_mut().enumerate() {
            *b = decorated.add(i).read();
        }
        undname::type_info_name(&dec[..len], &mut name)
    } else {
        None
    };
    match n {
        Some(n) => {
            for (i, &b) in name[..n].iter().enumerate() {
                text.add(i).write(b);
            }
            text.add(n).write(0);
        }
        None => {
            // Longer than this core reads: the decorated name without its
            // dot, as for a name the undecorator cannot read.
            let skip = usize::from(decorated.read() == b'.');
            for i in skip..len {
                text.add(i - skip).write(decorated.add(i).read());
            }
            text.add(len - skip).write(0);
        }
    }
    if let Err(winner) = cached.compare_exchange_seen(GuestPtr::null(), text) {
        free(node);
        return winner;
    }
    push(root, node);
    text
}

/// `void __std_type_info_destroy_list(__type_info_node *root)` (D772, D892):
/// give each name of the list that `flush` emptied to `free`.
pub fn free_names(flushed: GuestPtr<NameNode>, free: impl Fn(GuestPtr<NameNode>)) {
    let mut node = flushed;
    while !node.is_null() {
        let next = field!(node, NameNode.next).read();
        free(node);
        node = next;
    }
}
