//! The PE image headers (`winnt.h`) as `#[repr(C)]` types, and
//! [`ImageHeaders`], the one view that reads them (D688 rule 5: the PE
//! headers were read by hand in ntdll, vcruntime-eh, `crt::cxxeh`,
//! `rtl::delayload` and [`crate::resource_file`]).
//!
//! The structs are the layout: every offset the view reads comes from them
//! with `offset_of!`, and each struct asserts its size and offsets against
//! literals written from `winnt.h` (and checked against the offsets the
//! callers used: `e_lfanew` 0x3C, the file header at 4, the optional header
//! at 24, `SizeOfImage` at 24 + 56, `NumberOfRvaAndSizes` and
//! `DataDirectory` at 24 + 108/112 (PE32+) and 24 + 92/96 (PE32), 40-byte
//! sections with `VirtualSize` 8, `VirtualAddress` 12, `SizeOfRawData` 16,
//! `PointerToRawData` 20 and `Characteristics` 36, and the export directory's
//! `NumberOfNames` 24 to `AddressOfNameOrdinals` 36). None has padding.
//!
//! The TLS directory and a base relocation block are here for `pe`'s
//! parsers, checked against the offsets its `tls.rs` and `reloc.rs` read: a
//! 40-byte `IMAGE_TLS_DIRECTORY64` (its four addresses at 0, 8, 16 and 24,
//! `SizeOfZeroFill` 32, `Characteristics` 36) and an 8-byte
//! `IMAGE_BASE_RELOCATION` (page 0, block size 4). So is a version
//! resource's `VS_FIXEDFILEINFO` (`winver.h`), for [`crate::resource_file`]:
//! 52 bytes, `dwSignature` first.
//!
//! The resource tree's structures and the message table's (`winnt.h`) are
//! here too, for ntdll's walks over a loaded image (D688 rule 5), checked
//! against the offsets ntdll and [`crate::resource_file`] and
//! [`crate::resource_write`] use: a 16-byte directory with its counts at
//! 12 and 14, then 8-byte entries (`Name` 0, `OffsetToData` 4); 16-byte
//! data entries (RVA 0, size 4, code page 8); names as a `u16` length then
//! the units; a message table's block count then 12-byte blocks from 4
//! (`LowId` 0, `HighId` 4, `OffsetToEntries` 8), and entries with their
//! `u16` length first and a 4-byte header. Only `MESSAGE_RESOURCE_ENTRY`
//! has padding (one byte after `Text[1]`).
//!
//! The view reads one field at a time through a [`Reader`]: guest memory
//! (guest-common's reader, `crt::cxxeh`'s `Mem`, `rtl::delayload`'s `Env`)
//! or a host byte buffer (`[u8]`, as [`crate::resource_file`] reads a file).
//! It checks nothing and returns raw values: what a bad header means (a
//! NULL, an `NTSTATUS`, a refused table) is each caller's policy, and each
//! caller keeps its own checks and the order of its reads.

use core::convert::Infallible;
use core::mem::{offset_of, size_of};

/// `IMAGE_DOS_SIGNATURE` ("MZ").
pub const IMAGE_DOS_SIGNATURE: u16 = 0x5A4D;
/// `IMAGE_NT_SIGNATURE` ("PE\0\0").
pub const IMAGE_NT_SIGNATURE: u32 = 0x0000_4550;
/// `IMAGE_NT_OPTIONAL_HDR32_MAGIC`.
pub const IMAGE_NT_OPTIONAL_HDR32_MAGIC: u16 = 0x10B;
/// `IMAGE_NT_OPTIONAL_HDR64_MAGIC`.
pub const IMAGE_NT_OPTIONAL_HDR64_MAGIC: u16 = 0x20B;
/// `IMAGE_FILE_MACHINE_I386`.
pub const IMAGE_FILE_MACHINE_I386: u16 = 0x014C;
/// `IMAGE_FILE_MACHINE_AMD64`.
pub const IMAGE_FILE_MACHINE_AMD64: u16 = 0x8664;
/// `IMAGE_SCN_MEM_EXECUTE`.
pub const IMAGE_SCN_MEM_EXECUTE: u32 = 0x2000_0000;
/// `IMAGE_DIRECTORY_ENTRY_EXPORT`.
pub const IMAGE_DIRECTORY_ENTRY_EXPORT: u32 = 0;
/// `IMAGE_DIRECTORY_ENTRY_RESOURCE`.
pub const IMAGE_DIRECTORY_ENTRY_RESOURCE: u32 = 2;
/// `IMAGE_DIRECTORY_ENTRY_DELAY_IMPORT`.
pub const IMAGE_DIRECTORY_ENTRY_DELAY_IMPORT: u32 = 13;
/// `IMAGE_NUMBEROF_DIRECTORY_ENTRIES`.
pub const IMAGE_NUMBEROF_DIRECTORY_ENTRIES: usize = 16;

