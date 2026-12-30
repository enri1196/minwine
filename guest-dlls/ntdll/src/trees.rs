//! ntdll's intrusive trees (D1275): splay links, AVL and red-black
//! balanced nodes, ANSI prefix tables, and the pointer mapping of the
//! process, over [`rtl::splay`], [`rtl::balanced`] and [`rtl::prefix`].
//!
//! The links lie in the program's memory, which serializes the calls. A walk along
//! links that go in a circle ends the process, and so does the removal of a node that its
//! neighbours do not know (native run A46, D1430).

use core::ffi::c_void;

use nt_types::{NtStatus, Ptr};
use rtl::balanced::{self, BalancedNode, Mapping, Place, RbTree};
use rtl::prefix::{self, AnsiString, PrefixTable, PrefixTableEntry};
use rtl::splay::{self, SplayLinks};

use guest_common::field;

use crate::heap::HeapBlock;
use crate::mem::{CORRUPT_TREE, Guest, Links};
use crate::ptr::GuestPtr;
use crate::secdesc::code;
use crate::sync::RwLock;

/// For splay links, as deep as the program likes: a circle takes some seconds.
fn links() -> Links {
    Links::new(CORRUPT_TREE, 1 << 31)
}

/// For balanced nodes: no tree of them has more than 130 levels.
fn balanced_links() -> Links {
    Links::new(CORRUPT_TREE, 1 << 16)
}

/// For prefix tables, whose steps compare names too.
fn prefix_links() -> Links {
    Links::new(CORRUPT_TREE, 1 << 26)
}

/// `PRTL_SPLAY_LINKS`.
type SplayPtr = GuestPtr<SplayLinks<Ptr>>; // raw-address: this width's layout

/// `PRTL_SPLAY_LINKS RtlSplay(PRTL_SPLAY_LINKS Links)`: the new root.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSplay(node: SplayPtr) -> SplayPtr {
    SplayPtr::new(splay::splay(&mut links(), node.addr())) // raw-address: `rtl`'s trees have numbers
}

/// `PRTL_SPLAY_LINKS RtlDelete(PRTL_SPLAY_LINKS Links)`: the new root, NULL
/// for an empty tree.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDelete(node: SplayPtr) -> SplayPtr {
    SplayPtr::new(splay::delete(&mut links(), node.addr())) // raw-address: `rtl`'s trees have numbers
}

/// `VOID RtlDeleteNoSplay(PRTL_SPLAY_LINKS Links, PRTL_SPLAY_LINKS *Root)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteNoSplay(node: SplayPtr, root: GuestPtr<SplayPtr>) {
    splay::delete_no_splay(&mut links(), node.addr(), root.addr()); // raw-address: `rtl`'s trees have numbers
}

/// `PRTL_SPLAY_LINKS RtlSubtreeSuccessor(PRTL_SPLAY_LINKS Links)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSubtreeSuccessor(node: SplayPtr) -> SplayPtr {
    SplayPtr::new(splay::subtree_neighbour(&links(), node.addr(), true)) // raw-address: `rtl`'s trees have numbers
}

/// `PRTL_SPLAY_LINKS RtlSubtreePredecessor(PRTL_SPLAY_LINKS Links)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSubtreePredecessor(node: SplayPtr) -> SplayPtr {
    SplayPtr::new(splay::subtree_neighbour(&links(), node.addr(), false)) // raw-address: `rtl`'s trees have numbers
}

/// `PRTL_SPLAY_LINKS RtlRealSuccessor(PRTL_SPLAY_LINKS Links)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRealSuccessor(node: SplayPtr) -> SplayPtr {
    SplayPtr::new(splay::neighbour(&links(), node.addr(), true)) // raw-address: `rtl`'s trees have numbers
}

/// `PRTL_SPLAY_LINKS RtlRealPredecessor(PRTL_SPLAY_LINKS Links)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRealPredecessor(node: SplayPtr) -> SplayPtr {
    SplayPtr::new(splay::neighbour(&links(), node.addr(), false)) // raw-address: `rtl`'s trees have numbers
}

/// `PRTL_BALANCED_NODE`.
type NodePtr = GuestPtr<BalancedNode<Ptr>>; // raw-address: this width's layout
type RbTreePtr = GuestPtr<RbTree<Ptr>>; // raw-address: this width's layout

