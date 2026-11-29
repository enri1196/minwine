//! The vtable slots of XAudio2 2.9's interfaces, in the order of
//! Microsoft's `xaudio2.h` with `XAUDIO2_VER` 9 (D549 item 1). The guest
//! DLL's vtables are built from these indices, and its tests check every
//! table against them.

/// IXAudio2.
pub const IXAUDIO2: [&str; 13] = [
    "QueryInterface",
    "AddRef",
    "Release",
    "RegisterForCallbacks",
    "UnregisterForCallbacks",
    "CreateSourceVoice",
    "CreateSubmixVoice",
    "CreateMasteringVoice",
    "StartEngine",
    "StopEngine",
    "CommitChanges",
    "GetPerformanceData",
    "SetDebugConfiguration",
];

/// IXAudio2Extension.
pub const IXAUDIO2_EXTENSION: [&str; 5] =
    ["QueryInterface", "AddRef", "Release", "GetProcessingQuantum", "GetProcessor"];

/// IXAudio2Voice: the first 19 slots of every voice.
pub const IXAUDIO2_VOICE: [&str; 19] = [
    "GetVoiceDetails",
    "SetOutputVoices",
    "SetEffectChain",
    "EnableEffect",
    "DisableEffect",
    "GetEffectState",
    "SetEffectParameters",
    "GetEffectParameters",
    "SetFilterParameters",
    "GetFilterParameters",
    "SetOutputFilterParameters",
    "GetOutputFilterParameters",
    "SetVolume",
    "GetVolume",
    "SetChannelVolumes",
    "GetChannelVolumes",
    "SetOutputMatrix",
    "GetOutputMatrix",
    "DestroyVoice",
];

/// IXAudio2SourceVoice's own slots, after IXAudio2Voice's.
pub const IXAUDIO2_SOURCE_VOICE: [&str; 10] = [
    "Start",
    "Stop",
    "SubmitSourceBuffer",
    "FlushSourceBuffers",
    "Discontinuity",
    "ExitLoop",
    "GetState",
    "SetFrequencyRatio",
    "GetFrequencyRatio",
    "SetSourceSampleRate",
];

/// IXAudio2MasteringVoice's own slot, after IXAudio2Voice's.
pub const IXAUDIO2_MASTERING_VOICE: [&str; 1] = ["GetChannelMask"];

/// IXAPO (`xapo.h`; D560 items 2 and 3).
pub const IXAPO: [&str; 13] = [
    "QueryInterface",
    "AddRef",
    "Release",
    "GetRegistrationProperties",
    "IsInputFormatSupported",
    "IsOutputFormatSupported",
    "Initialize",
    "Reset",
    "LockForProcess",
    "UnlockForProcess",
    "Process",
    "CalcInputFrames",
    "CalcOutputFrames",
];

/// IXAPOParameters (`xapo.h`).
pub const IXAPO_PARAMETERS: [&str; 5] = ["QueryInterface", "AddRef", "Release", "SetParameters", "GetParameters"];

/// IXAudio2VoiceCallback (the program's object).
pub const IXAUDIO2_VOICE_CALLBACK: [&str; 7] = [
    "OnVoiceProcessingPassStart",
    "OnVoiceProcessingPassEnd",
    "OnStreamEnd",
    "OnBufferStart",
    "OnBufferEnd",
    "OnLoopEnd",
    "OnVoiceError",
];

/// IXAudio2EngineCallback (the program's object).
pub const IXAUDIO2_ENGINE_CALLBACK: [&str; 3] = ["OnProcessingPassStart", "OnProcessingPassEnd", "OnCriticalError"];

/// The index of `name` in `table` (a test and build-time helper).
pub const fn index(table: &[&str], name: &str) -> usize {
    let mut i = 0;
    while i < table.len() {
        if eq(table[i], name) {
            return i;
        }
        i += 1;
    }
    panic!("no such slot")
}

const fn eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// A voice method's slot: IXAudio2Voice's, then the derived interface's.
pub const fn voice(name: &str) -> usize {
    index(&IXAUDIO2_VOICE, name)
}

pub const fn source(name: &str) -> usize {
    IXAUDIO2_VOICE.len() + index(&IXAUDIO2_SOURCE_VOICE, name)
}

/// The voice callback's slots, as the runtime names them to the facade's
/// thunk (operation 115's callback kinds).
pub mod callback {
    use super::{IXAUDIO2_ENGINE_CALLBACK, IXAUDIO2_VOICE_CALLBACK, index};
    pub const VOICE_PASS_START: usize = index(&IXAUDIO2_VOICE_CALLBACK, "OnVoiceProcessingPassStart");
    pub const VOICE_PASS_END: usize = index(&IXAUDIO2_VOICE_CALLBACK, "OnVoiceProcessingPassEnd");
    pub const STREAM_END: usize = index(&IXAUDIO2_VOICE_CALLBACK, "OnStreamEnd");
    pub const BUFFER_START: usize = index(&IXAUDIO2_VOICE_CALLBACK, "OnBufferStart");
    pub const BUFFER_END: usize = index(&IXAUDIO2_VOICE_CALLBACK, "OnBufferEnd");
    pub const LOOP_END: usize = index(&IXAUDIO2_VOICE_CALLBACK, "OnLoopEnd");
    pub const VOICE_ERROR: usize = index(&IXAUDIO2_VOICE_CALLBACK, "OnVoiceError");
    pub const PASS_START: usize = index(&IXAUDIO2_ENGINE_CALLBACK, "OnProcessingPassStart");
    pub const PASS_END: usize = index(&IXAUDIO2_ENGINE_CALLBACK, "OnProcessingPassEnd");
    pub const CRITICAL_ERROR: usize = index(&IXAUDIO2_ENGINE_CALLBACK, "OnCriticalError");
}