/// The size of the field `field` returns, for [`assert_layout!`]'s padding
/// check: the closure is never called, it only names the field's type.
pub(crate) const fn field_size<T, F>(_field: fn(T) -> F) -> usize {
    size_of::<F>()
}

/// `assert_layout!(Struct, size = N, { field: offset, ... })`: compile-time
/// asserts of the size and of every field's offset, against literals
/// written from `winnt.h`, and that the listed fields add up to the size
/// (no implicit padding, no field left out). pe-core has no dependencies,
/// so this is its own copy of the `crt::abi` macro.
///
/// `assert_layout!(Struct, size = N, padded, { ... })` leaves out the
/// padding check, for a struct whose `winnt.h` size has a tail of padding
/// (`MESSAGE_RESOURCE_ENTRY`); it is only read, never written whole.
macro_rules! assert_layout {
    ($s:ty, size = $size:literal, padded, { $($f:ident: $off:literal),+ $(,)? }) => {
        const _: () = {
            assert!(size_of::<$s>() == $size, concat!("the size of ", stringify!($s)));
            $(
                assert!(
                    offset_of!($s, $f) == $off,
                    concat!("the offset of ", stringify!($s), ".", stringify!($f)),
                );
            )+
        };
    };
    ($s:ty, size = $size:literal, { $($f:ident: $off:literal),+ $(,)? }) => {
        assert_layout!($s, size = $size, padded, { $($f: $off),+ });
        const _: () = assert!(
            0 $(+ field_size(|s: $s| s.$f))+ == $size,
            concat!(stringify!($s), " has implicit padding, or a field is not listed"),
        );
    };
}

pub(crate) use assert_layout;

/// `IMAGE_DOS_HEADER`. `e_lfanew` is a `LONG` in `winnt.h`; minwine has
/// always read it as unsigned, so it is a `u32` here.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageDosHeader {
    pub e_magic: u16,
    pub e_cblp: u16,
    pub e_cp: u16,
    pub e_crlc: u16,
    pub e_cparhdr: u16,
    pub e_minalloc: u16,
    pub e_maxalloc: u16,
    pub e_ss: u16,
    pub e_sp: u16,
    pub e_csum: u16,
    pub e_ip: u16,
    pub e_cs: u16,
    pub e_lfarlc: u16,
    pub e_ovno: u16,
    pub e_res: [u16; 4],
    pub e_oemid: u16,
    pub e_oeminfo: u16,
    pub e_res2: [u16; 10],
    pub e_lfanew: u32,
}

assert_layout!(ImageDosHeader, size = 64, {
    e_magic: 0, e_cblp: 2, e_cp: 4, e_crlc: 6, e_cparhdr: 8, e_minalloc: 10, e_maxalloc: 12, e_ss: 14,
    e_sp: 16, e_csum: 18, e_ip: 20, e_cs: 22, e_lfarlc: 24, e_ovno: 26, e_res: 28, e_oemid: 36,
    e_oeminfo: 38, e_res2: 40, e_lfanew: 0x3C,
});

/// `IMAGE_FILE_HEADER`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageFileHeader {
    pub machine: u16,
    pub number_of_sections: u16,
    pub time_date_stamp: u32,
    pub pointer_to_symbol_table: u32,
    pub number_of_symbols: u32,
    pub size_of_optional_header: u16,
    pub characteristics: u16,
}

assert_layout!(ImageFileHeader, size = 20, {
    machine: 0, number_of_sections: 2, time_date_stamp: 4, pointer_to_symbol_table: 8,
    number_of_symbols: 12, size_of_optional_header: 16, characteristics: 18,
});

/// `IMAGE_DATA_DIRECTORY`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageDataDirectory {
    pub virtual_address: u32,
    pub size: u32,
}

assert_layout!(ImageDataDirectory, size = 8, { virtual_address: 0, size: 4 });

