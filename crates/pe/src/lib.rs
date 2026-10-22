//! PE32+ images: parse, validate, lay out (plan M1).
//!
//! The parser runs in the guest process (plan §2): it is compatibility code,
//! not part of the security boundary. It still rejects anything malformed
//! with an explicit error, because silent acceptance turns into confusing
//! loader bugs later, and it is a fuzzing target.
//!
//! Present: header and section-table validation, [`map`] into a zeroed
//! buffer of `SizeOfImage` bytes.
//! M1: base relocations, import binding against a module table, forwarders,
//! API set names, TLS directory.

use std::fmt;

use goblin::pe::header::{COFF_MACHINE_X86_64, Header};
use goblin::pe::optional_header::MAGIC_64;
use goblin::pe::section_table::{IMAGE_SCN_MEM_EXECUTE, IMAGE_SCN_MEM_READ, IMAGE_SCN_MEM_WRITE};

/// Upper bound on `SizeOfImage` we accept (2 GiB).
pub const MAX_IMAGE_SIZE: u32 = 0x8000_0000;
/// Windows' limit on the number of sections.
pub const MAX_SECTIONS: usize = 96;
pub const PAGE_SIZE: u32 = 0x1000;

const IMAGE_FILE_DLL: u16 = 0x2000;

/// Why an image was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeError {
    /// goblin could not parse the headers.
    Malformed(String),
    UnsupportedMachine(u16),
    NoOptionalHeader,
    /// PE32 (32-bit) images are a non-goal (plan §1).
    NotPe32Plus(u16),
    BadSectionAlignment(u32),
    BadFileAlignment(u32),
    BadSizeOfImage(u32),
    BadSizeOfHeaders(u32),
    BadSectionCount(usize),
    /// A section's address is unaligned, overlaps another or the headers,
    /// or extends past `SizeOfImage`.
    BadSectionLayout {
        name: String,
    },
    /// A section's raw data lies outside the file.
    SectionDataOutOfFile {
        name: String,
    },
    /// Writable and executable at once (plan §8, invariant 3).
    WriteExecuteSection {
        name: String,
    },
    BadEntryPoint(u32),
    BadDataDirectory {
        index: usize,
    },
}

impl fmt::Display for PeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PeError::Malformed(s) => write!(f, "malformed PE: {s}"),
            PeError::UnsupportedMachine(m) => write!(f, "unsupported machine {m:#06x} (x86-64 only)"),
            PeError::NoOptionalHeader => f.write_str("missing optional header"),
            PeError::NotPe32Plus(m) => write!(f, "optional header magic {m:#06x}: only PE32+ (64-bit) is supported"),
            PeError::BadSectionAlignment(a) => write!(f, "SectionAlignment {a:#x} must be a power of two >= 4096"),
            PeError::BadFileAlignment(a) => {
                write!(f, "FileAlignment {a:#x} must be a power of two in 512..=SectionAlignment")
            }
            PeError::BadSizeOfImage(s) => write!(f, "SizeOfImage {s:#x} is invalid"),
            PeError::BadSizeOfHeaders(s) => write!(f, "SizeOfHeaders {s:#x} is invalid"),
            PeError::BadSectionCount(n) => write!(f, "{n} sections (expected 1..={MAX_SECTIONS})"),
            PeError::BadSectionLayout { name } => write!(f, "section {name:?} has an invalid layout"),
            PeError::SectionDataOutOfFile { name } => write!(f, "section {name:?} raw data is outside the file"),
            PeError::WriteExecuteSection { name } => write!(f, "section {name:?} is writable and executable"),
            PeError::BadEntryPoint(rva) => write!(f, "entry point {rva:#x} is not in an executable section"),
            PeError::BadDataDirectory { index } => write!(f, "data directory {index} is outside the image"),
        }
    }
}

impl std::error::Error for PeError {}

/// Page protection derived from section characteristics. Never W+X.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prot {
    pub read: bool,
    pub write: bool,
    pub execute: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub name: String,
    pub rva: u32,
    /// Effective in-memory size (`VirtualSize`, or `SizeOfRawData` if zero).
    pub virtual_size: u32,
    pub raw_offset: u32,
    pub raw_size: u32,
    pub characteristics: u32,
    pub prot: Prot,
}

/// An RVA range from the data directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dir {
    pub rva: u32,
    pub size: u32,
}

/// Data directories the loader uses (indexes per the PE spec).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dirs {
    pub export: Option<Dir>,
    pub import: Option<Dir>,
    pub exception: Option<Dir>,
    pub base_reloc: Option<Dir>,
    pub tls: Option<Dir>,
    pub load_config: Option<Dir>,
    pub iat: Option<Dir>,
    pub delay_import: Option<Dir>,
    pub clr: Option<Dir>,
}

