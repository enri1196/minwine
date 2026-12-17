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
//!
//! A WoW64 process gets them in the i686 layout (D1114): only 32-bit code
//! reads them there, through the PEB32. Every builder takes `x86` for that.

use std::mem::{offset_of, size_of};

use nt_types::abi::{
    BuffPtr, LdrDataTableEntry, ListEntry, PebLdrData, Plain, UnicodeString, UnicodeString32, Wow64Struct,
};

/// Bytes per module slot: the entry and its names.
pub const SLOT_SIZE: usize = 0x400;

/// UTF-16 units of a slot's name buffer.
const NAME_UNITS: usize = (SLOT_SIZE - size_of::<LdrDataTableEntry>()) / 2;

nt_types::abi_struct! {
    #[layout(size = 0x400, no_padding, plain)]
    /// One module's slot, minwine's own: its entry, then `FullDllName` as
    /// a NUL-terminated UTF-16 string, which `BaseDllName` points into. The
    /// guest reaches the name only through the entry's pointers.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct LdrSlot {
        pub entry: LdrDataTableEntry = 0,
        pub name: [u16; NAME_UNITS] = 0x120,
    }
}

/// Longest `FullDllName`, in UTF-16 units, without the NUL.
pub const MAX_FULL_NAME: usize = NAME_UNITS - 1;

/// A `LIST_ENTRY` at `addr` that links to itself (an empty list, or an
/// entry in no list).
fn self_linked(addr: u64) -> ListEntry {
    ListEntry { flink: addr, blink: addr }
}

/// The offset of a field in the x64 layout, or in the i686 one.
macro_rules! off {
    ($x86:expr, $t:ty, $f:ident) => {
        if $x86 { <$t>::x86_offset(stringify!($f)) } else { offset_of!($t, $f) }
    };
}

/// `s`'s bytes in the x64 layout, or narrowed to the i686 one.
fn layout<T: Plain + Wow64Struct>(s: &T, x86: bool) -> Vec<u8> {
    let mut b = vec![0u8; T::SIZE];
    s.write_to(&mut b);
    if !x86 {
        return b;
    }
    let mut n = vec![0u8; <T as Wow64Struct>::X86_SIZE];
    T::convert(false, &b, &mut n, &mut |v| v);
    n
}