/// `IMAGE_OPTIONAL_HEADER64`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageOptionalHeader64 {
    pub magic: u16,
    pub major_linker_version: u8,
    pub minor_linker_version: u8,
    pub size_of_code: u32,
    pub size_of_initialized_data: u32,
    pub size_of_uninitialized_data: u32,
    pub address_of_entry_point: u32,
    pub base_of_code: u32,
    pub image_base: u64,
    pub section_alignment: u32,
    pub file_alignment: u32,
    pub major_operating_system_version: u16,
    pub minor_operating_system_version: u16,
    pub major_image_version: u16,
    pub minor_image_version: u16,
    pub major_subsystem_version: u16,
    pub minor_subsystem_version: u16,
    pub win32_version_value: u32,
    pub size_of_image: u32,
    pub size_of_headers: u32,
    pub check_sum: u32,
    pub subsystem: u16,
    pub dll_characteristics: u16,
    pub size_of_stack_reserve: u64,
    pub size_of_stack_commit: u64,
    pub size_of_heap_reserve: u64,
    pub size_of_heap_commit: u64,
    pub loader_flags: u32,
    pub number_of_rva_and_sizes: u32,
    pub data_directory: [ImageDataDirectory; IMAGE_NUMBEROF_DIRECTORY_ENTRIES],
}

assert_layout!(ImageOptionalHeader64, size = 240, {
    magic: 0, major_linker_version: 2, minor_linker_version: 3, size_of_code: 4,
    size_of_initialized_data: 8, size_of_uninitialized_data: 12, address_of_entry_point: 16,
    base_of_code: 20, image_base: 24, section_alignment: 32, file_alignment: 36,
    major_operating_system_version: 40, minor_operating_system_version: 42, major_image_version: 44,
    minor_image_version: 46, major_subsystem_version: 48, minor_subsystem_version: 50,
    win32_version_value: 52, size_of_image: 56, size_of_headers: 60, check_sum: 64, subsystem: 68,
    dll_characteristics: 70, size_of_stack_reserve: 72, size_of_stack_commit: 80,
    size_of_heap_reserve: 88, size_of_heap_commit: 96, loader_flags: 104,
    number_of_rva_and_sizes: 108, data_directory: 112,
});

/// `IMAGE_OPTIONAL_HEADER32` (an x86 image, D445).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageOptionalHeader32 {
    pub magic: u16,
    pub major_linker_version: u8,
    pub minor_linker_version: u8,
    pub size_of_code: u32,
    pub size_of_initialized_data: u32,
    pub size_of_uninitialized_data: u32,
    pub address_of_entry_point: u32,
    pub base_of_code: u32,
    pub base_of_data: u32,
    pub image_base: u32,
    pub section_alignment: u32,
    pub file_alignment: u32,
    pub major_operating_system_version: u16,
    pub minor_operating_system_version: u16,
    pub major_image_version: u16,
    pub minor_image_version: u16,
    pub major_subsystem_version: u16,
    pub minor_subsystem_version: u16,
    pub win32_version_value: u32,
    pub size_of_image: u32,
    pub size_of_headers: u32,
    pub check_sum: u32,
    pub subsystem: u16,
    pub dll_characteristics: u16,
    pub size_of_stack_reserve: u32,
    pub size_of_stack_commit: u32,
    pub size_of_heap_reserve: u32,
    pub size_of_heap_commit: u32,
    pub loader_flags: u32,
    pub number_of_rva_and_sizes: u32,
    pub data_directory: [ImageDataDirectory; IMAGE_NUMBEROF_DIRECTORY_ENTRIES],
}

assert_layout!(ImageOptionalHeader32, size = 224, {
    magic: 0, major_linker_version: 2, minor_linker_version: 3, size_of_code: 4,
    size_of_initialized_data: 8, size_of_uninitialized_data: 12, address_of_entry_point: 16,
    base_of_code: 20, base_of_data: 24, image_base: 28, section_alignment: 32, file_alignment: 36,
    major_operating_system_version: 40, minor_operating_system_version: 42, major_image_version: 44,
    minor_image_version: 46, major_subsystem_version: 48, minor_subsystem_version: 50,
    win32_version_value: 52, size_of_image: 56, size_of_headers: 60, check_sum: 64, subsystem: 68,
    dll_characteristics: 70, size_of_stack_reserve: 72, size_of_stack_commit: 76,
    size_of_heap_reserve: 80, size_of_heap_commit: 84, loader_flags: 88,
    number_of_rva_and_sizes: 92, data_directory: 96,
});

/// `IMAGE_NT_HEADERS64`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageNtHeaders64 {
    pub signature: u32,
    pub file_header: ImageFileHeader,
    pub optional_header: ImageOptionalHeader64,
}

assert_layout!(ImageNtHeaders64, size = 264, { signature: 0, file_header: 4, optional_header: 24 });

