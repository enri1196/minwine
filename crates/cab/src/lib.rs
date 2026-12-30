//! Cabinet files ([MS-CAB], "Cabinet File Format"): the `CFHEADER`, its
//! `CFFOLDER` and `CFFILE` entries, and each folder's `CFDATA` blocks.
//!
//! Supported: one cabinet that is not part of a set (no previous or next
//! cabinet), version 1.3, folders stored (`tcompTYPE_NONE`) or compressed
//! with MSZIP ([MS-MCI]) or LZX (`lzx`, D1198). Quantum folders are
//! [`CabError::Unsupported`]. The blocks' checksums are not checked: the
//! caller validates what it takes (D859).
//!
//! What a folder decompresses to is taken from memory with an answer if there
//! is none ([`CabError::NoMemory`]); the lists of folders and files, which the
//! cabinet itself holds, are not.
//!
//! MSZIP: each block's data is the signature `CK` and a deflate stream
//! (RFC 1951) whose back-references may reach the previous blocks' output,
//! up to 32 KiB back. The stream is decoded with that history in front, as
//! a stored deflate block, by `zune-inflate` (D859).

#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

mod lzx;

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;

use nt_types::abi::Plain;
use zune_inflate::{DeflateDecoder, DeflateOptions};

const SIGNATURE: [u8; 4] = *b"MSCF";
const PREV_CABINET: u16 = 0x0001;
const NEXT_CABINET: u16 = 0x0002;
const RESERVE_PRESENT: u16 = 0x0004;

// The structures as [MS-CAB] §2 lists them, little-endian. No SDK header
// declares them (fdi.h has none), so the offsets are the specification's.
nt_types::abi_struct! {
    #[layout(size = 36, no_padding, plain)]
    /// `CFHEADER` without its optional fields.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    struct CfHeader {
        signature: [u8; 4] = 0,
        reserved1: u32 = 4,
        cb_cabinet: u32 = 8,
        reserved2: u32 = 12,
        coff_files: u32 = 16,
        reserved3: u32 = 20,
        version_minor: u8 = 24,
        version_major: u8 = 25,
        c_folders: u16 = 26,
        c_files: u16 = 28,
        flags: u16 = 30,
        set_id: u16 = 32,
        i_cabinet: u16 = 34,
    }
}

nt_types::abi_struct! {
    #[layout(size = 4, no_padding, plain)]
    /// `CFHEADER`'s reserve sizes, present with `cfhdrRESERVE_PRESENT`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    struct CfReserve {
        cb_cf_header: u16 = 0,
        cb_cf_folder: u8 = 2,
        cb_cf_data: u8 = 3,
    }
}

nt_types::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `CFFOLDER` without its reserved bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    struct CfFolder {
        coff_cab_start: u32 = 0,
        c_cf_data: u16 = 4,
        type_compress: u16 = 6,
    }
}

nt_types::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `CFFILE` without its name.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    struct CfFile {
        cb_file: u32 = 0,
        uoff_folder_start: u32 = 4,
        i_folder: u16 = 8,
        date: u16 = 10,
        time: u16 = 12,
        attribs: u16 = 14,
    }
}

nt_types::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `CFDATA` without its reserved bytes and data.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    struct CfData {
        csum: u32 = 0,
        cb_data: u16 = 4,
        cb_uncomp: u16 = 6,
    }
}
/// `iFolder` values naming a file continued from or into another cabinet.
const CONTINUED: u16 = 0xFFFD;
/// `_A_NAME_IS_UTF`: the name is UTF-8.
pub const NAME_IS_UTF: u16 = 0x80;
/// The most uncompressed bytes a `CFDATA` block holds.
pub const BLOCK: usize = 0x8000;
/// `typeCompress`' method (its low four bits).
pub const NONE: u16 = 0;
pub const MSZIP: u16 = 1;
/// The window's size, as a power of two, is in the bits from 8 up.
pub const LZX: u16 = 3;
/// MSZIP's window: how far back a block's references reach.
const WINDOW: usize = 0x8000;

