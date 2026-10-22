//! PE32+ images: parse, validate, lay out (plan M1).
//!
//! The parser runs in the guest process (plan §2): it is compatibility code,
//! not part of the security boundary. It still rejects anything malformed
//! with an explicit error, because silent acceptance turns into confusing
//! loader bugs later, and it is a fuzzing target.
//!
//! - [`parse`]: header and section-table validation.
//! - [`map`]: lay the image out in a zeroed buffer of `SizeOfImage` bytes.
//!   Everything below works on that buffer, where an RVA is an offset.
//! - [`relocate`]: apply `.reloc` (DIR64 and ABSOLUTE only) for any base.
//! - [`exports`], [`imports`], [`tls`]: the export, import and TLS
//!   directories. Binding imports against other modules is the loader's job
//!   (`crates/loader`); [`write_u64`] patches an IAT slot.
//!
//! Delay-load imports are never parsed or bound here: the image's own
//! `__delayLoadHelper2` resolves them (plan M1).

use std::fmt;

use goblin::pe::header::{COFF_MACHINE_X86_64, Header};
use goblin::pe::optional_header::MAGIC_64;
use goblin::pe::section_table::{IMAGE_SCN_MEM_EXECUTE, IMAGE_SCN_MEM_READ, IMAGE_SCN_MEM_WRITE};

mod exports;
mod imports;
mod reloc;
mod tls;

pub use exports::{ExportTarget, Exports, Forwarder, exports};
pub use imports::{Import, ImportDll, imports};
pub use reloc::{REL_ABSOLUTE, REL_DIR64, reloc_sites, relocate};
pub use tls::{MAX_TLS_CALLBACKS, Tls, tls};

/// Upper bound on `SizeOfImage` we accept (2 GiB).
pub const MAX_IMAGE_SIZE: u32 = 0x8000_0000;
/// Windows' limit on the number of sections.
pub const MAX_SECTIONS: usize = 96;
pub const PAGE_SIZE: u32 = 0x1000;
/// Image bases are multiples of the 64 KiB allocation granularity.
pub const ALLOCATION_GRANULARITY: u64 = 0x1_0000;
/// Longest export, import or forwarder name we accept.
pub const MAX_NAME_LEN: usize = 4096;

const IMAGE_FILE_RELOCS_STRIPPED: u16 = 0x0001;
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
    /// `SectionAlignment` below the 4 KiB page size.
    SectionAlignmentTooSmall(u32),
    /// `SectionAlignment` not a power of two.
    BadSectionAlignment(u32),
    BadFileAlignment(u32),
    BadSizeOfImage(u32),
    BadSizeOfHeaders(u32),
    BadSectionCount(usize),
    /// A section's address is not a multiple of `SectionAlignment`, or its
    /// size is zero.
    BadSectionLayout {
        name: String,
    },
    /// A section starts before the previous one (or the headers) ends.
    SectionOverlap {
        name: String,
    },
    /// A section extends past `SizeOfImage`.
    SectionOutOfImage {
        name: String,
    },
    /// An address plus a size does not fit in 32 bits.
    SizeOverflow {
        what: String,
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
    /// A load address that is not 64 KiB aligned, or where the image would
    /// wrap the address space.
    BadImageBase(u64),
    /// The image must move but has `IMAGE_FILE_RELOCS_STRIPPED` set.
    RelocsStripped,
    /// A base relocation block header is truncated or has a bad size.
    BadRelocBlock {
        rva: u32,
    },
    /// A relocation type other than ABSOLUTE or DIR64.
    UnsupportedRelocType {
        kind: u8,
        rva: u32,
    },
    /// A DIR64 site whose 8 bytes are not all inside the image.
    RelocOutOfImage {
        rva: u32,
    },
    BadExportDirectory {
        reason: &'static str,
    },
    /// A (non-forwarder) export RVA outside the image.
    ExportOutOfImage {
        ordinal: u16,
    },
    /// A forwarder string that is not `dll.Name` or `dll.#ordinal`.
    BadForwarder {
        ordinal: u16,
    },
    BadImportDirectory {
        reason: &'static str,
    },
    BadTlsDirectory {
        reason: &'static str,
    },
    /// A name that is unterminated, too long, empty or not printable ASCII.
    BadName {
        rva: u32,
    },
}

