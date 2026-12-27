//! The report descriptor parser (feature `alloc`), HID 1.11 §6.2.2's
//! items, and the blob writer.

use alloc::vec::Vec;

use nt_types::abi::Plain;

use crate::layout::{CapExt, Counts, Header, HidpButtonCaps, HidpCaps, HidpLinkNode, HidpValueCaps};
use crate::{CAP_SIZE, CAPS_SIZE, FEATURE, FLAG_ARRAY, FLAG_BUTTON, INPUT, NODE_SIZE, OUTPUT};

/// Why a descriptor is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// An item runs past the end.
    Truncated,
    /// `Pop` with nothing pushed, or more than 16 pushes.
    GlobalStack,
    /// `End Collection` without a collection, or a collection left open.
    UnbalancedCollection,
    /// Report ID 0, which HID 1.11 reserves.
    ReportIdZero,
    /// A report longer than a `USHORT` length counts.
    ReportTooLong,
    /// No top-level collection.
    NoCollection,
}

/// One button or value cap: the fields of `HIDP_BUTTON_CAPS` /
/// `HIDP_VALUE_CAPS`, and where its data is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cap {
    /// `HIDP_REPORT_TYPE`.
    pub kind: u32,
    pub button: bool,
    /// An array item (else a variable one).
    pub array: bool,
    pub usage_page: u16,
    pub report_id: u8,
    /// The main item's data bits.
    pub bit_field: u16,
    pub link_collection: u16,
    pub link_usage: u16,
    pub link_usage_page: u16,
    pub is_range: bool,
    pub is_string_range: bool,
    pub is_designator_range: bool,
    pub is_absolute: bool,
    pub has_null: bool,
    pub bit_size: u16,
    pub report_count: u16,
    pub units_exp: u32,
    pub units: u32,
    /// The item's logical range; for an array the part of it that numbers
    /// this cap's usages.
    pub logical_min: i32,
    pub logical_max: i32,
    pub physical_min: i32,
    pub physical_max: i32,
    pub usage_min: u16,
    pub usage_max: u16,
    pub string_min: u16,
    pub string_max: u16,
    pub designator_min: u16,
    pub designator_max: u16,
    pub data_index_min: u16,
    pub data_index_max: u16,
    /// Its first bit, counted from the byte after the report ID.
    pub start_bit: u32,
}

/// `HIDP_LINK_COLLECTION_NODE`'s fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkNode {
    pub usage: u16,
    pub usage_page: u16,
    pub parent: u16,
    pub children: u16,
    pub next_sibling: u16,
    pub first_child: u16,
    pub collection_type: u8,
}

/// A top-level collection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Collection {
    pub usage_page: u16,
    pub usage: u16,
    /// The device's reports carry report IDs.
    pub numbered: bool,
    /// The report IDs of each kind (`INPUT`, `OUTPUT`, `FEATURE`) this
    /// collection's items use, ascending; `[0]` for unnumbered reports.
    pub report_ids: [Vec<u8>; 3],
    /// `Input/Output/FeatureReportByteLength`: the longest report of the
    /// kind plus the report ID byte, 0 when it has none.
    pub lengths: [u16; 3],
    /// Each report's own byte length, its report ID byte counted: (kind,
    /// report ID, length).
    pub report_bytes: Vec<(u32, u8, u16)>,
    /// Node 0 is the collection itself.
    pub nodes: Vec<LinkNode>,
    /// In the order the blob keeps: by kind, buttons before values, each
    /// in descriptor order.
    pub caps: Vec<Cap>,
    /// `Number{Input,Output,Feature}DataIndices`.
    pub data_indices: [u16; 3],
}

#[derive(Clone, Copy, Debug, Default)]
struct Globals {
    usage_page: u16,
    logical_min: i32,
    logical_max: i32,
    physical_min: i32,
    physical_max: i32,
    unit_exp: u32,
    unit: u32,
    report_size: u32,
    report_id: u8,
    report_count: u32,
}

/// A usage local item: a usage or a range, with its page when the item
/// gave one (a 4-byte usage, HID 1.11 §6.2.2.8).
#[derive(Clone, Copy, Debug)]
enum Usage {
    One(Option<u16>, u16),
    Range(Option<u16>, u16, u16),
}

#[derive(Clone, Debug, Default)]
struct Locals {
    usages: Vec<Usage>,
    min: Option<(Option<u16>, u16)>,
    string: Option<(u16, u16, bool)>,
    designator: Option<(u16, u16, bool)>,
}

/// A collection being built.
struct Building {
    c: Collection,
    /// Descriptor-order caps, sorted into the blob order at the end.
    caps: Vec<Cap>,
    /// The last child added to each node.
    last_child: Vec<Option<u16>>,
}

