//! `Lock`'s regions, and the play and write cursors.
//!
//! **Lock** (Microsoft's `IDirectSoundBuffer8::Lock` page): the region
//! starts at `dwOffset`, or at the write cursor with
//! `DSBLOCK_FROMWRITECURSOR`, and is `dwBytes` long, or the whole buffer
//! with `DSBLOCK_ENTIREBUFFER`; a region past the buffer's end goes on at
//! its start, given back as the second part. Inferred: an offset at or
//! past the size, a length of 0 or longer than the buffer, or an unknown
//! flag, is `DSERR_INVALIDPARAM`; the whole buffer locked from an offset
//! other than 0 wraps like any region.
//!
//! **The cursors** ("Current Play and Write Positions", Microsoft): the
//! play cursor is where the device is playing, the write cursor where the
//! data after it is safe to change. Here the mixer reads the buffer at its
//! position, and the endpoint holds what it mixed and has not yet played:
//! the write cursor is the mixer's position, and the play cursor that
//! position less the frames still queued at the endpoint (its padding at
//! the buffer's rate), so both move once per pass of the mixing thread.
//! A stopped buffer has both at its position (inferred).

use crate::flags::{DSBLOCK_ENTIREBUFFER, DSBLOCK_FROMWRITECURSOR};
use crate::hr::DSERR_INVALIDPARAM;

/// A locked region: `first_len` bytes from `first_offset`, then
/// `second_len` bytes from the buffer's start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub first_offset: u32,
    pub first_len: u32,
    pub second_len: u32,
}

/// `Lock(offset, bytes, ..., flags)` on a buffer of `size` bytes whose
/// write cursor is `write`.
pub fn lock(size: u32, offset: u32, bytes: u32, flags: u32, write: u32) -> Result<Region, u32> {
    if flags & !(DSBLOCK_FROMWRITECURSOR | DSBLOCK_ENTIREBUFFER) != 0 {
        return Err(DSERR_INVALIDPARAM);
    }
    let start = if flags & DSBLOCK_FROMWRITECURSOR != 0 { write } else { offset };
    let len = if flags & DSBLOCK_ENTIREBUFFER != 0 { size } else { bytes };
    if start >= size || len == 0 || len > size {
        return Err(DSERR_INVALIDPARAM);
    }
    let first = len.min(size - start);
    Ok(Region { first_offset: start, first_len: first, second_len: len - first })
}

/// The play and write cursors, in bytes, of a buffer of `frames` frames
/// of `block` bytes whose mixer position is frame `at`, with `lag` frames
/// mixed and still queued at the endpoint.
pub fn cursors(at: u32, lag: u32, frames: u32, block: u32, playing: bool, looping: bool) -> (u32, u32) {
    let write = at.min(frames.saturating_sub(1)) * block;
    if !playing || frames == 0 {
        return (write, write);
    }
    let at = at.min(frames - 1);
    let play = if looping { (at + frames - lag % frames) % frames } else { at.saturating_sub(lag) };
    (play * block, write)
}

/// `SetCurrentPosition(pos)` on a buffer of `size` bytes in `block`-byte
/// frames: the frame it starts at. Microsoft: the position is from 0 to
/// the size less one; inferred: `DSERR_INVALIDPARAM` beyond, and a position
/// inside a frame starts at that frame.
pub fn set_position(size: u32, block: u32, pos: u32) -> Result<u32, u32> {
    if pos >= size || block == 0 {
        return Err(DSERR_INVALIDPARAM);
    }
    Ok(pos / block)
}
