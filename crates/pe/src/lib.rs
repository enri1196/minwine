//! PE32+ images: parse, validate, lay out (plan M1).
//!
//! The parser runs in the guest process (plan §2): it is compatibility code,
//! not part of the security boundary. It still rejects anything malformed
//! with an explicit error, because silent acceptance turns into confusing
//! loader bugs later, and it is a fuzzing target.
//!
//! - [`parse`]: header and section-table validation for the loader
//!   (PE32+ x86-64); [`parse_x86`]: the same for a 32-bit (i386, PE32)
//!   image, which only a 32-bit process loads (WoW64, D1125, D1126).
//! - [`parse_image_file`]: the memory manager's validation for an image
//!   section (`SEC_IMAGE`, D445): any machine Windows knows, PE32 or PE32+.
//! - [`map`]: lay the image out in a zeroed buffer of `SizeOfImage` bytes,
//!   by [`layout`], which image sections share; [`page_protections`]: the
//!   protection of each page of the laid-out image.
//!   Everything below works on that buffer, where an RVA is an offset.
//! - [`relocate`]: apply `.reloc` for any base: DIR64 and ABSOLUTE for
//!   PE32+, HIGHLOW and ABSOLUTE for PE32.
//! - [`managed`]: .NET Framework images, and the PE32+ form of an AnyCPU one.
//! - [`exports`], [`imports`], [`tls`]: the export, import and TLS
//!   directories. Binding imports against other modules is the loader's job
//!   (`crates/loader`); [`write_iat_slot`] and [`write_iat_slot32`] patch
//!   an IAT slot of a PE32+ or a PE32 image. They read any [`ImageBytes`]:
//!   a laid-out image, or its file ([`FileBytes`]).
//!
//! Delay-load imports are never parsed or bound here: the image's own
//! `__delayLoadHelper2` resolves them (plan M1).

use std::fmt;

use goblin::pe::header::{COFF_MACHINE_X86_64, Header};
use goblin::pe::optional_header::{MAGIC_32, MAGIC_64};
use goblin::pe::section_table::{IMAGE_SCN_MEM_EXECUTE, IMAGE_SCN_MEM_READ, IMAGE_SCN_MEM_WRITE};
use nt_types::abi::SectionImageInformation;

mod bytes;
mod exports;
mod headers;
mod imports;
pub mod managed;
mod reloc;
mod tls;

/// The resource reader and writer, shared with the guest DLLs through
/// `pe_core` (D682 item 5).
pub use pe_core::{resource_file, resource_write};

pub use bytes::{FileBytes, ImageBytes, bytes_at};
pub use exports::{ExportTarget, Exports, Forwarder, exports};
pub use headers::{ABSENT_DLL_BASE, absent_dll_image, has_pe_signature, synthetic_header, synthetic_header32};
pub use imports::{Import, ImportDll, imports};
pub use reloc::{REL_ABSOLUTE, REL_DIR64, REL_HIGHLOW, reloc_sites, relocate};
pub use tls::{MAX_TLS_CALLBACKS, Tls, tls};

