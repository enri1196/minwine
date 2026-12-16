//! minwine's preparsed-data blob read back (D941), and the report
//! functions over it. Allocates nothing: the guest hid.dll uses it.

use nt_types::abi::Plain;

use crate::layout::{CapExt, Counts, Header, HidpButtonCaps, HidpCaps, HidpValueCaps};
use crate::{
    CAP_SIZE, CAPS_SIZE, COUNTS_AT, FEATURE, FLAG_ARRAY, FLAG_BUTTON, HEADER_SIZE, LINK_ROOT, LINK_UNSPECIFIED, MAGIC,
    NODE_SIZE, NODES_AT, RECORD_SIZE, VERSION, status,
};

/// A checked blob.
#[derive(Clone, Copy, Debug)]
pub struct Preparsed<'a> {
    b: &'a [u8],
    caps_struct: HidpCaps,
    counts: Counts,
}

/// One cap's record in a blob, decoded.
#[derive(Clone, Copy, Debug)]
pub struct CapRef<'a> {
    r: &'a [u8],
    value: HidpValueCaps,
    button_count: u16,
    ext: CapExt,
}

impl<'a> CapRef<'a> {
    fn new(r: &'a [u8]) -> CapRef<'a> {
        let value = HidpValueCaps::read_from(r).expect("a record holds its structure");
        let button = HidpButtonCaps::read_from(r).expect("a record holds its structure");
        let ext = CapExt::read_from(&r[CAP_SIZE..]).expect("a record holds its extension");
        CapRef { r, value, button_count: button.report_count, ext }
    }
    /// Its `HIDP_BUTTON_CAPS` or `HIDP_VALUE_CAPS`.
    pub fn windows(&self) -> &'a [u8] {
        &self.r[..CAP_SIZE]
    }
    pub fn kind(&self) -> u32 {
        u32::from(self.ext.kind)
    }
    pub fn button(&self) -> bool {
        self.ext.flags & FLAG_BUTTON != 0
    }
    pub fn array(&self) -> bool {
        self.ext.flags & FLAG_ARRAY != 0
    }
    pub fn start_bit(&self) -> u32 {
        self.ext.start_bit
    }
    pub fn usage_page(&self) -> u16 {
        self.value.usage_page
    }
    pub fn report_id(&self) -> u8 {
        self.value.report_id
    }
    pub fn link_collection(&self) -> u16 {
        self.value.link_collection
    }
    pub fn is_range(&self) -> bool {
        self.value.is_range != 0
    }
    pub fn has_null(&self) -> bool {
        !self.button() && self.value.has_null != 0
    }
    /// The field size (a button's too, which its Windows structure has no
    /// field for).
    pub fn bit_size(&self) -> u16 {
        self.ext.bit_size
    }
    pub fn report_count(&self) -> u16 {
        if self.button() { self.button_count } else { self.value.report_count }
    }
    pub fn logical_min(&self) -> i32 {
        self.ext.logical_min
    }
    pub fn logical_max(&self) -> i32 {
        self.ext.logical_max
    }
    pub fn physical_min(&self) -> i32 {
        self.value.physical_min
    }
    pub fn physical_max(&self) -> i32 {
        self.value.physical_max
    }
    pub fn usage_min(&self) -> u16 {
        self.value.range[0]
    }
    pub fn usage_max(&self) -> u16 {
        if self.is_range() { self.value.range[1] } else { self.usage_min() }
    }
    fn has_usage(&self, u: u16) -> bool {
        (self.usage_min()..=self.usage_max()).contains(&u)
    }
    fn in_link(&self, link: u16) -> bool {
        match link {
            LINK_UNSPECIFIED => true,
            LINK_ROOT => self.link_collection() == 0,
            l => self.link_collection() == l,
        }
    }
}

/// Bits `[start, start + n)` of `data`, least significant first (HID's
/// order); `None` past the end.
fn bits(data: &[u8], start: u32, n: u16) -> Option<u32> {
    if n == 0 || n > 32 {
        return None;
    }
    let end = start.checked_add(u32::from(n))?;
    if end.div_ceil(8) as usize > data.len() {
        return None;
    }
    let mut v = 0u64;
    for i in 0..u32::from(n) {
        let bit = start + i;
        if data[(bit / 8) as usize] >> (bit % 8) & 1 != 0 {
            v |= 1 << i;
        }
    }
    Some(v as u32)
}

