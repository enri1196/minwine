//! The name in an assembly's metadata.

use core::mem::offset_of;

use pe_core::clr::{ILONLY, IMAGE_DIRECTORY_ENTRY_COM_DESCRIPTOR, ImageCor20Header};
use pe_core::image::{Format, IMAGE_DOS_SIGNATURE, IMAGE_NT_SIGNATURE, ImageHeaders};

use crate::name::{Arch, Key};

/// `COMIMAGE_FLAGS_32BITREQUIRED`.
const REQUIRED_32BIT: u32 = 0x2;

/// Why a file is no assembly to install.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// Not a managed image, or one without a manifest.
    NoAssembly,
    /// Its metadata does not hold together.
    Damaged,
}

/// What an assembly's manifest says it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Manifest<'a> {
    pub name: &'a str,
    /// Empty for a neutral one.
    pub culture: &'a str,
    pub version: [u16; 4],
    pub key: Key,
    /// `None` for one of .NET 1.0 and 1.1.
    pub arch: Option<Arch>,
    /// The runtime it was made for (`v2.0.50727`).
    pub runtime: &'a str,
    /// Is it of more files than this one?
    pub has_more_files: bool,
}

/// A cursor over little-endian fields.
#[derive(Clone, Copy)]
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(n)?;
        self.0 = tail;
        Some(head)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    /// An index of 2 bytes, or of 4.
    fn index(&mut self, wide: bool) -> Option<usize> {
        if wide { self.u32().map(|n| n as usize) } else { self.u16().map(usize::from) }
    }
}

/// `len` bytes of the file at an address of the image.
fn at_rva(file: &[u8], sections: impl Iterator<Item = [u32; 4]>, rva: u32, len: u32) -> Option<&[u8]> {
    let [start, _, raw, raw_size] = sections
        .into_iter()
        .find(|&[start, size, _, raw_size]| rva.checked_sub(start).is_some_and(|into| into < size.max(raw_size)))?;
    let into = rva - start;
    let end = into.checked_add(len).filter(|&end| end <= raw_size)?;
    file.get(raw.checked_add(into)? as usize..raw.checked_add(end)? as usize)
}

/// A kind of column of the metadata's tables (ECMA-335 II.22).
#[derive(Clone, Copy)]
enum Column {
    /// So many bytes.
    Fixed(usize),
    String,
    Guid,
    Blob,
    /// A row of a table.
    Row(u8),
    /// A row of one of the tables, whose number takes so many bits.
    Coded(u8, &'static [u8]),
}
use Column::{Blob, Coded, Fixed, Guid, Row, String};

const TYPE_DEF_OR_REF: Column = Coded(2, &[0x02, 0x01, 0x1B]);
const HAS_CONSTANT: Column = Coded(2, &[0x04, 0x08, 0x17]);
const HAS_CUSTOM_ATTRIBUTE: Column = Coded(
    5,
    &[
        0x06, 0x04, 0x01, 0x02, 0x08, 0x09, 0x0A, 0x00, 0x0E, 0x17, 0x14, 0x11, 0x1A, 0x1B, 0x20, 0x23, 0x26, 0x27,
        0x28, 0x2A, 0x2B, 0x2C,
    ],
);
const HAS_FIELD_MARSHAL: Column = Coded(1, &[0x04, 0x08]);
const HAS_DECL_SECURITY: Column = Coded(2, &[0x02, 0x06, 0x20]);
const MEMBER_REF_PARENT: Column = Coded(3, &[0x02, 0x01, 0x1A, 0x06, 0x1B]);
const HAS_SEMANTICS: Column = Coded(1, &[0x14, 0x17]);
const METHOD_DEF_OR_REF: Column = Coded(1, &[0x06, 0x0A]);
const MEMBER_FORWARDED: Column = Coded(1, &[0x04, 0x06]);
const CUSTOM_ATTRIBUTE_TYPE: Column = Coded(3, &[0x06, 0x0A]);
const RESOLUTION_SCOPE: Column = Coded(2, &[0x00, 0x1A, 0x23, 0x01]);

/// The `Assembly` table, and the columns of those before it, by number. The
/// "pointer" and "edit and continue" tables (0x03, 0x05, 0x07, 0x13, 0x16,
/// 0x1E, 0x1F) are the ones of unoptimized metadata (`corhdr.h`).
const ASSEMBLY: usize = 0x20;
/// The `File` table: the assembly's other files.
const FILE: usize = 0x26;
const BEFORE: [&[Column]; ASSEMBLY] = [
    &[Fixed(2), String, Guid, Guid, Guid],
    &[RESOLUTION_SCOPE, String, String],
    &[Fixed(4), String, String, TYPE_DEF_OR_REF, Row(0x04), Row(0x06)],
    &[Row(0x04)],
    &[Fixed(2), String, Blob],
    &[Row(0x06)],
    &[Fixed(8), String, Blob, Row(0x08)],
    &[Row(0x08)],
    &[Fixed(4), String],
    &[Row(0x02), TYPE_DEF_OR_REF],
    &[MEMBER_REF_PARENT, String, Blob],
    &[Fixed(2), HAS_CONSTANT, Blob],
    &[HAS_CUSTOM_ATTRIBUTE, CUSTOM_ATTRIBUTE_TYPE, Blob],
    &[HAS_FIELD_MARSHAL, Blob],
    &[Fixed(2), HAS_DECL_SECURITY, Blob],
    &[Fixed(6), Row(0x02)],
    &[Fixed(4), Row(0x04)],
    &[Blob],
    &[Row(0x02), Row(0x14)],
    &[Row(0x14)],
    &[Fixed(2), String, TYPE_DEF_OR_REF],
    &[Row(0x02), Row(0x17)],
    &[Row(0x17)],
    &[Fixed(2), String, Blob],
    &[Fixed(2), Row(0x06), HAS_SEMANTICS],
    &[Row(0x02), METHOD_DEF_OR_REF, METHOD_DEF_OR_REF],
    &[String],
    &[Blob],
    &[Fixed(2), MEMBER_FORWARDED, String, Row(0x1A)],
    &[Fixed(4), Row(0x04)],
    &[Fixed(8)],
    &[Fixed(4)],
];

/// The widths of the indices.
struct Widths {
    /// `HeapSizes`.
    heaps: u8,
    rows: [u32; 64],
}

impl Widths {
    const STRINGS: u8 = 1;
    const GUIDS: u8 = 2;
    const BLOBS: u8 = 4;

