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
//!   walked here ([`crate::engine::engine_callbacks`]).

use nt_types::window::xaudio2 as sel;
use xaudio2::slots::callback as cb;

use crate::base::method;
use crate::engine;
use crate::ptr::{call1, call2, call3};

pub extern "system" fn thunk(kind: nt_types::Ptr, object: nt_types::Ptr, a: nt_types::Ptr, b: nt_types::Ptr) -> u64 {
    let (kind, object, a, b) = (nt_types::wide(kind), nt_types::wide(object), nt_types::wide(a), nt_types::wide(b));
    if kind >= sel::ENGINE_KIND {
        engine::engine_callbacks(object, (kind - sel::ENGINE_KIND) as usize, a);
        return 0;
    }
    let slot = kind as usize;
    let f = method(object, slot);
    match slot {
        // OnVoiceProcessingPassStart(UINT32 BytesRequired).
        cb::VOICE_PASS_START => call2(f, object, a & 0xFFFF_FFFF),
        // OnBufferStart, OnBufferEnd, OnLoopEnd(void *pBufferContext).
        cb::BUFFER_START | cb::BUFFER_END | cb::LOOP_END => call2(f, object, a),
        // OnVoiceError(void *pBufferContext, HRESULT Error).
        cb::VOICE_ERROR => call3(f, object, a, b & 0xFFFF_FFFF),
        // OnVoiceProcessingPassEnd, OnStreamEnd.
        _ => call1(f, object),
    };
    0
}