/// The largest `SizeOfImage` accepted. Windows refuses 0x7FFFF000 and
/// above (`STATUS_INVALID_IMAGE_FORMAT` for an image section, 193 for a
/// load or a process; native run 48995863837, `m11_large_image_probe`);
/// 0x10012000 loads there. That a size one page below loads is inferred
/// (D840, amends D831).
pub const MAX_IMAGE_SIZE: u32 = 0x7FFF_E000;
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
    /// An x86-64 image whose optional header is not PE32+.
    NotPe32Plus(u16),
    /// An i386 image whose optional header is not PE32 (D1126).
    NotPe32(u16),
    /// An optional header magic that does not match the machine (image
    /// sections, D445).
    BadMagic {
        machine: u16,
        magic: u16,
    },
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
            PeError::UnsupportedMachine(m) => write!(f, "unsupported machine {m:#06x}"),
            PeError::NoOptionalHeader => f.write_str("missing optional header"),
            PeError::NotPe32Plus(m) => write!(f, "optional header magic {m:#06x}: an x86-64 image must be PE32+"),
            PeError::NotPe32(m) => write!(f, "optional header magic {m:#06x}: an i386 image must be PE32"),
            PeError::BadMagic { machine, magic } => {
                write!(f, "optional header magic {magic:#06x} does not match machine {machine:#06x}")
            }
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
            PeError::BadEntryPoint(rva) => write!(f, "entry point {rva:#x} is not in an executable section"),
            PeError::BadDataDirectory { index } => write!(f, "data directory {index} is outside the image"),
            PeError::BadImageBase(b) => {
                write!(f, "cannot load at {b:#x}: not 64 KiB aligned, or the image would wrap or end past 4 GiB (PE32)")
            }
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

/// Page protection derived from section characteristics; may be W+X (D98).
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
    /// `None` also for one outside the image, which refuses no image: it
    /// only has no resources (D1625).
    pub resource: Option<Dir>,
    pub exception: Option<Dir>,
    pub base_reloc: Option<Dir>,
    pub tls: Option<Dir>,
    pub load_config: Option<Dir>,
    pub iat: Option<Dir>,
    pub delay_import: Option<Dir>,
    pub clr: Option<Dir>,
}

/// A validated image description: PE32+ x86-64 from [`parse`], PE32 i386
/// from [`parse_x86`], any machine Windows knows from [`parse_image_file`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// `FileHeader.Machine`.
    pub machine: u16,
    /// PE32+ (optional header magic 0x20B) rather than PE32 (0x10B).
    pub pe32plus: bool,
    /// `FileHeader.Characteristics`.
    pub characteristics: u16,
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
    /// `SizeOfCode`, `CheckSum` and `LoaderFlags`.
    pub size_of_code: u32,
    pub checksum: u32,
    pub loader_flags: u32,
    /// (major, minor) operating-system and subsystem versions.
    pub os_version: (u16, u16),
    pub subsystem_version: (u16, u16),
    pub sections: Vec<Section>,
    pub dirs: Dirs,
}

impl Image {
    /// `SectionAlignment` below the page size: Windows maps such an image
    /// flat (file offset = RVA), which only image sections accept.
    pub fn mapped_flat(&self) -> bool {
        self.section_alignment < PAGE_SIZE
    }
}

/// `IMAGE_FILE_MACHINE_*` values of the machines Windows knows (image
/// sections, D445).
pub const MACHINE_I386: u16 = 0x014C;
pub const MACHINE_ARMNT: u16 = 0x01C4;
pub const MACHINE_AMD64: u16 = 0x8664;
pub const MACHINE_ARM64: u16 = 0xAA64;

/// Why a file cannot back an image section (D445).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageFileError {
    /// The file is empty.
    Empty,
    /// No `MZ`, or no `PE\0\0` signature at `e_lfanew` (D281's rule).
    NotPe,
    /// A PE signature with headers the memory manager refuses.
    Bad(PeError),
}

/// Which checks [`parse_with`] runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// The loader: PE32+ x86-64 only, entry point and data directories
    /// checked.
    Loader,
    /// The loader of a 32-bit process: PE32 i386 only, the same checks as
    /// [`Mode::Loader`] (D1126).
    LoaderX86,
    /// An image section: any machine Windows knows, PE32 or PE32+, flat
    /// images, no entry point check, data directories past the image
    /// ignored.
    Section,
}

fn align_up(v: u64, a: u64) -> u64 {
    v.div_ceil(a) * a
}

fn section_name(raw: &[u8; 8]) -> String {
    let end = raw.iter().position(|&b| b == 0).unwrap_or(8);
    String::from_utf8_lossy(&raw[..end]).into_owned()
}

