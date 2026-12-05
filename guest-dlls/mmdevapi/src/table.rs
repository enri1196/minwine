//! One consistent read of operation 114's endpoint table (D480 item 9):
//! ENDPOINTS in pages of 64 records, again from the start when the
//! generation changes between pages, at most 8 times.
//!
//! The page and the records read are `Vec` owners on the process heap
//! (D709): operation 114 writes the page through its address during the
//! call, and `wasapi::table` parses the owner's bytes after it.

use alloc::vec::Vec;

use nt_types::window::audio as sel;
use wasapi::device::Flow;
use wasapi::guid::Guid;
use wasapi::table::{self, DeviceFormat, Endpoint};

use crate::base;
use crate::imports::ProcessHeap;

const PAGE: usize = table::HEADER + table::MAX_RECORDS * table::ENDPOINT;
const RECORD: usize = table::ENDPOINT;

/// The records of one read, on the heap.
pub struct Table {
    recs: Vec<u8, ProcessHeap>,
    n: u32,
}

/// One page into `page`: its header, or `None` when the call failed.
fn read_page(page: &mut [u8], first: u32) -> Option<table::Header> {
    let v = base::call(&[sel::ENDPOINTS, page.as_mut_ptr() as u64, u64::from(first), table::MAX_RECORDS as u64])?;
    if v as u32 != 0 {
        return None;
    }
    table::header(page)
}

impl Table {
    /// The table now; `None` without memory or when operation 114 refused
    /// (an empty table, when the audio part could not start, is `Some`).
    pub fn read() -> Option<Table> {
        let mut page = Vec::new_in(ProcessHeap::new());
        page.try_reserve_exact(PAGE).ok()?;
        page.resize(PAGE, 0);
        Self::read_into(&mut page)
    }

    fn read_into(page: &mut [u8]) -> Option<Table> {
        for attempt in 0..8 {
            let h = read_page(page, 0)?;
            let mut recs = Vec::new_in(ProcessHeap::new());
            recs.try_reserve_exact(RECORD * h.total.max(1) as usize).ok()?;
            // Freed on every early return.
            let mut t = Table { recs, n: 0 };
            let mut w = h;
            let consistent = loop {
                // A page holds at most MAX_RECORDS, all operation 114 writes.
                let take = w.written.min(h.total - t.n).min(table::MAX_RECORDS as u32);
                let records = &page[table::HEADER..table::HEADER + RECORD * take as usize];
                t.recs.extend_from_slice(records);
                t.n += take;
                if w.generation != h.generation || w.total != h.total {
                    break false;
                }
                if t.n >= h.total || take == 0 {
                    break true;
                }
                w = read_page(page, t.n)?;
            };
            if consistent || attempt == 7 {
                return Some(t);
            }
        }
        None
    }

    /// The records read.
    pub fn count(&self) -> u32 {
        self.n
    }

    /// Record `i`'s bytes (`i` below [`count`](Self::count)).
    fn record(&self, i: u32) -> &[u8] {
        let at = RECORD * i as usize;
        &self.recs[at..at + RECORD]
    }

    pub fn get(&self, i: u32) -> Option<Endpoint> {
        if i >= self.n {
            return None;
        }
        table::endpoint(self.record(i))
    }

    /// SDL's device format in record `i` (D467), as `wasapi::table`
    /// reads it.
    pub fn device_format(&self, i: u32) -> Option<DeviceFormat> {
        if i >= self.n {
            return None;
        }
        table::device_format(self.record(i))
    }

    /// The index of endpoint `guid` of `flow`.
    pub fn find(&self, flow: Flow, guid: &Guid) -> Option<u32> {
        (0..self.n).find(|&i| self.get(i).is_some_and(|e| e.flow == flow && e.guid == *guid))
    }

    /// The default endpoint of `flow` (D480 item 3).
    pub fn default(&self, flow: Flow) -> Option<Endpoint> {
        (0..self.n).filter_map(|i| self.get(i)).find(|e| e.flow == flow && e.is_default)
    }

    /// Record `i`'s name, as the record holds it (cut at 255 units).
    pub fn name(&self, i: u32) -> impl Iterator<Item = u16> + Clone + '_ {
        let units = &self.record(i)[table::NAME..table::NAME + 2 * (table::NAME_UNITS - 1)];
        units.as_chunks::<2>().0.iter().map(|&u| u16::from_le_bytes(u)).take_while(|&u| u != 0)
    }
}
