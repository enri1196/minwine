//! Synthetic cabinets, deflate streams and bundles for the tests: built
//! from the formats' rules, no Microsoft bytes.

use std::mem::offset_of;

use pe_core::image::{
    ImageDosHeader, ImageFileHeader, ImageNtHeaders32, ImageNtHeaders64, ImageOptionalHeader32, ImageOptionalHeader64,
    ImageSectionHeader,
};

use crate::cab::NONE;

/// A cabinet of one folder: `blocks` are each block's data as stored (an
/// MSZIP block's with its `CK`) and its uncompressed size; `files` are
/// (name, offset in the folder, size). `reserve` adds a `RESERVE_PRESENT`
/// header with that many header, folder and data reserved bytes.
pub fn cabinet(
    method: u16,
    blocks: &[(Vec<u8>, usize)],
    files: &[(&str, u32, u32)],
    reserve: Option<(u16, u8, u8)>,
) -> Vec<u8> {
    let (header_reserve, folder_reserve, data_reserve) = reserve.unwrap_or((0, 0, 0));
    let mut fixed = 36;
    if reserve.is_some() {
        fixed += 4 + header_reserve as usize;
    }
    let folders_at = fixed;
    let files_at = folders_at + 8 + folder_reserve as usize;
    let files_len: usize = files.iter().map(|(n, _, _)| 16 + n.len() + 1).sum();
    let data_at = files_at + files_len;
    let data_len: usize = blocks.iter().map(|(b, _)| 8 + data_reserve as usize + b.len()).sum();
    let total = data_at + data_len;
    let mut c = Vec::with_capacity(total);
    c.extend_from_slice(b"MSCF");
    c.extend_from_slice(&0u32.to_le_bytes());
    c.extend_from_slice(&(total as u32).to_le_bytes());
    c.extend_from_slice(&0u32.to_le_bytes());
    c.extend_from_slice(&(files_at as u32).to_le_bytes());
    c.extend_from_slice(&0u32.to_le_bytes());
    c.extend_from_slice(&[3, 1]);
    c.extend_from_slice(&1u16.to_le_bytes());
    c.extend_from_slice(&(files.len() as u16).to_le_bytes());
    c.extend_from_slice(&(if reserve.is_some() { 4u16 } else { 0 }).to_le_bytes());
    c.extend_from_slice(&0x1234u16.to_le_bytes());
    c.extend_from_slice(&0u16.to_le_bytes());
    if reserve.is_some() {
        c.extend_from_slice(&header_reserve.to_le_bytes());
        c.extend_from_slice(&[folder_reserve, data_reserve]);
        c.resize(c.len() + header_reserve as usize, 0xAA);
    }
    assert_eq!(c.len(), folders_at);
    c.extend_from_slice(&(data_at as u32).to_le_bytes());
    c.extend_from_slice(&(blocks.len() as u16).to_le_bytes());
    c.extend_from_slice(&method.to_le_bytes());
    c.resize(c.len() + folder_reserve as usize, 0xBB);
    for (name, offset, size) in files {
        c.extend_from_slice(&size.to_le_bytes());
        c.extend_from_slice(&offset.to_le_bytes());
        c.extend_from_slice(&0u16.to_le_bytes());
        c.extend_from_slice(&[0x21, 0x5B, 0x00, 0x60, 0x20, 0x00]);
        c.extend_from_slice(name.as_bytes());
        c.push(0);
    }
    for (b, plain) in blocks {
        c.extend_from_slice(&0u32.to_le_bytes());
        c.extend_from_slice(&(b.len() as u16).to_le_bytes());
        c.extend_from_slice(&(*plain as u16).to_le_bytes());
        c.resize(c.len() + data_reserve as usize, 0xCC);
        c.extend_from_slice(b);
    }
    assert_eq!(c.len(), total);
    c
}

/// A stored cabinet holding `files` back to back, in 32 KiB blocks.
pub fn stored(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut data = Vec::new();
    let mut entries = Vec::new();
    for (name, bytes) in files {
        entries.push((*name, data.len() as u32, bytes.len() as u32));
        data.extend_from_slice(bytes);
    }
    let blocks: Vec<(Vec<u8>, usize)> = data.chunks(crate::cab::BLOCK).map(|b| (b.to_vec(), b.len())).collect();
    cabinet(NONE, &blocks, &entries, None)
}

