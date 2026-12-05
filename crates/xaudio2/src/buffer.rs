//! SubmitSourceBuffer's checks (D554 item 8; MS-ADPCM, D556): every refusal
//! is `XAUDIO2_E_INVALID_CALL`, before FAudio is called (FAudio accepts
//! some of them, for example a play region that starts at the buffer's
//! end).

use nt_types::abi::Xaudio2Buffer;

use crate::flags::XAUDIO2_END_OF_STREAM;
use crate::hr::XAUDIO2_E_INVALID_CALL;
use crate::limits::{XAUDIO2_LOOP_INFINITE, XAUDIO2_MAX_BUFFER_BYTES, XAUDIO2_MAX_QUEUED_BUFFERS};

/// Check `b` for a voice of `block_align` bytes per block of
/// `samples_per_block` frames (1 for PCM and float) that has `queued`
/// buffers; `wma` when an `XAUDIO2_BUFFER_WMA` came with it. On an ADPCM
/// voice `PlayLength` and `LoopLength` are whole blocks (documented, D556),
/// and so are `PlayBegin` and `LoopBegin` (native run r3, D561).
pub fn check(b: &Xaudio2Buffer, block_align: u32, samples_per_block: u32, queued: u32, wma: bool) -> Result<(), u32> {
    let refuse = Err(XAUDIO2_E_INVALID_CALL);
    if wma
        || b.flags & !XAUDIO2_END_OF_STREAM != 0
        || b.audio_bytes == 0
        || b.audio_data == 0
        || b.audio_bytes > XAUDIO2_MAX_BUFFER_BYTES
        || block_align == 0
        || !b.audio_bytes.is_multiple_of(block_align)
        || queued >= XAUDIO2_MAX_QUEUED_BUFFERS
        || samples_per_block == 0
        || !b.play_length.is_multiple_of(samples_per_block)
        || !b.loop_length.is_multiple_of(samples_per_block)
        || !b.play_begin.is_multiple_of(samples_per_block)
        || !b.loop_begin.is_multiple_of(samples_per_block)
    {
        return refuse;
    }
    let frames = u64::from(b.audio_bytes / block_align) * u64::from(samples_per_block);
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