impl fmt::Display for PeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PeError::Malformed(s) => write!(f, "malformed PE: {s}"),
            PeError::UnsupportedMachine(m) => write!(f, "unsupported machine {m:#06x} (x86-64 only)"),
            PeError::NoOptionalHeader => f.write_str("missing optional header"),
            PeError::NotPe32Plus(m) => write!(f, "optional header magic {m:#06x}: only PE32+ (64-bit) is supported"),
            PeError::SectionAlignmentTooSmall(a) => write!(f, "SectionAlignment {a:#x} is below the 4096-byte page"),
            PeError::BadSectionAlignment(a) => write!(f, "SectionAlignment {a:#x} must be a power of two"),
            PeError::BadFileAlignment(a) => {
                write!(f, "FileAlignment {a:#x} must be a power of two in 512..=SectionAlignment")
            }
            PeError::BadSizeOfImage(s) => write!(f, "SizeOfImage {s:#x} is invalid"),
            PeError::BadSizeOfHeaders(s) => write!(f, "SizeOfHeaders {s:#x} is invalid"),
            PeError::BadSectionCount(n) => write!(f, "{n} sections (expected 1..={MAX_SECTIONS})"),
            PeError::BadSectionLayout { name } => write!(f, "section {name:?} is unaligned or empty"),
            PeError::SectionOverlap { name } => write!(f, "section {name:?} overlaps the headers or another section"),
            PeError::SectionOutOfImage { name } => write!(f, "section {name:?} extends past SizeOfImage"),
            PeError::SizeOverflow { what } => write!(f, "{what} overflows 32 bits"),
            PeError::SectionDataOutOfFile { name } => write!(f, "section {name:?} raw data is outside the file"),
            PeError::WriteExecuteSection { name } => write!(f, "section {name:?} is writable and executable"),
            PeError::BadEntryPoint(rva) => write!(f, "entry point {rva:#x} is not in an executable section"),
            PeError::BadDataDirectory { index } => write!(f, "data directory {index} is outside the image"),
            PeError::BadImageBase(b) => write!(f, "cannot load at {b:#x}: not 64 KiB aligned or wraps"),
            PeError::RelocsStripped => f.write_str("the image must be relocated but its relocations are stripped"),
            PeError::BadRelocBlock { rva } => write!(f, "base relocation block at {rva:#x} is malformed"),
            PeError::UnsupportedRelocType { kind, rva } => {
                write!(f, "relocation type {kind} at {rva:#x} is not supported")
            }
            PeError::RelocOutOfImage { rva } => write!(f, "relocation site {rva:#x} is outside the image"),
            PeError::BadExportDirectory { reason } => write!(f, "export directory: {reason}"),
            PeError::ExportOutOfImage { ordinal } => write!(f, "export ordinal {ordinal} points outside the image"),
            PeError::BadForwarder { ordinal } => write!(f, "export ordinal {ordinal} has a malformed forwarder"),
            PeError::BadImportDirectory { reason } => write!(f, "import directory: {reason}"),
            PeError::BadTlsDirectory { reason } => write!(f, "TLS directory: {reason}"),
            PeError::BadName { rva } => write!(f, "name at {rva:#x} is malformed"),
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
    /// `IMAGE_FILE_RELOCS_STRIPPED`: the image can only load at its
    /// preferred base.
    pub relocs_stripped: bool,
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
    if sa < PAGE_SIZE {
        return Err(PeError::SectionAlignmentTooSmall(sa));
    }
    if !sa.is_power_of_two() {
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
        let vsize = if s.virtual_size == 0 { s.size_of_raw_data } else { s.virtual_size };
        let rva = s.virtual_address;
        if !rva.is_multiple_of(sa) || vsize == 0 {
            return Err(PeError::BadSectionLayout { name });
        }
        let end = rva
            .checked_add(vsize)
            .ok_or_else(|| PeError::SizeOverflow { what: format!("section {name:?} VirtualAddress + VirtualSize") })?;
        if (rva as u64) < next_free {
            return Err(PeError::SectionOverlap { name });
        }
        if end > size_of_image {
            return Err(PeError::SectionOutOfImage { name });
        }
        next_free = align_up(end as u64, sa as u64);
        if s.size_of_raw_data != 0 {
            let raw_end = s.pointer_to_raw_data.checked_add(s.size_of_raw_data).ok_or_else(|| {
                PeError::SizeOverflow { what: format!("section {name:?} PointerToRawData + SizeOfRawData") }
            })?;
            if raw_end as usize > bytes.len() {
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
                let end = d
                    .virtual_address
                    .checked_add(d.size)
                    .ok_or_else(|| PeError::SizeOverflow { what: format!("data directory {index}") })?;
                if end > size_of_image {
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
        relocs_stripped: coff.characteristics & IMAGE_FILE_RELOCS_STRIPPED != 0,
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
        // No raw data (bss): `PointerToRawData` is meaningless and unchecked.
        if n == 0 {
            continue;
        }
        let (src, dst) = (s.raw_offset as usize, s.rva as usize);
        out[dst..dst + n].copy_from_slice(&bytes[src..src + n]);
    }
    out
}

/// What an import or a forwarder asks for: an export name or an ordinal.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Symbol {
    Name(String),
    Ordinal(u16),
}

impl fmt::Display for Symbol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Symbol::Name(n) => f.write_str(n),
            Symbol::Ordinal(o) => write!(f, "#{o}"),
        }
    }
}

/// Write an IAT slot (8 bytes, little-endian) of a mapped image.
pub fn write_iat_slot(mapped: &mut [u8], rva: u32, value: u64) -> Result<(), PeError> {
    let slot = mapped
        .get_mut(rva as usize..)
        .and_then(|t| t.get_mut(..8))
        .ok_or(PeError::BadImportDirectory { reason: "IAT slot outside the image" })?;
    slot.copy_from_slice(&value.to_le_bytes());
    Ok(())
}

// Bounds-checked readers over a mapped image (RVA == offset).

fn bytes_at(m: &[u8], rva: u32, len: usize) -> Option<&[u8]> {
    m.get(rva as usize..)?.get(..len)
}

fn u16_at(m: &[u8], rva: u32) -> Option<u16> {
    bytes_at(m, rva, 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
}

fn u32_at(m: &[u8], rva: u32) -> Option<u32> {
    bytes_at(m, rva, 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn u64_at(m: &[u8], rva: u32) -> Option<u64> {
    let b = bytes_at(m, rva, 8)?;
    Some(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
}

/// A NUL-terminated, non-empty name of printable ASCII, at most
/// [`MAX_NAME_LEN`] bytes.
fn name_at(m: &[u8], rva: u32) -> Result<String, PeError> {
    let bad = PeError::BadName { rva };
    let tail = m.get(rva as usize..).ok_or(bad.clone())?;
    let len = tail.iter().take(MAX_NAME_LEN + 1).position(|&b| b == 0).ok_or(bad.clone())?;
    let s = &tail[..len];
    if s.is_empty() || !s.iter().all(u8::is_ascii_graphic) {
        return Err(bad);
    }
    Ok(s.iter().map(|&b| b as char).collect())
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
