use super::builder::*;
use super::*;

#[test]
fn parses_and_maps_a_minimal_image() {
    let bytes = Builder::default().build();
    let img = parse(&bytes).unwrap();
    assert!(!img.is_dll);
    assert_eq!(img.preferred_base, 0x1_4000_0000);
    assert_eq!(img.size_of_image, 0x4000);
    assert_eq!(img.sections.len(), 2);
    assert_eq!(img.sections[0].prot, Prot { read: true, write: false, execute: true });
    assert_eq!(img.sections[1].prot, Prot { read: true, write: true, execute: false });

    let m = map(&bytes, &img);
    assert_eq!(m.len(), 0x4000);
    assert_eq!(&m[..2], b"MZ");
    assert_eq!(&m[0x1000..0x1010], &[0xC3; 0x10]);
    assert_eq!(&m[0x2000..0x2004], b"DATA");
    // The rest of .data (bss part) and gaps are zero.
    assert!(m[0x2004..0x3800].iter().all(|&b| b == 0));
    // .text's raw padding past VirtualSize (zero in this file) is copied
    // (D901); past SizeOfRawData the page is zero.
    assert!(m[0x1010..0x2000].iter().all(|&b| b == 0));
}

#[test]
fn rejects_wrong_machine_and_pe32() {
    let b = Builder { machine: 0x14c, ..Default::default() };
    assert_eq!(parse(&b.build()).unwrap_err(), PeError::UnsupportedMachine(0x14c));
    // 0x1aa64 ARM64
    let b = Builder { machine: 0xaa64, ..Default::default() };
    assert_eq!(parse(&b.build()).unwrap_err(), PeError::UnsupportedMachine(0xaa64));
}

#[test]
fn rejects_section_alignment_below_a_page() {
    for sa in [0, 0x200, 0x800, 0xFFF] {
        let b =
            Builder { section_alignment: sa, file_alignment: 0x200, size_of_image: Some(0x4000), ..Default::default() };
        assert_eq!(parse(&b.build()).unwrap_err(), PeError::SectionAlignmentTooSmall(sa), "{sa:#x}");
    }
    let b = Builder { section_alignment: 0x1800, size_of_image: Some(0x4800), ..Default::default() };
    assert_eq!(parse(&b.build()).unwrap_err(), PeError::BadSectionAlignment(0x1800));
}

#[test]
fn accepts_write_execute_sections() {
    let mut b = Builder::default();
    b.sections[0].chars = SCN_CODE | 0x8000_0000;
    let image = parse(&b.build()).unwrap();
    assert_eq!(image.sections[0].prot, Prot { read: true, write: true, execute: true });
}

#[test]
fn rejects_overlapping_sections() {
    let mut b = Builder::default();
    b.sections[1].rva = 0x1000; // same page as .text
    assert_eq!(parse(&b.build()).unwrap_err(), PeError::SectionOverlap { name: ".data".into() });

    let mut b = Builder::default();
    b.sections[0].vsize = 0x1001; // .text now spills into .data's page
    b.sections[0].data = vec![0xC3; 0x1001];
    assert_eq!(parse(&b.build()).unwrap_err(), PeError::SectionOverlap { name: ".data".into() });

    let mut b = Builder::default();
    b.sections.swap(0, 1); // out of order
    assert_eq!(parse(&b.build()).unwrap_err(), PeError::SectionOverlap { name: ".text".into() });

    let mut b = Builder::default();
    b.sections[0].rva = 0; // overlaps the headers
    b.entry = 0;
    b.size_of_image = Some(0x4000);
    assert_eq!(parse(&b.build()).unwrap_err(), PeError::SectionOverlap { name: ".text".into() });
}

#[test]
fn rejects_sections_outside_the_image() {
    let b = Builder { size_of_image: Some(0x3000), ..Default::default() }; // .data ends at 0x3800
    assert_eq!(parse(&b.build()).unwrap_err(), PeError::SectionOutOfImage { name: ".data".into() });
}

#[test]
fn rejects_unaligned_and_empty_sections() {
    let mut b = Builder::default();
    b.sections[1].rva = 0x2100;
    assert_eq!(parse(&b.build()).unwrap_err(), PeError::BadSectionLayout { name: ".data".into() });

    let mut b = Builder::default();
    b.sections[1].vsize = 0;
    b.sections[1].data.clear();
    b.size_of_image = Some(0x4000);
    assert_eq!(parse(&b.build()).unwrap_err(), PeError::BadSectionLayout { name: ".data".into() });
}

#[test]
fn rejects_size_overflow() {
    // VirtualAddress + VirtualSize wraps.
    let mut b = Builder { size_of_image: Some(0x4000), ..Default::default() };
    b.sections[1].rva = 0xFFFF_F000;
    b.sections[1].vsize = 0x2000;
    assert!(matches!(parse(&b.build()), Err(PeError::SizeOverflow { what }) if what.contains("VirtualSize")));

    // PointerToRawData + SizeOfRawData wraps.
    let mut bytes = Builder::default().build();
    put32(&mut bytes, SECTION_TABLE + 40 + 20, 0xFFFF_FF00);
    assert!(matches!(parse(&bytes), Err(PeError::SizeOverflow { what }) if what.contains("SizeOfRawData")));

    // A data directory's RVA + Size wraps.
    let mut b = Builder::default();
    b.dirs[1] = (0xFFFF_FF00, 0x200);
    assert_eq!(parse(&b.build()).unwrap_err(), PeError::SizeOverflow { what: "data directory 1".into() });
}

#[test]
fn rejects_raw_data_outside_the_file() {
    let bytes = Builder::default().build();
    let truncated = &bytes[..bytes.len() - 0x200];
    assert!(matches!(parse(truncated), Err(PeError::SectionDataOutOfFile { .. })));
}

#[test]
fn rejects_entry_outside_the_image() {
    // D970: an entry in a non-executable section (or the headers) loads;
    // calling it faults in the program, as on Windows.
    for entry in [0x2000, 0x3FFF, 0x10] {
        assert_eq!(parse(&Builder { entry, ..Default::default() }.build()).unwrap().entry_rva, entry);
    }
    let b = Builder { entry: 0x4000, ..Default::default() };
    assert_eq!(parse(&b.build()).unwrap_err(), PeError::BadEntryPoint(0x4000));
    // A DLL may have no entry point.
    let b = Builder { entry: 0, dll: true, ..Default::default() };
    assert!(parse(&b.build()).unwrap().is_dll);
}

#[test]
fn rejects_data_directories_outside_the_image() {
    let mut b = Builder::default();
    b.dirs[1] = (0x3f00, 0x200);
    assert_eq!(parse(&b.build()).unwrap_err(), PeError::BadDataDirectory { index: 1 });
}

#[test]
fn rejects_garbage_without_panicking() {
    for len in [0, 1, 2, 0x40, 0x100, 0x400] {
        let mut v = vec![0u8; len];
        if len >= 2 {
            v[..2].copy_from_slice(b"MZ");
        }
        assert!(parse(&v).is_err());
    }
    // Every single-byte truncation of a valid image fails cleanly or parses.
    let bytes = Builder::default().build();
    for cut in 0..bytes.len() {
        let _ = parse(&bytes[..cut]);
    }
}

