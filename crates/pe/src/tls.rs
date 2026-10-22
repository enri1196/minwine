//! The TLS directory (data directory 9), for static TLS (M2/M4).
//!
//! `IMAGE_TLS_DIRECTORY64` holds virtual addresses, not RVAs, and they are
//! base-relocated like any other pointer. [`tls`] therefore takes the base
//! the image's pointers currently refer to: the preferred base before
//! [`crate::relocate`], the load base after it.

use crate::{Image, PeError, u32_at, u64_at};

/// `IMAGE_TLS_DIRECTORY64`.
const DIR_SIZE: u32 = 40;
/// Bound on the callback array (real images have a handful).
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
    /// TLS callbacks, in order. Each lies in an executable section.
    pub callbacks: Vec<u32>,
    pub characteristics: u32,
}

/// Parse the TLS directory of a mapped image whose pointers are relative to
/// `base`. `Ok(None)` if the image has none.
pub fn tls(mapped: &[u8], image: &Image, base: u64) -> Result<Option<Tls>, PeError> {
    let Some(dir) = image.dirs.tls else { return Ok(None) };
    let bad = |reason| PeError::BadTlsDirectory { reason };
    if dir.size < DIR_SIZE {
        return Err(bad("smaller than IMAGE_TLS_DIRECTORY64"));
    }
    let q = |off: u32| u64_at(mapped, dir.rva + off).ok_or(bad("truncated"));
    let (start, end, index, callbacks_va) = (q(0)?, q(8)?, q(16)?, q(24)?);
    let zero_fill = u32_at(mapped, dir.rva + 32).ok_or(bad("truncated"))?;
    let characteristics = u32_at(mapped, dir.rva + 36).ok_or(bad("truncated"))?;

    // VA -> RVA, requiring `len` bytes from there to be inside the image.
    let rva = |va: u64, len: u64| -> Option<u32> {
        let r = va.checked_sub(base)?;
        (r.checked_add(len)? <= mapped.len() as u64).then_some(r as u32)
    };

    let (template_rva, template_size) = if start == 0 && end == 0 {
        (0, 0)
    } else {
        let size = end.checked_sub(start).ok_or(bad("template ends before it starts"))?;
        let r = rva(start, size).ok_or(bad("template outside the image"))?;
        (r, size as u32)
    };
    let index_rva = rva(index, 4).ok_or(bad("index slot outside the image"))?;

    let mut callbacks = Vec::new();
    if callbacks_va != 0 {
        let table = rva(callbacks_va, 8).ok_or(bad("callback array outside the image"))?;
        for i in 0..=MAX_TLS_CALLBACKS {
            let va = table
                .checked_add(8 * i)
                .and_then(|a| u64_at(mapped, a))
                .ok_or(bad("callback array outside the image"))?;
            if va == 0 {
                break;
            }
            if i == MAX_TLS_CALLBACKS {
                return Err(bad("too many callbacks"));
            }
            let cb = rva(va, 1).ok_or(bad("callback outside the image"))?;
            let in_code = image
                .sections
                .iter()
                .any(|s| s.prot.execute && cb >= s.rva && (cb as u64) < s.rva as u64 + s.virtual_size as u64);
            if !in_code {
                return Err(bad("callback not in an executable section"));
            }
            callbacks.push(cb);
        }
    }
    Ok(Some(Tls { template_rva, template_size, zero_fill, index_rva, callbacks, characteristics }))
}
