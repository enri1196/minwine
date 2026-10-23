//! The loader's guest-visible bookkeeping (plan M4): `PEB_LDR_DATA` and
//! one `LDR_DATA_TABLE_ENTRY` per module, as bytes. The runtime writes them
//! into a region of guest memory it owns and keeps them in step with its
//! own module table, which stays the authority: the runtime never reads
//! these structures back, so a guest that corrupts them only confuses
//! itself.
//!
//! Each module gets a fixed slot of [`SLOT_SIZE`] bytes: the entry, then
//! `FullDllName` as a NUL-terminated UTF-16 string. `BaseDllName` points at
//! the file name inside it, as on Windows.

use nt_types::layout::{ldr_data_table_entry as e, peb_ldr_data as l};

/// Bytes per module slot: the entry and its names.
pub const SLOT_SIZE: usize = 0x400;

/// Where `FullDllName`'s buffer starts in a slot.
const NAME_OFFSET: usize = e::SIZE;

/// Longest `FullDllName`, in UTF-16 units, without the NUL.
pub const MAX_FULL_NAME: usize = (SLOT_SIZE - NAME_OFFSET) / 2 - 1;

fn put16(b: &mut [u8], o: usize, v: u16) {
    b[o..o + 2].copy_from_slice(&v.to_le_bytes());
}
fn put32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
fn put64(b: &mut [u8], o: usize, v: u64) {
    b[o..o + 8].copy_from_slice(&v.to_le_bytes());
}

/// `PEB_LDR_DATA` at `addr`, with its three lists empty.
pub fn ldr_data(addr: u64) -> Vec<u8> {
    let mut b = vec![0u8; l::SIZE];
    put32(&mut b, l::LENGTH, l::SIZE as u32);
    b[l::INITIALIZED] = 1;
    for head in [l::IN_LOAD_ORDER_MODULE_LIST, l::IN_MEMORY_ORDER_MODULE_LIST, l::IN_INITIALIZATION_ORDER_MODULE_LIST] {
        put64(&mut b, head, addr + head as u64);
        put64(&mut b, head + 8, addr + head as u64);
    }
    b
}

/// What a module's entry says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryInfo<'a> {
    pub base: u64,
    /// 0 when the image has no entry point.
    pub entry_point: u64,
    pub size_of_image: u32,
    /// The DOS path it was loaded from (`C:\Windows\System32\kernel32.dll`).
    pub full_name: &'a str,
    pub flags: u32,
    pub load_count: u16,
    /// `0xFFFF` without TLS, as Windows reports.
    pub tls_index: u16,
    pub time_date_stamp: u32,
    pub original_base: u64,
    pub load_reason: u32,
}

/// The slot for one module at `addr` ([`SLOT_SIZE`] bytes). Its list links
/// point at themselves until [`link`] chains them.
pub fn entry(info: &EntryInfo<'_>, addr: u64) -> Vec<u8> {
    let mut b = vec![0u8; SLOT_SIZE];
    for links in [e::IN_LOAD_ORDER_LINKS, e::IN_MEMORY_ORDER_LINKS, e::IN_INITIALIZATION_ORDER_LINKS, e::HASH_LINKS] {
        put64(&mut b, links, addr + links as u64);
        put64(&mut b, links + 8, addr + links as u64);
    }
    put64(&mut b, e::DLL_BASE, info.base);
    put64(&mut b, e::ENTRY_POINT, info.entry_point);
    put32(&mut b, e::SIZE_OF_IMAGE, info.size_of_image);
    let units: Vec<u16> = info.full_name.encode_utf16().take(MAX_FULL_NAME).collect();
    for (i, u) in units.iter().enumerate() {
        put16(&mut b, NAME_OFFSET + 2 * i, *u);
    }
    let len = (2 * units.len()) as u16;
    let buffer = addr + NAME_OFFSET as u64;
    put16(&mut b, e::FULL_DLL_NAME, len);
    put16(&mut b, e::FULL_DLL_NAME + 2, len + 2);
    put64(&mut b, e::FULL_DLL_NAME + 8, buffer);
    // The file name is what follows the last separator.
    let file = units.iter().rposition(|&u| u == b'\\' as u16 || u == b'/' as u16).map_or(0, |i| i + 1);
    let base_len = (2 * (units.len() - file)) as u16;
    put16(&mut b, e::BASE_DLL_NAME, base_len);
    put16(&mut b, e::BASE_DLL_NAME + 2, base_len + 2);
    put64(&mut b, e::BASE_DLL_NAME + 8, buffer + 2 * file as u64);
    put32(&mut b, e::FLAGS, info.flags);
    put16(&mut b, e::OBSOLETE_LOAD_COUNT, info.load_count);
    put16(&mut b, e::TLS_INDEX, info.tls_index);
    put32(&mut b, e::TIME_DATE_STAMP, info.time_date_stamp);
    put64(&mut b, e::ORIGINAL_BASE, info.original_base);
    put32(&mut b, e::BASE_NAME_HASH_VALUE, base_name_hash(&units[file..]));
    put32(&mut b, e::LOAD_REASON, info.load_reason);
    put32(&mut b, e::REFERENCE_COUNT, 1);
    b
}

/// `BaseNameHashValue`: the x65599 hash of the uppercased base name, as
/// `RtlHashUnicodeString(..., TRUE, HASH_STRING_ALGORITHM_X65599)`.
fn base_name_hash(name: &[u16]) -> u32 {
    rtl::hash::hash(name.iter().copied(), true, rtl::hash::X65599).unwrap_or(0)
}

/// The list a [`link`] call chains.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Load,
    Memory,
    Initialization,
}