/// Golden test against a real image produced by lld-link (see
/// `tests/fixtures/README.md` for how it was built).
#[test]
fn golden_lld_fixture() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures");
    let bytes = std::fs::read(format!("{dir}/min.exe")).unwrap();
    let expected = std::fs::read_to_string(format!("{dir}/min.exe.golden")).unwrap();
    let img = parse(&bytes).unwrap();
    assert_eq!(describe(&img), expected);
    let m = map(&bytes, &img);
    for s in &img.sections {
        let n = s.raw_size.min(s.virtual_size) as usize;
        assert_eq!(
            &m[s.rva as usize..s.rva as usize + n],
            &bytes[s.raw_offset as usize..s.raw_offset as usize + n],
            "section {}",
            s.name
        );
    }
}

#[test]
fn read_only_section_protection() {
    let mut b = Builder::default();
    b.sections.push(Sec { name: ".rdata", rva: 0x4000, vsize: 0x20, data: vec![1; 0x20], chars: SCN_RDATA });
    let img = parse(&b.build()).unwrap();
    assert_eq!(img.sections[2].prot, Prot { read: true, write: false, execute: false });
}

// ---------------------------------------------------------------- directories
//
// The tests below lay a directory into the mapped default image (.data is
// RW at 0x2000..0x3800, .text is RX at 0x1000..0x1010) and point the
// parsed `Image` at it.

fn mapped() -> (Image, Vec<u8>) {
    let bytes = Builder::default().build();
    let img = parse(&bytes).unwrap();
    let m = map(&bytes, &img);
    (img, m)
}

fn put_str(m: &mut [u8], at: usize, s: &str) {
    m[at..at + s.len()].copy_from_slice(s.as_bytes());
    m[at + s.len()] = 0;
}

/// A relocation block: page RVA, then (type, offset) entries.
fn reloc_block(m: &mut [u8], at: usize, page: u32, entries: &[(u16, u16)]) -> u32 {
    let size = 8 + 2 * entries.len() as u32;
    put32(m, at, page);
    put32(m, at + 4, size);
    for (i, (kind, off)) in entries.iter().enumerate() {
        put16(m, at + 8 + 2 * i, kind << 12 | off);
    }
    size
}

#[test]
fn relocates_dir64_and_skips_absolute() {
    let (mut img, mut m) = mapped();
    put64(&mut m, 0x2010, 0x1_4000_1000);
    put64(&mut m, 0x2018, 0x1_4000_2004);
    put64(&mut m, 0x2000, 0x1111); // only an ABSOLUTE entry points here
    let size = reloc_block(&mut m, 0x2800, 0x2000, &[(10, 0x10), (10, 0x18), (0, 0)]);
    img.dirs.base_reloc = Some(Dir { rva: 0x2800, size });
    assert_eq!(reloc_sites(&m, &img).unwrap(), vec![0x2010, 0x2018]);

    let mut up = m.clone();
    relocate(&mut up, &img, 0x7FF0_0000_0000).unwrap();
    let delta = 0x7FF0_0000_0000u64.wrapping_sub(0x1_4000_0000);
    assert_eq!(&up[0x2010..0x2018], &(0x1_4000_1000u64.wrapping_add(delta)).to_le_bytes());
    assert_eq!(&up[0x2018..0x2020], &(0x1_4000_2004u64.wrapping_add(delta)).to_le_bytes());
    assert_eq!(&up[0x2000..0x2008], &0x1111u64.to_le_bytes());

    // A lower base (negative delta) wraps back to the same addresses.
    let mut down = m.clone();
    relocate(&mut down, &img, 0x1_0000).unwrap();
    assert_eq!(&down[0x2010..0x2018], &0x1_1000u64.to_le_bytes());

    // The preferred base needs no work.
    let mut same = m.clone();
    relocate(&mut same, &img, img.preferred_base).unwrap();
    assert_eq!(same, m);
}

#[test]
fn rejects_unsupported_relocation_types_without_writing() {
    let (mut img, mut m) = mapped();
    put64(&mut m, 0x2010, 0x1_4000_1000);
    // HIGHLOW (3) after a valid DIR64: nothing may be written.
    let size = reloc_block(&mut m, 0x2800, 0x2000, &[(10, 0x10), (3, 0x20)]);
    img.dirs.base_reloc = Some(Dir { rva: 0x2800, size });
    let before = m.clone();
    assert_eq!(
        relocate(&mut m, &img, 0x2_0000_0000).unwrap_err(),
        PeError::UnsupportedRelocType { kind: 3, rva: 0x2020 }
    );
    assert_eq!(m, before);
    for kind in [1, 2, 4, 5, 9, 11, 15] {
        reloc_block(&mut m, 0x2800, 0x2000, &[(kind, 0x30), (0, 0)]);
        assert!(matches!(reloc_sites(&m, &img), Err(PeError::UnsupportedRelocType { .. })), "type {kind}");
    }
}

#[test]
fn rejects_relocation_sites_outside_the_image() {
    let (mut img, mut m) = mapped();
    // 0x3FFC + 8 > SizeOfImage (0x4000).
    let size = reloc_block(&mut m, 0x2800, 0x3000, &[(10, 0xFFC), (0, 0)]);
    img.dirs.base_reloc = Some(Dir { rva: 0x2800, size });
    assert_eq!(reloc_sites(&m, &img).unwrap_err(), PeError::RelocOutOfImage { rva: 0x3FFC });
    // A page RVA so large that page + offset wraps.
    reloc_block(&mut m, 0x2800, 0xFFFF_F000, &[(10, 0xFFF), (0, 0)]);
    assert!(matches!(reloc_sites(&m, &img), Err(PeError::RelocOutOfImage { .. })));
}

#[test]
fn rejects_malformed_relocation_blocks() {
    let (mut img, mut m) = mapped();
    for (size_field, dir_size) in [(4, 12), (0, 12), (13, 16), (24, 12)] {
        put32(&mut m, 0x2800, 0x2000);
        put32(&mut m, 0x2804, size_field);
        img.dirs.base_reloc = Some(Dir { rva: 0x2800, size: dir_size });
        assert_eq!(reloc_sites(&m, &img).unwrap_err(), PeError::BadRelocBlock { rva: 0x2800 }, "{size_field}");
    }
    // A directory with a trailing partial header.
    let size = reloc_block(&mut m, 0x2800, 0x2000, &[(10, 0), (0, 0)]);
    img.dirs.base_reloc = Some(Dir { rva: 0x2800, size: size + 4 });
    assert_eq!(reloc_sites(&m, &img).unwrap_err(), PeError::BadRelocBlock { rva: 0x2800 + size });
}

#[test]
fn relocation_needs_an_aligned_base_and_relocations() {
    let (img, mut m) = mapped();
    assert_eq!(relocate(&mut m, &img, 0x1_4000_1000).unwrap_err(), PeError::BadImageBase(0x1_4000_1000));
    // The image would wrap the address space.
    let top = u64::MAX - 0xFFFF;
    let big = Builder { size_of_image: Some(0x2_0000), ..Default::default() }.build();
    let big_img = parse(&big).unwrap();
    assert_eq!(relocate(&mut map(&big, &big_img), &big_img, top).unwrap_err(), PeError::BadImageBase(top));
    // No relocation directory and not stripped: nothing to fix up.
    relocate(&mut m, &img, 0x2_0000_0000).unwrap();

    let b = Builder { characteristics: 0x0023, ..Default::default() }; // + RELOCS_STRIPPED
    let bytes = b.build();
    let img = parse(&bytes).unwrap();
    assert!(img.relocs_stripped);
    let mut m = map(&bytes, &img);
    relocate(&mut m, &img, img.preferred_base).unwrap();
    assert_eq!(relocate(&mut m, &img, 0x2_0000_0000).unwrap_err(), PeError::RelocsStripped);
}