/// Why a cabinet cannot be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CabError {
    /// No `MSCF` signature.
    NotCabinet,
    /// A structure runs past the cabinet's end.
    Truncated,
    /// A format version other than 1.3 (major, minor).
    Version(u8, u8),
    /// Part of a set of cabinets, or a file continued across cabinets.
    Spanned,
    /// A folder compressed with a method other than none, MSZIP or LZX
    /// (`typeCompress`).
    Unsupported(u16),
    /// Inconsistent fields or data that does not decode.
    Corrupt(&'static str),
    /// No memory for a folder's data.
    NoMemory,
}

impl core::fmt::Display for CabError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            CabError::NotCabinet => write!(f, "not a cabinet file"),
            CabError::Truncated => write!(f, "the cabinet is truncated"),
            CabError::Version(major, minor) => write!(f, "cabinet format {major}.{minor} (1.3 is read)"),
            CabError::Spanned => write!(f, "a cabinet set spanning several files is not read"),
            CabError::Unsupported(t) => write!(f, "compression type {t:#06x} is not read (none, MSZIP and LZX are)"),
            CabError::Corrupt(what) => write!(f, "corrupt cabinet: {what}"),
            CabError::NoMemory => write!(f, "no memory for the cabinet's data"),
        }
    }
}

impl core::error::Error for CabError {}

/// One file of a cabinet (`CFFILE`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// The name's bytes, in UTF-8 with [`NAME_IS_UTF`] and else in the
    /// creator's code page.
    pub bytes: Vec<u8>,
    pub size: u32,
    /// Its date and time in the FAT file system's form.
    pub date: u16,
    pub time: u16,
    pub attributes: u16,
    /// `uoffFolderStart`: where it starts in its folder's uncompressed data.
    offset: u32,
    pub folder: u16,
}

impl Entry {
    /// Its place in the folder's data.
    pub fn range(&self) -> Option<core::ops::Range<usize>> {
        let start = usize::try_from(self.offset).ok()?;
        Some(start..start.checked_add(usize::try_from(self.size).ok()?)?)
    }
}

/// What a cabinet's header says of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// `cbCabinet`.
    pub size: u32,
    pub version: (u8, u8),
    pub folders: u16,
    pub files: u16,
    pub set_id: u16,
    /// Its number in the set.
    pub index: u16,
    /// There is a cabinet before it, and one after it.
    pub previous: bool,
    pub next: bool,
    /// It has reserved fields.
    pub reserve: bool,
}

impl Header {
    /// How many bytes of the file [`read`](Self::read) needs.
    pub const BYTES: usize = CfHeader::SIZE;

    /// The header at the start of `bytes`, of any version.
    pub fn read(bytes: &[u8]) -> Result<Header, CabError> {
        if !bytes.starts_with(&SIGNATURE) {
            return Err(CabError::NotCabinet);
        }
        let h: CfHeader = read(bytes, 0)?;
        Ok(Header {
            size: h.cb_cabinet,
            version: (h.version_major, h.version_minor),
            folders: h.c_folders,
            files: h.c_files,
            set_id: h.set_id,
            index: h.i_cabinet,
            previous: h.flags & PREV_CABINET != 0,
            next: h.flags & NEXT_CABINET != 0,
            reserve: h.flags & RESERVE_PRESENT != 0,
        })
    }
}

#[derive(Clone, Debug)]
struct Folder {
    /// `coffCabStart`: the first `CFDATA` block.
    data: usize,
    blocks: u16,
    compression: u16,
}

/// A parsed cabinet over its bytes.
#[derive(Debug)]
pub struct Cabinet<'a> {
    bytes: &'a [u8],
    data_reserve: usize,
    folders: Vec<Folder>,
    files: Vec<Entry>,
}

/// The structure `T` at byte `at` of `b`.
fn read<T: Plain>(b: &[u8], at: usize) -> Result<T, CabError> {
    b.get(at..).and_then(T::read_from).ok_or(CabError::Truncated)
}

