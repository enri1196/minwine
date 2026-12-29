//! XAudio2 2.9's interfaces (D1337): the two callback interfaces and an effect's
//! two (D1603), which xaudio2_9.dll calls on the program's objects, and its own
//! objects' second interfaces. The order of the methods and their arguments are Microsoft's:
//! its `windows` crate 0.62.2, generated from the SDK's headers (D1334).

use nt_types::abi::{WaveFormatEx, XapoLockBuffer, XapoProcessBuffer, XapoRegistrationProperties};

use super::{IUnknown, iid, interface};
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

    /// `IXAPO` (`xapo.h`), an effect.
    IXAPO(IXAPOVtbl): IUnknown = iid::IID_IXAPO {
        3 => get_registration_properties(out: GuestPtr<GuestPtr<XapoRegistrationProperties>>);
        4 => is_input_format_supported(
            output: GuestPtr<WaveFormatEx>, requested: GuestPtr<WaveFormatEx>,
            supported: GuestPtr<GuestPtr<WaveFormatEx>>,
        );
        5 => is_output_format_supported(
            input: GuestPtr<WaveFormatEx>, requested: GuestPtr<WaveFormatEx>,
            supported: GuestPtr<GuestPtr<WaveFormatEx>>,
        );
        6 => initialize(data: GuestPtr<u8>, bytes: u32);
        7 => reset() -> ();
        8 => lock_for_process(
            inputs: u32, input: GuestPtr<XapoLockBuffer>, outputs: u32, output: GuestPtr<XapoLockBuffer>,
        );
        9 => unlock_for_process() -> ();
        10 => process(
            inputs: u32, input: GuestPtr<XapoProcessBuffer>, outputs: u32, output: GuestPtr<XapoProcessBuffer>,
            enabled: u32,
        ) -> ();
        11 => calc_input_frames(output: u32) -> u32;
        12 => calc_output_frames(input: u32) -> u32;
    }

    /// `IXAPOParameters` (`xapo.h`).
    IXAPOParameters(IXAPOParametersVtbl): IUnknown = iid::IID_IXAPO_PARAMETERS {
        3 => set_parameters(parameters: GuestPtr<u8>, bytes: u32) -> ();
        4 => get_parameters(parameters: GuestPtr<u8>, bytes: u32) -> ();
    }
}
