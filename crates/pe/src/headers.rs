//! The PE headers minwine checks or writes outside [`parse`](crate::parse),
//! at the offsets of pe-core's `winnt.h` structs (step 7 audit §I 17): the
//! signature check CreateProcess and image sections make first, the
//! header page of a module the loader synthesizes, and the file of an
//! absent DLL (D735).

use core::mem::{offset_of, size_of};

use nt_types::abi::Plain;
use pe_core::image::{
    IMAGE_DOS_SIGNATURE, IMAGE_FILE_MACHINE_AMD64, IMAGE_FILE_MACHINE_I386, IMAGE_NT_OPTIONAL_HDR32_MAGIC,
    IMAGE_NT_OPTIONAL_HDR64_MAGIC, IMAGE_NT_SIGNATURE, IMAGE_NUMBEROF_DIRECTORY_ENTRIES, ImageDataDirectory,
    ImageDosHeader, ImageFileHeader, ImageHeaders, ImageNtHeaders32, ImageNtHeaders64, ImageOptionalHeader32,
    ImageOptionalHeader64, ImageSectionHeader,
};

use crate::PAGE_SIZE;

/// Does `bytes` have `PE\0\0` where its DOS header's `e_lfanew` (a
/// little-endian u32 at 0x3C) says? A file too short for either has not.
/// Native Windows Server 2025 reports 216 for a non-empty file without one
/// and 193 for a file with one (probe run 43392278080, D281).
pub fn has_pe_signature(bytes: &[u8]) -> bool {
    let Ok(nt) = ImageHeaders::<[u8]>::e_lfanew(bytes, 0) else {
        return false;
    };
    ImageHeaders::new(bytes, u64::from(nt)).signature() == Ok(IMAGE_NT_SIGNATURE)
}

/// The header page of a synthesized DLL: a DOS header, `PE\0\0`, a COFF
/// header with no sections, and a PE32+ optional header whose data
/// directories are all empty (no exports). Enough for code that walks a
/// module's headers (`RtlImageNtHeader`) to find a valid image.
pub fn synthetic_header(base: u64, size_of_image: u32) -> Vec<u8> {
    // The NT headers follow the DOS header (e_lfanew 0x40).
    let nt_at = size_of::<ImageDosHeader>();
    let dos = ImageDosHeader { e_magic: IMAGE_DOS_SIGNATURE, e_lfanew: nt_at as u32, ..ImageDosHeader::default() };
    let nt = ImageNtHeaders64 {
        signature: IMAGE_NT_SIGNATURE,
        file_header: ImageFileHeader {
            machine: IMAGE_FILE_MACHINE_AMD64,
            number_of_sections: 0,
            size_of_optional_header: size_of::<ImageOptionalHeader64>() as u16,
            // EXECUTABLE_IMAGE | LARGE_ADDRESS_AWARE | DLL.
            characteristics: 0x2022,
            ..ImageFileHeader::default()
        },
        optional_header: ImageOptionalHeader64 {
            magic: IMAGE_NT_OPTIONAL_HDR64_MAGIC,
            image_base: base,
            section_alignment: PAGE_SIZE,
            file_alignment: 0x200,
            major_operating_system_version: 6,
            major_subsystem_version: 6,
            size_of_image,
            size_of_headers: PAGE_SIZE,
            // Console.
            subsystem: 3,
            // HIGH_ENTROPY_VA | DYNAMIC_BASE | NX_COMPAT.
            dll_characteristics: 0x0160,
            number_of_rva_and_sizes: IMAGE_NUMBEROF_DIRECTORY_ENTRIES as u32,
            ..ImageOptionalHeader64::default()
        },
    };
    let mut b = vec![0u8; PAGE_SIZE as usize];
    put_dos(&mut b, &dos);
    put_nt64(&mut b[nt_at..], &nt);
    b
}

