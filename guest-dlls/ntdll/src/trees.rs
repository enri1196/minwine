//! ntdll's intrusive trees (D1275): splay links, AVL and red-black
//! balanced nodes, ANSI prefix tables, and the pointer mapping of the
//! process, over [`rtl::splay`], [`rtl::balanced`] and [`rtl::prefix`].

use core::sync::atomic::AtomicU64;

use guest_common::log::Once;
use nt_types::status::NtStatus;
use nt_types::{Ptr, wide};
use rtl::balanced::{self, Mapping, Place};
use rtl::mem::Memory;
use rtl::{field, prefix, splay};

use crate::mem::{Guest, alloc, locked, release};
use crate::ptr::{read_ptr, write_ptr};

/// `PRTL_SPLAY_LINKS RtlSplay(PRTL_SPLAY_LINKS Links)`: the new root.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSplay(links: Ptr) -> u64 {
    splay::splay(&mut Guest, wide(links))
}

/// `PRTL_SPLAY_LINKS RtlDelete(PRTL_SPLAY_LINKS Links)`: the new root, NULL
/// for an empty tree.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDelete(links: Ptr) -> u64 {
    splay::delete(&mut Guest, wide(links))
}

/// `VOID RtlDeleteNoSplay(PRTL_SPLAY_LINKS Links, PRTL_SPLAY_LINKS *Root)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteNoSplay(links: Ptr, root: Ptr) {
    splay::delete_no_splay(&mut Guest, wide(links), wide(root));
}

/// `PRTL_SPLAY_LINKS RtlSubtreeSuccessor(PRTL_SPLAY_LINKS Links)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSubtreeSuccessor(links: Ptr) -> u64 {
    splay::subtree_neighbour(&Guest, wide(links), true)
}

/// `PRTL_SPLAY_LINKS RtlSubtreePredecessor(PRTL_SPLAY_LINKS Links)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSubtreePredecessor(links: Ptr) -> u64 {
    splay::subtree_neighbour(&Guest, wide(links), false)
}

/// `PRTL_SPLAY_LINKS RtlRealSuccessor(PRTL_SPLAY_LINKS Links)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRealSuccessor(links: Ptr) -> u64 {
    splay::neighbour(&Guest, wide(links), true)
}

/// `PRTL_SPLAY_LINKS RtlRealPredecessor(PRTL_SPLAY_LINKS Links)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRealPredecessor(links: Ptr) -> u64 {
    splay::neighbour(&Guest, wide(links), false)
}

/// `CHAR RtlAvlInsertNodeEx(PRTL_BALANCED_NODE *Root, PRTL_BALANCED_NODE Parent, BOOLEAN Right, PRTL_BALANCED_NODE Node)`:
/// 1 when the tree grew higher (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAvlInsertNodeEx(root: Ptr, parent: Ptr, right: u8, node: Ptr) -> u8 {
    balanced::avl_insert_node(&mut Guest, wide(root), wide(parent), right != 0, wide(node)) as u8
}

/// `VOID RtlAvlRemoveNode(PRTL_BALANCED_NODE *Root, PRTL_BALANCED_NODE Node)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAvlRemoveNode(root: Ptr, node: Ptr) {
    balanced::avl_remove_node(&mut Guest, wide(root), wide(node));
}

/// The changes of a red-black tree that were not made, each logged once.
static REFUSED: Once = Once::new();

/// Only a tree with encoded links is refused: their encoding is not
/// documented.
fn changed(done: bool, flag: u64, function: &[u8]) -> u8 {
    if !done {
        REFUSED.log(flag, &[b"ntdll.dll!", function, b": a red-black tree with encoded links is not supported"]);
    }
    done.into()
}

/// `BOOLEAN RtlRbInsertNodeEx(PRTL_RB_TREE Tree, PRTL_BALANCED_NODE Parent, BOOLEAN Right, PRTL_BALANCED_NODE Node)`:
/// FALSE for a tree with encoded links.
#[unsafe(no_mangle)]
pub extern "system" fn RtlRbInsertNodeEx(tree: Ptr, parent: Ptr, right: u8, node: Ptr) -> u8 {
    let done = balanced::rb_insert_node(&mut Guest, wide(tree), wide(parent), right != 0, wide(node));
    changed(done, 1, b"RtlRbInsertNodeEx")
}

/// `BOOLEAN RtlRbRemoveNode(PRTL_RB_TREE Tree, PRTL_BALANCED_NODE Node)`:
/// FALSE for a tree with encoded links.
#[unsafe(no_mangle)]
pub extern "system" fn RtlRbRemoveNode(tree: Ptr, node: Ptr) -> u8 {
    changed(balanced::rb_remove_node(&mut Guest, wide(tree), wide(node)), 2, b"RtlRbRemoveNode")
}