/// An export directory at 0x2100 (size 0x200) with base 10:
/// 10 `Alpha` -> 0x1000, 11 unused, 12 (no name) -> 0x1008,
/// 13 `Fwd` -> `other.Target`, 14 `FwdOrd` -> `other.#7`, 15 `Data` -> 0x2000.
fn export_image() -> (Image, Vec<u8>) {
    let (mut img, mut m) = mapped();
    let d = 0x2100;
    put32(&mut m, d + 12, 0x2280); // Name
    put32(&mut m, d + 16, 10); // Base
    put32(&mut m, d + 20, 6); // NumberOfFunctions
    put32(&mut m, d + 24, 4); // NumberOfNames
    put32(&mut m, d + 28, 0x2140); // AddressOfFunctions
    put32(&mut m, d + 32, 0x2160); // AddressOfNames
    put32(&mut m, d + 36, 0x2180); // AddressOfNameOrdinals
    for (i, rva) in [0x1000, 0, 0x1008, 0x2200, 0x2220, 0x2000].iter().enumerate() {
        put32(&mut m, 0x2140 + 4 * i, *rva);
    }
    // Names in ascending order, as the format requires.
    for (i, (name_rva, index)) in [(0x2240, 0u16), (0x2250, 5), (0x2260, 3), (0x2270, 4)].iter().enumerate() {
        put32(&mut m, 0x2160 + 4 * i, *name_rva);
        put16(&mut m, 0x2180 + 2 * i, *index);
    }
    put_str(&mut m, 0x2200, "other.Target");
    put_str(&mut m, 0x2220, "other.#7");
    put_str(&mut m, 0x2240, "Alpha");
    put_str(&mut m, 0x2250, "Data");
    put_str(&mut m, 0x2260, "Fwd");
    put_str(&mut m, 0x2270, "FwdOrd");
    put_str(&mut m, 0x2280, "test.dll");
    img.dirs.export = Some(Dir { rva: d as u32, size: 0x200 });
    (img, m)
}

#[test]
fn parses_exports_by_name_ordinal_and_forwarder() {
    let (img, m) = export_image();
    let e = exports(&m, &img).unwrap().unwrap();
    assert_eq!(e.dll_name, "test.dll");
    assert_eq!(e.ordinal_base, 10);
    assert_eq!(e.by_name("Alpha"), Some(ExportTarget::Rva(0x1000)));
    assert_eq!(e.by_ordinal(10), Some(ExportTarget::Rva(0x1000)));
    assert_eq!(e.by_ordinal(11), None, "unused slot");
    assert_eq!(e.by_ordinal(12), Some(ExportTarget::Rva(0x1008)), "ordinal-only export");
    assert_eq!(e.by_name("Data"), Some(ExportTarget::Rva(0x2000)));
    let fwd = |dll: &str, symbol| Some(ExportTarget::Forward(Forwarder { dll: dll.into(), symbol }));
    assert_eq!(e.by_name("Fwd"), fwd("other", Symbol::Name("Target".into())));
    assert_eq!(e.by_name("FwdOrd"), fwd("other", Symbol::Ordinal(7)));
    assert_eq!(e.by_ordinal(9), None);
    assert_eq!(e.by_ordinal(16), None);
    assert_eq!(e.names().len(), 4);
}

/// The strings are found wherever they are (D1069): in the directory, past
/// its end, and across it.
#[test]
fn export_strings_need_not_lie_in_the_directory() {
    let (mut img, m) = export_image();
    let read = |img: &Image, m: &Vec<u8>| {
        let e = exports(m, img).unwrap().unwrap();
        let names: Vec<_> = e.names().map(|(n, i)| (n.to_string(), i)).collect();
        (names, e.targets().collect::<Vec<_>>())
    };
    let whole = read(&img, &m);
    assert_eq!(whole.0.len(), 4);
    // To 0x2230, 0x2242 (in `Alpha`), 0x2245 (at its NUL) and 0x2250.
    for size in [0x130, 0x142, 0x145, 0x150] {
        img.dirs.export = Some(Dir { rva: 0x2100, size });
        assert_eq!(read(&img, &m), whole, "{size:#x}");
    }
    // One that ends past the image.
    img.dirs.export = Some(Dir { rva: 0x2100, size: u32::MAX });
    assert_eq!(read(&img, &m).0, whole.0);
}

#[test]
fn rejects_malformed_export_directories() {
    let bad = |f: &dyn Fn(&mut Image, &mut Vec<u8>)| {
        let (mut img, mut m) = export_image();
        f(&mut img, &mut m);
        exports(&m, &img).unwrap_err()
    };
    let reason = |e| match e {
        PeError::BadExportDirectory { reason } => reason,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        reason(bad(&|i, _| i.dirs.export = Some(Dir { rva: 0x2100, size: 39 }))),
        "smaller than IMAGE_EXPORT_DIRECTORY"
    );
    assert_eq!(reason(bad(&|_, m| put32(m, 0x2100 + 20, 0x1_0001))), "too many entries");
    assert_eq!(reason(bad(&|_, m| put32(m, 0x2100 + 16, 0xFFFF))), "ordinals above 65535");
    assert_eq!(reason(bad(&|_, m| put32(m, 0x2100 + 16, 0x1_0000))), "ordinal base above 65535");
    assert_eq!(reason(bad(&|_, m| put32(m, 0x2100 + 28, 0x3FF0))), "table outside the image");
    assert_eq!(reason(bad(&|_, m| put32(m, 0x2100 + 36, 0x3FFF))), "table outside the image");
    assert_eq!(reason(bad(&|_, m| put16(m, 0x2180, 6))), "name ordinal outside the address table");
    assert_eq!(bad(&|_, m| put32(m, 0x2140, 0x4000)), PeError::ExportOutOfImage { ordinal: 10 });
    assert_eq!(bad(&|_, m| put_str(m, 0x2200, "noDot")), PeError::BadForwarder { ordinal: 13 });
    assert_eq!(bad(&|_, m| put_str(m, 0x2220, "other.#99999")), PeError::BadForwarder { ordinal: 14 });
    assert_eq!(bad(&|_, m| m[0x2201] = 0x80), PeError::BadName { rva: 0x2200 }, "a forwarder string");
}

