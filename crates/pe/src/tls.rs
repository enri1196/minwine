//! The TLS directory (data directory 9), for static TLS (M2/M4).
//!
//! `IMAGE_TLS_DIRECTORY64` (PE32+) and `IMAGE_TLS_DIRECTORY32` (PE32,
//! D1126) hold virtual addresses, not RVAs, and they are
//! base-relocated like any other pointer. [`tls`] therefore takes the base
//! the image's pointers currently refer to: the preferred base before
//! [`crate::relocate`], the load base after it.

use core::mem::{offset_of, size_of};

use pe_core::image::ImageTlsDirectory64;

use crate::bytes::{u32_at, u64_at};
use crate::{Image, ImageBytes, PeError};

/// `IMAGE_TLS_DIRECTORY64`'s size.
const DIR_SIZE: u32 = size_of::<ImageTlsDirectory64>() as u32;
/// `IMAGE_TLS_DIRECTORY32`'s size: four 4-byte addresses, then
/// `SizeOfZeroFill` and `Characteristics`.
const DIR32_SIZE: u32 = 24;
/// Bound on the callbacks the loader walks in one call (real images have a
/// handful).
pub const MAX_TLS_CALLBACKS: u32 = 1024;

/// A validated TLS directory, with every address turned into an RVA.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tls {
    /// The initialised template, copied into each thread's TLS block.
    pub template_rva: u32,
    pub template_size: u32,
    /// Zeroed bytes that follow the template in each thread's block.
    pub zero_fill: u32,
    /// The `_tls_index` slot (4 bytes) the loader writes the module's TLS
    /// index into.
    pub index_rva: u32,
    /// The callback array (`AddressOfCallBacks`), `None` when it is NULL.
    /// Its entries are not read here: Windows' loader reads them one by
    /// one as it calls them, after the imports are bound, so an array in
    /// the IAT holds the imported functions by then (D968).
    pub callbacks_rva: Option<u32>,
    pub characteristics: u32,
}

/// Parse the TLS directory of a mapped image whose pointers are relative to
/// `base`. `Ok(None)` if the image has none.
pub fn tls(mapped: &(impl ImageBytes + ?Sized), image: &Image, base: u64) -> Result<Option<Tls>, PeError> {
    let Some(dir) = image.dirs.tls else { return Ok(None) };
    let bad = |reason| PeError::BadTlsDirectory { reason };
    let width: u32 = if image.pe32plus { 8 } else { 4 };
    let d = if image.pe32plus {
        if dir.size < DIR_SIZE {
            return Err(bad("smaller than IMAGE_TLS_DIRECTORY64"));
        }
        directory(mapped, dir.rva).ok_or(bad("truncated"))?
    } else {
        if dir.size < DIR32_SIZE {
            return Err(bad("smaller than IMAGE_TLS_DIRECTORY32"));
        }
        directory32(mapped, dir.rva).ok_or(bad("truncated"))?
    };
    let (start, end, index, callbacks_va) =
        (d.start_address_of_raw_data, d.end_address_of_raw_data, d.address_of_index, d.address_of_call_backs);
    let (zero_fill, characteristics) = (d.size_of_zero_fill, d.characteristics);

    // VA -> RVA, requiring `len` bytes from there to be inside the image.
    let rva = |va: u64, len: u64| -> Option<u32> {
        let r = va.checked_sub(base)?;
        (r.checked_add(len)? <= mapped.size() as u64).then_some(r as u32)
    };

    let (template_rva, template_size) = if start == 0 && end == 0 {
        (0, 0)
    } else {
        let size = end.checked_sub(start).ok_or(bad("template ends before it starts"))?;
        let r = rva(start, size).ok_or(bad("template outside the image"))?;
        (r, size as u32)
    };
    let index_rva = rva(index, 4).ok_or(bad("index slot outside the image"))?;

    let callbacks_rva = match callbacks_va {
        0 => None,
        va => Some(rva(va, width.into()).ok_or(bad("callback array outside the image"))?),
    };
    Ok(Some(Tls { template_rva, template_size, zero_fill, index_rva, callbacks_rva, characteristics }))
}

/// The `IMAGE_TLS_DIRECTORY32` at `rva` of the mapped PE32 image, widened
/// to the 64-bit form; `None` if a field is cut short.
fn directory32(mapped: &(impl ImageBytes + ?Sized), rva: u32) -> Option<ImageTlsDirectory64> {
    // `parse` checked that the directory lies inside the image, so
    // `rva + offset` cannot overflow.
    let at = |offset: u32| u32_at(mapped, rva + offset);
    Some(ImageTlsDirectory64 {
        start_address_of_raw_data: at(0)?.into(),
        end_address_of_raw_data: at(4)?.into(),
        address_of_index: at(8)?.into(),
        address_of_call_backs: at(12)?.into(),
        size_of_zero_fill: at(16)?,
        characteristics: at(20)?,
    })
}

/// The `IMAGE_TLS_DIRECTORY64` at `rva` of the mapped image, read field by
/// field in order; `None` if a field is cut short.
fn directory(mapped: &(impl ImageBytes + ?Sized), rva: u32) -> Option<ImageTlsDirectory64> {
    // `parse` checked that the directory lies inside the image, so
    // `rva + offset` cannot overflow.
    let at = |offset: usize| rva + offset as u32;
    Some(ImageTlsDirectory64 {
        start_address_of_raw_data: u64_at(mapped, at(offset_of!(ImageTlsDirectory64, start_address_of_raw_data)))?,
        end_address_of_raw_data: u64_at(mapped, at(offset_of!(ImageTlsDirectory64, end_address_of_raw_data)))?,
        address_of_index: u64_at(mapped, at(offset_of!(ImageTlsDirectory64, address_of_index)))?,
        address_of_call_backs: u64_at(mapped, at(offset_of!(ImageTlsDirectory64, address_of_call_backs)))?,
        size_of_zero_fill: u32_at(mapped, at(offset_of!(ImageTlsDirectory64, size_of_zero_fill)))?,
        characteristics: u32_at(mapped, at(offset_of!(ImageTlsDirectory64, characteristics)))?,
    })
}