    fn wide(&self, heap: u8) -> bool {
        self.heaps & heap != 0
    }

    fn of(&self, column: Column) -> usize {
        let wide = |wide| if wide { 4 } else { 2 };
        match column {
            Fixed(n) => n,
            String => wide(self.wide(Self::STRINGS)),
            Guid => wide(self.wide(Self::GUIDS)),
            Blob => wide(self.wide(Self::BLOBS)),
            Row(table) => wide(self.rows[usize::from(table)] > 0xFFFF),
            Coded(bits, tables) => wide(tables.iter().any(|&t| self.rows[usize::from(t)] > 0xFFFF >> bits)),
        }
    }
}

fn text(strings: &[u8], at: usize) -> Option<&str> {
    let from = strings.get(at..)?;
    let end = from.iter().position(|&b| b == 0)?;
    core::str::from_utf8(&from[..end]).ok()
}

/// A blob, with its length before it (II.24.2.4).
fn blob(blobs: &[u8], at: usize) -> Option<&[u8]> {
    if at == 0 {
        return Some(&[]);
    }
    let mut b = Bytes(blobs.get(at..)?);
    let first = b.u8()?;
    let len = match first {
        0..0x80 => usize::from(first),
        0x80..0xC0 => usize::from(first & 0x3F) << 8 | usize::from(b.u8()?),
        _ => {
            usize::from(first & 0x1F) << 24
                | usize::from(b.u8()?) << 16
                | usize::from(b.u8()?) << 8
                | usize::from(b.u8()?)
        }
    };
    b.take(len)
}

/// The parts of the metadata root (II.24.2).
struct Streams<'a> {
    runtime: &'a str,
    tables: &'a [u8],
    strings: &'a [u8],
    blobs: &'a [u8],
}

fn streams(metadata: &[u8]) -> Option<Streams<'_>> {
    const SIGNATURE: u32 = 0x424A_5342;
    let mut b = Bytes(metadata);
    if b.u32()? != SIGNATURE {
        return None;
    }
    b.take(8)?;
    let version = b.u32()? as usize;
    let runtime = text(b.take(version)?, 0)?;
    b.u16()?;
    let mut out = Streams { runtime, tables: &[], strings: &[], blobs: &[] };
    for _ in 0..b.u16()? {
        let (at, len) = (b.u32()? as usize, b.u32()? as usize);
        let end = b.0.iter().take(32).position(|&c| c == 0)?;
        let name = b.take((end + 1).next_multiple_of(4))?;
        let data = metadata.get(at..at.checked_add(len)?)?;
        match &name[..end] {
            b"#~" | b"#-" => out.tables = data,
            b"#Strings" => out.strings = data,
            b"#Blob" => out.blobs = data,
            _ => {}
        }
    }
    Some(out)
}

