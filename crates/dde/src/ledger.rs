//! The blocks of messages that crossed to another process.
//!
//! In one process a posted message hands its block over: one side frees it,
//! which one the option bits and the answer say. Between processes there are
//! two blocks, the sender's own and the copy in the receiver. Each side's
//! program frees what Learn has it free; the other block would stay for ever.
//! The ledger of each process notes the blocks its own side of the transport
//! must free, and at which message:
//!
//! | message | the receiver frees | the sender frees |
//! |---|---|---|
//! | WM_DDE_ADVISE | the options, if it accepts | the options, if refused |
//! | WM_DDE_DATA, WM_DDE_POKE | with `fRelease`, unless it refuses | without it, or if refused |
//! | WM_DDE_EXECUTE | nothing | the commands, after the answer |
//!
//! (Learn, "WM_DDE_ADVISE", "WM_DDE_DATA", "WM_DDE_POKE", "WM_DDE_EXECUTE",
//! each under "Posting" and "Receiving".)

use alloc::vec::Vec;

use crate::{Alloc, bits, msg, push};

/// When the transport frees a noted block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum When {
    /// The answer accepts: the sender's own block, which the receiver "freed".
    Accepted,
    /// The answer refuses: the receiver's copy, which the sender "frees".
    Refused,
    /// Any answer.
    Answered,
}

/// One block. `me` is the window of this process, `peer` the other's.
#[derive(Clone, Copy, Debug)]
struct Note {
    me: u64,
    peer: u64,
    /// The message was sent from here (its answer comes in), else received
    /// (its answer goes out).
    sent: bool,
    message: u32,
    /// The item's atom here, 0 for WM_DDE_EXECUTE.
    item: u16,
    block: u64,
    /// WM_DDE_EXECUTE's block as its sender knows it.
    original: u64,
    when: When,
}

/// What becomes of the sender's own block once the message is on its way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sent {
    /// Free it now: the receiver would have.
    Free,
    /// The program frees it, or the ledger does at the answer.
    Keep,
}

pub struct Ledger<A: Alloc> {
    notes: Vec<Note, A>,
    /// Item atoms kept until the answer (`me`, `peer`, atom).
    items: Vec<(u64, u64, u16), A>,
}

impl<A: Alloc> core::fmt::Debug for Ledger<A> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("Ledger").field(&self.notes.len()).finish()
    }
}

/// The receiver frees the block of message `m` with option word `b` without
/// having to answer first.
fn released(m: u32, b: u16) -> bool {
    matches!(m, msg::DATA | msg::POKE) && b & bits::RELEASE != 0
}

impl<A: Alloc> Ledger<A> {
    pub fn new(a: A) -> Ledger<A> {
        Ledger { notes: Vec::new_in(a.clone()), items: Vec::new_in(a) }
    }

    pub fn len(&self) -> usize {
        self.notes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.notes.is_empty() && self.items.is_empty()
    }

    /// Message `m` with option word `b` about `item` went from `me` to
    /// `peer`. True: its atom stays counted until the answer comes, so that
    /// the answer names the item by the same atom, as it does when the
    /// receiver is the one to delete it. False: delete it now.
    pub fn hold(&mut self, me: u64, peer: u64, m: u32, b: u16, item: u16) -> bool {
        let answered = matches!(m, msg::ADVISE | msg::UNADVISE | msg::REQUEST | msg::POKE)
            || (m == msg::DATA && b & bits::ACK_REQ != 0);
        answered && item != 0 && push(&mut self.items, (me, peer, item))
    }

    /// An answer about `item` came from `peer`: true when its atom was held,
    /// and is to be deleted once.
    pub fn let_go(&mut self, me: u64, peer: u64, item: u16) -> bool {
        let at = self.items.iter().position(|&i| i == (me, peer, item));
        at.map(|at| self.items.remove(at)).is_some()
    }

