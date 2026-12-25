//! A client's transactions (DdeClientTransaction).
//!
//! The server answers the messages of a conversation in the order they came
//! ("About Dynamic Data Exchange": "the server ... must process them in the
//! order in which they were posted"), so an answer belongs to the oldest
//! transaction it fits. A transaction that was abandoned, or whose time ran
//! out, stays in the list until its answer came, to take it.

use alloc::vec::Vec;

use crate::{Alloc, bits, err, push, xtyp};

/// What a transaction is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Xact {
    /// The id the program has.
    pub id: u32,
    /// `XTYP_*`, with the flags of XTYP_ADVSTART.
    pub kind: u32,
    pub item: u16,
    pub format: u16,
    pub is_async: bool,
    /// The program does not want the answer any more.
    pub abandoned: bool,
    /// DdeSetUserHandle's value for it.
    pub user: u64,
    /// WM_DDE_EXECUTE's block.
    pub block: u64,
}

/// An answer from the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// WM_DDE_ACK for an item, with its status word.
    Ack { item: u16, status: u16 },
    /// WM_DDE_ACK for the commands in this block.
    Executed { block: u64, status: u16 },
    /// WM_DDE_DATA with `fResponse`.
    Data { item: u16, format: u16 },
}

/// A finished transaction: its status word and DDEML's error for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Done {
    pub xact: Xact,
    pub status: u16,
    pub error: u32,
}

pub struct Xacts<A: Alloc> {
    list: Vec<Xact, A>,
}

impl<A: Alloc> core::fmt::Debug for Xacts<A> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_list().entries(self.list.iter()).finish()
    }
}

impl Xact {
    fn takes(&self, a: Answer) -> bool {
        let class = self.kind & 0xF0;
        match a {
            Answer::Executed { block, .. } => class == 0x50 && self.block == block,
            Answer::Ack { item, .. } => class != 0x50 && self.item == item,
            Answer::Data { item, format } => class == 0xB0 && self.item == item && self.format == format,
        }
    }
}

impl<A: Alloc> Xacts<A> {
    pub fn new(a: A) -> Xacts<A> {
        Xacts { list: Vec::new_in(a) }
    }

    /// Note a transaction about to be posted; false without memory.
    #[must_use]
    pub fn begin(&mut self, x: Xact) -> bool {
        push(&mut self.list, x)
    }

    /// The transaction was not posted after all.
    pub fn cancel(&mut self, id: u32) {
        self.list.retain(|x| x.id != id);
    }

    pub fn get(&self, id: u32) -> Option<&Xact> {
        self.list.iter().find(|x| x.id == id && !x.abandoned)
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut Xact> {
        self.list.iter_mut().find(|x| x.id == id && !x.abandoned)
    }

    /// The newest one the program still waits for.
    pub fn last(&self) -> Option<&Xact> {
        self.list.iter().rev().find(|x| !x.abandoned)
    }

    /// The transaction `a` answers, out of the list; `None` for an answer to
    /// nothing. An abandoned one comes out too, for the caller to drop the
    /// answer.
    pub fn answer(&mut self, a: Answer) -> Option<Done> {
        let at = self.list.iter().position(|x| x.takes(a))?;
        let xact = self.list.remove(at);
        let status = match a {
            Answer::Ack { status, .. } | Answer::Executed { status, .. } => status,
            Answer::Data { .. } => bits::ACK,
        };
        // An acknowledgement, even one that accepts, is not the data a
        // request asked for.
        let refused = xact.kind & 0xF0 == 0xB0 && !matches!(a, Answer::Data { .. });
        let error = match crate::ack_error(status) {
            err::NONE if refused => err::NOTPROCESSED,
            e => e,
        };
        Some(Done { xact, status, error })
    }

    /// DdeAbandonTransaction of `id`, or of every asynchronous one for 0.
    /// False when there is none.
    pub fn abandon(&mut self, id: u32) -> bool {
        let mut any = false;
        for x in &mut self.list {
            if !x.abandoned && (x.id == id || (id == 0 && x.is_async)) {
                x.abandoned = true;
                any = true;
            }
        }
        any
    }

    /// The conversation ended: one transaction it left, until there is none.
    pub fn ended(&mut self) -> Option<Xact> {
        if self.list.is_empty() { None } else { Some(self.list.remove(0)) }
    }
}

/// `XST_*` while the client waits for the answer to a transaction of `kind`.
pub const fn waiting_state(kind: u32) -> u32 {
    match kind & 0xF0 {
        0x30 => 11,
        0x40 => 12,
        0x50 => 9,
        0x90 => 7,
        _ => 5,
    }
}

/// `kind` is a transaction a client may begin.
pub const fn valid(kind: u32) -> bool {
    match kind {
        xtyp::ADVSTOP | xtyp::EXECUTE | xtyp::POKE | xtyp::REQUEST => true,
        k => k & !(xtyp::NODATA | xtyp::ACKREQ) == xtyp::ADVSTART,
    }
}
