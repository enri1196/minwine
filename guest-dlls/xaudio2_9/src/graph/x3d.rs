//! X3DAudio, by FAudio's F3DAudio on the program's own structures (D560 item
//! 6): FAudio only asserts what is checked here, and its assertions are
//! compiled out.

use guest_common::field;
use nt_types::abi::{X3dAudioDistanceCurve, X3dAudioDspSettings, X3dAudioEmitter, X3dAudioHandle, X3dAudioListener};
use xaudio2::x3d;

use crate::faudio::imports as fa;
use crate::ptr::GuestPtr;

/// X3DAudioInitialize: F3DAudio's 20 bytes (D717), with r1's channel count.
pub fn initialize(mask: u32, speed: f32, handle: GuestPtr<X3dAudioHandle>) {
    fa::F3DAudioInitialize8(mask, speed, handle);
    field!(handle, X3dAudioHandle.channel_count).write(x3d::channel_count(mask));
}

/// X3DAudioCalculate; nothing is written for what F3DAudio does not take.
pub fn calculate(
    handle: GuestPtr<X3dAudioHandle>,
    listener: GuestPtr<X3dAudioListener>,
    emitter: GuestPtr<X3dAudioEmitter>,
    flags: u32,
    dsp: GuestPtr<X3dAudioDspSettings>,
) {
    let h = handle.read();
    let count = h.channel_count;
    if !x3d::handle_ok(h.speaker_mask, count) || listener.is_null() || emitter.is_null() || dsp.is_null() {
        return;
    }
    let (e, d) = (emitter.read(), dsp.read());
    let channels = e.channel_count;
    let curves = e.curves();
    if !(1..=x3d::MAX_CHANNELS).contains(&channels)
        || (channels > 1 && e.channel_azimuths == 0)
        || !curves.iter().all(|&c| curve_ok(GuestPtr::new(c)))
        || d.dst_channel_count != count
        || d.src_channel_count != channels
    {
        return;
    }
    // Without an array for them, no delays.
    let flags = if d.delay_times == 0 { flags & !x3d::X3DAUDIO_CALCULATE_DELAY } else { flags };
    fa::F3DAudioCalculate(handle, listener, emitter, flags, dsp);
}

/// No curve, or one with points that F3DAudio can walk.
fn curve_ok(curve: GuestPtr<X3dAudioDistanceCurve>) -> bool {
    if curve.is_null() {
        return true;
    }
    let c = curve.read();
    c.points != 0 && (2..=x3d::MAX_CURVE_POINTS).contains(&{ c.point_count })
}