fn unsigned(d: &[u8]) -> u32 {
    d.iter().rev().fold(0u32, |a, &b| (a << 8) | u32::from(b))
}

fn signed(d: &[u8]) -> i32 {
    match d.len() {
        1 => i32::from(d[0] as i8),
        2 => i32::from(i16::from_le_bytes([d[0], d[1]])),
        4 => i32::from_le_bytes([d[0], d[1], d[2], d[3]]),
        _ => 0,
    }
}

/// The page and usage of a local usage item.
fn usage_item(d: &[u8]) -> (Option<u16>, u16) {
    let v = unsigned(d);
    if d.len() == 4 { (Some((v >> 16) as u16), v as u16) } else { (None, v as u16) }
}

/// Parse `desc` into its top-level collections.
pub fn parse(desc: &[u8]) -> Result<Vec<Collection>, Error> {
    let numbered = items(desc).any(|i| matches!(i, Ok((1, 8, _))));
    let mut g = Globals::default();
    let mut stack: Vec<Globals> = Vec::new();
    let mut l = Locals::default();
    let mut out: Vec<Collection> = Vec::new();
    let mut open: Vec<u16> = Vec::new();
    let mut cur: Option<Building> = None;
    // Bits so far of each (kind, report ID), across the device.
    let mut bits: Vec<((u32, u8), u32)> = Vec::new();
    for item in items(desc) {
        let (ty, tag, d) = item?;
        match (ty, tag) {
            // Main items.
            (0, 8 | 9 | 0xB) => {
                let kind = match tag {
                    8 => INPUT,
                    9 => OUTPUT,
                    _ => FEATURE,
                };
                let flags = unsigned(d) as u16 & 0x1FF;
                let at = bits.iter().position(|(k, _)| *k == (kind, g.report_id)).unwrap_or_else(|| {
                    bits.push(((kind, g.report_id), 0));
                    bits.len() - 1
                });
                let start = bits[at].1;
                let total = start
                    .checked_add(g.report_size.saturating_mul(g.report_count))
                    .filter(|t| t / 8 + 1 < u32::from(u16::MAX))
                    .ok_or(Error::ReportTooLong)?;
                bits[at].1 = total;
                if let Some(b) = cur.as_mut() {
                    let link = *open.last().expect("inside a collection");
                    main_item(b, &g, &l, kind, flags, start, link);
                    let ids = &mut b.c.report_ids[kind as usize];
                    if let Err(i) = ids.binary_search(&g.report_id) {
                        ids.insert(i, g.report_id);
                    }
                }
                l = Locals::default();
            }
            (0, 0xA) => {
                let (page, usage) = match l.usages.first() {
                    Some(Usage::One(p, u)) => (p.unwrap_or(g.usage_page), *u),
                    Some(Usage::Range(p, u, _)) => (p.unwrap_or(g.usage_page), *u),
                    None => (g.usage_page, 0),
                };
                let ty = unsigned(d) as u8;
                match cur.as_mut() {
                    None => {
                        let node = LinkNode { usage, usage_page: page, collection_type: ty, ..Default::default() };
                        cur = Some(Building {
                            c: Collection {
                                usage_page: page,
                                usage,
                                numbered,
                                report_ids: Default::default(),
                                lengths: [0; 3],
                                report_bytes: Vec::new(),
                                nodes: alloc::vec![node],
                                caps: Vec::new(),
                                data_indices: [0; 3],
                            },
                            caps: Vec::new(),
                            last_child: alloc::vec![None],
                        });
                        open.push(0);
                    }
                    Some(b) => {
                        let parent = *open.last().expect("inside a collection");
                        let n = b.c.nodes.len() as u16;
                        b.c.nodes.push(LinkNode {
                            usage,
                            usage_page: page,
                            parent,
                            collection_type: ty,
                            ..Default::default()
                        });
                        b.last_child.push(None);
                        let p = &mut b.c.nodes[parent as usize];
                        p.children += 1;
                        match b.last_child[parent as usize] {
                            Some(prev) => b.c.nodes[prev as usize].next_sibling = n,
                            None => b.c.nodes[parent as usize].first_child = n,
                        }
                        b.last_child[parent as usize] = Some(n);
                        open.push(n);
                    }
                }
                l = Locals::default();
            }
            (0, 0xC) => {
                open.pop().ok_or(Error::UnbalancedCollection)?;
                if open.is_empty()
                    && let Some(b) = cur.take()
                {
                    out.push(finish(b, &bits));
                }
                l = Locals::default();
            }
            (0, _) => l = Locals::default(),
            // Global items.
            (1, 0) => g.usage_page = unsigned(d) as u16,
            (1, 1) => g.logical_min = signed(d),
            (1, 2) => g.logical_max = signed(d),
            (1, 3) => g.physical_min = signed(d),
            (1, 4) => g.physical_max = signed(d),
            (1, 5) => g.unit_exp = unsigned(d),
            (1, 6) => g.unit = unsigned(d),
            (1, 7) => g.report_size = unsigned(d),
            (1, 8) => {
                let id = unsigned(d);
                if id == 0 || id > 0xFF {
                    return Err(Error::ReportIdZero);
                }
                g.report_id = id as u8;
            }
            (1, 9) => g.report_count = unsigned(d),
            (1, 0xA) => {
                if stack.len() >= 16 {
                    return Err(Error::GlobalStack);
                }
                stack.push(g);
            }
            (1, 0xB) => g = stack.pop().ok_or(Error::GlobalStack)?,
            // Local items.
            (2, 0) => {
                let (p, u) = usage_item(d);
                l.usages.push(Usage::One(p, u));
            }
            (2, 1) => l.min = Some(usage_item(d)),
            (2, 2) => {
                let (p, max) = usage_item(d);
                if let Some((pm, min)) = l.min.take() {
                    l.usages.push(Usage::Range(pm.or(p), min, max.max(min)));
                }
            }
            (2, 3) => l.designator = Some((unsigned(d) as u16, unsigned(d) as u16, false)),
            (2, 4) => l.designator = Some((unsigned(d) as u16, l.designator.map_or(0, |x| x.1), true)),
            (2, 5) => l.designator = Some((l.designator.map_or(0, |x| x.0), unsigned(d) as u16, true)),
            (2, 7) => l.string = Some((unsigned(d) as u16, unsigned(d) as u16, false)),
            (2, 8) => l.string = Some((unsigned(d) as u16, l.string.map_or(0, |x| x.1), true)),
            (2, 9) => l.string = Some((l.string.map_or(0, |x| x.0), unsigned(d) as u16, true)),
            _ => {}
        }
    }
    if !open.is_empty() {
        return Err(Error::UnbalancedCollection);
    }
    if out.is_empty() {
        return Err(Error::NoCollection);
    }
    Ok(out)
}