/// A validated PE32+ image description.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub is_dll: bool,
    pub preferred_base: u64,
    pub entry_rva: u32,
    pub size_of_image: u32,
    pub size_of_headers: u32,
    pub section_alignment: u32,
    pub file_alignment: u32,
    pub subsystem: u16,
    pub dll_characteristics: u16,
    pub stack_reserve: u64,
    pub stack_commit: u64,
    pub sections: Vec<Section>,
    pub dirs: Dirs,
}

fn align_up(v: u64, a: u64) -> u64 {
    v.div_ceil(a) * a
}

fn section_name(raw: &[u8; 8]) -> String {
    let end = raw.iter().position(|&b| b == 0).unwrap_or(8);
    String::from_utf8_lossy(&raw[..end]).into_owned()
}

/// Parse and validate a PE32+ x86-64 image.
pub fn parse(bytes: &[u8]) -> Result<Image, PeError> {
    let header = Header::parse(bytes).map_err(|e| PeError::Malformed(e.to_string()))?;
    let coff = header.coff_header;
    if coff.machine != COFF_MACHINE_X86_64 {
        return Err(PeError::UnsupportedMachine(coff.machine));
    }
    let opt = header.optional_header.ok_or(PeError::NoOptionalHeader)?;
    if opt.standard_fields.magic != MAGIC_64 {
        return Err(PeError::NotPe32Plus(opt.standard_fields.magic));
    }
    let w = opt.windows_fields;

    let sa = w.section_alignment;
    if sa < PAGE_SIZE || !sa.is_power_of_two() {
        return Err(PeError::BadSectionAlignment(sa));
    }
    let fa = w.file_alignment;
    if fa < 512 || !fa.is_power_of_two() || fa > sa {
        return Err(PeError::BadFileAlignment(fa));
    }
    let size_of_image = w.size_of_image;
    if size_of_image == 0 || size_of_image > MAX_IMAGE_SIZE {
        return Err(PeError::BadSizeOfImage(size_of_image));
    }
    let size_of_headers = w.size_of_headers;
    if size_of_headers == 0 || size_of_headers > size_of_image || size_of_headers as usize > bytes.len() {
        return Err(PeError::BadSizeOfHeaders(size_of_headers));
    }

    let n = coff.number_of_sections as usize;
    if n == 0 || n > MAX_SECTIONS {
        return Err(PeError::BadSectionCount(n));
    }
    let mut off = header.dos_header.pe_pointer as usize
        + 4
        + goblin::pe::header::SIZEOF_COFF_HEADER
        + coff.size_of_optional_header as usize;
    let table = coff.sections(bytes, &mut off).map_err(|e| PeError::Malformed(e.to_string()))?;

    let mut sections = Vec::with_capacity(n);
    // The first section may not overlap the (aligned) headers.
    let mut next_free = align_up(size_of_headers as u64, sa as u64);
    for s in &table {
        let name = s.real_name.clone().unwrap_or_else(|| section_name(&s.name));
        let bad_layout = || PeError::BadSectionLayout { name: name.clone() };
        let vsize = if s.virtual_size == 0 { s.size_of_raw_data } else { s.virtual_size };
        let rva = s.virtual_address as u64;
        let end = rva + vsize as u64; // u32 + u32 cannot overflow u64
        if !rva.is_multiple_of(sa as u64) || rva < next_free || end > size_of_image as u64 || vsize == 0 {
            return Err(bad_layout());
        }
        next_free = align_up(end, sa as u64);
        if s.size_of_raw_data != 0 {
            let raw_end = s.pointer_to_raw_data as u64 + s.size_of_raw_data as u64;
            if raw_end > bytes.len() as u64 {
                return Err(PeError::SectionDataOutOfFile { name });
            }
        }
        let c = s.characteristics;
        let prot = Prot {
            read: c & IMAGE_SCN_MEM_READ != 0,
            write: c & IMAGE_SCN_MEM_WRITE != 0,
            execute: c & IMAGE_SCN_MEM_EXECUTE != 0,
        };
        if prot.write && prot.execute {
            return Err(PeError::WriteExecuteSection { name });
        }
        sections.push(Section {
            name,
            rva: s.virtual_address,
            virtual_size: vsize,
            raw_offset: s.pointer_to_raw_data,
            raw_size: s.size_of_raw_data,
            characteristics: c,
            prot,
        });
    }

    let entry_rva = opt.standard_fields.address_of_entry_point;
    let is_dll = coff.characteristics & IMAGE_FILE_DLL != 0;
    if entry_rva != 0 || !is_dll {
        let ok = sections
            .iter()
            .any(|s| s.prot.execute && entry_rva >= s.rva && (entry_rva as u64) < s.rva as u64 + s.virtual_size as u64);
        if !ok {
            return Err(PeError::BadEntryPoint(entry_rva));
        }
    }

    let dd = &opt.data_directories;
    let dir = |index: usize, d: Option<&goblin::pe::data_directories::DataDirectory>| -> Result<Option<Dir>, PeError> {
        match d {
            Some(d) if d.virtual_address != 0 || d.size != 0 => {
                if d.virtual_address as u64 + d.size as u64 > size_of_image as u64 {
                    return Err(PeError::BadDataDirectory { index });
                }
                Ok(Some(Dir { rva: d.virtual_address, size: d.size }))
            }
            _ => Ok(None),
        }
    };
    let dirs = Dirs {
        export: dir(0, dd.get_export_table())?,
        import: dir(1, dd.get_import_table())?,
        exception: dir(3, dd.get_exception_table())?,
        base_reloc: dir(5, dd.get_base_relocation_table())?,
        tls: dir(9, dd.get_tls_table())?,
        load_config: dir(10, dd.get_load_config_table())?,
        iat: dir(12, dd.get_import_address_table())?,
        delay_import: dir(13, dd.get_delay_import_descriptor())?,
        clr: dir(14, dd.get_clr_runtime_header())?,
    };

    Ok(Image {
        is_dll,
        preferred_base: w.image_base,
        entry_rva,
        size_of_image,
        size_of_headers,
        section_alignment: sa,
        file_alignment: fa,
        subsystem: w.subsystem,
        dll_characteristics: w.dll_characteristics,
        stack_reserve: w.size_of_stack_reserve,
        stack_commit: w.size_of_stack_commit,
        sections,
        dirs,
    })
}