/// D969: the loader leaves the name table alone, as Windows' does. A name
/// that is no name is left out (its export stays reachable by ordinal) and
/// a repeated name keeps its first entry; neither refuses the image.
#[test]
fn export_names_that_are_no_names_are_left_out() {
    let names = |f: &dyn Fn(&mut Vec<u8>)| {
        let (img, mut m) = export_image();
        f(&mut m);
        let e = exports(&m, &img).unwrap().unwrap();
        assert_eq!(e.by_ordinal(10), Some(ExportTarget::Rva(0x1000)), "Alpha's export, by ordinal");
        e.names().map(|(n, i)| (n.to_string(), i)).collect::<Vec<_>>()
    };
    let rest = || vec![("Data".to_string(), 5), ("Fwd".to_string(), 3), ("FwdOrd".to_string(), 4)];
    assert_eq!(names(&|m| m[0x2240] = 0), rest(), "zeroed, as PsPcSdkAppMgr.exe's packer leaves 13 of its names");
    assert_eq!(names(&|m| m[0x2241] = 0x80), rest(), "not printable");
    assert_eq!(names(&|m| put32(m, 0x2160, 0x3FFE)), rest(), "unterminated at the end of the image");
    let long = |m: &mut Vec<u8>| {
        put32(m, 0x2160, 0x2290);
        m[0x2290..0x2290 + MAX_NAME_LEN + 1].fill(b'a');
    };
    assert_eq!(names(&long), rest(), "too long");
    // `Data` again for index 3: the first entry, index 5, stays.
    let dup = names(&|m| put32(m, 0x2168, 0x2250));
    assert_eq!(dup, vec![("Alpha".to_string(), 0), ("Data".to_string(), 5), ("FwdOrd".to_string(), 4)]);
    // Out of order (D1065): still found, and the first `Data` still stays.
    let swap = names(&|m| {
        put32(m, 0x2160, 0x2270);
        put32(m, 0x216C, 0x2240);
    });
    let (alpha, data, fwd, fwd_ord) = ("Alpha", "Data", "Fwd", "FwdOrd");
    assert_eq!(swap, [(alpha, 4), (data, 5), (fwd, 3), (fwd_ord, 0)].map(|(n, i)| (n.to_string(), i)));
    let dup = names(&|m| {
        put32(m, 0x2160, 0x2270);
        put32(m, 0x216C, 0x2250);
    });
    assert_eq!(dup, [(data, 5), (fwd, 3), (fwd_ord, 0)].map(|(n, i)| (n.to_string(), i)));
    // The directory's own Name is not the loader's business either.
    let (img, mut m) = export_image();
    m[0x2280] = 0;
    assert_eq!(exports(&m, &img).unwrap().unwrap().dll_name, "");
}

/// An import directory at 0x2400: `one.dll` imports `Foo` (hint/name at
/// 0x2500) and ordinal 7 through an INT at 0x2440 and IAT at 0x2460;
/// `TWO.DLL` has no INT, so its IAT at 0x2480 is read for `Bar`.
fn import_image() -> (Image, Vec<u8>) {
    let (mut img, mut m) = mapped();
    let d = 0x2400;
    put32(&mut m, d, 0x2440);
    put32(&mut m, d + 12, 0x2520);
    put32(&mut m, d + 16, 0x2460);
    put32(&mut m, d + 20 + 12, 0x2530);
    put32(&mut m, d + 20 + 16, 0x2480);
    // Third descriptor all zero: end of list.
    for (table, entries) in [(0x2440, [0x2500, 1 << 63 | 7]), (0x2460, [0x2500, 1 << 63 | 7])] {
        put64(&mut m, table, entries[0]);
        put64(&mut m, table + 8, entries[1]);
    }
    put64(&mut m, 0x2480, 0x2510);
    put16(&mut m, 0x2500, 0x1234);
    put_str(&mut m, 0x2502, "Foo");
    put_str(&mut m, 0x2512, "Bar");
    put_str(&mut m, 0x2520, "one.dll");
    put_str(&mut m, 0x2530, "TWO.DLL");
    img.dirs.import = Some(Dir { rva: d as u32, size: 60 });
    (img, m)
}

#[test]
fn parses_imports_by_name_and_ordinal() {
    let (img, m) = import_image();
    let v = imports(&m, &img).unwrap();
    assert_eq!(
        v,
        vec![
            ImportDll {
                dll: "one.dll".into(),
                entries: vec![
                    Import { slot_rva: 0x2460, symbol: Symbol::Name("Foo".into()), hint: 0x1234 },
                    Import { slot_rva: 0x2468, symbol: Symbol::Ordinal(7), hint: 0 },
                ],
            },
            ImportDll {
                dll: "TWO.DLL".into(),
                entries: vec![Import { slot_rva: 0x2480, symbol: Symbol::Name("Bar".into()), hint: 0 }],
            },
        ]
    );
    let mut m = m;
    write_iat_slot(&mut m, 0x2460, 0xDEAD_BEEF).unwrap();
    assert_eq!(&m[0x2460..0x2468], &0xDEAD_BEEFu64.to_le_bytes());
    assert!(write_iat_slot(&mut m, 0x3FF9, 1).is_err());
}

#[test]
fn rejects_malformed_import_directories() {
    let bad = |f: &dyn Fn(&mut Image, &mut Vec<u8>)| {
        let (mut img, mut m) = import_image();
        f(&mut img, &mut m);
        imports(&m, &img).unwrap_err()
    };
    let reason = |e| match e {
        PeError::BadImportDirectory { reason } => reason,
        other => panic!("{other:?}"),
    };
    assert_eq!(reason(bad(&|_, m| put64(m, 0x2448, 1 << 63 | 1 << 20))), "reserved bits set in an ordinal thunk");
    assert_eq!(reason(bad(&|_, m| put64(m, 0x2440, 0x8000_2500))), "reserved bits set in a name thunk");
    assert_eq!(reason(bad(&|_, m| put64(m, 0x2440, 1 << 40))), "reserved bits set in a name thunk");
    assert_eq!(reason(bad(&|_, m| put32(m, 0x2400 + 16, 0x3FF8))), "IAT slot outside the image");
    assert_eq!(reason(bad(&|_, m| put32(m, 0x2400, 0x3FFC))), "thunk table outside the image");
    assert_eq!(
        reason(bad(&|i, _| i.dirs.import = Some(Dir { rva: 0x3FF0, size: 0x10 }))),
        "descriptor outside the image"
    );
    // No terminating descriptor before the end of the image.
    let (mut img, mut m) = import_image();
    for d in (0x3000..0x4000).step_by(20).take_while(|d| d + 20 <= 0x4000) {
        put32(&mut m, d + 12, 0x2530);
        put32(&mut m, d + 16, 0x2480);
    }
    img.dirs.import = Some(Dir { rva: 0x3000, size: 20 });
    assert_eq!(reason(imports(&m, &img).unwrap_err()), "descriptor outside the image");
    assert_eq!(bad(&|_, m| put32(m, 0x2400 + 12, 0x3FFF)), PeError::BadName { rva: 0x3FFF });
    assert_eq!(bad(&|_, m| m[0x2502] = b' '), PeError::BadName { rva: 0x2502 });
}

/// A TLS directory at 0x2600: template 0x2700..0x2710, index at 0x2720,
/// callbacks at 0x2730 -> [.text+0, .text+8].
fn tls_image() -> (Image, Vec<u8>) {
    let (mut img, mut m) = mapped();
    let base = img.preferred_base;
    put64(&mut m, 0x2600, base + 0x2700);
    put64(&mut m, 0x2608, base + 0x2710);
    put64(&mut m, 0x2610, base + 0x2720);
    put64(&mut m, 0x2618, base + 0x2730);
    put32(&mut m, 0x2620, 0x20);
    put32(&mut m, 0x2624, 0x0030_0000);
    put64(&mut m, 0x2730, base + 0x1000);
    put64(&mut m, 0x2738, base + 0x1008);
    img.dirs.tls = Some(Dir { rva: 0x2600, size: 40 });
    (img, m)
}

