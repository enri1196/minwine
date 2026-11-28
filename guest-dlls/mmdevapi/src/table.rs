//! One consistent read of operation 114's endpoint table (D480 item 9):
//! ENDPOINTS in pages of 64 records, again from the start when the
//! generation changes between pages, at most 8 times.

use nt_types::window::audio as sel;
use wasapi::device::Flow;
use wasapi::guid::Guid;
use wasapi::table::{self, Endpoint};

use crate::base;
use crate::ptr::{self, read_u16};

// The record layout wasapi parses is operation 114's.
const _: () = assert!(table::HEADER == sel::ENDPOINTS_HEADER);
const _: () = assert!(table::ENDPOINT == sel::ENDPOINT_SIZE);
const _: () = assert!(table::NAME == sel::ENDPOINT_NAME);
const _: () = assert!(table::NAME_UNITS == sel::NAME_UNITS);
const _: () = assert!(table::NOTIFICATION == sel::NOTIFICATION_SIZE);
const _: () = assert!(table::MAX_RECORDS == sel::MAX_RECORDS);

const PAGE: u64 = (table::HEADER + table::MAX_RECORDS * table::ENDPOINT) as u64;
const RECORD: u64 = table::ENDPOINT as u64;

/// The records of one read, owned (heap).
pub struct Table {
    recs: u64,
    n: u32,
}

impl Drop for Table {
    fn drop(&mut self) {
        base::free(self.recs);
    }
}

/// One page into `page`: its header, or `None` when the call failed.
fn read_page(page: u64, first: u32) -> Option<table::Header> {
    let v = base::call(&[sel::ENDPOINTS, page, u64::from(first), table::MAX_RECORDS as u64])?;
    if v as u32 != 0 {
        return None;
    }
    table::header(ptr::bytes(page, table::HEADER))
}

impl Table {
    /// The table now; `None` without memory or when operation 114 refused
    /// (an empty table, when the audio part could not start, is `Some`).
    pub fn read() -> Option<Table> {
        let page = base::alloc(PAGE);
        if page == 0 {
            return None;
        }
        let t = Self::read_into(page);
        base::free(page);
        t
    }

    fn read_into(page: u64) -> Option<Table> {
        for attempt in 0..8 {
            let h = read_page(page, 0)?;
            let recs = base::alloc(RECORD * u64::from(h.total.max(1)));
            if recs == 0 {
                return None;
            }
            // Owned from here: dropped (freed) on every early return.
            let mut t = Table { recs, n: 0 };
            let mut w = h;
            let consistent = loop {
                let take = w.written.min(h.total - t.n);
                ptr::copy(recs + RECORD * u64::from(t.n), page + table::HEADER as u64, RECORD * u64::from(take));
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

    /// The address of record `i`.
    pub fn rec(&self, i: u32) -> u64 {
        self.recs + RECORD * u64::from(i)
    }

    pub fn get(&self, i: u32) -> Option<Endpoint> {
        if i >= self.n {
            return None;
        }
        table::endpoint(ptr::bytes(self.rec(i), table::ENDPOINT))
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
        let base = self.rec(i) + table::NAME as u64;
        (0..table::NAME_UNITS as u64 - 1).map(move |k| read_u16(base + 2 * k)).take_while(|&u| u != 0)
    }
}