/// `IMAGE_NT_HEADERS32`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageNtHeaders32 {
    pub signature: u32,
    pub file_header: ImageFileHeader,
    pub optional_header: ImageOptionalHeader32,
}

assert_layout!(ImageNtHeaders32, size = 248, { signature: 0, file_header: 4, optional_header: 24 });

/// `IMAGE_SECTION_HEADER`. `Misc` is a union of `PhysicalAddress` and
/// `VirtualSize`; minwine reads it as `VirtualSize`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageSectionHeader {
    pub name: [u8; 8],
    pub virtual_size: u32,
    pub virtual_address: u32,
    pub size_of_raw_data: u32,
    pub pointer_to_raw_data: u32,
    pub pointer_to_relocations: u32,
    pub pointer_to_linenumbers: u32,
    pub number_of_relocations: u16,
    pub number_of_linenumbers: u16,
    pub characteristics: u32,
}

assert_layout!(ImageSectionHeader, size = 40, {
    name: 0, virtual_size: 8, virtual_address: 12, size_of_raw_data: 16, pointer_to_raw_data: 20,
    pointer_to_relocations: 24, pointer_to_linenumbers: 28, number_of_relocations: 32,
    number_of_linenumbers: 34, characteristics: 36,
});

/// `IMAGE_EXPORT_DIRECTORY`. Its arrays are RVAs: `AddressOfFunctions`
/// (`u32` RVAs), `AddressOfNames` (`u32` RVAs of the names, sorted) and
/// `AddressOfNameOrdinals` (`u16` indexes into the functions).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageExportDirectory {
    pub characteristics: u32,
    pub time_date_stamp: u32,
    pub major_version: u16,
    pub minor_version: u16,
    pub name: u32,
    pub base: u32,
    pub number_of_functions: u32,
    pub number_of_names: u32,
    pub address_of_functions: u32,
    pub address_of_names: u32,
    pub address_of_name_ordinals: u32,
}

assert_layout!(ImageExportDirectory, size = 40, {
    characteristics: 0, time_date_stamp: 4, major_version: 8, minor_version: 10, name: 12, base: 16,
    number_of_functions: 20, number_of_names: 24, address_of_functions: 28, address_of_names: 32,
    address_of_name_ordinals: 36,
});

/// `IMAGE_TLS_DIRECTORY64`: its addresses are virtual addresses
/// (base-relocated like any pointer), not RVAs. `Characteristics` is read
/// whole, a `DWORD` as llvm-mingw's `winnt.h` declares it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageTlsDirectory64 {
    pub start_address_of_raw_data: u64,
    pub end_address_of_raw_data: u64,
    pub address_of_index: u64,
    pub address_of_call_backs: u64,
    pub size_of_zero_fill: u32,
    pub characteristics: u32,
}

assert_layout!(ImageTlsDirectory64, size = 40, {
    start_address_of_raw_data: 0, end_address_of_raw_data: 8, address_of_index: 16, address_of_call_backs: 24,
    size_of_zero_fill: 32, characteristics: 36,
});

/// `IMAGE_BASE_RELOCATION`: one block's page RVA and its size, this header
/// included; `u16` entries (type in the top 4 bits, page offset in the
/// rest) fill the rest of the block (`TypeOffset[1]` in `winnt.h` is
/// commented out, so the header is 8 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageBaseRelocation {
    pub virtual_address: u32,
    pub size_of_block: u32,
}

assert_layout!(ImageBaseRelocation, size = 8, { virtual_address: 0, size_of_block: 4 });

// ------------------------------------------------------------ the resource tree

/// `IMAGE_RESOURCE_NAME_IS_STRING`: the high bit of an entry's `Name`, set
/// when the rest is the offset of an [`ImageResourceDirStringU`] from the
/// tree's root rather than an ID.
pub const IMAGE_RESOURCE_NAME_IS_STRING: u32 = 0x8000_0000;
/// `IMAGE_RESOURCE_DATA_IS_DIRECTORY`: the high bit of an entry's
/// `OffsetToData`, set when the rest is the offset of a subdirectory from
/// the tree's root rather than of an [`ImageResourceDataEntry`].
pub const IMAGE_RESOURCE_DATA_IS_DIRECTORY: u32 = 0x8000_0000;

/// `IMAGE_RESOURCE_DIRECTORY`. Its `NumberOfNamedEntries` and then
/// `NumberOfIdEntries` [`ImageResourceDirectoryEntry`]s follow it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageResourceDirectory {
    pub characteristics: u32,
    pub time_date_stamp: u32,
    pub major_version: u16,
    pub minor_version: u16,
    pub number_of_named_entries: u16,
    pub number_of_id_entries: u16,
}