fn sign_extend(v: u32, n: u16) -> i32 {
    if n == 0 || n >= 32 {
        return v as i32;
    }
    let shift = 32 - u32::from(n);
    ((v << shift) as i32) >> shift
}

impl<'a> Preparsed<'a> {
    /// The blob's total size from its first [`HEADER_SIZE`] bytes, if they
    /// are a blob's header.
    pub fn size_of(header: &[u8]) -> Option<usize> {
        let h = Header::read_from(header)?;
        (h.magic == MAGIC && h.version == VERSION).then_some(h.size as usize)
    }

    /// `b` checked: magic, version, size and counts.
    pub fn new(b: &'a [u8]) -> Option<Preparsed<'a>> {
        let size = Self::size_of(b)?;
        if size != b.len() || b.len() < NODES_AT {
            return None;
        }
        let caps_struct = HidpCaps::read_from(&b[HEADER_SIZE..])?;
        let counts = Counts::read_from(&b[COUNTS_AT..])?;
        let (nodes, caps) = (usize::from(counts.nodes), usize::from(counts.caps));
        if NODES_AT + nodes * NODE_SIZE + caps * RECORD_SIZE != b.len() {
            return None;
        }
        Some(Preparsed { b, caps_struct, counts })
    }

    /// Its `HIDP_CAPS`.
    pub fn caps(&self) -> &'a [u8] {
        &self.b[HEADER_SIZE..HEADER_SIZE + CAPS_SIZE]
    }

    /// The report byte length of `kind` (0 for an unknown kind).
    pub fn report_length(&self, kind: u32) -> u16 {
        self.caps_struct.report_byte_length.get(kind as usize).copied().unwrap_or(0)
    }

    pub fn numbered(&self) -> bool {
        self.counts.numbered != 0
    }

    pub fn node_count(&self) -> usize {
        usize::from(self.counts.nodes)
    }