impl<'a> Manifest<'a> {
    pub fn read(file: &'a [u8]) -> Result<Manifest<'a>, Bad> {
        let none = |_| Bad::NoAssembly;
        if ImageHeaders::dos_magic(file, 0) != Ok(IMAGE_DOS_SIGNATURE) {
            return Err(Bad::NoAssembly);
        }
        let h = ImageHeaders::new(file, u64::from(ImageHeaders::e_lfanew(file, 0).map_err(none)?));
        if h.signature() != Ok(IMAGE_NT_SIGNATURE) {
            return Err(Bad::NoAssembly);
        }
        let format = h.magic().ok().and_then(Format::of).ok_or(Bad::NoAssembly)?;
        let clr = u32::from(IMAGE_DIRECTORY_ENTRY_COM_DESCRIPTOR);
        if h.number_of_rva_and_sizes(format).map_err(none)? <= clr {
            return Err(Bad::NoAssembly);
        }
        let clr = h.data_directory(format, clr).map_err(none)?;
        if clr.virtual_address == 0 {
            return Err(Bad::NoAssembly);
        }
        let table = h.section_table(h.size_of_optional_header().map_err(none)?);
        let count = h.number_of_sections().map_err(none)?;
        let sections = || {
            (0..u64::from(count)).map_while(|i| {
                let s = h.section(table, i);
                Some([
                    s.virtual_address().ok()?,
                    s.virtual_size().ok()?,
                    s.pointer_to_raw_data().ok()?,
                    s.size_of_raw_data().ok()?,
                ])
            })
        };
        let header =
            at_rva(file, sections(), clr.virtual_address, size_of::<ImageCor20Header>() as u32).ok_or(Bad::Damaged)?;
        let field = |at: usize| Bytes(&header[at..]).u32().unwrap_or_default();
        let data = offset_of!(ImageCor20Header, meta_data);
        let metadata = at_rva(file, sections(), field(data), field(data + 4)).ok_or(Bad::Damaged)?;
        let s = streams(metadata).ok_or(Bad::Damaged)?;
        let flags = field(offset_of!(ImageCor20Header, flags));
        let arch = match format {
            _ if s.runtime.starts_with("v1.") => None,
            Format::Pe32Plus => Some(Arch::Amd64),
            Format::Pe32 if flags & (ILONLY | REQUIRED_32BIT) == ILONLY => Some(Arch::Msil),
            Format::Pe32 => Some(Arch::X86),
        };
        assembly(&s).ok_or(Bad::Damaged)?.map(|m| Manifest { arch, ..m }).ok_or(Bad::NoAssembly)
    }
}

/// The row of the `Assembly` table (II.22.2); `Some(None)` for a module of
/// another assembly.
fn assembly<'a>(s: &Streams<'a>) -> Option<Option<Manifest<'a>>> {
    let mut b = Bytes(s.tables);
    b.take(6)?;
    let mut w = Widths { heaps: b.u8()?, rows: [0; 64] };
    b.u8()?;
    let present = u64::from(b.u32()?) | u64::from(b.u32()?) << 32;
    b.take(8)?;
    for (table, rows) in w.rows.iter_mut().enumerate() {
        if present >> table & 1 != 0 {
            *rows = b.u32()?;
        }
    }
    // Metadata with "extra data" has a word more here (`corhdr.h`'s
    // unoptimized form).
    if w.heaps & 0x40 != 0 {
        b.u32()?;
    }
    for (columns, &rows) in BEFORE.iter().zip(&w.rows) {
        let row: usize = columns.iter().map(|&c| w.of(c)).sum();
        b.take(row.checked_mul(rows as usize)?)?;
    }
    if w.rows[ASSEMBLY] == 0 {
        return Some(None);
    }
    b.u32()?;
    let version = [b.u16()?, b.u16()?, b.u16()?, b.u16()?];
    b.u32()?;
    let key = Key::of(blob(s.blobs, b.index(w.wide(Widths::BLOBS))?)?);
    let name = text(s.strings, b.index(w.wide(Widths::STRINGS))?)?;
    let culture = text(s.strings, b.index(w.wide(Widths::STRINGS))?)?;
    Some(Some(Manifest {
        name,
        culture,
        version,
        key,
        arch: None,
        runtime: s.runtime,
        has_more_files: w.rows[FILE] != 0,
    }))
}