/// `VOID RtlAvlInsertNodeEx(PRTL_BALANCED_NODE *Root, PRTL_BALANCED_NODE Parent, BOOLEAN Right, PRTL_BALANCED_NODE Node)`:
/// what Windows leaves in the result register is no answer (run r1, D1400),
/// of this function and the three below.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAvlInsertNodeEx(root: GuestPtr<NodePtr>, parent: NodePtr, right: u8, node: NodePtr) {
    balanced::avl_insert_node(&mut balanced_links(), root.addr(), parent.addr(), right != 0, node.addr()); // raw-address: `rtl`'s trees have numbers
}

/// `VOID RtlAvlRemoveNode(PRTL_BALANCED_NODE *Root, PRTL_BALANCED_NODE Node)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAvlRemoveNode(root: GuestPtr<NodePtr>, node: NodePtr) {
    let (mut m, root, node) = (balanced_links(), root.addr(), node.addr()); // raw-address: `rtl`'s trees have numbers
    let known = balanced::avl_is_known(&mut m, root, node);
    m.check(known);
    balanced::avl_remove_node(&mut m, root, node);
}

/// `VOID RtlRbInsertNodeEx(PRTL_RB_TREE Tree, PRTL_BALANCED_NODE Parent, BOOLEAN Right, PRTL_BALANCED_NODE Node)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRbInsertNodeEx(tree: RbTreePtr, parent: NodePtr, right: u8, node: NodePtr) {
    balanced::rb_insert_node(&mut balanced_links(), tree.addr(), parent.addr(), right != 0, node.addr()); // raw-address: `rtl`'s trees have numbers
}

/// `VOID RtlRbRemoveNode(PRTL_RB_TREE Tree, PRTL_BALANCED_NODE Node)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRbRemoveNode(tree: RbTreePtr, node: NodePtr) {
    let (mut m, tree, node) = (balanced_links(), tree.addr(), node.addr()); // raw-address: `rtl`'s trees have numbers
    let known = balanced::rb_is_known(&mut m, tree, node);
    m.check(known);
    balanced::rb_remove_node(&mut m, tree, node);
}

type PrefixTablePtr = GuestPtr<PrefixTable<Ptr>>; // raw-address: this width's layout
type PrefixPtr = GuestPtr<PrefixTableEntry<Ptr>>; // raw-address: this width's layout
type StringPtr = GuestPtr<AnsiString<Ptr>>; // raw-address: this width's layout

/// `VOID PfxInitialize(PPREFIX_TABLE PrefixTable)`
#[unsafe(no_mangle)]
pub extern "system" fn PfxInitialize(table: PrefixTablePtr) {
    prefix::init(&mut Guest, table.addr()); // raw-address: `rtl`'s trees have numbers
}

/// `BOOLEAN PfxInsertPrefix(PPREFIX_TABLE PrefixTable, PSTRING Prefix, PPREFIX_TABLE_ENTRY PrefixTableEntry)`
#[unsafe(no_mangle)]
pub extern "system" fn PfxInsertPrefix(table: PrefixTablePtr, name: StringPtr, entry: PrefixPtr) -> u8 {
    prefix::insert(&mut prefix_links(), table.addr(), name.addr(), entry.addr()).into() // raw-address: `rtl`'s trees have numbers
}

/// `VOID PfxRemovePrefix(PPREFIX_TABLE PrefixTable, PPREFIX_TABLE_ENTRY PrefixTableEntry)`
#[unsafe(no_mangle)]
pub extern "system" fn PfxRemovePrefix(table: PrefixTablePtr, entry: PrefixPtr) {
    prefix::remove(&mut prefix_links(), table.addr(), entry.addr()); // raw-address: `rtl`'s trees have numbers
}

/// `PPREFIX_TABLE_ENTRY PfxFindPrefix(PPREFIX_TABLE PrefixTable, PSTRING FullName)`
#[unsafe(no_mangle)]
pub extern "system" fn PfxFindPrefix(table: PrefixTablePtr, name: StringPtr) -> PrefixPtr {
    PrefixPtr::new(prefix::find(&prefix_links(), table.addr(), name.addr())) // raw-address: `rtl`'s trees have numbers
}

// ------------------------------------------------------- the pointer mapping

/// A key or a value of the program's: ntdll never follows it.
type Mapped = GuestPtr<c_void>;
type MappingNode = Mapping<Ptr>; // raw-address: this width's layout
type Tree = RbTree<Ptr>; // raw-address: this width's layout

/// The process's pointer mapping: a tree of [`Mapping`]s, blocks of the process heap. Under its lock no
/// memory is taken or given back, and nothing of the program's is touched (D1427).
static MAPPING: RwLock<Tree> = RwLock::new(RbTree { root: 0, min: 0 });