/// Parse and validate a PE32+ x86-64 image. A 32-bit image is
/// `UnsupportedMachine`: a 64-bit process never loads one.
pub fn parse(bytes: &[u8]) -> Result<Image, PeError> {
    parse_with(bytes, bytes.len(), Mode::Loader)
}

/// [`parse`] of a file of `file_len` bytes from its first bytes alone. The
/// answer is [`parse`]'s of the whole file, but an error may only mean that
/// the headers go on past `start`: ask [`parse`] then (D1064).
pub fn parse_start(start: &[u8], file_len: usize) -> Result<Image, PeError> {
    parse_with(start, file_len, Mode::Loader)
}

/// Parse and validate a PE32 i386 image for a 32-bit process (WoW64,
/// D1126), with the loader's checks. Any other machine is
/// `UnsupportedMachine`.
pub fn parse_x86(bytes: &[u8]) -> Result<Image, PeError> {
    parse_with(bytes, bytes.len(), Mode::LoaderX86)
}

/// Parse and validate a file as the memory manager does for an image
/// section (D445): `MZ` and a `PE\0\0` signature at `e_lfanew`, then the
/// headers. Machines i386, ARMNT, x86-64 and ARM64 with the matching
/// optional header (PE32 for the 32-bit ones, PE32+ for the others).
/// A `SectionAlignment` below the page size needs `FileAlignment` equal to
/// it (the PE format's rule) and maps the image flat.
pub fn parse_image_file(bytes: &[u8]) -> Result<Image, ImageFileError> {
    if bytes.is_empty() {
        return Err(ImageFileError::Empty);
    }
    if bytes.len() < 0x40 || &bytes[..2] != b"MZ" {
        return Err(ImageFileError::NotPe);
    }
    if !has_pe_signature(bytes) {
        return Err(ImageFileError::NotPe);
    }
    parse_with(bytes, bytes.len(), Mode::Section).map_err(ImageFileError::Bad)
}