assert_layout!(ImageResourceDirectory, size = 16, {
    characteristics: 0, time_date_stamp: 4, major_version: 8, minor_version: 10,
    number_of_named_entries: 12, number_of_id_entries: 14,
});

/// `IMAGE_RESOURCE_DIRECTORY_ENTRY`: two unions of a `DWORD` each, read
/// whole. `Name` is an ID, or with [`IMAGE_RESOURCE_NAME_IS_STRING`] the
/// offset of the name; `OffsetToData` is the offset of a data entry, or
/// with [`IMAGE_RESOURCE_DATA_IS_DIRECTORY`] of a subdirectory.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageResourceDirectoryEntry {
    pub name: u32,
    pub offset_to_data: u32,
}

assert_layout!(ImageResourceDirectoryEntry, size = 8, { name: 0, offset_to_data: 4 });

/// `IMAGE_RESOURCE_DATA_ENTRY`: the data's RVA (`OffsetToData`), its size
/// and code page.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageResourceDataEntry {
    pub offset_to_data: u32,
    pub size: u32,
    pub code_page: u32,
    pub reserved: u32,
}

assert_layout!(ImageResourceDataEntry, size = 16, { offset_to_data: 0, size: 4, code_page: 8, reserved: 12 });

/// `IMAGE_RESOURCE_DIR_STRING_U`: a name's `Length` in UTF-16 units, then
/// that many units, not terminated (`NameString[1]` in `winnt.h`, a
/// flexible array).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageResourceDirStringU {
    pub length: u16,
    pub name_string: [u16; 1],
}

assert_layout!(ImageResourceDirStringU, size = 4, { length: 0, name_string: 2 });

/// `MESSAGE_RESOURCE_ENTRY`: one message of a block, `Length` bytes with
/// this header; `Flags` says whether `Text` is ANSI or UTF-16 (`Text[1]`
/// in `winnt.h`, a flexible array, after which `winnt.h`'s size has one
/// byte of padding).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MessageResourceEntry {
    pub length: u16,
    pub flags: u16,
    pub text: [u8; 1],
}

assert_layout!(MessageResourceEntry, size = 6, padded, { length: 0, flags: 2, text: 4 });

/// `MESSAGE_RESOURCE_BLOCK`: the IDs `LowId..=HighId`, whose entries start
/// `OffsetToEntries` bytes into the [`MessageResourceData`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MessageResourceBlock {
    pub low_id: u32,
    pub high_id: u32,
    pub offset_to_entries: u32,
}

assert_layout!(MessageResourceBlock, size = 12, { low_id: 0, high_id: 4, offset_to_entries: 8 });

/// `MESSAGE_RESOURCE_DATA`: an `RT_MESSAGETABLE` resource, its
/// `NumberOfBlocks` blocks from `Blocks` (`Blocks[1]` in `winnt.h`, a
/// flexible array).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MessageResourceData {
    pub number_of_blocks: u32,
    pub blocks: [MessageResourceBlock; 1],
}

assert_layout!(MessageResourceData, size = 16, { number_of_blocks: 0, blocks: 4 });

/// `VS_FFI_SIGNATURE`: [`VsFixedFileInfo::signature`].
pub const VS_FFI_SIGNATURE: u32 = 0xFEEF_04BD;

/// `VS_FIXEDFILEINFO` (`winver.h`): the `Value` of an `RT_VERSION`
/// resource's root `VS_VERSIONINFO` block, its `wValueLength` this size.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VsFixedFileInfo {
    pub signature: u32,
    pub struc_version: u32,
    pub file_version_ms: u32,
    pub file_version_ls: u32,
    pub product_version_ms: u32,
    pub product_version_ls: u32,
    pub file_flags_mask: u32,
    pub file_flags: u32,
    pub file_os: u32,
    pub file_type: u32,
    pub file_subtype: u32,
    pub file_date_ms: u32,
    pub file_date_ls: u32,
}

assert_layout!(VsFixedFileInfo, size = 52, {
    signature: 0, struc_version: 4, file_version_ms: 8, file_version_ls: 12, product_version_ms: 16,
    product_version_ls: 20, file_flags_mask: 24, file_flags: 28, file_os: 32, file_type: 36, file_subtype: 40,
    file_date_ms: 44, file_date_ls: 48,
});