/// Where the value of `key` is.
fn mapped(tree: &Tree, key: Mapped) -> Option<GuestPtr<Mapped>> {
    match place(tree, key) {
        Place::At(node) => Some(value_of(GuestPtr::new(node))), // raw-address: `rtl`'s trees have numbers
        Place::Below { .. } => None,
    }
}

fn place(tree: &Tree, key: Mapped) -> Place {
    let tree = core::ptr::from_ref(tree) as u64;
    balanced::map_find(&Guest, tree, key.addr()) // raw-address: `rtl`'s trees have numbers
}

fn key_of(node: GuestPtr<MappingNode>) -> GuestPtr<Mapped> {
    field!(node, MappingNode.key).cast()
}

fn value_of(node: GuestPtr<MappingNode>) -> GuestPtr<Mapped> {
    field!(node, MappingNode.value).cast()
}

/// `NTSTATUS RtlCompareExchangePointerMapping(PVOID Key, PVOID Value, PVOID *CompareValue, PVOID *PreviousValue)`:
/// a key that is there keeps its value unless `*CompareValue` is it (or
/// `CompareValue` is NULL). A bad place changes nothing.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompareExchangePointerMapping(
    key: Mapped,
    value: Mapped,
    compare: GuestPtr<Mapped>,
    previous: GuestPtr<Mapped>,
) -> NtStatus {
    let expected = (!compare.is_null()).then(|| compare.read_once());
    if !previous.is_null() {
        previous.probe_write();
    }
    let (status, was) = exchange(key, value, expected);
    if status != NtStatus::INSUFFICIENT_RESOURCES && !previous.is_null() {
        previous.write(was);
    }
    status
}

fn exchange(key: Mapped, value: Mapped, expected: Option<Mapped>) -> (NtStatus, Mapped) {
    // Taken without the lock, and what is left of it freed without it.
    let mut new: Option<HeapBlock> = None;
    loop {
        let mut tree = MAPPING.write();
        let (parent, right) = match place(&tree, key) {
            Place::At(node) => {
                let slot = value_of(GuestPtr::new(node)); // raw-address: `rtl`'s trees have numbers
                let was = slot.read();
                if expected.is_none_or(|e| e == was) {
                    slot.write(value);
                }
                return (NtStatus::OBJECT_NAME_EXISTS, was);
            }
            Place::Below { parent, right } => (parent, right),
        };
        if let Some(block) = new.take() {
            let node = block.into_ptr::<MappingNode>();
            key_of(node).write(key);
            value_of(node).write(value);
            let tree = GuestPtr::of(&mut *tree);
            balanced::rb_insert_node(&mut Guest, tree.addr(), parent, right, node.addr()); // raw-address: `rtl`'s trees have numbers
            return (NtStatus::SUCCESS, expected.unwrap_or_default());
        }
        drop(tree);
        new = HeapBlock::new_zeroed(balanced::mapping_len::<Ptr>()); // raw-address: `rtl`'s trees have numbers
        if new.is_none() {
            return (NtStatus::INSUFFICIENT_RESOURCES, Mapped::null());
        }
    }
}

/// `NTSTATUS RtlQueryPointerMapping(PVOID Key, PVOID *Value)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryPointerMapping(key: Mapped, value: GuestPtr<Mapped>) -> NtStatus {
    let was = mapped(&MAPPING.read(), key).map(GuestPtr::read);
    code(was.map(|was| value.write(was)).ok_or(NtStatus::NOT_FOUND))
}

/// `NTSTATUS RtlRemovePointerMapping(PVOID Key, PVOID *Value)`: with a bad place the key is
/// gone too (native run A47).
#[unsafe(no_mangle)]
pub extern "system" fn RtlRemovePointerMapping(key: Mapped, value: GuestPtr<Mapped>) -> NtStatus {
    code(remove(key).map(|was| value.write(was)).ok_or(NtStatus::NOT_FOUND))
}

fn remove(key: Mapped) -> Option<Mapped> {
    let mut tree = MAPPING.write();
    let Place::At(node) = place(&tree, key) else { return None };
    let was = value_of(GuestPtr::new(node)).read(); // raw-address: `rtl`'s trees have numbers
    let tree_ptr = GuestPtr::of(&mut *tree);
    balanced::rb_remove_node(&mut Guest, tree_ptr.addr(), node); // raw-address: `rtl`'s trees have numbers
    drop(tree);
    drop(HeapBlock::from_raw(node));
    Some(was)
}