/// The items of `desc` as (type, tag, data); long items are skipped.
fn items(desc: &[u8]) -> impl Iterator<Item = Result<(u8, u8, &[u8]), Error>> {
    let mut at = 0usize;
    let mut failed = false;
    core::iter::from_fn(move || {
        loop {
            if failed || at >= desc.len() {
                return None;
            }
            let b = desc[at];
            if b == 0xFE {
                // A long item: bDataSize, bLongItemTag, data.
                let Some(&n) = desc.get(at + 1) else {
                    failed = true;
                    return Some(Err(Error::Truncated));
                };
                at += 3 + usize::from(n);
                if at > desc.len() {
                    failed = true;
                    return Some(Err(Error::Truncated));
                }
                continue;
            }
            let size = [0, 1, 2, 4][usize::from(b & 3)];
            let Some(d) = desc.get(at + 1..at + 1 + size) else {
                failed = true;
                return Some(Err(Error::Truncated));
            };
            at += 1 + size;
            return Some(Ok(((b >> 2) & 3, b >> 4, d)));
        }
    })
}

/// The caps of one Input, Output or Feature item.
fn main_item(b: &mut Building, g: &Globals, l: &Locals, kind: u32, flags: u16, start: u32, link: u16) {
    let constant = flags & 1 != 0;
    let array = flags & 2 == 0;
    if l.usages.is_empty() {
        // Padding (a constant item without usages), or a data item without
        // one: no cap (inferred).
        let _ = constant;
        return;
    }
    let size = g.report_size;
    let count = g.report_count;
    if size == 0 || count == 0 {
        return;
    }
    let button = array || size == 1;
    let node = b.c.nodes[link as usize];
    let (smin, smax, srange) = l.string.unwrap_or((0, 0, false));
    let (dmin, dmax, drange) = l.designator.unwrap_or((0, 0, false));
    let base = Cap {
        kind,
        button,
        array,
        usage_page: g.usage_page,
        report_id: g.report_id,
        bit_field: flags,
        link_collection: link,
        link_usage: node.usage,
        link_usage_page: node.usage_page,
        is_range: false,
        is_string_range: srange,
        is_designator_range: drange,
        is_absolute: flags & 4 == 0,
        has_null: flags & 0x40 != 0,
        bit_size: size.min(u32::from(u16::MAX)) as u16,
        report_count: 1,
        units_exp: g.unit_exp,
        units: g.unit,
        logical_min: g.logical_min,
        logical_max: g.logical_max,
        physical_min: g.physical_min,
        physical_max: g.physical_max,
        usage_min: 0,
        usage_max: 0,
        string_min: smin,
        string_max: smax,
        designator_min: dmin,
        designator_max: dmax,
        data_index_min: 0,
        data_index_max: 0,
        start_bit: start,
    };
    let with = |u: &Usage, report_count: u32, start_bit: u32| {
        let mut c = base.clone();
        c.report_count = report_count.min(u32::from(u16::MAX)) as u16;
        c.start_bit = start_bit;
        match *u {
            Usage::One(p, u) => {
                c.usage_page = p.unwrap_or(g.usage_page);
                (c.usage_min, c.usage_max) = (u, u);
            }
            Usage::Range(p, lo, hi) => {
                c.usage_page = p.unwrap_or(g.usage_page);
                c.is_range = true;
                (c.usage_min, c.usage_max) = (lo, hi);
            }
        }
        c
    };
    let span = |u: &Usage| match *u {
        Usage::One(..) => 1,
        Usage::Range(_, lo, hi) => u32::from(hi - lo) + 1,
    };
    if array {
        // An array: each field holds the number of a usage, counted through the
        // item's usages and ranges from the logical minimum. Each cap has the
        // numbers of its own usages as its logical range.
        let mut first = i64::from(g.logical_min);
        for u in &l.usages {
            let next = first + i64::from(span(u));
            let mut c = with(u, count, start);
            c.logical_min = first.min(i64::from(i32::MAX)) as i32;
            c.logical_max = (next - 1).min(i64::from(g.logical_max)) as i32;
            b.caps.push(c);
            first = next;
        }
        return;
    }
    // A variable item: its usages take its fields in order; a value item's
    // last usage takes the fields left (inferred).
    let mut slot = 0u32;
    let last = l.usages.len() - 1;
    for (i, u) in l.usages.iter().enumerate() {
        if slot >= count {
            break;
        }
        let mut n = span(u).min(count - slot);
        if i == last && !button {
            n = count - slot;
        }
        b.caps.push(with(u, n, start + slot * size));
        slot += n;
    }
}