// The view reads the fields both optional-header formats share at one
// offset: Magic, SizeOfInitializedData, SectionAlignment, FileAlignment,
// SizeOfImage, SizeOfHeaders and CheckSum.
const _: () = {
    assert!(offset_of!(ImageOptionalHeader64, magic) == offset_of!(ImageOptionalHeader32, magic));
    assert!(
        offset_of!(ImageOptionalHeader64, size_of_initialized_data)
            == offset_of!(ImageOptionalHeader32, size_of_initialized_data)
    );
    assert!(
        offset_of!(ImageOptionalHeader64, section_alignment) == offset_of!(ImageOptionalHeader32, section_alignment)
    );
    assert!(offset_of!(ImageOptionalHeader64, file_alignment) == offset_of!(ImageOptionalHeader32, file_alignment));
    assert!(offset_of!(ImageOptionalHeader64, size_of_image) == offset_of!(ImageOptionalHeader32, size_of_image));
    assert!(offset_of!(ImageOptionalHeader64, size_of_headers) == offset_of!(ImageOptionalHeader32, size_of_headers));
    assert!(offset_of!(ImageOptionalHeader64, check_sum) == offset_of!(ImageOptionalHeader32, check_sum));
};

// ------------------------------------------------------------ the view

/// Where the view reads: guest memory by address, or a byte buffer by
/// offset, little-endian and unaligned. A failed read is the reader's
/// error: a guest reader cannot fail (a bad address faults in the guest,
/// [`Infallible`]); a checked one says where it failed.
pub trait Reader {
    type Error;
    fn read_u16(&self, at: u64) -> Result<u16, Self::Error>;
    fn read_u32(&self, at: u64) -> Result<u32, Self::Error>;
}

/// A read past the end of a byte buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutOfBounds;

/// A host byte buffer: an address is an offset into it.
impl Reader for [u8] {
    type Error = OutOfBounds;

    fn read_u16(&self, at: u64) -> Result<u16, OutOfBounds> {
        Ok(u16::from_le_bytes(*bytes(self, at)?))
    }

    fn read_u32(&self, at: u64) -> Result<u32, OutOfBounds> {
        Ok(u32::from_le_bytes(*bytes(self, at)?))
    }
}

/// The `N` bytes at offset `at` of `b`.
fn bytes<const N: usize>(b: &[u8], at: u64) -> Result<&[u8; N], OutOfBounds> {
    let at = usize::try_from(at).map_err(|_| OutOfBounds)?;
    b.get(at..at.checked_add(N).ok_or(OutOfBounds)?).and_then(|s| s.try_into().ok()).ok_or(OutOfBounds)
}

/// The value of a read that cannot fail (a guest reader's).
pub trait Infallibly<T> {
    fn infallible(self) -> T;
}

impl<T> Infallibly<T> for Result<T, Infallible> {
    fn infallible(self) -> T {
        match self {
            Ok(v) => v,
            Err(e) => match e {},
        }
    }
}

/// The two optional-header formats, by their `Magic`: where
/// `NumberOfRvaAndSizes` and `DataDirectory` sit differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// `IMAGE_OPTIONAL_HEADER32` (magic 0x10B).
    Pe32,
    /// `IMAGE_OPTIONAL_HEADER64` (magic 0x20B).
    Pe32Plus,
}

impl Format {
    /// The format of an optional header whose `Magic` is `magic`.
    pub const fn of(magic: u16) -> Option<Format> {
        match magic {
            IMAGE_NT_OPTIONAL_HDR64_MAGIC => Some(Format::Pe32Plus),
            IMAGE_NT_OPTIONAL_HDR32_MAGIC => Some(Format::Pe32),
            _ => None,
        }
    }

    /// `NumberOfRvaAndSizes`' offset in the optional header.
    pub const fn number_of_rva_and_sizes(self) -> usize {
        match self {
            Format::Pe32Plus => offset_of!(ImageOptionalHeader64, number_of_rva_and_sizes),
            Format::Pe32 => offset_of!(ImageOptionalHeader32, number_of_rva_and_sizes),
        }
    }

    /// `DataDirectory`'s offset in the optional header.
    pub const fn data_directory(self) -> usize {
        match self {
            Format::Pe32Plus => offset_of!(ImageOptionalHeader64, data_directory),
            Format::Pe32 => offset_of!(ImageOptionalHeader32, data_directory),
        }
    }
}

/// The offset of the optional header in the NT headers (24 in both formats).
pub const OPTIONAL_HEADER: usize = offset_of!(ImageNtHeaders64, optional_header);
const _: () = assert!(OPTIONAL_HEADER == offset_of!(ImageNtHeaders32, optional_header));
const FILE_HEADER: usize = offset_of!(ImageNtHeaders64, file_header);

