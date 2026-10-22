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
    // Raw padding beyond VirtualSize is not copied.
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
fn rejects_small_or_odd_section_alignment() {
    for sa in [0x200, 0x1800, 0] {
        let b = Builder { section_alignment: sa, size_of_image: Some(0x4000), ..Default::default() };
        assert!(
            matches!(parse(&b.build()), Err(PeError::BadSectionAlignment(_)) | Err(PeError::Malformed(_))),
            "{sa:#x}"
        );
    }
}

#[test]
fn rejects_write_execute_sections() {
    let mut b = Builder::default();
    b.sections[0].chars = SCN_CODE | 0x8000_0000;
    assert_eq!(parse(&b.build()).unwrap_err(), PeError::WriteExecuteSection { name: ".text".into() });
}

#[test]
fn rejects_overlapping_unaligned_and_out_of_image_sections() {
    let mut b = Builder::default();
    b.sections[1].rva = 0x1000; // overlaps .text
    assert!(matches!(parse(&b.build()), Err(PeError::BadSectionLayout { .. })));

    let mut b = Builder::default();
    b.sections[1].rva = 0x2100; // unaligned
    assert!(matches!(parse(&b.build()), Err(PeError::BadSectionLayout { .. })));

    let b = Builder { size_of_image: Some(0x3000), ..Default::default() }; // .data ends at 0x3800
    assert!(matches!(parse(&b.build()), Err(PeError::BadSectionLayout { .. })));

    let mut b = Builder::default();
    b.sections[0].rva = 0; // overlaps the headers
    b.entry = 0;
    assert!(matches!(parse(&b.build()), Err(PeError::BadSectionLayout { .. })));
}

#[test]
fn rejects_raw_data_outside_the_file() {
    let bytes = Builder::default().build();
    let truncated = &bytes[..bytes.len() - 0x200];
    assert!(matches!(parse(truncated), Err(PeError::SectionDataOutOfFile { .. })));
}

#[test]
fn rejects_entry_outside_code() {
    let b = Builder { entry: 0x2000, ..Default::default() };
    assert_eq!(parse(&b.build()).unwrap_err(), PeError::BadEntryPoint(0x2000));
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
