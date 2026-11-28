//! A tiny PE32+ writer for tests. Produces structurally valid images that
//! individual tests then corrupt.

pub const SCN_CODE: u32 = 0x0000_0020 | 0x2000_0000 | 0x4000_0000; // CODE | EXECUTE | READ
pub const SCN_RDATA: u32 = 0x0000_0040 | 0x4000_0000; // INITIALIZED_DATA | READ
pub const SCN_DATA: u32 = 0x0000_0040 | 0x4000_0000 | 0x8000_0000; // + WRITE

pub struct Sec {
    pub name: &'static str,
    pub rva: u32,
    pub vsize: u32,
    pub data: Vec<u8>,
    pub chars: u32,
}

/// File offset of the section table (DOS stub 0x40, PE signature, COFF
/// header, 240-byte optional header).
pub const SECTION_TABLE: usize = 0x40 + 4 + 20 + 240;

pub struct Builder {
    pub machine: u16,
    pub magic: u16,
    pub image_base: u64,
    pub entry: u32,
    pub section_alignment: u32,
    pub file_alignment: u32,
    pub size_of_image: Option<u32>,
    pub size_of_headers: u32,
    pub dll: bool,
    /// COFF characteristics other than `IMAGE_FILE_DLL`.
    pub characteristics: u16,
    pub sections: Vec<Sec>,
    pub dirs: [(u32, u32); 16],
    /// Write a PE32 optional header (224 bytes; `magic` should be 0x10B).
    pub pe32: bool,
}

impl Default for Builder {
    fn default() -> Self {
        Self {
            machine: 0x8664,
            magic: 0x20b,
            image_base: 0x1_4000_0000,
            entry: 0x1000,
            section_alignment: 0x1000,
            file_alignment: 0x200,
            size_of_image: None,
            size_of_headers: 0x400,
            dll: false,
            characteristics: 0x0022, // EXECUTABLE_IMAGE | LARGE_ADDRESS_AWARE
            sections: vec![
                Sec { name: ".text", rva: 0x1000, vsize: 0x10, data: vec![0xC3; 0x10], chars: SCN_CODE },
                Sec { name: ".data", rva: 0x2000, vsize: 0x1800, data: b"DATA".to_vec(), chars: SCN_DATA },
            ],
            dirs: [(0, 0); 16],
            pe32: false,
        }
    }
}

pub fn put16(b: &mut [u8], o: usize, v: u16) {
    b[o..o + 2].copy_from_slice(&v.to_le_bytes());
}
pub fn put32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
pub fn put64(b: &mut [u8], o: usize, v: u64) {
    b[o..o + 8].copy_from_slice(&v.to_le_bytes());
}

impl Builder {
    pub fn build(&self) -> Vec<u8> {
        let fa = self.file_alignment as usize;
        let mut file = vec![0u8; self.size_of_headers as usize];
        let mut raw = Vec::new();
        for s in &self.sections {
            let off = file.len().div_ceil(fa) * fa;
            file.resize(off, 0);
            raw.push((off as u32, s.data.len().div_ceil(fa) as u32 * fa as u32));
            file.extend_from_slice(&s.data);
        }
        let end = file.len().div_ceil(fa) * fa;
        file.resize(end, 0);

        // DOS header.
        file[0..2].copy_from_slice(b"MZ");
        put32(&mut file, 0x3C, 0x40);
        // PE signature + COFF header.
        let pe = 0x40;
        file[pe..pe + 4].copy_from_slice(b"PE\0\0");
        let coff = pe + 4;
        put16(&mut file, coff, self.machine);
        put16(&mut file, coff + 2, self.sections.len() as u16);
        let opt_size = if self.pe32 { 224 } else { 240 };
        put16(&mut file, coff + 16, opt_size as u16);
        put16(&mut file, coff + 18, self.characteristics | if self.dll { 0x2000 } else { 0 });
        // Optional header (PE32+).
        let o = coff + 20;
        put16(&mut file, o, self.magic);
        put32(&mut file, o + 16, self.entry);
        if self.pe32 {
            put32(&mut file, o + 28, self.image_base as u32);
        } else {
            put64(&mut file, o + 24, self.image_base);
        }
        put32(&mut file, o + 32, self.section_alignment);
        put32(&mut file, o + 36, self.file_alignment);
        put16(&mut file, o + 40, 6);
        put16(&mut file, o + 48, 6);
        let soi = self.size_of_image.unwrap_or_else(|| {
            let last_end = self.sections.iter().map(|s| s.rva + s.vsize).max().unwrap_or(0);
            last_end.div_ceil(self.section_alignment) * self.section_alignment
        });
        put32(&mut file, o + 56, soi);
        put32(&mut file, o + 60, self.size_of_headers);
        put16(&mut file, o + 68, 3); // console
        put16(&mut file, o + 70, 0x8160); // high-entropy VA | dynamic base | NX | terminal server aware
        let dirs_at = if self.pe32 {
            for (i, v) in [0x10_0000u32, 0x1000, 0x10_0000, 0x1000].iter().enumerate() {
                put32(&mut file, o + 72 + 4 * i, *v);
            }
            put32(&mut file, o + 92, 16);
            o + 96
        } else {
            put64(&mut file, o + 72, 0x10_0000);
            put64(&mut file, o + 80, 0x1000);
            put64(&mut file, o + 88, 0x10_0000);
            put64(&mut file, o + 96, 0x1000);
            put32(&mut file, o + 108, 16);
            o + 112
        };
        for (i, (rva, size)) in self.dirs.iter().enumerate() {
            put32(&mut file, dirs_at + i * 8, *rva);
            put32(&mut file, dirs_at + 4 + i * 8, *size);
        }
        // Section table.
        let mut t = o + opt_size;
        for (s, (off, rsize)) in self.sections.iter().zip(&raw) {
            let mut name = [0u8; 8];
            name[..s.name.len()].copy_from_slice(s.name.as_bytes());
            file[t..t + 8].copy_from_slice(&name);
            put32(&mut file, t + 8, s.vsize);
            put32(&mut file, t + 12, s.rva);
            put32(&mut file, t + 16, *rsize);
            put32(&mut file, t + 20, *off);
            put32(&mut file, t + 36, s.chars);
            t += 40;
        }
        file
    }
}
