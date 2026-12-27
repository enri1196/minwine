//! The advise loops of a conversation.

use alloc::vec::Vec;

use crate::{Alloc, push};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    pub item: u16,
    pub format: u16,
    /// XTYPF_NODATA: a warm link.
    pub no_data: bool,
    /// XTYPF_ACKREQ: one WM_DDE_DATA at a time.
    pub ack: bool,
    /// Server: a WM_DDE_DATA waits for its answer.
    pub waiting: bool,
    /// Server: the item changed meanwhile.
    pub changed: bool,
    /// Server: the block of the data that waits.
    pub block: u64,
}

pub struct Links<A: Alloc> {
    list: Vec<Link, A>,
}

impl<A: Alloc> core::fmt::Debug for Links<A> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_list().entries(self.list.iter()).finish()
    }
}

impl<A: Alloc> Links<A> {
    pub fn new(a: A) -> Links<A> {
        Links { list: Vec::new_in(a) }
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Link> {
        self.list.iter()
    }

    /// Start the loop for an item and format, or change its kind ("An
    /// application can alter the advise loop type"). False without memory.
    #[must_use]
    pub fn start(&mut self, item: u16, format: u16, no_data: bool, ack: bool) -> bool {
        if let Some(l) = self.list.iter_mut().find(|l| l.item == item && l.format == format) {
            (l.no_data, l.ack) = (no_data, ack);
            return true;
        }
        push(&mut self.list, Link { item, format, no_data, ack, waiting: false, changed: false, block: 0 })
    }

    /// End the loops of `item` (0 for all) in `format` (0 for all), as
    /// WM_DDE_UNADVISE says: one that ended, until there is none.
    pub fn stop(&mut self, item: u16, format: u16) -> Option<Link> {
        let at = self.list.iter().position(|l| (item == 0 || l.item == item) && (format == 0 || l.format == format))?;
        Some(self.list.remove(at))
    }

    /// Whether [`stop`](Self::stop) would end one.
    pub fn has(&self, item: u16, format: u16) -> bool {
        self.list.iter().any(|l| (item == 0 || l.item == item) && (format == 0 || l.format == format))
    }

    /// The item of a loop changed (DdePostAdvise): false when its last data is
    /// not answered yet, and the change is noted for then.
    pub fn may_post(&mut self, item: u16, format: u16) -> bool {
        match self.list.iter_mut().find(|l| l.item == item && l.format == format) {
            Some(l) if l.waiting => {
                l.changed = true;
                false
            }
            Some(_) => true,
            None => false,
        }
    }

    /// WM_DDE_DATA with `block` was posted.
    pub fn posted(&mut self, item: u16, format: u16, block: u64) {
        if let Some(l) = self.list.iter_mut().find(|l| l.item == item && l.format == format) {
            (l.waiting, l.block) = (l.ack, if l.ack { block } else { 0 });
        }
    }

    /// The client answered data of `item`: its loop as it was, with
    /// `changed` when the item changed while it waited, to be told now
    /// ("late").
    pub fn acked(&mut self, item: u16) -> Option<Link> {
        let l = self.list.iter_mut().find(|l| l.item == item && l.waiting)?;
        let was = *l;
        (l.waiting, l.changed, l.block) = (false, false, 0);
        Some(was)
    }
}