    /// Link node `i`'s `HIDP_LINK_COLLECTION_NODE` (UserContext 0).
    pub fn node(&self, i: usize) -> &'a [u8] {
        let at = NODES_AT + i * NODE_SIZE;
        &self.b[at..at + NODE_SIZE]
    }

    pub fn cap_count(&self) -> usize {
        usize::from(self.counts.caps)
    }

    pub fn cap(&self, i: usize) -> CapRef<'a> {
        let at = NODES_AT + self.node_count() * NODE_SIZE + i * RECORD_SIZE;
        CapRef::new(&self.b[at..at + RECORD_SIZE])
    }

    /// The caps of `kind`, buttons or values, in order.
    pub fn caps_of(&self, kind: u32, button: bool) -> impl Iterator<Item = CapRef<'a>> + '_ {
        (0..self.cap_count()).map(|i| self.cap(i)).filter(move |c| c.kind() == kind && c.button() == button)
    }

    /// The common checks of a report function: the kind, the report's
    /// length (Learn: equal to the collection's length of the kind).
    fn check(&self, kind: u32, report: &[u8]) -> Result<(), u32> {
        if kind > FEATURE {
            return Err(status::INVALID_REPORT_TYPE);
        }
        let n = usize::from(self.report_length(kind));
        if n == 0 {
            return Err(status::REPORT_DOES_NOT_EXIST);
        }
        if report.len() != n {
            return Err(status::INVALID_REPORT_LENGTH);
        }
        Ok(())
    }

    fn id_matches(&self, c: &CapRef<'_>, report: &[u8]) -> bool {
        !self.numbered() || report.first() == Some(&c.report_id())
    }

    /// `HidP_MaxUsageListLength`: the buttons of `kind` on `page` (0: all
    /// pages) one report function can give: an array's fields, a variable
    /// item's usages.
    pub fn max_usage_list_length(&self, kind: u32, page: u16) -> u32 {
        self.caps_of(kind, true)
            .filter(|c| page == 0 || c.usage_page() == page)
            .map(|c| if c.array() { u32::from(c.report_count()) } else { u32::from(c.usage_max() - c.usage_min()) + 1 })
            .sum()
    }

    /// `HidP_GetUsages`' buttons that are on in `report`, given to `each`
    /// as (usage page, usage), in cap order.
    pub fn usages(
        &self,
        kind: u32,
        page: u16,
        link: u16,
        report: &[u8],
        mut each: impl FnMut(u16, u16),
    ) -> Result<(), u32> {
        self.check(kind, report)?;
        let data = &report[1..];
        let mut found = false;
        let mut other_report = false;
        for c in self.caps_of(kind, true).filter(|c| (page == 0 || c.usage_page() == page) && c.in_link(link)) {
            if !self.id_matches(&c, report) {
                other_report = true;
                continue;
            }
            found = true;
            if c.array() {
                let n = c.bit_size();
                for i in 0..u32::from(c.report_count()) {
                    let Some(v) = bits(data, c.start_bit() + i * u32::from(n), n) else { break };
                    let v = sign_extend(v, n);
                    if v < c.logical_min() || v > c.logical_max() {
                        continue;
                    }
                    let u = i64::from(c.usage_min()) + i64::from(v) - i64::from(c.logical_min());
                    if u > 0 && u <= i64::from(c.usage_max()) {
                        each(c.usage_page(), u as u16);
                    }
                }
            } else {
                for i in 0..u32::from(c.report_count()) {
                    if bits(data, c.start_bit() + i, 1) == Some(1) {
                        each(c.usage_page(), c.usage_min().wrapping_add(i as u16));
                    }
                }
            }
        }
        if !found && other_report {
            return Err(status::INCOMPATIBLE_REPORT_ID);
        }
        if !found {
            return Err(status::USAGE_NOT_FOUND);
        }
        Ok(())
    }

    /// The value cap of `usage` on `page` in `link` for this report, and
    /// the bit its value starts at.
    fn value_cap(&self, kind: u32, page: u16, link: u16, usage: u16, report: &[u8]) -> Result<(CapRef<'a>, u32), u32> {
        self.check(kind, report)?;
        let mut other_report = false;
        for c in self.caps_of(kind, false) {
            if c.usage_page() != page || !c.in_link(link) || !c.has_usage(usage) {
                continue;
            }
            if !self.id_matches(&c, report) {
                other_report = true;
                continue;
            }
            let k = u32::from(usage - c.usage_min());
            return Ok((c, c.start_bit() + k * u32::from(c.bit_size())));
        }
        Err(if other_report { status::INCOMPATIBLE_REPORT_ID } else { status::USAGE_NOT_FOUND })
    }

    /// `HidP_GetUsageValue`: the raw value (a value array's first, inferred).
    pub fn usage_value(&self, kind: u32, page: u16, link: u16, usage: u16, report: &[u8]) -> Result<u32, u32> {
        let (c, start) = self.value_cap(kind, page, link, usage, report)?;
        bits(&report[1..], start, c.bit_size()).ok_or(status::USAGE_NOT_FOUND)
    }

    /// `HidP_GetScaledUsageValue` (Learn): the value sign-extended when
    /// its logical range is signed, scaled from the logical to the physical
    /// range; outside the logical range `HIDP_STATUS_NULL` for a value with
    /// a null state, else `HIDP_STATUS_VALUE_OUT_OF_RANGE`; a bad range
    /// `HIDP_STATUS_BAD_LOG_PHY_VALUES`.
    pub fn scaled_usage_value(&self, kind: u32, page: u16, link: u16, usage: u16, report: &[u8]) -> Result<i32, u32> {
        let (c, start) = self.value_cap(kind, page, link, usage, report)?;
        let raw = bits(&report[1..], start, c.bit_size()).ok_or(status::USAGE_NOT_FOUND)?;
        let (lmin, lmax) = (i64::from(c.logical_min()), i64::from(c.logical_max()));
        let (pmin, pmax) = (i64::from(c.physical_min()), i64::from(c.physical_max()));
        if lmin >= lmax || pmin >= pmax {
            return Err(status::BAD_LOG_PHY_VALUES);
        }
        let v = if lmin < 0 { i64::from(sign_extend(raw, c.bit_size())) } else { i64::from(raw) };
        if v < lmin || v > lmax {
            return Err(if c.has_null() { status::NULL } else { status::VALUE_OUT_OF_RANGE });
        }
        Ok(((v - lmin) * (pmax - pmin) / (lmax - lmin) + pmin) as i32)
    }
}