/// The NT headers (`IMAGE_NT_HEADERS`) at `nt`, read field by field
/// through `R`. Nothing is checked: each accessor reads one field and
/// returns it raw.
pub struct ImageHeaders<'r, R: ?Sized> {
    r: &'r R,
    nt: u64,
}

impl<R: ?Sized> Clone for ImageHeaders<'_, R> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<R: ?Sized> Copy for ImageHeaders<'_, R> {}

impl<R: ?Sized> core::fmt::Debug for ImageHeaders<'_, R> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "ImageHeaders({:#x})", self.nt)
    }
}

impl<'r, R: Reader + ?Sized> ImageHeaders<'r, R> {
    /// `IMAGE_DOS_HEADER.e_magic` of the image at `base`.
    pub fn dos_magic(r: &R, base: u64) -> Result<u16, R::Error> {
        r.read_u16(base + offset_of!(ImageDosHeader, e_magic) as u64)
    }

    /// `IMAGE_DOS_HEADER.e_lfanew` of the image at `base`: where its NT
    /// headers start, relative to `base`.
    pub fn e_lfanew(r: &R, base: u64) -> Result<u32, R::Error> {
        r.read_u32(base + offset_of!(ImageDosHeader, e_lfanew) as u64)
    }

    /// The NT headers at `nt`.
    pub const fn new(r: &'r R, nt: u64) -> Self {
        ImageHeaders { r, nt }
    }

    /// Their address.
    pub const fn nt(&self) -> u64 {
        self.nt
    }

    /// The address `offset` bytes into the NT headers.
    const fn at(&self, offset: usize) -> u64 {
        self.nt + offset as u64
    }

    /// `Signature`.
    pub fn signature(&self) -> Result<u32, R::Error> {
        self.r.read_u32(self.at(offset_of!(ImageNtHeaders64, signature)))
    }

    /// `FileHeader.Machine`.
    pub fn machine(&self) -> Result<u16, R::Error> {
        self.r.read_u16(self.at(FILE_HEADER + offset_of!(ImageFileHeader, machine)))
    }

    /// `FileHeader.TimeDateStamp`.
    pub fn time_date_stamp(&self) -> Result<u32, R::Error> {
        self.r.read_u32(self.at(FILE_HEADER + offset_of!(ImageFileHeader, time_date_stamp)))
    }

    /// `FileHeader.PointerToSymbolTable`.
    pub fn pointer_to_symbol_table(&self) -> Result<u32, R::Error> {
        self.r.read_u32(self.at(FILE_HEADER + offset_of!(ImageFileHeader, pointer_to_symbol_table)))
    }

    /// `FileHeader.NumberOfSymbols`.
    pub fn number_of_symbols(&self) -> Result<u32, R::Error> {
        self.r.read_u32(self.at(FILE_HEADER + offset_of!(ImageFileHeader, number_of_symbols)))
    }

    /// `FileHeader.NumberOfSections`.
    pub fn number_of_sections(&self) -> Result<u16, R::Error> {
        self.r.read_u16(self.at(FILE_HEADER + offset_of!(ImageFileHeader, number_of_sections)))
    }

    /// `FileHeader.SizeOfOptionalHeader`.
    pub fn size_of_optional_header(&self) -> Result<u16, R::Error> {
        self.r.read_u16(self.at(FILE_HEADER + offset_of!(ImageFileHeader, size_of_optional_header)))
    }

    /// The address of the optional header.
    pub const fn optional_header(&self) -> u64 {
        self.at(OPTIONAL_HEADER)
    }

    /// `OptionalHeader.Magic` (both formats).
    pub fn magic(&self) -> Result<u16, R::Error> {
        self.r.read_u16(self.at(OPTIONAL_HEADER + offset_of!(ImageOptionalHeader64, magic)))
    }

    /// `OptionalHeader.SizeOfInitializedData` (the same offset in both
    /// formats).
    pub fn size_of_initialized_data(&self) -> Result<u32, R::Error> {
        self.r.read_u32(self.at(OPTIONAL_HEADER + offset_of!(ImageOptionalHeader64, size_of_initialized_data)))
    }

    /// `OptionalHeader.SectionAlignment` (the same offset in both formats).
    pub fn section_alignment(&self) -> Result<u32, R::Error> {
        self.r.read_u32(self.at(OPTIONAL_HEADER + offset_of!(ImageOptionalHeader64, section_alignment)))
    }

    /// `OptionalHeader.FileAlignment` (the same offset in both formats).
    pub fn file_alignment(&self) -> Result<u32, R::Error> {
        self.r.read_u32(self.at(OPTIONAL_HEADER + offset_of!(ImageOptionalHeader64, file_alignment)))
    }