/// An MSZIP block: `CK` and a final stored deflate block of `data`.
pub fn mszip_stored(data: &[u8]) -> (Vec<u8>, usize) {
    let len = data.len() as u16;
    let mut b = b"CK".to_vec();
    b.push(1);
    b.extend_from_slice(&len.to_le_bytes());
    b.extend_from_slice(&(!len).to_le_bytes());
    b.extend_from_slice(data);
    (b, data.len())
}

/// Deflate's bit order: values least significant bit first, Huffman codes
/// most significant bit first.
#[derive(Debug, Default)]
pub struct Bits {
    out: Vec<u8>,
    bit: u32,
}

impl Bits {
    pub fn value(&mut self, v: u32, n: u32) {
        for i in 0..n {
            if self.bit == 0 {
                self.out.push(0);
            }
            *self.out.last_mut().unwrap() |= (((v >> i) & 1) as u8) << self.bit;
            self.bit = (self.bit + 1) % 8;
        }
    }

    pub fn code(&mut self, code: u32, n: u32) {
        for i in (0..n).rev() {
            self.value((code >> i) & 1, 1);
        }
    }

    pub fn finish(self) -> Vec<u8> {
        self.out
    }
}

/// A symbol of a fixed-Huffman deflate block.
#[derive(Debug)]
pub enum Sym {
    Lit(u8),
    /// Length 3 to 10, distance 1 to 4: codes without extra bits.
    Copy(u32, u32),
}

/// An MSZIP block of one final fixed-Huffman deflate block (RFC 1951
/// 3.2.6) of `syms`, decoding to `plain` bytes.
pub fn mszip_fixed(syms: &[Sym], plain: usize) -> (Vec<u8>, usize) {
    let mut w = Bits::default();
    w.value(1, 1);
    w.value(1, 2);
    let litlen = |w: &mut Bits, s: u32| match s {
        0..=143 => w.code(0x30 + s, 8),
        144..=255 => w.code(0x190 + s - 144, 9),
        256..=279 => w.code(s - 256, 7),
        _ => w.code(0xC0 + s - 280, 8),
    };
    for s in syms {
        match *s {
            Sym::Lit(b) => litlen(&mut w, u32::from(b)),
            Sym::Copy(len, dist) => {
                assert!((3..=10).contains(&len) && (1..=4).contains(&dist));
                litlen(&mut w, 254 + len);
                w.code(dist - 1, 5);
            }
        }
    }
    litlen(&mut w, 256);
    let mut b = b"CK".to_vec();
    b.extend(w.finish());
    (b, plain)
}

/// A PE32 bundle: headers with one `.wixburn` section, a stub of `stub`
/// bytes in all, then the UX container, `gap` bytes (an original
/// signature), then the payload containers. The section records
/// `version`, `format` and the containers' sizes.
pub fn bundle(containers: &[Vec<u8>], gap: usize, version: u32, format: u32) -> Vec<u8> {
    const NT: usize = size_of::<ImageDosHeader>();
    const FILE: usize = NT + offset_of!(ImageNtHeaders32, file_header);
    const OPTIONAL: usize = NT + offset_of!(ImageNtHeaders32, optional_header);
    const TABLE: usize = NT + size_of::<ImageNtHeaders32>();
    let section_at = 0x200;
    let stub = 0x400;
    let mut b = vec![0u8; stub];
    put(&mut b, offset_of!(ImageDosHeader, e_magic), b"MZ");
    put(&mut b, offset_of!(ImageDosHeader, e_lfanew), &(NT as u32).to_le_bytes());
    put(&mut b, NT + offset_of!(ImageNtHeaders32, signature), b"PE\0\0");
    put(&mut b, FILE + offset_of!(ImageFileHeader, machine), &0x14Cu16.to_le_bytes());
    put(&mut b, FILE + offset_of!(ImageFileHeader, number_of_sections), &1u16.to_le_bytes());
    let optional = size_of::<ImageOptionalHeader32>() as u16;
    put(&mut b, FILE + offset_of!(ImageFileHeader, size_of_optional_header), &optional.to_le_bytes());
    put(&mut b, OPTIONAL + offset_of!(ImageOptionalHeader32, magic), &0x10Bu16.to_le_bytes());
    put(&mut b, TABLE + offset_of!(ImageSectionHeader, name), b".wixburn");
    put(&mut b, TABLE + offset_of!(ImageSectionHeader, virtual_size), &0x38u32.to_le_bytes());
    put(&mut b, TABLE + offset_of!(ImageSectionHeader, size_of_raw_data), &0x200u32.to_le_bytes());
    put(&mut b, TABLE + offset_of!(ImageSectionHeader, pointer_to_raw_data), &(section_at as u32).to_le_bytes());
    let ux = containers.first().map_or(0, Vec::len);
    let signature = stub + ux;
    let mut s = Vec::new();
    s.extend_from_slice(&0x00F1_4300u32.to_le_bytes());
    s.extend_from_slice(&version.to_le_bytes());
    s.extend_from_slice(&[0x11; 16]);
    s.extend_from_slice(&(stub as u32).to_le_bytes());
    s.extend_from_slice(&0u32.to_le_bytes());
    s.extend_from_slice(&(if gap > 0 { signature as u32 } else { 0 }).to_le_bytes());
    s.extend_from_slice(&(gap as u32).to_le_bytes());
    s.extend_from_slice(&format.to_le_bytes());
    s.extend_from_slice(&(containers.len() as u32).to_le_bytes());
    for c in containers {
        s.extend_from_slice(&(c.len() as u32).to_le_bytes());
    }
    b[section_at..section_at + s.len()].copy_from_slice(&s);
    for (i, c) in containers.iter().enumerate() {
        b.extend_from_slice(c);
        if i == 0 {
            b.resize(b.len() + gap, 0x5A);
        }
    }
    // The bundle's own certificate table after the containers.
    b.extend_from_slice(&[0xEE; 24]);
    b
}