#[test]
fn parses_the_tls_directory() {
    let (img, m) = tls_image();
    let t = tls(&m, &img, img.preferred_base).unwrap().unwrap();
    assert_eq!(
        t,
        Tls {
            template_rva: 0x2700,
            template_size: 0x10,
            zero_fill: 0x20,
            index_rva: 0x2720,
            callbacks_rva: Some(0x2730),
            characteristics: 0x0030_0000,
        }
    );
    // After relocation the same directory reads the same through the new base.
    let mut img2 = img.clone();
    let mut m2 = m.clone();
    let mut sites = Vec::new();
    for rva in [0x2600u16, 0x2608, 0x2610, 0x2618, 0x2730, 0x2738] {
        sites.push((10u16, rva - 0x2000));
    }
    let size = reloc_block(&mut m2, 0x2800, 0x2000, &sites);
    img2.dirs.base_reloc = Some(Dir { rva: 0x2800, size });
    relocate(&mut m2, &img2, 0x5_0000_0000).unwrap();
    assert_eq!(tls(&m2, &img2, 0x5_0000_0000).unwrap().unwrap(), t);

    // No callbacks and an empty template are fine.
    let (img, mut m) = tls_image();
    put64(&mut m, 0x2618, 0);
    put64(&mut m, 0x2600, 0);
    put64(&mut m, 0x2608, 0);
    let t = tls(&m, &img, img.preferred_base).unwrap().unwrap();
    assert_eq!((t.template_size, t.callbacks_rva), (0, None));

    // The array's entries are the loader's to read when it calls them
    // (D968): one in the IAT, still an import-by-ordinal thunk here, or
    // one outside every executable section, or past the image, is no error.
    for entry in [0x8000_0000_0000_0001, img.preferred_base + 0x2000, img.preferred_base + 0x9000] {
        let (img, mut m) = tls_image();
        put64(&mut m, 0x2730, entry);
        assert_eq!(tls(&m, &img, img.preferred_base).unwrap().unwrap().callbacks_rva, Some(0x2730));
    }
}

#[test]
fn rejects_malformed_tls_directories() {
    let bad = |f: &dyn Fn(&mut Image, &mut Vec<u8>)| {
        let (mut img, mut m) = tls_image();
        f(&mut img, &mut m);
        match tls(&m, &img, img.preferred_base).unwrap_err() {
            PeError::BadTlsDirectory { reason } => reason,
            other => panic!("{other:?}"),
        }
    };
    let base = 0x1_4000_0000u64;
    assert_eq!(bad(&|i, _| i.dirs.tls = Some(Dir { rva: 0x2600, size: 16 })), "smaller than IMAGE_TLS_DIRECTORY64");
    assert_eq!(bad(&|_, m| put64(m, 0x2608, base + 0x26FF)), "template ends before it starts");
    assert_eq!(bad(&|_, m| put64(m, 0x2608, base + 0x4001)), "template outside the image");
    assert_eq!(bad(&|_, m| put64(m, 0x2600, base - 0x1000)), "template outside the image");
    assert_eq!(bad(&|_, m| put64(m, 0x2610, base + 0x3FFD)), "index slot outside the image");
    assert_eq!(bad(&|_, m| put64(m, 0x2610, 0)), "index slot outside the image");
    assert_eq!(bad(&|_, m| put64(m, 0x2618, base + 0x3FFC)), "callback array outside the image");
    assert_eq!(bad(&|_, m| put64(m, 0x2618, base - 8)), "callback array outside the image");
}

/// Found by the fuzzer: a section with no raw data may carry any
/// `PointerToRawData`; `map` must not slice the file at it.
#[test]
fn maps_sections_without_raw_data_regardless_of_their_pointer() {
    let mut bytes = Builder::default().build();
    put32(&mut bytes, SECTION_TABLE + 40 + 16, 0); // .data SizeOfRawData
    put32(&mut bytes, SECTION_TABLE + 40 + 20, 0xCCCC_CC00); // PointerToRawData
    let img = parse(&bytes).unwrap();
    let m = map(&bytes, &img);
    assert!(m[0x2000..0x3800].iter().all(|&b| b == 0));
}

// ------------------------------------------------- raw bytes past VirtualSize (D901)

/// A's file byte at section offset `k`, never zero (as the probe's).
fn a_byte(k: usize) -> u8 {
    ((k * 13 + 0x5b) & 0xff) as u8 | 1
}

/// The probe's shape (tests/guest-progs/m11_section_tail_probe.c): a DLL
/// with section A at 0x1000 (`vs` / `raw`, filled with [`a_byte`]) and
/// section B (0x200 bytes of 0xEE) at `b_rva`. Returns the file, its map
/// and its image-section layout.
fn section_tail(vs: u32, raw: usize, chars: u32, b_rva: u32) -> (Vec<u8>, Vec<u8>) {
    let b = Builder {
        dll: true,
        entry: 0,
        sections: vec![
            Sec { name: "A", rva: 0x1000, vsize: vs, data: (0..raw).map(a_byte).collect(), chars },
            Sec { name: "B", rva: b_rva, vsize: 0x200, data: vec![0xEE; 0x200], chars: SCN_RDATA },
        ],
        ..Default::default()
    };
    let bytes = b.build();
    let img = parse(&bytes).unwrap();
    let m = map(&bytes, &img);
    assert_eq!(section_image(&bytes, false).unwrap().layout, layout(&img, bytes.len()));
    let b_at = b_rva as usize;
    assert!(m[b_at..b_at + 0x200].iter().all(|&x| x == 0xEE), "B keeps its own bytes");
    (bytes, m)
}

fn holds_a(m: &[u8], len: usize) -> bool {
    m[0x1000..0x1000 + len].iter().enumerate().all(|(k, &x)| x == a_byte(k))
}

#[test]
fn raw_bytes_past_virtual_size_are_mapped_to_the_page_end() {
    // in-page: VirtualSize 0x100, SizeOfRawData 0x400.
    let (_, m) = section_tail(0x100, 0x400, SCN_RDATA, 0x2000);
    assert!(holds_a(&m, 0x400));
    assert!(m[0x1400..0x2000].iter().all(|&x| x == 0));
    // next-page: 0x1100 / 0x1400, the tail on A's second page.
    let (_, m) = section_tail(0x1100, 0x1400, SCN_RDATA, 0x3000);
    assert!(holds_a(&m, 0x1400));
    assert!(m[0x2400..0x3000].iter().all(|&x| x == 0));
    // game: Clair Obscur's .text, 0x112e0 / 0x11400, code.
    let (_, m) = section_tail(0x112e0, 0x11400, SCN_CODE, 0x13000);
    assert!(holds_a(&m, 0x11400));
    assert!(m[0x12400..0x13000].iter().all(|&x| x == 0));
    // vs-zero: VirtualSize 0 stands for the raw size, all of it mapped.
    let (_, m) = section_tail(0, 0x400, SCN_RDATA, 0x2000);
    assert!(holds_a(&m, 0x400));
    assert!(m[0x1400..0x2000].iter().all(|&x| x == 0));
}

#[test]
fn raw_bytes_stop_at_the_rounded_virtual_size() {
    // into-next: 0x100 / 0x1400 with B at 0x2000; A's copy ends at 0x2000
    // and the page at 0x2000 is B's (section_tail checks B).
    let (bytes, m) = section_tail(0x100, 0x1400, SCN_RDATA, 0x2000);
    assert!(holds_a(&m, 0x1000));
    let img = parse(&bytes).unwrap();
    assert_eq!(layout(&img, bytes.len())[1].2, 0x1000);
    assert_eq!(file_offset(&img, 0x1FFF), Some(layout(&img, bytes.len())[1].1 + 0xFFF));
    // past-page: the same with B at 0x3000. Windows refuses this image
    // (run 49801712176); minwine loads it (D901) and maps one page of A.
    let (_, m) = section_tail(0x100, 0x1400, SCN_RDATA, 0x3000);
    assert!(holds_a(&m, 0x1000));
    assert!(m[0x2000..0x3000].iter().all(|&x| x == 0));
}

