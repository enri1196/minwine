//! The callback thunk (D550 item 6): the one function the engine thread's
//! callback context (D232) runs. Operation 115's `PASS` calls it as a
//! nested guest call on the engine thread, inside the pass, once per
//! FAudio callback: `thunk(kind, object, a, b)`.
//!
//! - A voice callback: `kind` is the IXAudio2VoiceCallback slot, `object`
//!   the program's callback object, `a` BytesRequired or the buffer's
//!   context, `b` the error of OnVoiceError.
//! - An engine callback: `kind` is `ENGINE_KIND` plus the
//!   IXAudio2EngineCallback slot, `object` this DLL's engine object, `a`
//!   the error of OnCriticalError; the program's engine callbacks are
//!   walked here ([`crate::engine::each_callback`]).

use guest_common::com::IXAudio2VoiceCallback;
use nt_types::Ptr;
use nt_types::window::xaudio2 as sel;
use xaudio2::slots::callback as cb;

use crate::engine::{self, Engine};
use crate::ptr::GuestPtr;

/// `object` is an [`Engine`] or an [`IXAudio2VoiceCallback`], as `kind` says;
/// `a` and `b` are the callback's arguments, a pointer or a number each.
pub extern "system" fn thunk(kind: Ptr, object: GuestPtr<u8>, a: Ptr, b: Ptr) -> u64 {
    let kind = nt_types::wide(kind);
    if kind >= sel::ENGINE_KIND {
        engine_callback(object.cast(), (kind - sel::ENGINE_KIND) as usize, nt_types::wide(a) as u32);
    } else {
        voice_callback(object.cast(), kind as usize, a, b);
    }
    0
}

fn engine_callback(engine: GuestPtr<Engine>, slot: usize, error: u32) {
    engine::each_callback(engine, |callback| match slot {
        cb::PASS_START => callback.on_processing_pass_start(),
        cb::PASS_END => callback.on_processing_pass_end(),
        _ => callback.on_critical_error(error),
    });
}

fn voice_callback(callback: GuestPtr<IXAudio2VoiceCallback>, slot: usize, a: Ptr, b: Ptr) {
    let context = GuestPtr::<u8>::new(nt_types::wide(a));
    match slot {
        cb::VOICE_PASS_START => callback.on_voice_processing_pass_start(nt_types::wide(a) as u32),
        cb::VOICE_PASS_END => callback.on_voice_processing_pass_end(),
        cb::STREAM_END => callback.on_stream_end(),
        cb::BUFFER_START => callback.on_buffer_start(context),
        cb::BUFFER_END => callback.on_buffer_end(context),
        cb::LOOP_END => callback.on_loop_end(context),
        _ => callback.on_voice_error(context, nt_types::wide(b) as u32),
    }
}