/// `VOID PfxInitialize(PPREFIX_TABLE PrefixTable)`
#[unsafe(no_mangle)]
pub extern "system" fn PfxInitialize(table: Ptr) {
    prefix::init(&mut Guest, wide(table));
}

/// `BOOLEAN PfxInsertPrefix(PPREFIX_TABLE PrefixTable, PSTRING Prefix, PPREFIX_TABLE_ENTRY PrefixTableEntry)`
#[unsafe(no_mangle)]
pub extern "system" fn PfxInsertPrefix(table: Ptr, name: Ptr, entry: Ptr) -> u8 {
    prefix::insert(&mut Guest, wide(table), wide(name), wide(entry)) as u8
}

/// `VOID PfxRemovePrefix(PPREFIX_TABLE PrefixTable, PPREFIX_TABLE_ENTRY PrefixTableEntry)`
#[unsafe(no_mangle)]
pub extern "system" fn PfxRemovePrefix(table: Ptr, entry: Ptr) {
    prefix::remove(&mut Guest, wide(table), wide(entry));
}

/// `PPREFIX_TABLE_ENTRY PfxFindPrefix(PPREFIX_TABLE PrefixTable, PSTRING FullName)`
#[unsafe(no_mangle)]
pub extern "system" fn PfxFindPrefix(table: Ptr, name: Ptr) -> u64 {
    prefix::find(&Guest, wide(table), wide(name))
}

/// The process's pointer mapping: an `RTL_RB_TREE` of [`Mapping`]s, and its
/// SRW lock.
static MAPPING: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static MAPPING_LOCK: AtomicU64 = AtomicU64::new(0);

fn mapping() -> u64 {
    MAPPING.as_ptr() as u64
}

/// `NTSTATUS RtlCompareExchangePointerMapping(PVOID Key, PVOID Value, PVOID *CompareValue, PVOID *PreviousValue)`:
/// a key that is there keeps its value unless `*CompareValue` is it (or
/// `CompareValue` is NULL).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompareExchangePointerMapping(key: Ptr, value: Ptr, compare: Ptr, previous: Ptr) -> u32 {
    let (key, value) = (wide(key), wide(value));
    let expected = (wide(compare) != 0).then(|| read_ptr(wide(compare)));
    let (status, was) = locked(&MAPPING_LOCK, || match balanced::map_find(&Guest, mapping(), key) {
        Place::At(node) => {
            let slot = field!(node, Mapping<Ptr>, value);
            let was = Guest.ptr(slot);
            if expected.is_none_or(|e| e == was) {
                Guest.set_ptr(slot, value);
            }
            (NtStatus::OBJECT_NAME_EXISTS.0, was)
        }
        Place::Below { parent, right } => {
            let node = alloc(balanced::mapping_len::<Ptr>());
            if node == 0 {
                return (NtStatus::INSUFFICIENT_RESOURCES.0, 0);
            }
            Guest.set_ptr(field!(node, Mapping<Ptr>, key), key);
            Guest.set_ptr(field!(node, Mapping<Ptr>, value), value);
            balanced::rb_insert_node(&mut Guest, mapping(), parent, right, node);
            (NtStatus::SUCCESS.0, expected.unwrap_or(0))
        }
    });
    if status != NtStatus::INSUFFICIENT_RESOURCES.0 && wide(previous) != 0 {
        write_ptr(wide(previous), was);
    }
    status
}

/// Answer a query: write what was found.
fn found(value: Ptr, was: Option<u64>) -> u32 {
    match was {
        Some(v) => {
            write_ptr(wide(value), v);
            NtStatus::SUCCESS.0
        }
        None => NtStatus::NOT_FOUND.0,
    }
}

/// `NTSTATUS RtlQueryPointerMapping(PVOID Key, PVOID *Value)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryPointerMapping(key: Ptr, value: Ptr) -> u32 {
    let was = locked(&MAPPING_LOCK, || match balanced::map_find(&Guest, mapping(), wide(key)) {
        Place::At(node) => Some(Guest.ptr(field!(node, Mapping<Ptr>, value))),
        Place::Below { .. } => None,
    });
    found(value, was)
}

/// `NTSTATUS RtlRemovePointerMapping(PVOID Key, PVOID *Value)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRemovePointerMapping(key: Ptr, value: Ptr) -> u32 {
    let was = locked(&MAPPING_LOCK, || match balanced::map_find(&Guest, mapping(), wide(key)) {
        Place::At(node) => {
            let was = Guest.ptr(field!(node, Mapping<Ptr>, value));
            balanced::rb_remove_node(&mut Guest, mapping(), node);
            release(node);
            Some(was)
        }
        Place::Below { .. } => None,
    });
    found(value, was)
}