    /// As [`ended`](Self::ended), for the atoms.
    pub fn ended_item(&mut self, me: u64, peer: u64) -> Option<u16> {
        let at = self.items.iter().position(|i| (i.0, i.1) == (me, peer))?;
        Some(self.items.remove(at).2)
    }

    /// Message `m` with option word `b`, item `item` and `block` went from
    /// window `me` to `peer` in another process.
    pub fn sent(&mut self, me: u64, peer: u64, m: u32, b: u16, item: u16, block: u64) -> Sent {
        if block == 0 {
            return Sent::Keep;
        }
        // Its answer decides who frees it: WM_DDE_POKE is always answered,
        // WM_DDE_DATA when it asks for that.
        let answered = m == msg::ADVISE || m == msg::POKE || (m == msg::DATA && b & bits::ACK_REQ != 0);
        if m == msg::EXECUTE || (m != msg::ADVISE && !released(m, b)) {
            return Sent::Keep;
        }
        let note = Note { me, peer, sent: true, message: m, item, block, original: block, when: When::Accepted };
        if answered && push(&mut self.notes, note) { Sent::Keep } else { Sent::Free }
    }

    /// Message `m` came from window `peer` of another process to `me`, with
    /// `block` made here for it. False without memory to note it.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn received(&mut self, me: u64, peer: u64, m: u32, b: u16, item: u16, block: u64, original: u64) -> bool {
        if block == 0 || (m == msg::DATA && released(m, b) && b & bits::ACK_REQ == 0) {
            return true;
        }
        let when = if m == msg::ADVISE || released(m, b) { When::Refused } else { When::Answered };
        push(&mut self.notes, Note { me, peer, sent: false, message: m, item, block, original, when })
    }

    /// The commands' handle in a WM_DDE_ACK from `me` to `peer`: the
    /// sender's own, for the copy `block`; `None` when it is no WM_DDE_EXECUTE's
    /// copy (the value is an atom).
    pub fn original(&self, me: u64, peer: u64, block: u64) -> Option<u64> {
        self.notes
            .iter()
            .find(|n| !n.sent && n.me == me && n.peer == peer && n.message == msg::EXECUTE && n.block == block)
            .map(|n| n.original)
    }

    fn matches(n: &Note, sent: bool, me: u64, peer: u64, item: u16, block: u64) -> bool {
        n.sent == sent
            && n.me == me
            && n.peer == peer
            && if n.message == msg::EXECUTE { block != 0 && n.block == block } else { block == 0 && n.item == item }
    }

    /// A WM_DDE_ACK of `status` goes from `me` to `peer` (`out`) or comes in,
    /// for `item`, or for WM_DDE_EXECUTE's `block`. The block to free, if one
    /// is left over: the oldest message of the item is the one answered.
    pub fn answered(&mut self, out: bool, me: u64, peer: u64, status: u16, item: u16, block: u64) -> Option<u64> {
        let at = self.notes.iter().position(|n| Self::matches(n, !out, me, peer, item, block))?;
        let n = self.notes.remove(at);
        let accepted = status & bits::ACK != 0;
        let free = match n.when {
            When::Accepted => accepted,
            When::Refused => !accepted,
            When::Answered => true,
        };
        free.then_some(n.block)
    }

    /// `me` is done with `peer` (it posts WM_DDE_TERMINATE): one copy made
    /// here that it left, until there is none. What it sent may still be
    /// answered, by a peer that has not read the message yet.
    pub fn ended(&mut self, me: u64, peer: u64) -> Option<u64> {
        let at = self.notes.iter().position(|n| !n.sent && n.me == me && n.peer == peer)?;
        Some(self.notes.remove(at).block)
    }

    /// `peer` answers `me` no more: its WM_DDE_TERMINATE came, or it is gone.
    /// What was sent and got no answer stays the program's.
    pub fn silent(&mut self, me: u64, peer: u64) {
        self.notes.retain(|n| !n.sent || n.me != me || n.peer != peer);
    }
}
