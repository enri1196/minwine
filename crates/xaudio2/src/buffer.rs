//! SubmitSourceBuffer's checks on a PCM or float voice (D554 item 8): every
//! refusal is `XAUDIO2_E_INVALID_CALL`, before FAudio is called (FAudio
//! accepts some of them, for example a play region that starts at the
//! buffer's end).

use crate::flags::XAUDIO2_END_OF_STREAM;
use crate::hr::XAUDIO2_E_INVALID_CALL;
use crate::layout::Buffer;
use crate::limits::{XAUDIO2_LOOP_INFINITE, XAUDIO2_MAX_BUFFER_BYTES, XAUDIO2_MAX_QUEUED_BUFFERS};

/// Check `b` for a voice of `block_align` bytes per frame that has `queued`
/// buffers; `wma` when an `XAUDIO2_BUFFER_WMA` came with it.
pub fn check(b: &Buffer, block_align: u32, queued: u32, wma: bool) -> Result<(), u32> {
    let refuse = Err(XAUDIO2_E_INVALID_CALL);
    if wma
        || b.flags & !XAUDIO2_END_OF_STREAM != 0
        || b.audio_bytes == 0
        || b.audio_data == 0
        || b.audio_bytes > XAUDIO2_MAX_BUFFER_BYTES
        || block_align == 0
        || !b.audio_bytes.is_multiple_of(block_align)
        || queued >= XAUDIO2_MAX_QUEUED_BUFFERS
    {
        return refuse;
    }
    let frames = u64::from(b.audio_bytes / block_align);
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
