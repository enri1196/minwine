use super::*;

/// `bytes` as an open file.
pub(crate) fn loader_file(bytes: &[u8], overlay: bool) -> ImageFile {
    let backing = sys::mm::Backing::anonymous(bytes.len() as u64).unwrap();
    backing.write_at(0, bytes).unwrap();
    ImageFile::File(nt_layer::sections::LoaderFile {
        backing: std::sync::Arc::new(backing),
        len: bytes.len() as u64,
        overlay,
    })
}

/// `image` with every section page aligned in the file, as guest-build
/// links minwine's own DLLs (D1064).
pub(crate) fn page_aligned(image: &[u8]) -> Vec<u8> {
    let image_info = pe::parse(image).unwrap();
    let nt = u32_at(image, 0x3C);
    let table = nt + 24 + u16::from_le_bytes([image[nt + 20], image[nt + 21]]) as usize;
    let mut put: Vec<(usize, u32)> = vec![(nt + 24 + 36, 0x1000), (nt + 24 + 60, 0x1000)];
    let mut out = image[..image_info.size_of_headers as usize].to_vec();
    out.resize(0x1000, 0);
    for (i, s) in image_info.sections.iter().enumerate() {
        if s.raw_size != 0 {
            let (at, from) = (out.len(), s.raw_offset as usize);
            out.extend_from_slice(&image[from..from + s.raw_size as usize]);
            out.resize(out.len().next_multiple_of(0x1000), 0);
            put.push((table + 40 * i + 16, (out.len() - at) as u32));
            put.push((table + 40 * i + 20, at as u32));
        }
    }
    for (at, v) in put {
        out[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    out
}

/// A file of `tests/fixtures`.
pub(crate) fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The number at `o`.
pub(crate) fn u32_at(b: &[u8], o: usize) -> usize {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as usize
}

fn contents(file: ImageFile, map: bool) -> (Image, Contents) {
    Opened::new(file, false).unwrap().contents(map).unwrap()
}

fn is_mapped(bytes: &[u8], overlay: bool, map: bool) -> bool {
    matches!(contents(loader_file(bytes, overlay), map).1, Contents::Mapped(_))
}

#[test]
fn only_page_aligned_overlay_files_are_mapped() {
    let aligned = page_aligned(&fixture("fixdll.dll"));
    assert!(is_mapped(&aligned, true, true));
    assert!(!is_mapped(&aligned, false, true), "a file programs may write");
    assert!(!is_mapped(&aligned, true, false), "a redirected module");
    assert!(!is_mapped(&fixture("fixdll.dll"), true, true), "FileAlignment 0x200");
    assert!(!is_mapped(&page_aligned(&pe::absent_dll_image("x.dll")), true, true), "no code");
}

/// Read from the file or from its bytes, the layout is `pe::map`'s, before
/// and after a change.
#[test]
fn the_contents_are_the_laid_out_image() {
    for bytes in [fixture("fixdll.dll"), page_aligned(&fixture("fixdll.dll"))] {
        let whole = pe::map(&bytes, &pe::parse(&bytes).unwrap());
        for file in [ImageFile::Bytes(bytes.clone()), loader_file(&bytes, false), loader_file(&bytes, true)] {
            let (_, mut c) = contents(file, true);
            assert_eq!(pe::bytes_at(&c, 0, c.size()).unwrap(), whole);
            c.write(0x1004, &[1, 2, 3, 4]);
            c.write(0x1008, &[5, 6]);
            assert_eq!(pe::bytes_at(&c, 0x1004, 6).unwrap(), [1, 2, 3, 4, 5, 6]);
        }
    }
}

/// A file that is no image gives the parser's error for its bytes.
#[test]
fn a_bad_file_is_refused_as_its_bytes_are() {
    let good = page_aligned(&fixture("fixdll.dll"));
    let mut machine = good.clone();
    let nt = u32_at(&good, 0x3C);
    machine[nt + 4..nt + 6].copy_from_slice(&0x14Cu16.to_le_bytes());
    for bad in [&b""[..], b"MZ", &good[..0x80], &good[..0x1000], &good[..good.len() - 1], &machine] {
        let want = LoadError::Pe(pe::parse(bad).unwrap_err()).to_string();
        for overlay in [false, true] {
            let got = Opened::new(loader_file(bad, overlay), false).unwrap_err().to_string();
            assert_eq!(got, want, "{} bytes", bad.len());
        }
    }
}

/// A file cut short after its headers were read is an error, whichever way
/// it goes in; the host reads no mapping of it.
#[test]
fn a_file_cut_short_is_an_error() {
    let bytes = page_aligned(&fixture("fixdll.dll"));
    let cut = || {
        let ImageFile::File(f) = loader_file(&bytes, true) else { unreachable!() };
        let file = std::fs::File::from(f.backing.descriptor().try_clone_to_owned().unwrap());
        (Opened::new(ImageFile::File(f), false).unwrap(), file)
    };
    let (opened, file) = cut();
    file.set_len(0x1000).unwrap();
    assert!(opened.contents(false).is_err());

    let (opened, file) = cut();
    let (image, contents) = opened.contents(true).unwrap();
    file.set_len(0x1000).unwrap();
    // What a reader makes of the zeros it gets does not matter: the image is
    // not put in place.
    let _ = pe::exports(&contents, &image);
    let mut vm = Vm::new(crate::testing::MockHost::default(), 0x1_0000, 1 << 46);
    let mut contents = contents;
    let base = contents.reserve(&mut vm, &image).unwrap();
    assert!(contents.place(&mut vm, &image, base).is_err());
}
