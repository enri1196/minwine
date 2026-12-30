//! The nodes of the wait table ([`crate::sync`]), one for each thread that
//! has waited on an address (D1218).
//!
//! They are not on the waiters' stacks: another thread may end a waiter or
//! send it somewhere else at any moment, and its stack is freed or reused
//! while the table still links the node. The memory here is never freed, and
//! a node goes to another thread only once the host has marked it: its thread
//! has left guest code for good.

use core::mem::size_of;
use core::sync::atomic::AtomicU64;

use guest_common::field;
use guest_common::sync::SpinLock;
use nt_types::abi::{TebBlock, WaitNode};

use crate::heap::VirtualRegion;
use crate::ptr::{self, GuestPtr};

pub(crate) type NodePtr = GuestPtr<WaitNode>;

const NODE: usize = size_of::<WaitNode>();
/// The nodes a process starts with.
const FIRST: usize = 64;
/// The nodes of each further block, the first of which links the blocks.
const MORE: usize = 256;

#[repr(C, align(64))]
struct First([AtomicU64; FIRST * NODE / 8]);

static NODES: First = First([const { AtomicU64::new(0) }; FIRST * NODE / 8]);

/// The newest further block, whose first node links the one before it, NULL
/// for none; the lock of who gets which node.
static BLOCKS: SpinLock<NodePtr> = SpinLock::new(GuestPtr::null());

/// Where `node` has the link to the next one.
pub(crate) fn next_word(node: NodePtr) -> GuestPtr<NodePtr> {
    field!(node, WaitNode.next).cast()
}

/// Every node, with the further blocks from `block` on.
fn all(block: NodePtr) -> impl Iterator<Item = NodePtr> {
    let first = NodePtr::new(NODES.0.as_ptr() as u64); // raw-address: where the static is
    let some = |b: NodePtr| (!b.is_null()).then_some(b);
    let blocks = core::iter::successors(some(block), move |&b| some(next_word(b).load()));
    (0..FIRST).map(move |n| first.add(n)).chain(blocks.flat_map(|b| (1..MORE).map(move |n| b.add(n))))
}

/// The calling thread's word for its node.
fn slot() -> GuestPtr<NodePtr> {
    field!(ptr::this_teb().cast::<TebBlock>(), TebBlock.wait_node).cast()
}

/// The calling thread's node, NULL if there is no memory for one.
#[inline]
pub(crate) fn mine() -> NodePtr {
    let node = slot().load();
    if node.is_null() { claim() } else { node }
}

#[cold]
#[inline(never)]
fn claim() -> NodePtr {
    loop {
        {
            let blocks = BLOCKS.lock();
            for n in all(*blocks) {
                let (tid, ended) = (field!(n, WaitNode.tid), field!(n, WaitNode.ended));
                if tid.load() != 0 && ended.load() == 0 {
                    continue;
                }
                // Its thread may have been ended while it was linked.
                crate::sync::take_out(n);
                tid.store(crate::sync::thread_id());
                ended.store(0);
                slot().store(n);
                return n;
            }
        }
        let Ok(block) = VirtualRegion::commit((MORE * NODE) as u64) else { return NodePtr::null() };
        let block = NodePtr::new(block.into_raw()); // raw-address: `VirtualRegion` has numbers
        let mut blocks = BLOCKS.lock();
        next_word(block).store(*blocks);
        *blocks = block;
    }
}

/// The table is empty again: at the process's exit, when no other thread is
/// left ([`crate::sync::discard_terminated_waiters`]).
pub(crate) fn forget_links() {
    for n in all(*BLOCKS.lock()) {
        field!(n, WaitNode.linked).store(0);
    }
}
