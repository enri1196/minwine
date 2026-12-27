use super::*;

/// A PE32+ header block: e_lfanew 0x80, two sections after a 0xF0-byte
/// optional header, and DataDirectory[2] at (0x3000, 0x40).
fn pe32_plus() -> [u8; 0x400] {
    let mut b = [0u8; 0x400];
    let mut put = |at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
    put(0, &IMAGE_DOS_SIGNATURE.to_le_bytes());
    put(0x3C, &0x80u32.to_le_bytes());
    put(0x80, &IMAGE_NT_SIGNATURE.to_le_bytes());
    put(0x84, &IMAGE_FILE_MACHINE_AMD64.to_le_bytes());
    put(0x86, &2u16.to_le_bytes());
    put(0x88, &0x6543_2100u32.to_le_bytes());
    put(0x8C, &0x7000u32.to_le_bytes());
    put(0x90, &9u32.to_le_bytes());
    put(0x94, &0xF0u16.to_le_bytes());
    put(0x98, &IMAGE_NT_OPTIONAL_HDR64_MAGIC.to_le_bytes());
    put(0x98 + 56, &0x5000u32.to_le_bytes());
    put(0x98 + 64, &0xABCDu32.to_le_bytes());
    put(0x98 + 108, &16u32.to_le_bytes());
    put(0x98 + 112 + 16, &0x3000u32.to_le_bytes());
    put(0x98 + 112 + 20, &0x40u32.to_le_bytes());
    let s = 0x98 + 0xF0 + 40;
    put(s + 8, &0x1234u32.to_le_bytes());
    put(s + 12, &0x2000u32.to_le_bytes());
    put(s + 16, &0x200u32.to_le_bytes());
    put(s + 20, &0x600u32.to_le_bytes());
    put(s + 36, &IMAGE_SCN_MEM_EXECUTE.to_le_bytes());
    b
}

#[test]
fn the_view_reads_each_field_at_its_winnt_offset() {
    let b = pe32_plus();
    let r: &[u8] = &b;
    assert_eq!(ImageHeaders::dos_magic(r, 0), Ok(IMAGE_DOS_SIGNATURE));
    assert_eq!(ImageHeaders::e_lfanew(r, 0), Ok(0x80));
    let h = ImageHeaders::new(r, 0x80);
    assert_eq!(h.signature(), Ok(IMAGE_NT_SIGNATURE));
    assert_eq!(h.machine(), Ok(IMAGE_FILE_MACHINE_AMD64));
    assert_eq!(h.number_of_sections(), Ok(2));
    assert_eq!(h.time_date_stamp(), Ok(0x6543_2100));
    assert_eq!((h.pointer_to_symbol_table(), h.number_of_symbols()), (Ok(0x7000), Ok(9)));
    assert_eq!(h.check_sum(), Ok(0xABCD));
    assert_eq!(h.size_of_optional_header(), Ok(0xF0));
    assert_eq!(h.optional_header(), 0x98);
    assert_eq!(h.magic(), Ok(IMAGE_NT_OPTIONAL_HDR64_MAGIC));
    assert_eq!(h.size_of_image(), Ok(0x5000));
    let f = Format::of(h.magic().unwrap()).unwrap();
    assert_eq!(f, Format::Pe32Plus);
    assert_eq!(h.number_of_rva_and_sizes(f), Ok(16));
    assert_eq!(h.data_directory_at(f, IMAGE_DIRECTORY_ENTRY_RESOURCE), 0x98 + 128);
    assert_eq!(
        h.data_directory(f, IMAGE_DIRECTORY_ENTRY_RESOURCE),
        Ok(ImageDataDirectory { virtual_address: 0x3000, size: 0x40 })
    );
    let table = h.section_table(0xF0);
    assert_eq!(table, 0x98 + 0xF0);
    let s = h.section(table, 1);
    assert_eq!(s.addr(), table + 40);
    assert_eq!(s.virtual_size(), Ok(0x1234));
    assert_eq!(s.virtual_address(), Ok(0x2000));
    assert_eq!(s.size_of_raw_data(), Ok(0x200));
    assert_eq!(s.pointer_to_raw_data(), Ok(0x600));
    assert_eq!(s.characteristics(), Ok(IMAGE_SCN_MEM_EXECUTE));
}

#[test]
fn pe32_moves_only_the_directory_fields() {
    assert_eq!(Format::of(0x10B), Some(Format::Pe32));
    assert_eq!(Format::of(0x20B), Some(Format::Pe32Plus));
    assert_eq!(Format::of(0x107), None);
    assert_eq!((Format::Pe32.number_of_rva_and_sizes(), Format::Pe32.data_directory()), (92, 96));
    assert_eq!((Format::Pe32Plus.number_of_rva_and_sizes(), Format::Pe32Plus.data_directory()), (108, 112));
    let b = pe32_plus();
    let h = ImageHeaders::new(&b[..], 0x80);
    assert_eq!(h.data_directory_at(Format::Pe32, 2), 0x98 + 96 + 16);
}

#[test]
fn a_byte_buffer_refuses_reads_past_its_end() {
    let b = [0x4Du8, 0x5A, 0, 0];
    let r: &[u8] = &b;
    assert_eq!(r.read_u16(0), Ok(0x5A4D));
    assert_eq!(r.read_u32(0), Ok(0x5A4D));
    assert_eq!(r.read_u16(3), Err(OutOfBounds));
    assert_eq!(r.read_u32(1), Err(OutOfBounds));
    assert_eq!(r.read_u32(u64::MAX), Err(OutOfBounds));
    assert_eq!(ImageHeaders::e_lfanew(r, 0), Err(OutOfBounds));
    let h = ImageHeaders::new(r, u64::MAX - 8);
    assert_eq!(h.signature(), Err(OutOfBounds));
}

#[test]
fn an_infallible_read_is_its_value() {
    let r: Result<u32, Infallible> = Ok(7);
    assert_eq!(r.infallible(), 7);
}
