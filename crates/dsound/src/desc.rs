//! `CreateSoundBuffer`'s checks of a `DSBUFFERDESC`, before the format is
//! read.
//!
//! From Microsoft's `DSBUFFERDESC` and `CreateSoundBuffer` pages: `dwSize`
//! is `sizeof(DSBUFFERDESC)` or `sizeof(DSBUFFERDESC1)`; the primary buffer
//! has no size and no format; a secondary buffer has both, its size from
//! `DSBSIZE_MIN` to `DSBSIZE_MAX`; `DSBCAPS_LOCHARDWARE` and
//! `DSBCAPS_LOCSOFTWARE` exclude each other and `DSBCAPS_LOCDEFER`;
//! `DSBCAPS_CTRL3D` excludes `DSBCAPS_CTRLPAN` and needs a mono format;
//! a `DSBCAPS_CTRLFX` buffer holds at least `DSBSIZE_FX_MIN` ms
//! (`DSERR_BUFFERTOOSMALL`). Every refusal there is `DSERR_INVALIDPARAM`.
//!
//! Inferred: an unknown flag is `DSERR_INVALIDPARAM`; `DSBCAPS_LOCHARDWARE`
//! is `DSERR_INVALIDCALL`, as since Vista no buffer is mixed in hardware;
//! the primary buffer takes no `DSBCAPS_CTRLFREQUENCY`, `DSBCAPS_CTRLFX` or
//! `DSBCAPS_CTRLPOSITIONNOTIFY` (`DSERR_INVALIDPARAM`).

use nt_types::abi::{DSBUFFERDESC1_SIZE, DsBufferDesc};

use crate::flags::*;
use crate::format::Format;
use crate::hr::{DSERR_BUFFERTOOSMALL, DSERR_INVALIDCALL, DSERR_INVALIDPARAM};

/// The buffer a valid description asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Primary,
    /// A secondary buffer; its format is read next.
    Secondary,
}

/// Is `size` a `dwSize` DirectSound reads?
pub const fn size_ok(size: u32) -> bool {
    size == DSBUFFERDESC1_SIZE || size == DsBufferDesc::SIZE as u32
}

use nt_types::abi::Plain;

/// The checks of `d` (its `dwSize` already checked) before its format.
pub fn check(d: &DsBufferDesc) -> Result<Kind, u32> {
    let f = d.flags;
    if f & !DSBCAPS_ALL != 0 {
        return Err(DSERR_INVALIDPARAM);
    }
    if f & DSBCAPS_LOCHARDWARE != 0 && f & (DSBCAPS_LOCSOFTWARE | DSBCAPS_LOCDEFER) != 0 {
        return Err(DSERR_INVALIDPARAM);
    }
    if f & DSBCAPS_LOCSOFTWARE != 0 && f & DSBCAPS_LOCDEFER != 0 {
        return Err(DSERR_INVALIDPARAM);
    }
    if f & DSBCAPS_CTRL3D != 0 && f & DSBCAPS_CTRLPAN != 0 {
        return Err(DSERR_INVALIDPARAM);
    }
    if f & DSBCAPS_PRIMARYBUFFER != 0 {
        if d.buffer_bytes != 0 || d.wfx_format != 0 {
            return Err(DSERR_INVALIDPARAM);
        }
        if f & (DSBCAPS_CTRLFREQUENCY | DSBCAPS_CTRLFX | DSBCAPS_CTRLPOSITIONNOTIFY) != 0 {
            return Err(DSERR_INVALIDPARAM);
        }
        return Ok(Kind::Primary);
    }
    if d.wfx_format == 0 || !(DSBSIZE_MIN..=DSBSIZE_MAX).contains(&d.buffer_bytes) {
        return Err(DSERR_INVALIDPARAM);
    }
    if f & DSBCAPS_LOCHARDWARE != 0 {
        return Err(DSERR_INVALIDCALL);
    }
    Ok(Kind::Secondary)
}

/// The checks of a secondary buffer's flags and size against its format.
pub fn check_format(flags: u32, bytes: u32, format: &Format) -> Result<(), u32> {
    if flags & DSBCAPS_CTRL3D != 0 && format.channels != 1 {
        return Err(DSERR_INVALIDPARAM);
    }
    if flags & DSBCAPS_CTRLFX != 0 {
        let min = u64::from(format.bytes_per_second()) * u64::from(DSBSIZE_FX_MIN_MS) / 1000;
        if u64::from(bytes) < min {
            return Err(DSERR_BUFFERTOOSMALL);
        }
    }
    Ok(())
}

/// The flags `GetCaps` reports for a buffer created with `flags`: those,
/// with `DSBCAPS_LOCSOFTWARE` in place of `DSBCAPS_LOCDEFER` (inferred:
/// every buffer is mixed in software since Vista).
pub const fn reported(flags: u32) -> u32 {
    if flags & DSBCAPS_PRIMARYBUFFER != 0 { flags } else { (flags & !DSBCAPS_LOCDEFER) | DSBCAPS_LOCSOFTWARE }
}