impl<'a> Cabinet<'a> {
    /// Parse the cabinet at the start of `bytes`; bytes after its
    /// `cbCabinet` (a signature appended to a signed cabinet) are ignored.
    pub fn parse(bytes: &'a [u8]) -> Result<Cabinet<'a>, CabError> {
        if !bytes.starts_with(&SIGNATURE) {
            return Err(CabError::NotCabinet);
        }
        let header: CfHeader = read(bytes, 0)?;
        let bytes = bytes.get(..header.cb_cabinet as usize).ok_or(CabError::Truncated)?;
        let (major, minor) = (header.version_major, header.version_minor);
        if (major, minor) != (1, 3) {
            return Err(CabError::Version(major, minor));
        }
        if header.flags & (PREV_CABINET | NEXT_CABINET) != 0 {
            return Err(CabError::Spanned);
        }
        let mut at = CfHeader::SIZE;
        let (mut folder_reserve, mut data_reserve) = (0, 0);
        if header.flags & RESERVE_PRESENT != 0 {
            let reserve: CfReserve = read(bytes, at)?;
            folder_reserve = usize::from(reserve.cb_cf_folder);
            data_reserve = usize::from(reserve.cb_cf_data);
            at += CfReserve::SIZE + usize::from(reserve.cb_cf_header);
        }
        let mut folders = Vec::with_capacity(header.c_folders.into());
        for _ in 0..header.c_folders {
            let f: CfFolder = read(bytes, at)?;
            folders.push(Folder { data: f.coff_cab_start as usize, blocks: f.c_cf_data, compression: f.type_compress });
            at += CfFolder::SIZE + folder_reserve;
        }
        let mut at = header.coff_files as usize;
        let mut files = Vec::with_capacity(header.c_files.into());
        for _ in 0..header.c_files {
            let f: CfFile = read(bytes, at)?;
            let (size, offset, folder, attributes) = (f.cb_file, f.uoff_folder_start, f.i_folder, f.attribs);
            let name_at = at + CfFile::SIZE;
            let len = bytes.get(name_at..).ok_or(CabError::Truncated)?.iter().position(|&b| b == 0);
            let raw = &bytes[name_at..name_at + len.ok_or(CabError::Truncated)?];
            at = name_at + raw.len() + 1;
            if folder >= CONTINUED {
                return Err(CabError::Spanned);
            }
            if usize::from(folder) >= folders.len() {
                return Err(CabError::Corrupt("a file's folder index"));
            }
            // A name not marked UTF-8 is in the creator's code page; only
            // ASCII names are matched, so the lossy text loses nothing.
            let name = if attributes & NAME_IS_UTF != 0 {
                String::from_utf8(raw.to_vec()).map_err(|_| CabError::Corrupt("a UTF-8 file name"))?
            } else {
                String::from_utf8_lossy(raw).into_owned()
            };
            let (bytes, date, time) = (raw.to_owned(), f.date, f.time);
            files.push(Entry { name, bytes, size, date, time, attributes, offset, folder });
        }
        Ok(Cabinet { bytes, data_reserve, folders, files })
    }

    /// The files, in the cabinet's order.
    pub fn files(&self) -> &[Entry] {
        &self.files
    }

    /// The files `want` picks, with their bytes, in the cabinet's order.
    /// Each folder is decompressed once, up to the end of the last file
    /// picked in it.
    pub fn extract(&self, want: impl Fn(&Entry) -> bool) -> Result<Vec<(String, Vec<u8>)>, CabError> {
        let picked: Vec<&Entry> = self.files.iter().filter(|e| want(e)).collect();
        let mut out = Vec::with_capacity(picked.len());
        for (index, folder) in self.folders.iter().enumerate() {
            let mine: Vec<&&Entry> = picked.iter().filter(|e| usize::from(e.folder) == index).collect();
            let ranges: Option<Vec<_>> = mine.iter().map(|e| e.range()).collect();
            let ranges = ranges.ok_or(CabError::Corrupt("a file's place in its folder"))?;
            let Some(need) = ranges.iter().map(|r| r.end).max() else { continue };
            let data = self.folder_data(folder, need)?;
            for (e, range) in mine.iter().zip(ranges) {
                out.push((e.name.clone(), data[range].to_vec()));
            }
        }
        // The cabinet's order, whatever the folders' order.
        out.sort_by_key(|(name, _)| picked.iter().position(|e| &e.name == name));
        Ok(out)
    }

    /// The uncompressed bytes of the folder of this number, up to the end of
    /// its last file.
    pub fn folder(&self, index: u16) -> Result<Vec<u8>, CabError> {
        const PLACE: CabError = CabError::Corrupt("a file's place in its folder");
        let folder = self.folders.get(usize::from(index)).ok_or(CabError::Corrupt("a file's folder index"))?;
        let mine = self.files.iter().filter(|e| e.folder == index);
        let need = mine.map(|e| e.range().map(|r| r.end)).try_fold(0, |most, end| Some(most.max(end?)));
        self.folder_data(folder, need.ok_or(PLACE)?)
    }

    /// The first `need` uncompressed bytes of `folder` (or a few more: the
    /// rest of the last block decoded).
    fn folder_data(&self, folder: &Folder, need: usize) -> Result<Vec<u8>, CabError> {
        let method = folder.compression & 0x000F;
        if !matches!(method, NONE | MSZIP | LZX) {
            return Err(CabError::Unsupported(folder.compression));
        }
        // No more than its blocks can hold, whatever the files' entries say.
        if need > usize::from(folder.blocks) * BLOCK {
            return Err(CabError::Truncated);
        }
        let mut out: Vec<u8> = Vec::new();
        if method != LZX {
            // The last block may hold more than is needed.
            out.try_reserve_exact(need.next_multiple_of(BLOCK)).map_err(|_| CabError::NoMemory)?;
        }
        // LZX's stream runs through the blocks: its data, and each one's size.
        let (mut stream, mut frames, mut sum) = (Vec::new(), Vec::new(), 0);
        let mut at = folder.data;
        for _ in 0..folder.blocks {
            if out.len().max(sum) >= need {
                break;
            }
            let block: CfData = read(self.bytes, at)?;
            let (packed, plain) = (usize::from(block.cb_data), usize::from(block.cb_uncomp));
            let start = at + CfData::SIZE + self.data_reserve;
            let data = self.bytes.get(start..start + packed).ok_or(CabError::Truncated)?;
            if plain > BLOCK {
                return Err(CabError::Corrupt("a data block larger than 32 KiB"));
            }
            if method == NONE {
                if packed != plain {
                    return Err(CabError::Corrupt("a stored block's sizes differ"));
                }
                out.try_reserve(data.len()).map_err(|_| CabError::NoMemory)?;
                out.extend_from_slice(data);
            } else if method == LZX {
                stream.try_reserve(data.len()).map_err(|_| CabError::NoMemory)?;
                stream.extend_from_slice(data);
                frames.push(plain);
                sum += plain;
            } else {
                let stream = data.strip_prefix(b"CK").ok_or(CabError::Corrupt("an MSZIP block without CK"))?;
                let block = inflate(&out, stream, plain)?;
                out.try_reserve(block.len()).map_err(|_| CabError::NoMemory)?;
                out.extend_from_slice(&block);
            }
            at = start + packed;
        }
        if method == LZX {
            out = lzx::decode(&stream, &frames, folder.compression >> 8 & 0x1F)?;
        }
        if out.len() < need {
            return Err(CabError::Truncated);
        }
        Ok(out)
    }
}

/// One MSZIP block: the deflate stream `stream`, whose references may reach
/// into `history` (the folder's output so far), decoding to `plain` bytes.
/// The history's last 32 KiB go in front as a stored deflate block (one
/// header byte, then `LEN` and `NLEN`), so the decoder sees one stream.
fn inflate(history: &[u8], stream: &[u8], plain: usize) -> Result<Vec<u8>, CabError> {
    let window = &history[history.len().saturating_sub(WINDOW)..];
    let len = window.len() as u16;
    let mut joined = Vec::with_capacity(5 + window.len() + stream.len());
    // BFINAL 0, BTYPE 00 (stored), the rest of the byte padding.
    joined.push(0);
    joined.extend_from_slice(&len.to_le_bytes());
    joined.extend_from_slice(&(!len).to_le_bytes());
    joined.extend_from_slice(window);
    joined.extend_from_slice(stream);
    let total = window.len() + plain;
    let options = DeflateOptions::default().set_limit(total).set_size_hint(total);
    let out = DeflateDecoder::new_with_options(&joined, options)
        .decode_deflate()
        .map_err(|_| CabError::Corrupt("an MSZIP block does not decode"))?;
    if out.len() != total {
        return Err(CabError::Corrupt("an MSZIP block's size differs from its header"));
    }
    Ok(out[window.len()..].to_vec())
}

#[cfg(test)]
mod tests;