fn parse_with(bytes: &[u8], file_len: usize, mode: Mode) -> Result<Image, PeError> {
    let header = Header::parse(bytes).map_err(|e| PeError::Malformed(e.to_string()))?;
    let coff = header.coff_header;
    let wide = match (mode, coff.machine) {
        (Mode::Loader, COFF_MACHINE_X86_64) => true,
        (Mode::LoaderX86, MACHINE_I386) => false,
        (Mode::Section, MACHINE_AMD64 | MACHINE_ARM64) => true,
        (Mode::Section, MACHINE_I386 | MACHINE_ARMNT) => false,
        _ => return Err(PeError::UnsupportedMachine(coff.machine)),
    };
    let opt = header.optional_header.ok_or(PeError::NoOptionalHeader)?;
    let magic = opt.standard_fields.magic;
    match mode {
        Mode::Loader if magic != MAGIC_64 => return Err(PeError::NotPe32Plus(magic)),
        Mode::LoaderX86 if magic != MAGIC_32 => return Err(PeError::NotPe32(magic)),
        Mode::Section if magic != if wide { MAGIC_64 } else { MAGIC_32 } => {
            return Err(PeError::BadMagic { machine: coff.machine, magic });
        }
        _ => {}
    }
    let w = opt.windows_fields;

    let sa = w.section_alignment;
    let fa = w.file_alignment;
    if sa < PAGE_SIZE {
        // The PE format: below the page size, FileAlignment must match.
        if mode != Mode::Section || sa == 0 || !sa.is_power_of_two() || fa != sa {
            return Err(PeError::SectionAlignmentTooSmall(sa));
        }
    } else {
        if !sa.is_power_of_two() {
            return Err(PeError::BadSectionAlignment(sa));
        }
        if fa < 512 || !fa.is_power_of_two() || fa > sa {
            return Err(PeError::BadFileAlignment(fa));
        }
    }
    let size_of_image = w.size_of_image;
    if size_of_image == 0 || size_of_image > MAX_IMAGE_SIZE {
        return Err(PeError::BadSizeOfImage(size_of_image));
    }
    let size_of_headers = w.size_of_headers;
    if size_of_headers == 0 || size_of_headers > size_of_image || size_of_headers as usize > file_len {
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
            if raw_end as usize > file_len {
                return Err(PeError::SectionDataOutOfFile { name });
            }
        }
        let c = s.characteristics;
        let prot = Prot {
            read: c & IMAGE_SCN_MEM_READ != 0,
            write: c & IMAGE_SCN_MEM_WRITE != 0,
            execute: c & IMAGE_SCN_MEM_EXECUTE != 0,
        };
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
    // The memory manager does not look at the entry point. The loader only
    // needs it inside the image: it calls it whatever the page's protection,
    // and a non-executable page faults in the program, where its own
    // handler may catch the fault (preloader.dll's entry is `ud2` in
    // .rdata with a handler in .pdata, D970). That an entry past the image
    // is refused is inferred.
    if mode != Mode::Section && (entry_rva != 0 || !is_dll) && entry_rva >= size_of_image {
        return Err(PeError::BadEntryPoint(entry_rva));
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
                    if mode == Mode::Section {
                        return Ok(None);
                    }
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
        resource: dir(2, dd.get_resource_table()).ok().flatten(),
        exception: dir(3, dd.get_exception_table())?,
        base_reloc: dir(5, dd.get_base_relocation_table())?,
        tls: dir(9, dd.get_tls_table())?,
        load_config: dir(10, dd.get_load_config_table())?,
        iat: dir(12, dd.get_import_address_table())?,
        delay_import: dir(13, dd.get_delay_import_descriptor())?,
        clr: dir(14, dd.get_clr_runtime_header())?,
    };

    Ok(Image {
        machine: coff.machine,
        pe32plus: wide,
        characteristics: coff.characteristics,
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
        size_of_code: opt.standard_fields.size_of_code as u32,
        checksum: w.check_sum,
        loader_flags: w.loader_flags,
        os_version: (w.major_operating_system_version, w.minor_operating_system_version),
        subsystem_version: (w.major_subsystem_version, w.minor_subsystem_version),
        sections,
        dirs,
    })
}

/// How many of a section's raw bytes an image holds (D901): `SizeOfRawData`,
/// at most `VirtualSize` rounded up to the `SectionAlignment` and never past
/// `SizeOfImage`. Native run 49801712176 shows the file's bytes past
/// `VirtualSize` up to the next page (`SectionAlignment` 0x1000); rounding
/// to a larger `SectionAlignment` is inferred. `VirtualSize` 0 stands for
/// the raw size ([`Section::virtual_size`]), so such a section copies all of
/// it. Sections cannot overlap ([`parse`] puts each at or past the previous
/// one's rounded end), so a copy never reaches the next section's bytes.
fn mapped_raw_len(image: &Image, s: &Section) -> u32 {
    let rounded = align_up(s.virtual_size as u64, image.section_alignment as u64);
    let room = image.size_of_image.saturating_sub(s.rva) as u64;
    (s.raw_size as u64).min(rounded).min(room) as u32
}

/// Where an image's file bytes go when it is laid out: (offset in the
/// image, offset in the file, length), for a file of `file_len` bytes. The
/// headers at 0 and each section's raw bytes at its RVA, `SizeOfRawData`
/// of them up to `VirtualSize` rounded up to the `SectionAlignment` (D901,
/// native run 49801712176); an image mapped flat ([`Image::mapped_flat`])
/// is the file itself, up to `SizeOfImage`. Everything else is zero.
/// [`map`] and image sections (D445) both lay images out by this.
pub fn layout(image: &Image, file_len: usize) -> Vec<(usize, usize, usize)> {
    if image.mapped_flat() {
        return vec![(0, 0, file_len.min(image.size_of_image as usize))];
    }
    let mut plan = vec![(0, 0, image.size_of_headers as usize)];
    for s in &image.sections {
        let n = mapped_raw_len(image, s) as usize;
        // No raw data (bss): `PointerToRawData` is meaningless and unchecked.
        if n != 0 {
            plan.push((s.rva as usize, s.raw_offset as usize, n));
        }
    }
    plan
}