impl List {
    /// The offsets of the list head in `PEB_LDR_DATA` and of the links in
    /// an entry.
    fn offsets(self) -> (usize, usize) {
        match self {
            List::Load => (l::IN_LOAD_ORDER_MODULE_LIST, e::IN_LOAD_ORDER_LINKS),
            List::Memory => (l::IN_MEMORY_ORDER_MODULE_LIST, e::IN_MEMORY_ORDER_LINKS),
            List::Initialization => (l::IN_INITIALIZATION_ORDER_MODULE_LIST, e::IN_INITIALIZATION_ORDER_LINKS),
        }
    }
}

/// The `LIST_ENTRY` writes that chain `entries` (slot addresses, in order)
/// into `list` of the `PEB_LDR_DATA` at `ldr`: `(address, Flink, Blink)`
/// for the head and every entry. An entry not in the list is not touched;
/// the caller resets its links with [`unlink`].
pub fn link(ldr: u64, list: List, entries: &[u64]) -> Vec<(u64, u64, u64)> {
    let (head_off, links_off) = list.offsets();
    let head = ldr + head_off as u64;
    let node = |i: usize| entries[i] + links_off as u64;
    let n = entries.len();
    if n == 0 {
        return vec![(head, head, head)];
    }
    let mut w = vec![(head, node(0), node(n - 1))];
    for i in 0..n {
        let next = if i + 1 < n { node(i + 1) } else { head };
        let prev = if i > 0 { node(i - 1) } else { head };
        w.push((node(i), next, prev));
    }
    w
}

/// The write that makes the slot at `addr`'s `list` links point at
/// themselves (an entry not in the list).
pub fn unlink(addr: u64, list: List) -> (u64, u64, u64) {
    let node = addr + list.offsets().1 as u64;
    (node, node, node)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u16_at(b: &[u8], o: usize) -> u16 {
        u16::from_le_bytes([b[o], b[o + 1]])
    }
    fn u64_at(b: &[u8], o: usize) -> u64 {
        u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
    }

    #[test]
    fn entry_names_point_into_the_slot() {
        let info = EntryInfo {
            base: 0x1_8000_0000,
            entry_point: 0x1_8000_1234,
            size_of_image: 0x5000,
            full_name: r"C:\app\Test.dll",
            flags: e::IMAGE_DLL,
            load_count: 1,
            tls_index: 0xFFFF,
            time_date_stamp: 7,
            original_base: 0x1_8000_0000,
            load_reason: e::LOAD_REASON_DYNAMIC_LOAD,
        };
        let at = 0x5_0000;
        let b = entry(&info, at);
        assert_eq!(b.len(), SLOT_SIZE);
        assert_eq!(u64_at(&b, e::DLL_BASE), 0x1_8000_0000);
        assert_eq!(u16_at(&b, e::FULL_DLL_NAME), 30);
        assert_eq!(u16_at(&b, e::FULL_DLL_NAME + 2), 32, "MaximumLength counts the NUL");
        let full = u64_at(&b, e::FULL_DLL_NAME + 8);
        assert_eq!(full, at + NAME_OFFSET as u64);
        assert_eq!(u16_at(&b, e::BASE_DLL_NAME), 16, "Test.dll");
        assert_eq!(u64_at(&b, e::BASE_DLL_NAME + 8), full + 14, "after C:\\app\\");
        let units: Vec<u16> = (0..15).map(|i| u16_at(&b, NAME_OFFSET + 2 * i)).collect();
        assert_eq!(String::from_utf16(&units).unwrap(), r"C:\app\Test.dll");
        assert_eq!(u16_at(&b, NAME_OFFSET + 30), 0, "NUL-terminated");
        assert_eq!(u64_at(&b, e::IN_LOAD_ORDER_LINKS), at, "unlinked entries point at themselves");
        assert_eq!(u64_at(&b, e::HASH_LINKS + 8), at + e::HASH_LINKS as u64);
        // RtlHashUnicodeString(L"TEST.DLL", x65599), computed by rtl.
        let h = rtl::hash::hash("Test.dll".encode_utf16(), true, rtl::hash::X65599).unwrap();
        assert_eq!(u32::from_le_bytes(b[e::BASE_NAME_HASH_VALUE..e::BASE_NAME_HASH_VALUE + 4].try_into().unwrap()), h);
    }

    #[test]
    fn long_names_are_cut_to_the_slot() {
        let name = format!(r"C:\work\{}.dll", "x".repeat(600));
        let info = EntryInfo {
            base: 0,
            entry_point: 0,
            size_of_image: 0,
            full_name: &name,
            flags: 0,
            load_count: 0,
            tls_index: 0,
            time_date_stamp: 0,
            original_base: 0,
            load_reason: 0,
        };
        let b = entry(&info, 0x1000);
        assert_eq!(u16_at(&b, e::FULL_DLL_NAME) as usize, 2 * MAX_FULL_NAME);
        assert_eq!(u16_at(&b, SLOT_SIZE - 2), 0);
    }

    #[test]
    fn lists_chain_through_the_head() {
        let ldr = 0x1_0000;
        let d = ldr_data(ldr);
        assert_eq!(u64_at(&d, l::IN_MEMORY_ORDER_MODULE_LIST), ldr + l::IN_MEMORY_ORDER_MODULE_LIST as u64);
        assert_eq!(link(ldr, List::Load, &[]), vec![(ldr + 0x10, ldr + 0x10, ldr + 0x10)]);
        let (a, b) = (0x2_0000, 0x3_0000);
        let w = link(ldr, List::Memory, &[a, b]);
        let (head, na, nb) = (ldr + 0x20, a + 0x10, b + 0x10);
        assert_eq!(w, vec![(head, na, nb), (na, nb, head), (nb, head, na)]);
        assert_eq!(unlink(a, List::Initialization), (a + 0x20, a + 0x20, a + 0x20));
    }
}