/// Lay out a validated image: a zeroed buffer of `SizeOfImage` bytes with
/// the headers at offset 0 and each section's raw data at its RVA. Only
/// `min(SizeOfRawData, VirtualSize)` bytes are copied, as Windows does.
pub fn map(bytes: &[u8], image: &Image) -> Vec<u8> {
    let mut out = vec![0u8; image.size_of_image as usize];
    let h = image.size_of_headers as usize;
    out[..h].copy_from_slice(&bytes[..h]);
    for s in &image.sections {
        let n = s.raw_size.min(s.virtual_size) as usize;
        let (src, dst) = (s.raw_offset as usize, s.rva as usize);
        out[dst..dst + n].copy_from_slice(&bytes[src..src + n]);
    }
    out
}

/// A stable, human-readable summary used by golden tests and `minwine inspect`.
pub fn describe(image: &Image) -> String {
    use std::fmt::Write as _;
    let mut s = String::new();
    let _ = writeln!(s, "kind            {}", if image.is_dll { "dll" } else { "exe" });
    let _ = writeln!(s, "preferred_base  {:#x}", image.preferred_base);
    let _ = writeln!(s, "entry_rva       {:#x}", image.entry_rva);
    let _ = writeln!(s, "size_of_image   {:#x}", image.size_of_image);
    let _ = writeln!(s, "size_of_headers {:#x}", image.size_of_headers);
    let _ = writeln!(s, "alignment       section={:#x} file={:#x}", image.section_alignment, image.file_alignment);
    let _ = writeln!(s, "subsystem       {}", image.subsystem);
    let _ = writeln!(s, "dll_chars       {:#06x}", image.dll_characteristics);
    let _ = writeln!(s, "stack           reserve={:#x} commit={:#x}", image.stack_reserve, image.stack_commit);
    for sec in &image.sections {
        let p = sec.prot;
        let _ = writeln!(
            s,
            "section {:<8} rva={:#07x} vsize={:#07x} raw={:#07x}+{:#07x} {}{}{}",
            sec.name,
            sec.rva,
            sec.virtual_size,
            sec.raw_offset,
            sec.raw_size,
            if p.read { 'r' } else { '-' },
            if p.write { 'w' } else { '-' },
            if p.execute { 'x' } else { '-' },
        );
    }
    let d = &image.dirs;
    for (name, dir) in [
        ("export", d.export),
        ("import", d.import),
        ("exception", d.exception),
        ("base_reloc", d.base_reloc),
        ("tls", d.tls),
        ("load_config", d.load_config),
        ("iat", d.iat),
        ("delay_import", d.delay_import),
        ("clr", d.clr),
    ] {
        if let Some(x) = dir {
            let _ = writeln!(s, "dir {name:<12} rva={:#07x} size={:#x}", x.rva, x.size);
        }
    }
    s
}

#[cfg(test)]
mod builder;
#[cfg(test)]
mod tests;