/// The `PAGE_*` values [`page_protections`] gives.
pub mod page {
    pub const NOACCESS: u32 = 0x01;
    pub const READONLY: u32 = 0x02;
    pub const WRITECOPY: u32 = 0x08;
    pub const EXECUTE: u32 = 0x10;
    pub const EXECUTE_READ: u32 = 0x20;
    pub const EXECUTE_WRITECOPY: u32 = 0x80;
}

/// The protection of a section's pages. Writable sections are
/// copy-on-write (`PAGE_WRITECOPY`, or `PAGE_EXECUTE_WRITECOPY` if also
/// executable), as Windows maps images (D98).
pub fn section_protection(p: Prot) -> u32 {
    match (p.read, p.write, p.execute) {
        (_, true, true) => page::EXECUTE_WRITECOPY,
        (_, true, false) => page::WRITECOPY,
        (true, false, true) => page::EXECUTE_READ,
        (false, false, true) => page::EXECUTE,
        (true, false, false) => page::READONLY,
        (false, false, false) => page::NOACCESS,
    }
}

/// The `PAGE_*` protection of every page of a laid-out image: headers and
/// gaps read-only, each section per its characteristics; an image mapped
/// flat is `PAGE_EXECUTE_WRITECOPY` throughout. The loader (D98) and image
/// sections (D445) share it.
pub fn page_protections(image: &Image) -> Vec<u32> {
    let pages = (image.size_of_image as u64).div_ceil(PAGE_SIZE as u64) as usize;
    if image.mapped_flat() {
        return vec![page::EXECUTE_WRITECOPY; pages];
    }
    let mut prot = vec![page::READONLY; pages];
    for s in &image.sections {
        let first = (s.rva as u64 / PAGE_SIZE as u64) as usize;
        let last = ((s.rva as u64 + s.virtual_size as u64).div_ceil(PAGE_SIZE as u64) as usize).min(pages);
        prot[first..last].fill(section_protection(s.prot));
    }
    prot
}

/// The file offset of `rva` in an image file: in the headers, or in the
/// raw data [`layout`] copies to a section.
pub fn file_offset(image: &Image, rva: u32) -> Option<usize> {
    if image.mapped_flat() || rva < image.size_of_headers {
        return Some(rva as usize);
    }
    image.sections.iter().find_map(|s| {
        let off = rva.checked_sub(s.rva)?;
        (off < mapped_raw_len(image, s)).then(|| s.raw_offset as usize + off as usize)
    })
}

/// An image section's facts (D445): what the memory manager keeps of an
/// image file, for the NT layer, which does not parse PE (D90).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SectionImage {
    /// `SizeOfImage` rounded up to a page.
    pub size: u64,
    /// [`layout`] of the file.
    pub layout: Vec<(usize, usize, usize)>,
    /// [`page_protections`], execute dropped for `SEC_IMAGE_NO_EXECUTE`.
    pub pages: Vec<u32>,
    pub preferred_base: u64,
    pub relocs_stripped: bool,
    pub machine: u16,
    /// `SECTION_IMAGE_INFORMATION` (x64), as `NtQuerySection` gives it.
    pub info: SectionImageInformation,
}

/// Validate an image file ([`parse_image_file`]) and give its section
/// facts, with execute dropped when `no_execute` (`SEC_IMAGE_NO_EXECUTE`).
pub fn section_image(bytes: &[u8], no_execute: bool) -> Result<SectionImage, ImageFileError> {
    let image = parse_image_file(bytes)?;
    let pages = page_protections(&image).into_iter().map(|p| if no_execute { drop_execute(p) } else { p }).collect();
    Ok(SectionImage {
        size: (image.size_of_image as u64).next_multiple_of(PAGE_SIZE as u64),
        layout: layout(&image, bytes.len()),
        pages,
        preferred_base: image.preferred_base,
        relocs_stripped: image.relocs_stripped,
        machine: image.machine,
        info: image_information(&image, bytes),
    })
}