/// [`synthetic_header`] for a 32-bit process (D1172): an i386 COFF header and
/// a PE32 optional header, as empty.
pub fn synthetic_header32(base: u32, size_of_image: u32) -> Vec<u8> {
    let nt_at = size_of::<ImageDosHeader>();
    let dos = ImageDosHeader { e_magic: IMAGE_DOS_SIGNATURE, e_lfanew: nt_at as u32, ..ImageDosHeader::default() };
    let nt = ImageNtHeaders32 {
        signature: IMAGE_NT_SIGNATURE,
        file_header: ImageFileHeader {
            machine: IMAGE_FILE_MACHINE_I386,
            number_of_sections: 0,
            size_of_optional_header: size_of::<ImageOptionalHeader32>() as u16,
            // EXECUTABLE_IMAGE | 32BIT_MACHINE | DLL.
            characteristics: 0x2102,
            ..ImageFileHeader::default()
        },
        optional_header: ImageOptionalHeader32 {
            magic: IMAGE_NT_OPTIONAL_HDR32_MAGIC,
            image_base: base,
            section_alignment: PAGE_SIZE,
            file_alignment: 0x200,
            major_operating_system_version: 6,
            major_subsystem_version: 6,
            size_of_image,
            size_of_headers: PAGE_SIZE,
            // Console.
            subsystem: 3,
            // DYNAMIC_BASE | NX_COMPAT.
            dll_characteristics: 0x0140,
            number_of_rva_and_sizes: IMAGE_NUMBEROF_DIRECTORY_ENTRIES as u32,
            ..ImageOptionalHeader32::default()
        },
    };
    let mut b = vec![0u8; PAGE_SIZE as usize];
    put_dos(&mut b, &dos);
    put_nt32(&mut b[nt_at..], &nt);
    b
}

/// The preferred base every absent DLL image shares (D735,
/// `docs/abi.md`): the first one loaded gets it, the others load
/// elsewhere, having nothing to relocate.
pub const ABSENT_DLL_BASE: u64 = 0x3FF8_F000_0000;

/// The file of an absent DLL (D735): a PE32+ DLL with one read-only
/// `.rdata` section holding `name` (and a NUL), no entry point, no
/// relocation directory and every data directory empty, so it exports and
/// imports nothing. `cargo xtask guest-dlls` writes it into System32 under
/// `name`; `cargo xtask check-guest-binaries` compares the file with it.
pub fn absent_dll_image(name: &str) -> Vec<u8> {
    const FILE_ALIGNMENT: u32 = 0x200;
    // The headers fit in one file-alignment unit; the section follows.
    let raw = FILE_ALIGNMENT;
    let data_len = name.len() as u32 + 1;
    let raw_size = data_len.next_multiple_of(FILE_ALIGNMENT);
    let rva = PAGE_SIZE;
    let size_of_image = rva + data_len.next_multiple_of(PAGE_SIZE);
    let nt_at = size_of::<ImageDosHeader>();
    let dos = ImageDosHeader { e_magic: IMAGE_DOS_SIGNATURE, e_lfanew: nt_at as u32, ..ImageDosHeader::default() };
    let nt = ImageNtHeaders64 {
        signature: IMAGE_NT_SIGNATURE,
        file_header: ImageFileHeader {
            machine: IMAGE_FILE_MACHINE_AMD64,
            number_of_sections: 1,
            size_of_optional_header: size_of::<ImageOptionalHeader64>() as u16,
            // EXECUTABLE_IMAGE | LARGE_ADDRESS_AWARE | DLL.
            characteristics: 0x2022,
            ..ImageFileHeader::default()
        },
        optional_header: ImageOptionalHeader64 {
            magic: IMAGE_NT_OPTIONAL_HDR64_MAGIC,
            size_of_initialized_data: raw_size,
            image_base: ABSENT_DLL_BASE,
            section_alignment: PAGE_SIZE,
            file_alignment: FILE_ALIGNMENT,
            major_operating_system_version: 6,
            major_subsystem_version: 6,
            size_of_image,
            size_of_headers: FILE_ALIGNMENT,
            // Windows GUI, as system DLLs are.
            subsystem: 2,
            // HIGH_ENTROPY_VA | DYNAMIC_BASE | NX_COMPAT.
            dll_characteristics: 0x0160,
            size_of_stack_reserve: 0x4_0000,
            size_of_stack_commit: 0x1000,
            size_of_heap_reserve: 0x10_0000,
            size_of_heap_commit: 0x1000,
            number_of_rva_and_sizes: IMAGE_NUMBEROF_DIRECTORY_ENTRIES as u32,
            ..ImageOptionalHeader64::default()
        },
    };
    let mut name8 = [0u8; 8];
    name8[..6].copy_from_slice(b".rdata");
    let section = ImageSectionHeader {
        name: name8,
        virtual_size: data_len,
        virtual_address: rva,
        size_of_raw_data: raw_size,
        pointer_to_raw_data: raw,
        // INITIALIZED_DATA | MEM_READ.
        characteristics: 0x4000_0040,
        ..ImageSectionHeader::default()
    };
    let mut b = vec![0u8; (raw + raw_size) as usize];
    put_dos(&mut b, &dos);
    put_nt64(&mut b[nt_at..], &nt);
    put_section(&mut b[nt_at + size_of::<ImageNtHeaders64>()..], &section);
    b[raw as usize..raw as usize + name.len()].copy_from_slice(name.as_bytes());
    b
}

