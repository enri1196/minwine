//! XAudio2 2.9's interfaces (D1337): the two callback interfaces that
//! xaudio2_9.dll calls on the program's objects, and its own objects' second
//! interfaces. The order of the methods and their arguments are Microsoft's:
//! its `windows` crate 0.62.2, generated from the SDK's headers (D1334).

use super::{IUnknown, interface};
use crate::ptr::GuestPtr;

interface! {
    /// `IXAudio2VoiceCallback` (`xaudio2.h`), the program's. It is no COM
    /// interface: it has none of `IUnknown`'s methods.
    IXAudio2VoiceCallback(IXAudio2VoiceCallbackVtbl) {
        0 => on_voice_processing_pass_start(bytes_required: u32) -> ();
        1 => on_voice_processing_pass_end() -> ();
        2 => on_stream_end() -> ();
        3 => on_buffer_start(context: GuestPtr<u8>) -> ();
        4 => on_buffer_end(context: GuestPtr<u8>) -> ();
        5 => on_loop_end(context: GuestPtr<u8>) -> ();
        6 => on_voice_error(context: GuestPtr<u8>, error: u32) -> ();
    }

    /// `IXAudio2EngineCallback` (`xaudio2.h`), the program's. It is no COM
    /// interface either.
    IXAudio2EngineCallback(IXAudio2EngineCallbackVtbl) {
        0 => on_processing_pass_start() -> ();
        1 => on_processing_pass_end() -> ();
        2 => on_critical_error(error: u32) -> ();
    }

    /// `IXAudio2Extension` (`xaudio2.h`).
    IXAudio2Extension(IXAudio2ExtensionVtbl): IUnknown {
        3 => get_processing_quantum;
        4 => get_processor;
    }

    /// `IXAPOParameters` (`xapo.h`).
    IXAPOParameters(IXAPOParametersVtbl): IUnknown {
        3 => set_parameters;
        4 => get_parameters;
    }
}
