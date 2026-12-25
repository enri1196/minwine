//! The nodes of the wait table ([`crate::sync`]), one for each thread that
//! has waited on an address (D1218).
//!
//! They are not on the waiters' stacks: another thread may end a waiter or
//! send it somewhere else at any moment, and its stack is freed or reused
//! while the table still links the node. The memory here is never freed, and
//! a node goes to another thread only once the host has marked it: its thread
//! has left guest code for good.

use core::mem::{offset_of, size_of};
use core::sync::atomic::AtomicU64;

use guest_common::field;
use guest_common::sync::SpinLock;
use nt_types::abi::{TebBlock, WaitNode};

use crate::heap::VirtualRegion;
use crate::ptr::{self, GuestPtr, load_ptr, load_u32, load_u64, store_ptr, store_u32, store_u64};

pub(crate) type NodePtr = GuestPtr<WaitNode>;

const NODE: usize = size_of::<WaitNode>();
/// The nodes a process starts with.
const FIRST: usize = 64;
/// The nodes of each further block, the first of which links the blocks.
const MORE: usize = 256;

#[repr(C, align(64))]
struct First([AtomicU64; FIRST * NODE / 8]);

static NODES: First = First([const { AtomicU64::new(0) }; FIRST * NODE / 8]);

/// The newest further block's address, 0 for none; the lock of who gets
/// which node.
static BLOCKS: SpinLock<u64> = SpinLock::new(0);

/// Every node, with the further blocks from `block` on.
fn all(block: u64) -> impl Iterator<Item = NodePtr> {
    let first = NodePtr::new(NODES.0.as_ptr() as u64);
    let next = |&b: &u64| Some(load_u64(field!(NodePtr::new(b), WaitNode.next).addr())).filter(|&n| n != 0);
    let blocks = core::iter::successors((block != 0).then_some(block), next);
    (0..FIRST).map(move |n| first.add(n)).chain(blocks.flat_map(|b| (1..MORE).map(move |n| NodePtr::new(b).add(n))))
}

/// The calling thread's word for its node.
fn slot() -> u64 {
    ptr::teb() + offset_of!(TebBlock, wait_node) as u64
}

/// The calling thread's node, NULL if there is no memory for one.
#[inline]
pub(crate) fn mine() -> NodePtr {
    match load_ptr(slot()) {
        0 => claim(),
        at => NodePtr::new(at),
    }
}

#[cold]
#[inline(never)]
fn claim() -> NodePtr {
    loop {
        {
            let blocks = BLOCKS.lock();
            for n in all(*blocks) {
                let ended = field!(n, WaitNode.ended).addr();
                if load_u64(field!(n, WaitNode.tid).addr()) != 0 && load_u32(ended) == 0 {
                    continue;
                }
                // Its thread may have been ended while it was linked.
                crate::sync::take_out(n);
                store_u64(field!(n, WaitNode.tid).addr(), crate::sync::thread_id());
                store_u32(ended, 0);
                store_ptr(slot(), n.addr());
                return n;
            }
        }
        let Ok(block) = VirtualRegion::commit((MORE * NODE) as u64) else { return NodePtr::null() };
        let base = block.into_raw();
        let mut blocks = BLOCKS.lock();
        store_u64(field!(NodePtr::new(base), WaitNode.next).addr(), *blocks);
        *blocks = base;
    }
}

/// The table is empty again: at the process's exit, when no other thread is
/// left ([`crate::sync::discard_terminated_waiters`]).
pub(crate) fn forget_links() {
    for n in all(*BLOCKS.lock()) {
        store_u32(field!(n, WaitNode.linked).addr(), 0);
    }
}