/// `put_fields!(out, Struct, value, field, ...)`: each listed field of
/// `value` little-endian at its `offset_of!` in `Struct`, into `out`.
macro_rules! put_fields {
    ($out:expr, $s:ty, $v:expr, $($f:ident),+ $(,)?) => {{
        let out: &mut [u8] = $out;
        let v: &$s = $v;
        $( Plain::write_to(&v.$f, &mut out[offset_of!($s, $f)..]); )+
    }};
}

fn put_dos(out: &mut [u8], h: &ImageDosHeader) {
    put_fields!(
        out,
        ImageDosHeader,
        h,
        e_magic,
        e_cblp,
        e_cp,
        e_crlc,
        e_cparhdr,
        e_minalloc,
        e_maxalloc,
        e_ss,
        e_sp,
        e_csum,
        e_ip,
        e_cs,
        e_lfarlc,
        e_ovno,
        e_res,
        e_oemid,
        e_oeminfo,
        e_res2,
        e_lfanew,
    );
}

fn put_nt64(out: &mut [u8], h: &ImageNtHeaders64) {
    put_fields!(out, ImageNtHeaders64, h, signature);
    put_file(&mut out[offset_of!(ImageNtHeaders64, file_header)..], &h.file_header);
    put_optional64(&mut out[offset_of!(ImageNtHeaders64, optional_header)..], &h.optional_header);
}

fn put_nt32(out: &mut [u8], h: &ImageNtHeaders32) {
    put_fields!(out, ImageNtHeaders32, h, signature);
    put_file(&mut out[offset_of!(ImageNtHeaders32, file_header)..], &h.file_header);
    put_optional32(&mut out[offset_of!(ImageNtHeaders32, optional_header)..], &h.optional_header);
}

fn put_file(out: &mut [u8], h: &ImageFileHeader) {
    put_fields!(
        out,
        ImageFileHeader,
        h,
        machine,
        number_of_sections,
        time_date_stamp,
        pointer_to_symbol_table,
        number_of_symbols,
        size_of_optional_header,
        characteristics,
    );
}

fn put_optional64(out: &mut [u8], h: &ImageOptionalHeader64) {
    put_fields!(
        &mut *out,
        ImageOptionalHeader64,
        h,
        magic,
        major_linker_version,
        minor_linker_version,
        size_of_code,
        size_of_initialized_data,
        size_of_uninitialized_data,
        address_of_entry_point,
        base_of_code,
        image_base,
        section_alignment,
        file_alignment,
        major_operating_system_version,
        minor_operating_system_version,
        major_image_version,
        minor_image_version,
        major_subsystem_version,
        minor_subsystem_version,
        win32_version_value,
        size_of_image,
        size_of_headers,
        check_sum,
        subsystem,
        dll_characteristics,
        size_of_stack_reserve,
        size_of_stack_commit,
        size_of_heap_reserve,
        size_of_heap_commit,
        loader_flags,
        number_of_rva_and_sizes,
    );
    put_directories(&mut out[offset_of!(ImageOptionalHeader64, data_directory)..], &h.data_directory);
}

fn put_optional32(out: &mut [u8], h: &ImageOptionalHeader32) {
    put_fields!(
        &mut *out,
        ImageOptionalHeader32,
        h,
        magic,
        major_linker_version,
        minor_linker_version,
        size_of_code,
        size_of_initialized_data,
        size_of_uninitialized_data,
        address_of_entry_point,
        base_of_code,
        base_of_data,
        image_base,
        section_alignment,
        file_alignment,
        major_operating_system_version,
        minor_operating_system_version,
        major_image_version,
        minor_image_version,
        major_subsystem_version,
        minor_subsystem_version,
        win32_version_value,
        size_of_image,
        size_of_headers,
        check_sum,
        subsystem,
        dll_characteristics,
        size_of_stack_reserve,
        size_of_stack_commit,
        size_of_heap_reserve,
        size_of_heap_commit,
        loader_flags,
        number_of_rva_and_sizes,
    );
    put_directories(&mut out[offset_of!(ImageOptionalHeader32, data_directory)..], &h.data_directory);
}

fn put_directories(out: &mut [u8], directories: &[ImageDataDirectory]) {
    for (d, out) in directories.iter().zip(out.chunks_mut(size_of::<ImageDataDirectory>())) {
        put_fields!(out, ImageDataDirectory, d, virtual_address, size);
    }
}

fn put_section(out: &mut [u8], h: &ImageSectionHeader) {
    put_fields!(
        out,
        ImageSectionHeader,
        h,
        name,
        virtual_size,
        virtual_address,
        size_of_raw_data,
        pointer_to_raw_data,
        pointer_to_relocations,
        pointer_to_linenumbers,
        number_of_relocations,
        number_of_linenumbers,
        characteristics,
    );
}
