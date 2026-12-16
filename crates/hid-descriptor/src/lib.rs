//! HID report descriptors as Windows' HID parser presents them (D940,
//! D941), shared by the host (which parses a device's descriptor) and the
//! guest hid.dll (which answers `HidP_*` over the result).
//!
//! - [`parse`] (feature `alloc`): a report descriptor's top-level
//!   collections, each with its report IDs, its report byte lengths, its
//!   button and value caps and its link collections, with the fields of
//!   Windows' `HIDP_CAPS`, `HIDP_BUTTON_CAPS`, `HIDP_VALUE_CAPS` and
//!   `HIDP_LINK_COLLECTION_NODE` (Learn, `hidpi.h`);
//! - [`Collection::preparsed`] (feature `alloc`): minwine's own
//!   preparsed-data blob of one collection, an opaque layout of minwine's
//!   design (D941): a magic, a version, then the structures in Windows'
//!   layouts so the guest copies them out as they are;
//! - [`Preparsed`]: the blob read back, allocation-free, with the report
//!   functions (`HidP_GetUsages`, `HidP_GetUsageValue`,
//!   `HidP_GetScaledUsageValue`, `HidP_MaxUsageListLength`).
//!
//! Learn documents the structures, the report length rule (each length
//! counts the report ID byte, 0 for a collection without report IDs, and is
//! that of the longest report of its kind) and the statuses. How Windows
//! orders caps and link nodes and splits a main item into caps is not
//! documented: the rules here (descriptor order, one cap per usage or usage
//! range, a value item's last usage taking the remaining count) are
//! inferred (D941).

#![no_std]

#[cfg(any(feature = "alloc", test))]
extern crate alloc;

#[cfg(any(feature = "alloc", test))]
mod parse;
#[cfg(any(feature = "alloc", test))]
pub use parse::{Cap, Collection, Error, LinkNode, parse};

mod blob;
pub use blob::{CapRef, Preparsed};

pub mod layout;

/// `HIDP_REPORT_TYPE`: `HidP_Input`, `HidP_Output`, `HidP_Feature`.
pub const INPUT: u32 = 0;
pub const OUTPUT: u32 = 1;
pub const FEATURE: u32 = 2;

/// `HIDP_LINK_COLLECTION_UNSPECIFIED` and `HIDP_LINK_COLLECTION_ROOT`.
pub const LINK_UNSPECIFIED: u16 = 0;
pub const LINK_ROOT: u16 = 0xFFFF;

/// `hidpi.h`'s statuses.
pub mod status {
    pub const SUCCESS: u32 = 0x0011_0000;
    pub const NULL: u32 = 0x8011_0001;
    pub const INVALID_PREPARSED_DATA: u32 = 0xC011_0001;
    pub const INVALID_REPORT_TYPE: u32 = 0xC011_0002;
    pub const INVALID_REPORT_LENGTH: u32 = 0xC011_0003;
    pub const USAGE_NOT_FOUND: u32 = 0xC011_0004;
    pub const VALUE_OUT_OF_RANGE: u32 = 0xC011_0005;
    pub const BAD_LOG_PHY_VALUES: u32 = 0xC011_0006;
    pub const BUFFER_TOO_SMALL: u32 = 0xC011_0007;
    pub const INCOMPATIBLE_REPORT_ID: u32 = 0xC011_000A;
    pub const REPORT_DOES_NOT_EXIST: u32 = 0xC011_0010;
}

/// `sizeof(HIDP_CAPS)`, `sizeof(HIDP_BUTTON_CAPS)` (= `HIDP_VALUE_CAPS`'s)
/// and `sizeof(HIDP_LINK_COLLECTION_NODE)` on x64 (`hidpi.h`, packed to 4).
pub const CAPS_SIZE: usize = 64;
pub const CAP_SIZE: usize = 72;
pub const NODE_SIZE: usize = 24;

/// The blob's magic and version (D941).
pub const MAGIC: [u8; 8] = *b"MWHIDPD\0";
pub const VERSION: u32 = 1;
/// The header: magic, version, total size; then `HIDP_CAPS`; then the
/// counts.
pub const HEADER_SIZE: usize = 16;
pub(crate) const COUNTS_AT: usize = HEADER_SIZE + CAPS_SIZE;
pub(crate) const NODES_AT: usize = COUNTS_AT + 8;
/// One cap's record: its Windows structure and minwine's 16 bytes (report
/// kind, flags, field size, start bit, logical range: a button's structure
/// has no field for the last three).
pub(crate) const RECORD_SIZE: usize = CAP_SIZE + 16;
pub(crate) const FLAG_BUTTON: u8 = 1;
pub(crate) const FLAG_ARRAY: u8 = 2;

#[cfg(test)]
mod tests;