/// The collection's report lengths, data indices and blob order.
fn finish(mut b: Building, bits: &[((u32, u8), u32)]) -> Collection {
    for kind in [INPUT, OUTPUT, FEATURE] {
        for &id in &b.c.report_ids[kind as usize] {
            let n = bits.iter().find(|(k, _)| *k == (kind, id)).map_or(0, |(_, n)| *n);
            b.c.report_bytes.push((kind, id, (n.div_ceil(8) + 1) as u16));
        }
        let longest = b.c.report_bytes.iter().filter(|r| r.0 == kind).map(|r| r.2).max();
        b.c.lengths[kind as usize] = longest.unwrap_or(0);
    }
    let mut caps = Vec::with_capacity(b.caps.len());
    for kind in [INPUT, OUTPUT, FEATURE] {
        let mut index = 0u16;
        for button in [true, false] {
            for c in b.caps.iter().filter(|c| c.kind == kind && c.button == button) {
                let mut c = c.clone();
                let n = if c.is_range { c.usage_max - c.usage_min } else { 0 };
                c.data_index_min = index;
                c.data_index_max = index.wrapping_add(n);
                index = index.wrapping_add(n).wrapping_add(1);
                caps.push(c);
            }
        }
        b.c.data_indices[kind as usize] = index;
    }
    b.c.caps = caps;
    b.c
}

impl Cap {
    /// The `Range`/`NotRange` union's words: each pair's second word 0
    /// when it is not a range.
    fn range(&self) -> [u16; 8] {
        let hi = |v: u16, range: bool| if range { v } else { 0 };
        [
            self.usage_min,
            hi(self.usage_max, self.is_range),
            self.string_min,
            hi(self.string_max, self.is_string_range),
            self.designator_min,
            hi(self.designator_max, self.is_designator_range),
            self.data_index_min,
            hi(self.data_index_max, self.is_range),
        ]
    }