#[test]
fn raw_bytes_never_run_past_the_image() {
    // A VirtualSize rounded up past SizeOfImage: the copy ends at the image.
    let b = Builder {
        dll: true,
        entry: 0,
        size_of_image: Some(0x1100),
        sections: vec![Sec {
            name: "A",
            rva: 0x1000,
            vsize: 0x100,
            data: (0..0x400).map(a_byte).collect(),
            chars: SCN_RDATA,
        }],
        ..Default::default()
    };
    let bytes = b.build();
    let img = parse(&bytes).unwrap();
    assert_eq!(layout(&img, bytes.len())[1].2, 0x100);
    let m = map(&bytes, &img);
    assert_eq!(m.len(), 0x1100);
    assert!(holds_a(&m, 0x100));
    // A SectionAlignment above the page rounds VirtualSize to it (inferred).
    let b = Builder {
        dll: true,
        entry: 0,
        section_alignment: 0x2000,
        sections: vec![Sec {
            name: "A",
            rva: 0x2000,
            vsize: 0x100,
            data: (0..0x2400).map(a_byte).collect(),
            chars: SCN_RDATA,
        }],
        ..Default::default()
    };
    let bytes = b.build();
    let img = parse(&bytes).unwrap();
    assert_eq!(layout(&img, bytes.len())[1], (0x2000, 0x400, 0x2000));
}

// ------------------------------------------------------------ image sections (D445)

#[test]
fn image_files_accept_the_machines_windows_knows() {
    let x64 = parse_image_file(&Builder::default().build()).unwrap();
    assert_eq!((x64.machine, x64.pe32plus), (MACHINE_AMD64, true));
    let arm64 = parse_image_file(&Builder { machine: MACHINE_ARM64, ..Default::default() }.build()).unwrap();
    assert_eq!(arm64.machine, MACHINE_ARM64);
    for machine in [MACHINE_I386, MACHINE_ARMNT] {
        let b = Builder { machine, magic: 0x10b, pe32: true, image_base: 0x1000_0000, ..Default::default() };
        let img = parse_image_file(&b.build()).unwrap();
        assert_eq!((img.machine, img.pe32plus, img.preferred_base), (machine, false, 0x1000_0000));
        assert_eq!(img.stack_reserve, 0x10_0000);
        // The loader still refuses them.
        assert_eq!(parse(&b.build()).unwrap_err(), PeError::UnsupportedMachine(machine));
    }
    // The magic must match the machine's width.
    let b = Builder { machine: MACHINE_I386, ..Default::default() };
    assert_eq!(
        parse_image_file(&b.build()).unwrap_err(),
        ImageFileError::Bad(PeError::BadMagic { machine: MACHINE_I386, magic: 0x20b })
    );
    let b = Builder { machine: 0x0200, ..Default::default() }; // IA64
    assert_eq!(parse_image_file(&b.build()).unwrap_err(), ImageFileError::Bad(PeError::UnsupportedMachine(0x200)));
}

#[test]
fn image_files_without_a_pe_signature_are_not_pe() {
    assert_eq!(parse_image_file(&[]).unwrap_err(), ImageFileError::Empty);
    assert_eq!(parse_image_file(b"hello world").unwrap_err(), ImageFileError::NotPe);
    let mut bytes = Builder::default().build();
    bytes[0] = b'X';
    assert_eq!(parse_image_file(&bytes).unwrap_err(), ImageFileError::NotPe);
    let mut bytes = Builder::default().build();
    put32(&mut bytes, 0x3C, 0x7FFF_FFF0);
    assert_eq!(parse_image_file(&bytes).unwrap_err(), ImageFileError::NotPe);
    let mut bytes = Builder::default().build();
    bytes[0x40..0x42].copy_from_slice(b"NE");
    assert_eq!(parse_image_file(&bytes).unwrap_err(), ImageFileError::NotPe);
    // A signature with broken headers is a bad image, not a non-image.
    let b = Builder { size_of_image: Some(0x3000), ..Default::default() };
    assert!(matches!(parse_image_file(&b.build()), Err(ImageFileError::Bad(PeError::SectionOutOfImage { .. }))));
}

#[test]
fn image_files_skip_the_loaders_entry_and_directory_checks() {
    let mut b = Builder { entry: 0x5000, ..Default::default() };
    b.dirs[0] = (0x3000, 0x2000); // past SizeOfImage
    let img = parse_image_file(&b.build()).unwrap();
    assert_eq!(img.entry_rva, 0x5000);
    assert_eq!(img.dirs.export, None);
    assert!(parse(&b.build()).is_err());
}

#[test]
fn low_alignment_images_map_flat() {
    let b = Builder {
        section_alignment: 0x200,
        file_alignment: 0x200,
        size_of_headers: 0x200,
        sections: vec![Sec { name: ".text", rva: 0x200, vsize: 0x200, data: vec![0xC3; 0x200], chars: SCN_CODE }],
        ..Default::default()
    };
    let bytes = b.build();
    assert_eq!(parse(&bytes).unwrap_err(), PeError::SectionAlignmentTooSmall(0x200));
    let img = parse_image_file(&bytes).unwrap();
    assert!(img.mapped_flat());
    assert_eq!(layout(&img, bytes.len()), vec![(0, 0, bytes.len())]);
    assert_eq!(page_protections(&img), vec![page::EXECUTE_WRITECOPY]);
    let m = map(&bytes, &img);
    assert_eq!(&m[..bytes.len()], &bytes[..]);
    // FileAlignment must equal SectionAlignment there.
    let b = Builder { file_alignment: 0x400, ..b };
    assert_eq!(
        parse_image_file(&b.build()).unwrap_err(),
        ImageFileError::Bad(PeError::SectionAlignmentTooSmall(0x200))
    );
}

#[test]
fn layout_and_page_protections_follow_the_sections() {
    let mut b = Builder::default();
    b.sections.push(Sec { name: ".rdata", rva: 0x4000, vsize: 0x1001, data: vec![1; 0x10], chars: SCN_RDATA });
    let bytes = b.build();
    let img = parse_image_file(&bytes).unwrap();
    let plan = layout(&img, bytes.len());
    assert_eq!(plan[0], (0, 0, 0x400));
    assert_eq!(plan[1].0, 0x1000);
    // All of .text's 0x200 raw bytes, past its VirtualSize of 0x10 (D901).
    assert_eq!(plan[1].2, 0x200);
    assert_eq!(
        page_protections(&img),
        vec![page::READONLY, page::EXECUTE_READ, page::WRITECOPY, page::WRITECOPY, page::READONLY, page::READONLY,]
    );
    assert_eq!(file_offset(&img, 0x1004), Some(plan[1].1 + 4));
    assert_eq!(file_offset(&img, 0x1800), None, "past the raw data");
    assert_eq!(file_offset(&img, 0x10), Some(0x10));
}