    /// `OptionalHeader.SizeOfImage` (the same offset in both formats).
    pub fn size_of_image(&self) -> Result<u32, R::Error> {
        self.r.read_u32(self.at(OPTIONAL_HEADER + offset_of!(ImageOptionalHeader64, size_of_image)))
    }

    /// `OptionalHeader.SizeOfHeaders` (the same offset in both formats).
    pub fn size_of_headers(&self) -> Result<u32, R::Error> {
        self.r.read_u32(self.at(OPTIONAL_HEADER + offset_of!(ImageOptionalHeader64, size_of_headers)))
    }

    /// `OptionalHeader.CheckSum` (the same offset in both formats).
    pub fn check_sum(&self) -> Result<u32, R::Error> {
        self.r.read_u32(self.at(OPTIONAL_HEADER + offset_of!(ImageOptionalHeader64, check_sum)))
    }

    /// `OptionalHeader.NumberOfRvaAndSizes` of a `format` header.
    pub fn number_of_rva_and_sizes(&self, format: Format) -> Result<u32, R::Error> {
        self.r.read_u32(self.at(OPTIONAL_HEADER + format.number_of_rva_and_sizes()))
    }

    /// The address of `OptionalHeader.DataDirectory[index]` of a `format`
    /// header; the caller checks `index` against `NumberOfRvaAndSizes`.
    pub const fn data_directory_at(&self, format: Format, index: u32) -> u64 {
        let first = self.at(OPTIONAL_HEADER + format.data_directory());
        first + index as u64 * size_of::<ImageDataDirectory>() as u64
    }

    /// `OptionalHeader.DataDirectory[index]` of a `format` header: its
    /// `VirtualAddress`, then its `Size`.
    pub fn data_directory(&self, format: Format, index: u32) -> Result<ImageDataDirectory, R::Error> {
        let d = self.data_directory_at(format, index);
        let virtual_address = self.r.read_u32(d + offset_of!(ImageDataDirectory, virtual_address) as u64)?;
        let size = self.r.read_u32(d + offset_of!(ImageDataDirectory, size) as u64)?;
        Ok(ImageDataDirectory { virtual_address, size })
    }

    /// The address of the section table, after an optional header of
    /// `size_of_optional_header` bytes.
    pub const fn section_table(&self, size_of_optional_header: u16) -> u64 {
        self.optional_header() + size_of_optional_header as u64
    }

    /// The `index`th section header of the table at `table`; the caller
    /// bounds `index` by `NumberOfSections`.
    pub const fn section(&self, table: u64, index: u64) -> Section<'r, R> {
        Section { r: self.r, at: table + index * size_of::<ImageSectionHeader>() as u64 }
    }
}

/// One `IMAGE_SECTION_HEADER`, read field by field.
pub struct Section<'r, R: ?Sized> {
    r: &'r R,
    at: u64,
}

impl<R: ?Sized> Clone for Section<'_, R> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<R: ?Sized> Copy for Section<'_, R> {}

impl<R: ?Sized> core::fmt::Debug for Section<'_, R> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Section({:#x})", self.at)
    }
}

impl<R: Reader + ?Sized> Section<'_, R> {
    /// The header's address.
    pub const fn addr(&self) -> u64 {
        self.at
    }

    fn field(&self, offset: usize) -> u64 {
        self.at + offset as u64
    }

    /// `Misc.VirtualSize`.
    pub fn virtual_size(&self) -> Result<u32, R::Error> {
        self.r.read_u32(self.field(offset_of!(ImageSectionHeader, virtual_size)))
    }

    /// `VirtualAddress`.
    pub fn virtual_address(&self) -> Result<u32, R::Error> {
        self.r.read_u32(self.field(offset_of!(ImageSectionHeader, virtual_address)))
    }

    /// `SizeOfRawData`.
    pub fn size_of_raw_data(&self) -> Result<u32, R::Error> {
        self.r.read_u32(self.field(offset_of!(ImageSectionHeader, size_of_raw_data)))
    }

    /// `PointerToRawData`.
    pub fn pointer_to_raw_data(&self) -> Result<u32, R::Error> {
        self.r.read_u32(self.field(offset_of!(ImageSectionHeader, pointer_to_raw_data)))
    }

    /// `Characteristics`.
    pub fn characteristics(&self) -> Result<u32, R::Error> {
        self.r.read_u32(self.field(offset_of!(ImageSectionHeader, characteristics)))
    }
}

#[cfg(test)]
mod tests;