/// The protection without execute rights (`SEC_IMAGE_NO_EXECUTE`).
fn drop_execute(p: u32) -> u32 {
    match p {
        page::EXECUTE | page::EXECUTE_READ => page::READONLY,
        page::EXECUTE_WRITECOPY => page::WRITECOPY,
        p => p,
    }
}

/// `SECTION_IMAGE_INFORMATION` from the headers (D445).
fn image_information(image: &Image, bytes: &[u8]) -> SectionImageInformation {
    use nt_types::section::image_flags as ii;
    const SCN_CNT_CODE: u32 = 0x20;
    let code = image.size_of_code != 0
        || image.sections.iter().any(|s| s.prot.execute || s.characteristics & SCN_CNT_CODE != 0);
    let mut flags = 0u8;
    if let Some(clr) = clr_flags(bytes, image) {
        if clr & managed::ILONLY != 0 {
            flags |= ii::COM_PLUS_IL_ONLY;
        }
        if clr & managed::PREFERRED_32BIT != 0 {
            flags |= ii::COM_PLUS_PREFER_32BIT;
        }
    }
    if image.mapped_flat() {
        flags |= ii::IMAGE_MAPPED_FLAT;
    }
    SectionImageInformation {
        transfer_address: image.preferred_base.wrapping_add(image.entry_rva as u64),
        maximum_stack_size: image.stack_reserve,
        committed_stack_size: image.stack_commit,
        sub_system_type: image.subsystem as u32,
        sub_system_minor_version: image.subsystem_version.1,
        sub_system_major_version: image.subsystem_version.0,
        major_operating_system_version: image.os_version.0,
        minor_operating_system_version: image.os_version.1,
        image_characteristics: image.characteristics,
        dll_characteristics: image.dll_characteristics,
        machine: image.machine,
        image_contains_code: code as u8,
        image_flags: flags,
        loader_flags: image.loader_flags,
        image_file_size: bytes.len().min(u32::MAX as usize) as u32,
        check_sum: image.checksum,
        ..Default::default()
    }
}

/// The `Flags` of the image's CLR (COR20) header, read from the file, if it
/// has one.
pub fn clr_flags(bytes: &[u8], image: &Image) -> Option<u32> {
    let d = image.dirs.clr?;
    let at = file_offset(image, d.rva.checked_add(16)?)?;
    let b = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Lay out a validated image: a zeroed buffer of `SizeOfImage` bytes with
/// the headers at offset 0 and each section's raw data at its RVA, as
/// [`layout`] places them: `SizeOfRawData` bytes, at most `VirtualSize`
/// rounded up to the `SectionAlignment` (D901, native run 49801712176).
pub fn map(bytes: &[u8], image: &Image) -> Vec<u8> {
    let mut out = vec![0u8; image.size_of_image as usize];
    for (dst, src, n) in layout(image, bytes.len()) {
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

/// Write an IAT slot (4 bytes, little-endian) of a mapped PE32 image. A
/// value above 4 GiB cannot be bound into a 32-bit image (D1124).
pub fn write_iat_slot32(mapped: &mut [u8], rva: u32, value: u64) -> Result<(), PeError> {
    let value = u32::try_from(value).map_err(|_| PeError::BadImportDirectory { reason: "IAT value above 4 GiB" })?;
    let slot = mapped
        .get_mut(rva as usize..)
        .and_then(|t| t.get_mut(..4))
        .ok_or(PeError::BadImportDirectory { reason: "IAT slot outside the image" })?;
    slot.copy_from_slice(&value.to_le_bytes());
    Ok(())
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