/// `PEB_LDR_DATA` at `addr`, with its three lists empty.
pub fn ldr_data(addr: u64, x86: bool) -> Vec<u8> {
    let head = |off: usize| self_linked(addr + off as u64);
    let length = if x86 { PebLdrData::X86_SIZE } else { PebLdrData::SIZE };
    let data = PebLdrData {
        length: length as u32,
        initialized: 1,
        in_load_order_module_list: head(off!(x86, PebLdrData, in_load_order_module_list)),
        in_memory_order_module_list: head(off!(x86, PebLdrData, in_memory_order_module_list)),
        in_initialization_order_module_list: head(off!(x86, PebLdrData, in_initialization_order_module_list)),
        ..PebLdrData::default()
    };
    layout(&data, x86)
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
pub fn entry(info: &EntryInfo<'_>, addr: u64, x86: bool) -> Vec<u8> {
    type E = LdrDataTableEntry;
    let links = |off: usize| self_linked(addr + off as u64);
    let units: Vec<u16> = info.full_name.encode_utf16().take(MAX_FULL_NAME).collect();
    let mut name = [0u16; NAME_UNITS];
    name[..units.len()].copy_from_slice(&units);
    let len = (2 * units.len()) as u16;
    let buffer = BuffPtr::<u16>::new(addr + offset_of!(LdrSlot, name) as u64);
    // The file name is what follows the last separator.
    let file = units.iter().rposition(|&u| u == b'\\' as u16 || u == b'/' as u16).map_or(0, |i| i + 1);
    let base_len = (2 * (units.len() - file)) as u16;
    let entry = E {
        in_load_order_links: links(off!(x86, E, in_load_order_links)),
        in_memory_order_links: links(off!(x86, E, in_memory_order_links)),
        in_initialization_order_links: links(off!(x86, E, in_initialization_order_links)),
        hash_links: links(off!(x86, E, hash_links)),
        dll_base: info.base,
        entry_point: info.entry_point,
        size_of_image: info.size_of_image,
        full_dll_name: UnicodeString { length: len, maximum_length: len + 2, buffer },
        base_dll_name: UnicodeString { length: base_len, maximum_length: base_len + 2, buffer: buffer.add(file) },
        flags: info.flags,
        obsolete_load_count: info.load_count,
        tls_index: info.tls_index,
        time_date_stamp: info.time_date_stamp,
        original_base: info.original_base,
        base_name_hash_value: base_name_hash(&units[file..]),
        load_reason: info.load_reason,
        reference_count: 1,
        ..E::default()
    };
    let mut b = vec![0u8; SLOT_SIZE];
    LdrSlot { entry, name }.write_to(&mut b);
    if x86 {
        // The narrowed entry, then zeros up to the name, which stays put.
        let n = layout(&entry, true);
        b[..offset_of!(LdrSlot, name)].fill(0);
        b[..n.len()].copy_from_slice(&n);
        // `UNICODE_STRING` has no x86 form of its own (it is
        // `UnicodeString32`): its two names are written as such.
        for (field, s) in [("full_dll_name", entry.full_dll_name), ("base_dll_name", entry.base_dll_name)] {
            let s32 =
                UnicodeString32 { length: s.length, maximum_length: s.maximum_length, buffer: s.buffer.addr() as u32 };
            let at = E::x86_offset(field);
            s32.write_to(&mut b[at..at + UnicodeString32::SIZE]);
        }
    }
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
    fn offsets(self, x86: bool) -> (usize, usize) {
        type L = PebLdrData;
        type E = LdrDataTableEntry;
        match self {
            List::Load => (off!(x86, L, in_load_order_module_list), off!(x86, E, in_load_order_links)),
            List::Memory => (off!(x86, L, in_memory_order_module_list), off!(x86, E, in_memory_order_links)),
            List::Initialization => {
                (off!(x86, L, in_initialization_order_module_list), off!(x86, E, in_initialization_order_links))
            }
        }
    }
}

/// The `LIST_ENTRY` writes that chain `entries` (slot addresses, in order)
/// into `list` of the `PEB_LDR_DATA` at `ldr`: `(address, Flink, Blink)`
/// for the head and every entry. An entry not in the list is not touched;
/// the caller resets its links with [`unlink`].
pub fn link(ldr: u64, list: List, entries: &[u64], x86: bool) -> Vec<(u64, u64, u64)> {
    let (head_off, links_off) = list.offsets(x86);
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
pub fn unlink(addr: u64, list: List, x86: bool) -> (u64, u64, u64) {
    let node = addr + list.offsets(x86).1 as u64;
    (node, node, node)
}

#[cfg(test)]
mod tests {
    use super::*;

    type E = LdrDataTableEntry;

    #[test]
    fn entry_names_point_into_the_slot() {
        let info = EntryInfo {
            base: 0x1_8000_0000,
            entry_point: 0x1_8000_1234,
            size_of_image: 0x5000,
            full_name: r"C:\app\Test.dll",
            flags: E::IMAGE_DLL,
            load_count: 1,
            tls_index: 0xFFFF,
            time_date_stamp: 7,
            original_base: 0x1_8000_0000,
            load_reason: E::LOAD_REASON_DYNAMIC_LOAD,
        };
        let at = 0x5_0000;
        let b = entry(&info, at, false);
        assert_eq!(b.len(), SLOT_SIZE);
        let slot = LdrSlot::read_from(&b).unwrap();
        let e = slot.entry;
        assert_eq!(e.dll_base, 0x1_8000_0000);
        assert_eq!(e.full_dll_name.length, 30);
        assert_eq!(e.full_dll_name.maximum_length, 32, "MaximumLength counts the NUL");
        let full = e.full_dll_name.buffer.addr();
        assert_eq!(full, at + offset_of!(LdrSlot, name) as u64);
        assert_eq!(e.base_dll_name.length, 16, "Test.dll");
        assert_eq!(e.base_dll_name.buffer.addr(), full + 14, "after C:\\app\\");
        assert_eq!(String::from_utf16(&slot.name[..15]).unwrap(), r"C:\app\Test.dll");
        assert_eq!(slot.name[15], 0, "NUL-terminated");
        assert_eq!(e.in_load_order_links.flink, at, "unlinked entries point at themselves");
        assert_eq!(e.hash_links.blink, at + offset_of!(E, hash_links) as u64);
        // RtlHashUnicodeString(L"TEST.DLL", x65599), computed by rtl.
        let h = rtl::hash::hash("Test.dll".encode_utf16(), true, rtl::hash::X65599).unwrap();
        assert_eq!(e.base_name_hash_value, h);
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
        let slot = LdrSlot::read_from(&entry(&info, 0x1000, false)).unwrap();
        assert_eq!(slot.entry.full_dll_name.length as usize, 2 * MAX_FULL_NAME);
        assert_eq!(slot.name[NAME_UNITS - 1], 0);
    }

    #[test]
    fn lists_chain_through_the_head() {
        let ldr = 0x1_0000;
        let d = PebLdrData::read_from(&ldr_data(ldr, false)).unwrap();
        assert_eq!((d.length, d.initialized), (0x58, 1));
        assert_eq!(d.in_memory_order_module_list.flink, ldr + 0x20);
        assert_eq!(link(ldr, List::Load, &[], false), vec![(ldr + 0x10, ldr + 0x10, ldr + 0x10)]);
        let (a, b) = (0x2_0000, 0x3_0000);
        let w = link(ldr, List::Memory, &[a, b], false);
        let (head, na, nb) = (ldr + 0x20, a + 0x10, b + 0x10);
        assert_eq!(w, vec![(head, na, nb), (na, nb, head), (nb, head, na)]);
        assert_eq!(unlink(a, List::Initialization, false), (a + 0x20, a + 0x20, a + 0x20));
    }

    #[test]
    fn the_x86_layout_is_what_32_bit_code_reads() {
        let rd = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let ldr = 0x5000u64;
        let d = ldr_data(ldr, true);
        assert_eq!(d.len(), PebLdrData::X86_SIZE);
        assert_eq!(rd(&d, 0), PebLdrData::X86_SIZE as u32);
        let head = PebLdrData::x86_offset("in_load_order_module_list");
        assert_eq!((rd(&d, head), rd(&d, head + 4)), (0x500C, 0x500C));
        let info = EntryInfo {
            base: 0x7000_0000,
            entry_point: 0x7000_1000,
            size_of_image: 0x2000,
            full_name: r"C:\Windows\System32\ntdll.dll",
            flags: 4,
            load_count: 1,
            tls_index: 0xFFFF,
            time_date_stamp: 0,
            original_base: 0x7000_0000,
            load_reason: 0,
        };
        let at = 0x1_0000u64;
        let b = entry(&info, at, true);
        assert_eq!(b.len(), SLOT_SIZE);
        assert_eq!(rd(&b, E::x86_offset("dll_base")), 0x7000_0000);
        assert_eq!(rd(&b, E::x86_offset("size_of_image")), 0x2000);
        let full = E::x86_offset("full_dll_name");
        assert_eq!(rd(&b, full + 4), (at + offset_of!(LdrSlot, name) as u64) as u32);
        let mem = E::x86_offset("in_memory_order_links");
        assert_eq!(rd(&b, mem), (at as u32) + mem as u32);
        assert_eq!(link(ldr, List::Memory, &[at], true)[1], (at + mem as u64, ldr + 0x14, ldr + 0x14));
    }
}