#[test]
fn image_files_record_the_header_fields() {
    let b = Builder { characteristics: 0x0023, ..Default::default() };
    let img = parse_image_file(&b.build()).unwrap();
    assert_eq!(img.characteristics, 0x0023);
    assert_eq!(img.os_version, (6, 0));
    assert_eq!(img.subsystem_version, (6, 0));
    assert!(img.relocs_stripped);
    assert_eq!(clr_flags(&b.build(), &img), None);
}

#[test]
fn section_images_carry_the_layout_pages_and_information() {
    let mut b = Builder { characteristics: 0x0023, ..Default::default() };
    b.sections[0].chars = SCN_CODE;
    let bytes = b.build();
    let s = section_image(&bytes, false).unwrap();
    assert_eq!(s.size, 0x4000);
    assert_eq!(s.pages, vec![page::READONLY, page::EXECUTE_READ, page::WRITECOPY, page::WRITECOPY]);
    assert_eq!((s.preferred_base, s.relocs_stripped, s.machine), (0x1_4000_0000, true, MACHINE_AMD64));
    let image = parse_image_file(&bytes).unwrap();
    assert_eq!(s.layout, layout(&image, bytes.len()));
    assert_eq!(s.info.transfer_address, 0x1_4000_1000);
    assert_eq!(s.info.machine, MACHINE_AMD64);
    assert_eq!(s.info.image_contains_code, 1);
    // SEC_IMAGE_NO_EXECUTE drops execute.
    let ne = section_image(&bytes, true).unwrap();
    assert_eq!(ne.pages, vec![page::READONLY, page::READONLY, page::WRITECOPY, page::WRITECOPY]);
    assert_eq!(section_image(b"not an image", false).unwrap_err(), ImageFileError::NotPe);
}

#[test]
fn a_pe_signature_is_found_only_where_e_lfanew_names_it() {
    // A header with the signature at 0x80, as native Windows probes build it.
    let mut pe = vec![0u8; 0x200];
    pe[0] = b'M';
    pe[1] = b'Z';
    pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    pe[0x80..0x84].copy_from_slice(b"PE\0\0");
    assert!(has_pe_signature(&pe));
    // MZ alone, text, and a short file: 216 on Windows.
    assert!(!has_pe_signature(b"MZ"));
    assert!(!has_pe_signature(b"not an image\r\n"));
    // MZ with e_lfanew 0, a huge e_lfanew, or no signature there.
    let mut zero = pe.clone();
    zero[0x3C..0x40].copy_from_slice(&0u32.to_le_bytes());
    assert!(!has_pe_signature(&zero));
    let mut huge = pe.clone();
    huge[0x3C..0x40].copy_from_slice(&0x7FFF_FF00u32.to_le_bytes());
    assert!(!has_pe_signature(&huge));
    let mut nosig = pe.clone();
    nosig[0x80..0x84].copy_from_slice(&[0; 4]);
    assert!(!has_pe_signature(&nosig));
}

/// D735: an absent DLL's file is a DLL our parser and goblin both accept,
/// with no entry point, no exports, no imports, nothing to relocate and its
/// name in its one read-only section.
#[test]
fn an_absent_dll_image_is_a_dll_with_nothing_in_it() {
    for name in ["iphlpapi.dll", "winspool.drv"] {
        let bytes = absent_dll_image(name);
        let img = parse(&bytes).unwrap();
        assert!(img.is_dll && !img.relocs_stripped);
        assert_eq!((img.entry_rva, img.preferred_base), (0, ABSENT_DLL_BASE));
        assert!(img.dirs.export.is_none() && img.dirs.import.is_none() && img.dirs.base_reloc.is_none());
        assert!(img.dirs.tls.is_none() && img.dirs.delay_import.is_none() && img.dirs.clr.is_none());
        assert_eq!(img.sections.len(), 1);
        let s = &img.sections[0];
        assert!(s.prot.read && !s.prot.write && !s.prot.execute);
        let mapped = map(&bytes, &img);
        assert_eq!(&mapped[s.rva as usize..s.rva as usize + name.len() + 1], [name.as_bytes(), &[0]].concat());
        let mut moved = mapped.clone();
        relocate(&mut moved, &img, 0x7_0000_0000).unwrap();
        assert_eq!(moved, mapped, "nothing to relocate");
        assert!(imports(&mapped, &img).unwrap().is_empty());
        assert!(exports(&mapped, &img).unwrap().is_none());
        let g = goblin::pe::PE::parse(&bytes).unwrap();
        assert!(g.is_lib && g.exports.is_empty() && g.imports.is_empty() && g.entry == 0);
        assert_eq!(g.image_base, ABSENT_DLL_BASE);
    }
    assert_eq!(absent_dll_image("a.dll"), absent_dll_image("a.dll"), "the same bytes every time");
}

/// D1064: an image read from its file holds the bytes [`map`] lays out,
/// wherever a reader starts, also across the chunks.
#[test]
fn an_image_read_from_its_file_is_the_mapped_one() {
    let mut b = Builder::default();
    b.sections[0].vsize = 0x9100;
    b.sections[0].data = (0..0x9100u32).map(|i| (i * 7 % 251) as u8).collect();
    b.sections[1].rva = 0xB000;
    b.sections[1].data = vec![0xD7; 0x1234];
    for fa in [0x200, 0x1000] {
        b.file_alignment = fa;
        b.size_of_headers = fa.max(0x400);
        let bytes = b.build();
        let img = parse(&bytes).unwrap();
        let whole = map(&bytes, &img);
        let read = |at: usize, buf: &mut [u8]| {
            buf.copy_from_slice(&bytes[at..at + buf.len()]);
            true
        };
        let mut f = FileBytes::new(&img, bytes.len(), read);
        assert_eq!((f.size(), whole.size()), (whole.len(), whole.len()));
        for (rva, len) in [(0, 0x40), (0x3FFE, 9), (0x3FF0, 0x5000), (0, whole.len()), (whole.len() - 1, 1)] {
            assert_eq!(bytes_at(&f, rva as u32, len).unwrap(), whole[rva..rva + len], "{rva:#x}+{len:#x}");
        }
        for bad in [(whole.len() as u32, 1), (0, whole.len() + 1), (u32::MAX, 8), (4, usize::MAX)] {
            assert_eq!((bytes_at(&f, bad.0, bad.1), bytes_at(&whole, bad.0, bad.1)), (None, None), "{bad:?}");
        }
        assert!(f.intact());
        // A change is seen by the readers, in the file it is not made.
        assert!(f.write(0x3FFD, &[1, 2, 3, 4, 5, 6, 7]));
        assert_eq!(bytes_at(&f, 0x3FFC, 9).unwrap()[1..8], [1, 2, 3, 4, 5, 6, 7]);
        assert!(!f.write(whole.len() - 1, &[1, 2]));
    }
}

/// D1064: a read that fails gives zeros and is not forgotten.
#[test]
fn a_failed_read_of_the_file_is_remembered() {
    let bytes = Builder::default().build();
    let img = parse(&bytes).unwrap();
    let f = FileBytes::new(&img, bytes.len(), |_: usize, _: &mut [u8]| false);
    assert!(f.intact());
    assert_eq!(bytes_at(&f, 0, 2).unwrap(), [0, 0]);
    assert!(!f.intact());
}

