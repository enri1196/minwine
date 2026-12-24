//! Base relocations (`.reloc`, data directory 5).
//!
//! Only the two types a PE32+ x86-64 image uses are accepted: DIR64 (add the
//! delta to 8 bytes) and ABSOLUTE (padding, skipped). Any other type is
//! rejected, as is any site whose 8 bytes leave the image.

use core::mem::{offset_of, size_of};

use pe_core::image::ImageBaseRelocation;

use crate::bytes::{u16_at, u32_at, u64_at};
use crate::{ALLOCATION_GRANULARITY, Image, ImageBytes, PeError};

pub const REL_ABSOLUTE: u8 = 0;
pub const REL_HIGHLOW: u8 = 3;
pub const REL_DIR64: u8 = 10;

/// Size of a block header (`IMAGE_BASE_RELOCATION`: `VirtualAddress`,
/// `SizeOfBlock`).
const BLOCK_HEADER: u32 = size_of::<ImageBaseRelocation>() as u32;

/// Every site of the image's relocation directory, in directory order: the
/// DIR64 sites of a PE32+ image, the HIGHLOW sites of a PE32 one (D1126).
/// Any other type, DIR64 in a PE32 image and HIGHLOW in a PE32+ one
/// included, is `UnsupportedRelocType`. The whole directory is validated
/// before anything is returned.
pub fn reloc_sites(mapped: &(impl ImageBytes + ?Sized), image: &Image) -> Result<Vec<u32>, PeError> {
    let Some(dir) = image.dirs.base_reloc else { return Ok(Vec::new()) };
    let (site_kind, width) = if image.pe32plus { (REL_DIR64, 8) } else { (REL_HIGHLOW, 4) };
    let mut sites = Vec::new();
    let mut off = 0u32;
    while off < dir.size {
        // `parse` checked that the directory lies inside the image, so
        // `dir.rva + off` cannot overflow.
        let block = dir.rva + off;
        let bad = PeError::BadRelocBlock { rva: block };
        let remaining = dir.size - off;
        if remaining < BLOCK_HEADER {
            return Err(bad);
        }
        let Some(ImageBaseRelocation { virtual_address: page, size_of_block: size }) = block_header(mapped, block)
        else {
            return Err(bad);
        };
        if size < BLOCK_HEADER || size > remaining || !size.is_multiple_of(2) {
            return Err(bad);
        }
        for i in 0..(size - BLOCK_HEADER) / 2 {
            let entry = u16_at(mapped, block + BLOCK_HEADER + 2 * i).ok_or(bad.clone())?;
            let kind = (entry >> 12) as u8;
            let rva = page.wrapping_add((entry & 0xFFF) as u32);
            match kind {
                REL_ABSOLUTE => {}
                k if k == site_kind => {
                    let fits = page
                        .checked_add((entry & 0xFFF) as u32)
                        .is_some_and(|r| r as u64 + width <= mapped.size() as u64);
                    if !fits {
                        return Err(PeError::RelocOutOfImage { rva });
                    }
                    sites.push(rva);
                }
                kind => return Err(PeError::UnsupportedRelocType { kind, rva }),
            }
        }
        off += size;
    }
    Ok(sites)
}

/// The `IMAGE_BASE_RELOCATION` at `block` of the mapped image, read field
/// by field in order; `None` if a field is cut short. The caller checked
/// that the directory holds the whole header, so `block + offset` cannot
/// overflow.
fn block_header(mapped: &(impl ImageBytes + ?Sized), block: u32) -> Option<ImageBaseRelocation> {
    let at = |offset: usize| block + offset as u32;
    Some(ImageBaseRelocation {
        virtual_address: u32_at(mapped, at(offset_of!(ImageBaseRelocation, virtual_address)))?,
        size_of_block: u32_at(mapped, at(offset_of!(ImageBaseRelocation, size_of_block)))?,
    })
}

/// Relocate a mapped image so it runs at `new_base`: every DIR64 site of a
/// PE32+ image gets `new_base - preferred_base` added (mod 2^64), every
/// HIGHLOW site of a PE32 image the same mod 2^32. A PE32 image must end
/// below 4 GiB. Nothing is written unless the whole directory is valid.
///
/// As on Windows, an image without a relocation directory loads anywhere
/// (it has nothing to fix up) unless it is marked relocs-stripped.
pub fn relocate(mapped: &mut [u8], image: &Image, new_base: u64) -> Result<(), PeError> {
    let end = new_base.checked_add(image.size_of_image as u64);
    if !new_base.is_multiple_of(ALLOCATION_GRANULARITY) || end.is_none_or(|e| !image.pe32plus && e > 1 << 32) {
        return Err(PeError::BadImageBase(new_base));
    }
    let delta = new_base.wrapping_sub(image.preferred_base);
    if delta == 0 {
        return Ok(());
    }
    if image.relocs_stripped {
        return Err(PeError::RelocsStripped);
    }
    for rva in reloc_sites(mapped, image)? {
        // In bounds: `reloc_sites` checked every site.
        if image.pe32plus {
            let v = u64_at(mapped, rva).ok_or(PeError::RelocOutOfImage { rva })?.wrapping_add(delta);
            mapped[rva as usize..rva as usize + 8].copy_from_slice(&v.to_le_bytes());
        } else {
            let v = u32_at(mapped, rva).ok_or(PeError::RelocOutOfImage { rva })?.wrapping_add(delta as u32);
            mapped[rva as usize..rva as usize + 4].copy_from_slice(&v.to_le_bytes());
        }
    }
    Ok(())
}