/// The headers `vc::is_x64_dll` checks (a PE32+ x64 DLL's), then
/// `payload`: not a loadable image.
pub fn x64_dll(payload: &[u8]) -> Vec<u8> {
    const NT: usize = size_of::<ImageDosHeader>();
    const FILE: usize = NT + offset_of!(ImageNtHeaders64, file_header);
    const OPTIONAL: usize = NT + offset_of!(ImageNtHeaders64, optional_header);
    let mut b = vec![0u8; NT + size_of::<ImageNtHeaders64>()];
    put(&mut b, offset_of!(ImageDosHeader, e_magic), b"MZ");
    put(&mut b, offset_of!(ImageDosHeader, e_lfanew), &(NT as u32).to_le_bytes());
    put(&mut b, NT + offset_of!(ImageNtHeaders64, signature), b"PE\0\0");
    put(&mut b, FILE + offset_of!(ImageFileHeader, machine), &0x8664u16.to_le_bytes());
    let optional = size_of::<ImageOptionalHeader64>() as u16;
    put(&mut b, FILE + offset_of!(ImageFileHeader, size_of_optional_header), &optional.to_le_bytes());
    // IMAGE_FILE_DLL | IMAGE_FILE_LARGE_ADDRESS_AWARE | IMAGE_FILE_EXECUTABLE_IMAGE.
    put(&mut b, FILE + offset_of!(ImageFileHeader, characteristics), &0x2022u16.to_le_bytes());
    put(&mut b, OPTIONAL + offset_of!(ImageOptionalHeader64, magic), &0x20Bu16.to_le_bytes());
    b.extend_from_slice(payload);
    b
}

/// `bytes` at byte `at` of `b`, the offsets coming from `pe_core::image`'s
/// structs.
fn put(b: &mut [u8], at: usize, bytes: &[u8]) {
    b[at..at + bytes.len()].copy_from_slice(bytes);
}

/// A bundle shaped like the observed Visual C++ redistributable: a UX
/// container, then a payload container holding an MSI, an ARM64 package
/// cabinet, a first x64 package and a second one with `x64` (file keys).
pub fn vc_bundle(x64: &[(&str, &[u8])]) -> Vec<u8> {
    let ux = stored(&[("0", b"<BurnManifest/>")]);
    let arm_dll = x64_dll(b"arm64");
    let arm = stored(&[("mfc140u.dll_arm64", &arm_dll)]);
    let minimum_dll = x64_dll(b"msvcp");
    let minimum = stored(&[("msvcp140.dll_amd64", &minimum_dll), ("msvcp140_1.dll_amd64", &x64_dll(b"msvcp1"))]);
    let additional = stored(x64);
    let payload = stored(&[("a0", b"\xD0\xCF\x11\xE0 msi"), ("a3", &arm), ("a4", &minimum), ("a5", &additional)]);
    bundle(&[ux, payload], 0x100, crate::burn::VERSION, crate::burn::FORMAT_CABINET)
}

#[test]
fn the_fixtures_use_the_methods_they_name() {
    // CFHEADER is 36 bytes; the folder's typeCompress is at 6 in CFFOLDER.
    use crate::cab::MSZIP;
    assert_eq!(cabinet(MSZIP, &[mszip_stored(b"x")], &[("x", 0, 1)], None)[36 + 6], MSZIP as u8);
}