    /// Its `HIDP_BUTTON_CAPS` or `HIDP_VALUE_CAPS` (x64 layout).
    pub fn windows(&self) -> [u8; CAP_SIZE] {
        let mut o = [0u8; CAP_SIZE];
        if self.button {
            HidpButtonCaps {
                usage_page: self.usage_page,
                report_id: self.report_id,
                bit_field: self.bit_field,
                link_collection: self.link_collection,
                link_usage: self.link_usage,
                link_usage_page: self.link_usage_page,
                is_range: u8::from(self.is_range),
                is_string_range: u8::from(self.is_string_range),
                is_designator_range: u8::from(self.is_designator_range),
                is_absolute: u8::from(self.is_absolute),
                report_count: self.report_count,
                range: self.range(),
                ..HidpButtonCaps::default()
            }
            .write_to(&mut o);
        } else {
            HidpValueCaps {
                usage_page: self.usage_page,
                report_id: self.report_id,
                bit_field: self.bit_field,
                link_collection: self.link_collection,
                link_usage: self.link_usage,
                link_usage_page: self.link_usage_page,
                is_range: u8::from(self.is_range),
                is_string_range: u8::from(self.is_string_range),
                is_designator_range: u8::from(self.is_designator_range),
                is_absolute: u8::from(self.is_absolute),
                has_null: u8::from(self.has_null),
                bit_size: self.bit_size,
                report_count: self.report_count,
                units_exp: self.units_exp,
                units: self.units,
                logical_min: self.logical_min,
                logical_max: self.logical_max,
                physical_min: self.physical_min,
                physical_max: self.physical_max,
                range: self.range(),
                ..HidpValueCaps::default()
            }
            .write_to(&mut o);
        }
        o
    }
}

impl Collection {
    /// The number of button and value caps of `kind`.
    pub fn count(&self, kind: u32, button: bool) -> u16 {
        self.caps.iter().filter(|c| c.kind == kind && c.button == button).count() as u16
    }

    /// Its `HIDP_CAPS`.
    pub fn caps_struct(&self) -> [u8; CAPS_SIZE] {
        let mut counts = [0u16; 9];
        for kind in [INPUT, OUTPUT, FEATURE] {
            let k = kind as usize;
            counts[3 * k] = self.count(kind, true);
            counts[3 * k + 1] = self.count(kind, false);
            counts[3 * k + 2] = self.data_indices[k];
        }
        let mut o = [0u8; CAPS_SIZE];
        HidpCaps {
            usage: self.usage,
            usage_page: self.usage_page,
            report_byte_length: self.lengths,
            number_link_collection_nodes: self.nodes.len() as u16,
            counts,
            ..HidpCaps::default()
        }
        .write_to(&mut o);
        o
    }

    /// minwine's preparsed-data blob of this collection (D941).
    pub fn preparsed(&self) -> Vec<u8> {
        let size = crate::NODES_AT + self.nodes.len() * NODE_SIZE + self.caps.len() * crate::RECORD_SIZE;
        let mut o = alloc::vec![0u8; size];
        Header { magic: crate::MAGIC, version: crate::VERSION, size: size as u32 }.write_to(&mut o);
        o[crate::HEADER_SIZE..crate::COUNTS_AT].copy_from_slice(&self.caps_struct());
        Counts {
            nodes: self.nodes.len() as u16,
            caps: self.caps.len() as u16,
            numbered: u8::from(self.numbered),
            reserved: [0; 3],
        }
        .write_to(&mut o[crate::COUNTS_AT..]);
        let mut at = crate::NODES_AT;
        for n in &self.nodes {
            HidpLinkNode {
                link_usage: n.usage,
                link_usage_page: n.usage_page,
                parent: n.parent,
                number_of_children: n.children,
                next_sibling: n.next_sibling,
                first_child: n.first_child,
                bits: u32::from(n.collection_type),
                user_context: 0,
            }
            .write_to(&mut o[at..]);
            at += NODE_SIZE;
        }
        for c in &self.caps {
            o[at..at + CAP_SIZE].copy_from_slice(&c.windows());
            CapExt {
                kind: c.kind as u8,
                flags: if c.button { FLAG_BUTTON } else { 0 } | if c.array { FLAG_ARRAY } else { 0 },
                bit_size: c.bit_size,
                start_bit: c.start_bit,
                logical_min: c.logical_min,
                logical_max: c.logical_max,
            }
            .write_to(&mut o[at + CAP_SIZE..]);
            at += crate::RECORD_SIZE;
        }
        o
    }

    /// Does report `id` of `kind` belong to this collection?
    pub fn has_report(&self, kind: u32, id: u8) -> bool {
        self.report_ids.get(kind as usize).is_some_and(|ids| ids.contains(&id))
    }

    /// Report `id` of `kind`'s own byte length, its report ID byte
    /// counted; `None` if it is not this collection's.
    pub fn report_length(&self, kind: u32, id: u8) -> Option<u16> {
        self.report_bytes.iter().find(|r| r.0 == kind && r.1 == id).map(|r| r.2)
    }
}
