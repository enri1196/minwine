//! A WiX Burn bundle's attached containers (D859): the layout observed in
//! the Visual C++ v14 x64 redistributable 14.52.37025.0
//! (`docs/m11-evidence/vc-redist/observation.txt`, D855), checked on every
//! read rather than assumed.
//!
//! The bundle is a PE image with a `.wixburn` section. Its raw data starts:
//!
//! | offset | field |
//! |---|---|
//! | 0 | magic `0x00F14300` |
//! | 4 | version (2) |
//! | 8 | the bundle's GUID (16 bytes) |
//! | 24 | the stub's size: where the first container starts |
//! | 28 | the stub's original checksum |
//! | 32 | the original signature's offset |
//! | 36 | the original signature's size |
//! | 40 | the containers' format (1: cabinet) |
//! | 44 | the number of containers |
//! | 48 | each container's size |
//!
//! Container 0 (the bootstrapper application's files) starts at the stub
//! size. The others follow the original signature, back to back: in the
//! observed file the signature starts where container 0 ends, container 1
//! starts where the signature ends, and the file's own certificate table
//! follows the last container. Without an original signature (offset 0)
//! they follow container 0. Each container must start with `MSCF`.

use pe_core::image::{IMAGE_DOS_SIGNATURE, IMAGE_NT_SIGNATURE, ImageHeaders};

pub const MAGIC: u32 = 0x00F1_4300;
pub const VERSION: u32 = 2;
/// The containers' format: cabinet files.
pub const FORMAT_CABINET: u32 = 1;
/// The section's fixed fields, before the containers' sizes.
const FIXED: usize = 48;
/// A bound on the containers listed (the observed bundle has 2).
const MAX_CONTAINERS: usize = 64;
/// Windows' limit on the number of sections.
const MAX_SECTIONS: u16 = 96;

/// Why a bundle's containers cannot be found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BurnError {
    /// Not a PE image.
    NotPe,
    /// No `.wixburn` section.
    NotBundle,
    /// The section's magic, version or format is not the observed one.
    Section(&'static str),
    /// A container outside the file, or not a cabinet.
    Container(usize),
}

impl std::fmt::Display for BurnError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BurnError::NotPe => write!(f, "not a PE image"),
            BurnError::NotBundle => write!(f, "no .wixburn section: not a Burn bundle"),
            BurnError::Section(what) => write!(f, "the .wixburn section's {what} is not the one read"),
            BurnError::Container(i) => write!(f, "attached container {i} is outside the file or not a cabinet"),
        }
    }
}

impl std::error::Error for BurnError {}

fn u32at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// The raw data of `exe`'s `.wixburn` section.
fn section(exe: &[u8]) -> Result<&[u8], BurnError> {
    let r: &[u8] = exe;
    if ImageHeaders::dos_magic(r, 0) != Ok(IMAGE_DOS_SIGNATURE) {
        return Err(BurnError::NotPe);
    }
    let nt = ImageHeaders::e_lfanew(r, 0).map_err(|_| BurnError::NotPe)?;
    let h = ImageHeaders::new(r, u64::from(nt));
    if h.signature() != Ok(IMAGE_NT_SIGNATURE) {
        return Err(BurnError::NotPe);
    }
    let count = h.number_of_sections().map_err(|_| BurnError::NotPe)?.min(MAX_SECTIONS);
    let table = h.section_table(h.size_of_optional_header().map_err(|_| BurnError::NotPe)?);
    for i in 0..u64::from(count) {
        let s = h.section(table, i);
        let at = usize::try_from(s.addr()).map_err(|_| BurnError::NotPe)?;
        if exe.get(at..at + 8) != Some(b".wixburn") {
            continue;
        }
        let raw = s.pointer_to_raw_data().map_err(|_| BurnError::NotPe)? as usize;
        let size = s.size_of_raw_data().map_err(|_| BurnError::NotPe)? as usize;
        return exe.get(raw..raw.checked_add(size).ok_or(BurnError::NotPe)?).ok_or(BurnError::NotPe);
    }
    Err(BurnError::NotBundle)
}

/// The attached containers of the bundle `exe`, container 0 first.
pub fn containers(exe: &[u8]) -> Result<Vec<&[u8]>, BurnError> {
    let s = section(exe)?;
    let field = |at| u32at(s, at).ok_or(BurnError::Section("size"));
    if field(0)? != MAGIC {
        return Err(BurnError::Section("magic"));
    }
    if field(4)? != VERSION {
        return Err(BurnError::Section("version"));
    }
    if field(40)? != FORMAT_CABINET {
        return Err(BurnError::Section("container format"));
    }
    let (stub, signature, signature_size) = (field(24)? as usize, field(32)? as usize, field(36)? as usize);
    let count = field(44)? as usize;
    if count == 0 || count > MAX_CONTAINERS {
        return Err(BurnError::Section("container count"));
    }
    let sizes = (0..count).map(|i| field(FIXED + 4 * i).map(|n| n as usize)).collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::with_capacity(count);
    let mut at = stub;
    for (i, &size) in sizes.iter().enumerate() {
        if i == 1 {
            at =
                if signature != 0 { signature.checked_add(signature_size).ok_or(BurnError::Container(i))? } else { at };
        }
        let c = exe.get(at..at.checked_add(size).ok_or(BurnError::Container(i))?).ok_or(BurnError::Container(i))?;
        if c.get(..4) != Some(b"MSCF") {
            return Err(BurnError::Container(i));
        }
        out.push(c);
        at += size;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{bundle, stored};

    #[test]
    fn the_containers_follow_the_stub_and_the_original_signature() {
        let ux = stored(&[("0", b"<manifest/>")]);
        let payload = stored(&[("a0", b"package")]);
        for gap in [0, 0x1234] {
            let b = bundle(&[ux.clone(), payload.clone()], gap, VERSION, FORMAT_CABINET);
            let c = containers(&b).unwrap();
            assert_eq!(c, [ux.as_slice(), payload.as_slice()], "gap {gap}");
        }
    }

    #[test]
    fn bad_bundles_are_errors() {
        let ux = stored(&[("0", b"m")]);
        assert_eq!(containers(b"not a pe").unwrap_err(), BurnError::NotPe);
        let mut no_section = bundle(std::slice::from_ref(&ux), 0, VERSION, FORMAT_CABINET);
        no_section[0x40 + 24 + 0xE0] = b'_';
        assert_eq!(containers(&no_section).unwrap_err(), BurnError::NotBundle);
        assert_eq!(containers(&bundle(std::slice::from_ref(&ux), 0, 3, 1)).unwrap_err(), BurnError::Section("version"));
        assert_eq!(
            containers(&bundle(std::slice::from_ref(&ux), 0, 2, 2)).unwrap_err(),
            BurnError::Section("container format")
        );
        assert_eq!(containers(&bundle(&[], 0, 2, 1)).unwrap_err(), BurnError::Section("container count"));
        // A container that is not a cabinet, and one past the file's end.
        let not_cab = bundle(&[ux.clone(), b"PK\x03\x04zip".to_vec()], 8, 2, 1);
        assert_eq!(containers(&not_cab).unwrap_err(), BurnError::Container(1));
        let mut b = bundle(&[ux.clone(), ux.clone()], 8, 2, 1);
        let n = b.len();
        b.truncate(n - 30);
        assert_eq!(containers(&b).unwrap_err(), BurnError::Container(1));
        let mut magic = bundle(&[ux], 0, 2, 1);
        magic[0x200] ^= 1;
        assert_eq!(containers(&magic).unwrap_err(), BurnError::Section("magic"));
    }
}