/// D1064: the first bytes of a file give the image the whole file gives,
/// or an error.
#[test]
fn the_start_of_a_file_is_enough_for_its_headers() {
    let bytes = Builder::default().build();
    let whole = describe(&parse(&bytes).unwrap());
    assert_eq!(describe(&parse_start(&bytes[..0x400], bytes.len()).unwrap()), whole);
    for n in 0..SECTION_TABLE + 80 {
        assert!(parse_start(&bytes[..n], bytes.len()).is_err(), "{n:#x} bytes");
    }
    // The file's length still counts.
    assert!(parse_start(&bytes[..0x400], bytes.len() - 1).is_err());
}

// ---- PE32 (i386) images: the WoW64 loader's mode (D1108) ----

fn x86_builder() -> Builder {
    Builder {
        machine: MACHINE_I386,
        magic: 0x10b,
        pe32: true,
        image_base: 0x40_0000,
        characteristics: 0x0102, // EXECUTABLE_IMAGE | 32BIT_MACHINE
        ..Builder::default()
    }
}

fn x86_mapped() -> (Image, Vec<u8>) {
    let bytes = x86_builder().build();
    let img = parse_x86(&bytes).unwrap();
    let m = map(&bytes, &img);
    (img, m)
}

#[test]
fn parse_x86_takes_i386_pe32_and_nothing_else() {
    let img = parse_x86(&x86_builder().build()).unwrap();
    assert_eq!(img.preferred_base, 0x40_0000);
    assert_eq!(img.entry_rva, 0x1000);
    assert!(!img.is_dll);
    // The 64-bit loader still refuses it; the x86 loader refuses x64.
    assert_eq!(parse(&x86_builder().build()).unwrap_err(), PeError::UnsupportedMachine(MACHINE_I386));
    assert_eq!(parse_x86(&Builder::default().build()).unwrap_err(), PeError::UnsupportedMachine(0x8664));
    // An i386 machine with a PE32+ optional header is not a PE32 image.
    let b = Builder { magic: 0x20b, pe32: false, ..x86_builder() };
    assert_eq!(parse_x86(&b.build()).unwrap_err(), PeError::NotPe32(0x20b));
    // The loader rules (alignment, entry point inside the image) hold too.
    let b = Builder { entry: 0x9000, ..x86_builder() };
    assert!(parse_x86(&b.build()).is_err());
}

#[test]
fn relocates_highlow_modulo_four_gib() {
    let (mut img, mut m) = x86_mapped();
    put32(&mut m, 0x2010, 0x40_1000);
    put32(&mut m, 0x2020, 0xFFFF_FFF0);
    let size = reloc_block(&mut m, 0x2800, 0x2000, &[(3, 0x10), (3, 0x20), (0, 0)]);
    img.dirs.base_reloc = Some(Dir { rva: 0x2800, size });
    assert_eq!(reloc_sites(&m, &img).unwrap(), vec![0x2010, 0x2020]);
    relocate(&mut m, &img, 0x7000_0000).unwrap();
    let get = |m: &[u8], at: usize| u32::from_le_bytes(m[at..at + 4].try_into().unwrap());
    assert_eq!(get(&m, 0x2010), 0x7000_1000);
    // The delta wraps as on Windows: a 32-bit add.
    assert_eq!(get(&m, 0x2020), 0xFFFF_FFF0u32.wrapping_add(0x7000_0000 - 0x40_0000));
    // Only four bytes are written per site.
    assert_eq!(&m[0x2014..0x2018], &[0; 4]);
}

#[test]
fn pe32_rejects_dir64_and_bases_past_four_gib() {
    let (mut img, mut m) = x86_mapped();
    let size = reloc_block(&mut m, 0x2800, 0x2000, &[(10, 0x10), (0, 0)]);
    img.dirs.base_reloc = Some(Dir { rva: 0x2800, size });
    let before = m.clone();
    assert_eq!(
        relocate(&mut m, &img, 0x7000_0000).unwrap_err(),
        PeError::UnsupportedRelocType { kind: 10, rva: 0x2010 }
    );
    assert_eq!(m, before);

    let (mut img, mut m) = x86_mapped();
    let size = reloc_block(&mut m, 0x2800, 0x2000, &[(3, 0x10), (0, 0)]);
    img.dirs.base_reloc = Some(Dir { rva: 0x2800, size });
    // A PE32 image must end below 4 GiB.
    assert!(matches!(relocate(&mut m, &img, 0x1_0000_0000).unwrap_err(), PeError::BadImageBase(_)));
    let mut big = img.clone();
    big.size_of_image = 0x1_0000;
    relocate(&mut m.clone(), &big, 0xFFFF_0000).unwrap();
    big.size_of_image = 0x1_1000;
    assert!(matches!(relocate(&mut m, &big, 0xFFFF_0000).unwrap_err(), PeError::BadImageBase(_)));
}

#[test]
fn parses_32_bit_import_thunks() {
    let (mut img, mut m) = x86_mapped();
    let d = 0x2400;
    put32(&mut m, d, 0x2440);
    put32(&mut m, d + 12, 0x2520);
    put32(&mut m, d + 16, 0x2460);
    for table in [0x2440, 0x2460] {
        put32(&mut m, table, 0x2500);
        put32(&mut m, table + 4, 1 << 31 | 7);
    }
    put_str(&mut m, 0x2502, "Foo");
    put_str(&mut m, 0x2520, "kernel32.dll");
    img.dirs.import = Some(Dir { rva: d as u32, size: 40 });
    let v = imports(&m, &img).unwrap();
    assert_eq!(
        v,
        vec![ImportDll {
            dll: "kernel32.dll".into(),
            entries: vec![
                Import { slot_rva: 0x2460, symbol: Symbol::Name("Foo".into()), hint: 0 },
                Import { slot_rva: 0x2464, symbol: Symbol::Ordinal(7), hint: 0 },
            ],
        }]
    );
    write_iat_slot32(&mut m, 0x2464, 0x7001_2345).unwrap();
    assert_eq!(&m[0x2464..0x2468], &0x7001_2345u32.to_le_bytes());
    // The next slot (the terminator) is untouched.
    assert_eq!(&m[0x2468..0x246C], &[0; 4]);
    assert!(write_iat_slot32(&mut m, 0x2460, 0x1_0000_0000).is_err(), "above 4 GiB");
    assert!(write_iat_slot32(&mut m, 0x3FFD, 1).is_err(), "past the image");
}

#[test]
fn parses_the_32_bit_tls_directory() {
    let (mut img, mut m) = x86_mapped();
    let base = img.preferred_base as u32;
    put32(&mut m, 0x2600, base + 0x2700);
    put32(&mut m, 0x2604, base + 0x2710);
    put32(&mut m, 0x2608, base + 0x2720);
    put32(&mut m, 0x260C, base + 0x2730);
    put32(&mut m, 0x2610, 0x20);
    put32(&mut m, 0x2614, 0x0030_0000);
    put32(&mut m, 0x2730, base + 0x1000);
    put32(&mut m, 0x2734, base + 0x1008);
    img.dirs.tls = Some(Dir { rva: 0x2600, size: 24 });
    let t = tls(&m, &img, img.preferred_base).unwrap().unwrap();
    assert_eq!(
        t,
        Tls {
            template_rva: 0x2700,
            template_size: 0x10,
            zero_fill: 0x20,
            index_rva: 0x2720,
            callbacks_rva: Some(0x2730),
            characteristics: 0x0030_0000,
        }
    );
    // A directory smaller than IMAGE_TLS_DIRECTORY32 is malformed.
    img.dirs.tls = Some(Dir { rva: 0x2600, size: 20 });
    assert!(tls(&m, &img, img.preferred_base).is_err());
}
