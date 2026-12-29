//! SubmitSourceBuffer's checks (D554 item 8; MS-ADPCM, D556): every refusal
//! is `XAUDIO2_E_INVALID_CALL`, before FAudio is called (FAudio accepts
//! some of them, for example a play region that starts at the buffer's
//! end). xWMA's are D1602's.

use nt_types::abi::Xaudio2Buffer;

use crate::flags::XAUDIO2_END_OF_STREAM;
use crate::format::Source;
use crate::hr::XAUDIO2_E_INVALID_CALL;
use crate::limits::{XAUDIO2_LOOP_INFINITE, XAUDIO2_MAX_BUFFER_BYTES, XAUDIO2_MAX_QUEUED_BUFFERS};

/// What a voice's format says of its buffers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    /// The bytes of a block, and its frames: 1 for PCM and float.
    pub block_align: u32,
    pub samples_per_block: u32,
    /// For xWMA, the bytes of a decoded frame ([`Source::decoded_frame`]).
    pub decoded_frame: Option<u32>,
}

impl Shape {
    pub fn of(format: &Source) -> Shape {
        Shape {
            block_align: format.block_align,
            samples_per_block: format.samples_per_block,
            decoded_frame: format.decoded_frame(),
        }
    }
}

/// What the `XAUDIO2_BUFFER_WMA` of a buffer says: its packets, and the bytes
/// they are when they are all decoded (the last entry of its array).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packets {
    pub count: u32,
    pub decoded: u32,
}

/// The most packets of a buffer (documented for `XAUDIO2_BUFFER_WMA`).
pub const MAX_PACKETS: u32 = 64 * 1024;

/// The frames of buffer `b`; `None` when its size, or what says its size, is
/// refused. An xWMA buffer needs its `packets`, and no other has any.
fn frames(b: &Xaudio2Buffer, shape: &Shape, packets: Option<Packets>) -> Option<u64> {
    match (shape.decoded_frame, packets) {
        (None, None) => Some(u64::from(b.audio_bytes / shape.block_align) * u64::from(shape.samples_per_block)),
        (Some(frame), Some(p)) if frame != 0 && (1..=MAX_PACKETS).contains(&p.count) && p.decoded >= frame => {
            Some(u64::from(p.decoded / frame))
        }
        _ => None,
    }
}

/// `b` as a voice of the format `shape` plays it: Windows takes an xWMA buffer
/// that ends in a part of a packet, and a play region past the sound's end,
/// which it plays up to there (native run 52524971790, D1604).
pub fn fit(mut b: Xaudio2Buffer, shape: &Shape, packets: Option<Packets>) -> Xaudio2Buffer {
    if let (Some(frame), Some(p)) = (shape.decoded_frame, packets) {
        b.audio_bytes -= b.audio_bytes.checked_rem(shape.block_align).unwrap_or(0);
        let rest = p.decoded.checked_div(frame).unwrap_or(0).saturating_sub(b.play_begin);
        b.play_length = b.play_length.min(rest);
    }
    b
}

/// Check `b`, with the `packets` that came with it, for a voice of the format
/// `shape` that has `queued` buffers. On an ADPCM voice `PlayLength` and
/// `LoopLength` are whole blocks (documented, D556), and so are `PlayBegin` and
/// `LoopBegin` (native run r3, D561). On an xWMA voice the regions count
/// decoded frames; which of them Windows refuses is inferred (D1602).
pub fn check(b: &Xaudio2Buffer, shape: &Shape, queued: u32, packets: Option<Packets>) -> Result<(), u32> {
    let refuse = Err(XAUDIO2_E_INVALID_CALL);
    let samples_per_block = shape.samples_per_block;
    if b.flags & !XAUDIO2_END_OF_STREAM != 0
        || b.audio_bytes == 0
        || b.audio_data == 0
        || b.audio_bytes > XAUDIO2_MAX_BUFFER_BYTES
        || shape.block_align == 0
        || !b.audio_bytes.is_multiple_of(shape.block_align)
        || queued >= XAUDIO2_MAX_QUEUED_BUFFERS
        || samples_per_block == 0
        || !b.play_length.is_multiple_of(samples_per_block)
        || !b.loop_length.is_multiple_of(samples_per_block)
        || !b.play_begin.is_multiple_of(samples_per_block)
        || !b.loop_begin.is_multiple_of(samples_per_block)
    {
        return refuse;
    }
    let Some(frames) = frames(b, shape, packets) else { return refuse };
    let begin = u64::from(b.play_begin);
    if begin >= frames || begin + u64::from(b.play_length) > frames {
        return refuse;
    }
    let play_end = if b.play_length == 0 { frames } else { begin + u64::from(b.play_length) };
    if b.loop_count == 0 {
        return if b.loop_begin != 0 || b.loop_length != 0 { refuse } else { Ok(()) };
    }
    if b.loop_count > XAUDIO2_LOOP_INFINITE {
        return refuse;
    }
    let loop_begin = u64::from(b.loop_begin);
    if loop_begin >= play_end {
        return refuse;
    }
    let loop_end = if b.loop_length == 0 { play_end } else { loop_begin + u64::from(b.loop_length) };
    if loop_end <= begin || loop_end > play_end {
        return refuse;
    }
    Ok(())
}
