//! minwine's preparsed-data blob read back (D941), and the report
//! functions over it. Allocates nothing: the guest hid.dll uses it.

use nt_types::abi::Plain;

use crate::layout::{CapExt, Counts, Header, HidpButtonCaps, HidpCaps, HidpLinkNode, HidpValueCaps};
use crate::{
    CAP_SIZE, CAPS_SIZE, COUNTS_AT, FLAG_ARRAY, FLAG_BUTTON, HEADER_SIZE, LinkCollection, MAGIC, NODE_SIZE, NODES_AT,
    RECORD_SIZE, ReportType, Status, Usage, UsagePage, VERSION,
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
    pub fn windows(&self) -> &'a [u8; CAP_SIZE] {
        self.r.first_chunk().expect("a record holds its structure")
    }
    fn is_of(&self, kind: ReportType) -> bool {
        u32::from(self.ext.kind) == kind as u32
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
    pub fn usage_page(&self) -> UsagePage {
        UsagePage(self.value.usage_page)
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
    /// Which of its fields is `usage`'s: of a range with more usages than
    /// fields, the last usages have none (inferred).
    fn field_of(&self, usage: Usage) -> Option<u16> {
        let field = usage.0.checked_sub(self.usage_min())?;
        (usage.0 <= self.usage_max() && field < self.report_count()).then_some(field)
    }

    /// Do `HidP_GetSpecificButtonCaps` and `HidP_GetSpecificValueCaps` give it
    /// for these (Learn)?
    pub fn is_found(&self, page: UsagePage, link: LinkCollection, usage: Usage) -> bool {
        page.finds(self.usage_page())
            && link.finds(self.link_collection())
            && (usage == Usage::ANY || (self.usage_min()..=self.usage_max()).contains(&usage.0))
    }

    /// What the bits of one of its fields say: a signed number if its logical
    /// range has negative ones.
    fn number(&self, raw: u32) -> i64 {
        if self.logical_min() < 0 { i64::from(sign_extend(raw, self.bit_size())) } else { i64::from(raw) }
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
    pub fn caps(&self) -> &'a [u8; CAPS_SIZE] {
        self.b[HEADER_SIZE..].first_chunk().expect("a checked blob")
    }

    /// The report byte length of `kind`.
    pub fn report_length(&self, kind: ReportType) -> u16 {
        self.caps_struct.report_byte_length[kind as usize]
    }

    pub fn numbered(&self) -> bool {
        self.counts.numbered != 0
    }

    pub fn node_count(&self) -> usize {
        usize::from(self.counts.nodes)
    }

    /// The link collections' `HIDP_LINK_COLLECTION_NODE`s (`UserContext` 0).
    pub fn nodes(&self) -> impl Iterator<Item = HidpLinkNode> + 'a {
        let nodes = &self.b[NODES_AT..NODES_AT + self.node_count() * NODE_SIZE];
        nodes.as_chunks::<NODE_SIZE>().0.iter().filter_map(|n| HidpLinkNode::read_from(n))
    }

    pub fn cap_count(&self) -> usize {
        usize::from(self.counts.caps)
    }

    pub fn cap(&self, i: usize) -> CapRef<'a> {
        let at = NODES_AT + self.node_count() * NODE_SIZE + i * RECORD_SIZE;
        CapRef::new(&self.b[at..at + RECORD_SIZE])
    }

    /// The caps of `kind`, buttons or values, in order.
    pub fn caps_of(&self, kind: ReportType, button: bool) -> impl Iterator<Item = CapRef<'a>> + '_ {
        (0..self.cap_count()).map(|i| self.cap(i)).filter(move |c| c.is_of(kind) && c.button() == button)
    }

    /// The common check of a report function: the report's length (Learn:
    /// equal to the collection's length of the kind).
    fn check(&self, kind: ReportType, report: &[u8]) -> Result<(), Status> {
        let n = usize::from(self.report_length(kind));
        if n == 0 {
            return Err(Status::REPORT_DOES_NOT_EXIST);
        }
        if report.len() != n {
            return Err(Status::INVALID_REPORT_LENGTH);
        }
        Ok(())
    }

    fn id_matches(&self, c: &CapRef<'_>, report: &[u8]) -> bool {
        !self.numbered() || report.first() == Some(&c.report_id())
    }

    /// `HidP_MaxUsageListLength`: the buttons of `kind` on `page` one report function can give: an array's fields, a variable
    /// item's usages.
    pub fn max_usage_list_length(&self, kind: ReportType, page: UsagePage) -> u32 {
        self.caps_of(kind, true)
            .filter(|c| page.finds(c.usage_page()))
            .map(|c| if c.array() { u32::from(c.report_count()) } else { u32::from(c.usage_max() - c.usage_min()) + 1 })
            .sum()
    }

    /// `HidP_GetUsages`' buttons that are on in `report`, given to `each`
    /// in cap order.
    pub fn usages(
        &self,
        kind: ReportType,
        page: UsagePage,
        link: LinkCollection,
        report: &[u8],
        mut each: impl FnMut(UsagePage, Usage),
    ) -> Result<(), Status> {
        self.check(kind, report)?;
        let data = &report[1..];
        let mut found = false;
        let mut other_report = false;
        for c in self.caps_of(kind, true).filter(|c| c.is_found(page, link, Usage::ANY)) {
            if !self.id_matches(&c, report) {
                other_report = true;
                continue;
            }
            found = true;
            if c.array() {
                let n = c.bit_size();
                for i in 0..u32::from(c.report_count()) {
                    let Some(v) = bits(data, c.start_bit() + i * u32::from(n), n) else { break };
                    let v = c.number(v);
                    if v < i64::from(c.logical_min()) || v > i64::from(c.logical_max()) {
                        continue;
                    }
                    let u = i64::from(c.usage_min()) + v - i64::from(c.logical_min());
                    if u > 0 && u <= i64::from(c.usage_max()) {
                        each(c.usage_page(), Usage(u as u16));
                    }
                }
            } else {
                for i in 0..u32::from(c.report_count()) {
                    if bits(data, c.start_bit() + i, 1) == Some(1) {
                        each(c.usage_page(), Usage(c.usage_min().wrapping_add(i as u16)));
                    }
                }
            }
        }
        if !found && other_report {
            return Err(Status::INCOMPATIBLE_REPORT_ID);
        }
        if !found {
            return Err(Status::USAGE_NOT_FOUND);
        }
        Ok(())
    }

    /// The value cap of `usage` on `page` in `link` for this report, and
    /// the bit its value starts at.
    fn value_cap(
        &self,
        kind: ReportType,
        page: UsagePage,
        link: LinkCollection,
        usage: Usage,
        report: &[u8],
    ) -> Result<(CapRef<'a>, u32), Status> {
        self.check(kind, report)?;
        let mut other_report = false;
        for c in self.caps_of(kind, false) {
            let Some(field) = c.field_of(usage) else { continue };
            if c.usage_page() != page || !link.finds(c.link_collection()) {
                continue;
            }
            if !self.id_matches(&c, report) {
                other_report = true;
                continue;
            }
            return Ok((c, c.start_bit() + u32::from(field) * u32::from(c.bit_size())));
        }
        Err(if other_report { Status::INCOMPATIBLE_REPORT_ID } else { Status::USAGE_NOT_FOUND })
    }

    /// `HidP_GetUsageValue`: the raw value (a value array's first, inferred).
    pub fn usage_value(
        &self,
        kind: ReportType,
        page: UsagePage,
        link: LinkCollection,
        usage: Usage,
        report: &[u8],
    ) -> Result<u32, Status> {
        let (c, start) = self.value_cap(kind, page, link, usage, report)?;
        bits(&report[1..], start, c.bit_size()).ok_or(Status::USAGE_NOT_FOUND)
    }

    /// `HidP_GetScaledUsageValue` (Learn): the value sign-extended when
    /// its logical range is signed, scaled from the logical to the physical
    /// range; outside the logical range `HIDP_STATUS_NULL` for a value with
    /// a null state, else `HIDP_STATUS_VALUE_OUT_OF_RANGE`; a bad range
    /// `HIDP_STATUS_BAD_LOG_PHY_VALUES`.
    pub fn scaled_usage_value(
        &self,
        kind: ReportType,
        page: UsagePage,
        link: LinkCollection,
        usage: Usage,
        report: &[u8],
    ) -> Result<i32, Status> {
        let (c, start) = self.value_cap(kind, page, link, usage, report)?;
        let raw = bits(&report[1..], start, c.bit_size()).ok_or(Status::USAGE_NOT_FOUND)?;
        let (lmin, lmax) = (i64::from(c.logical_min()), i64::from(c.logical_max()));
        let (pmin, pmax) = (i64::from(c.physical_min()), i64::from(c.physical_max()));
        if lmin >= lmax || pmin >= pmax {
            return Err(Status::BAD_LOG_PHY_VALUES);
        }
        let v = c.number(raw);
        if v < lmin || v > lmax {
            return Err(if c.has_null() { Status::NULL } else { Status::VALUE_OUT_OF_RANGE });
        }
        // Neither factor is negative, and their product is under 2^64.
        let scaled = (v - lmin) as u64 * (pmax - pmin) as u64 / (lmax - lmin) as u64;
        Ok((pmin + scaled as i64) as i32)
    }
}
