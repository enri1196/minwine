//! Hand-declared bindings for the pinned FAudio 26.11 (D225: no crate
//! exists; D550 item 5). Declared from the pinned headers `FAudio.h`,
//! `FAudioFX.h`, `FAPO.h`, `FAPOFX.h` and `F3DAudio.h`, plus the two
//! platform-contract functions of `src/FAudio_internal.h`.
//!
//! The headers wrap most structures in `#pragma pack(push, 1)`: those are
//! `#[repr(C, packed)]` here (read their fields by value, never by
//! reference). The callback tables and `FAPO` are outside the packed
//! regions and keep C's natural layout. The sizes and offsets are checked
//! against the host C compiler's reading of the same headers by
//! `tests/faudio_layout.rs`.

#![allow(non_camel_case_types, non_snake_case)]

use std::ffi::c_void;
use std::marker::{PhantomData, PhantomPinned};

/// The engine (`struct FAudio`), opaque.
#[repr(C)]
#[derive(Debug)]
pub struct FAudio {
    _opaque: [u8; 0],
    _marker: PhantomData<(*mut u8, PhantomPinned)>,
}

/// A voice (`struct FAudioVoice`), opaque. Source, submix and mastering
/// voices are all this type in FAudio.
#[repr(C)]
#[derive(Debug)]
pub struct FAudioVoice {
    _opaque: [u8; 0],
    _marker: PhantomData<(*mut u8, PhantomPinned)>,
}

pub type FAudioSourceVoice = FAudioVoice;
pub type FAudioSubmixVoice = FAudioVoice;
pub type FAudioMasteringVoice = FAudioVoice;

/// `FAudioProcessor`.
pub type FAudioProcessor = u32;
/// `FAudioDeviceRole` (a C enum: `int`).
pub type FAudioDeviceRole = i32;
/// `FAudioFilterType` (a C enum: `int`).
pub type FAudioFilterType = i32;
/// `FAudioStreamCategory` (a C enum: `int`).
pub type FAudioStreamCategory = i32;

pub const FAUDIO_DEFAULT_PROCESSOR: FAudioProcessor = 0xFFFF_FFFF;

pub const FAUDIO_OK: u32 = 0x0;
pub const FAUDIO_E_FAIL: u32 = 0x8000_4005;
pub const FAUDIO_E_OUT_OF_MEMORY: u32 = 0x8007_000e;
pub const FAUDIO_E_INVALID_ARG: u32 = 0x8007_0057;
pub const FAUDIO_E_UNSUPPORTED_FORMAT: u32 = 0x8889_0008;
pub const FAUDIO_E_INVALID_CALL: u32 = 0x8896_0001;
pub const FAUDIO_E_DEVICE_INVALIDATED: u32 = 0x8896_0004;
pub const FAPO_E_FORMAT_UNSUPPORTED: u32 = 0x8897_0001;

pub const FAUDIO_MAX_BUFFER_BYTES: u32 = 0x8000_0000;
pub const FAUDIO_MAX_QUEUED_BUFFERS: u32 = 64;
pub const FAUDIO_MAX_AUDIO_CHANNELS: u32 = 64;
pub const FAUDIO_MIN_SAMPLE_RATE: u32 = 1000;
pub const FAUDIO_MAX_SAMPLE_RATE: u32 = 200_000;
pub const FAUDIO_MAX_VOLUME_LEVEL: f32 = 16_777_216.0;
pub const FAUDIO_MIN_FREQ_RATIO: f32 = 1.0 / 1024.0;
pub const FAUDIO_MAX_FREQ_RATIO: f32 = 1024.0;
pub const FAUDIO_DEFAULT_FREQ_RATIO: f32 = 2.0;
pub const FAUDIO_MAX_FILTER_ONEOVERQ: f32 = 1.5;
pub const FAUDIO_MAX_FILTER_FREQUENCY: f32 = 1.0;
pub const FAUDIO_MAX_LOOP_COUNT: u32 = 254;
pub const FAUDIO_COMMIT_NOW: u32 = 0;
pub const FAUDIO_COMMIT_ALL: u32 = 0;
pub const FAUDIO_INVALID_OPSET: u32 = u32::MAX;
pub const FAUDIO_NO_LOOP_REGION: u32 = 0;
pub const FAUDIO_LOOP_INFINITE: u32 = 255;
pub const FAUDIO_DEFAULT_CHANNELS: u32 = 0;
pub const FAUDIO_DEFAULT_SAMPLERATE: u32 = 0;

pub const FAUDIO_DEBUG_ENGINE: u32 = 0x0001;
pub const FAUDIO_VOICE_NOPITCH: u32 = 0x0002;
pub const FAUDIO_VOICE_NOSRC: u32 = 0x0004;
pub const FAUDIO_VOICE_USEFILTER: u32 = 0x0008;
pub const FAUDIO_VOICE_MUSIC: u32 = 0x0010;
pub const FAUDIO_PLAY_TAILS: u32 = 0x0020;
pub const FAUDIO_END_OF_STREAM: u32 = 0x0040;
pub const FAUDIO_SEND_USEFILTER: u32 = 0x0080;
pub const FAUDIO_VOICE_NOSAMPLESPLAYED: u32 = 0x0100;
pub const FAUDIO_1024_QUANTUM: u32 = 0x8000;

pub const FAUDIO_FORMAT_PCM: u16 = 1;
pub const FAUDIO_FORMAT_MSADPCM: u16 = 2;
pub const FAUDIO_FORMAT_IEEE_FLOAT: u16 = 3;
pub const FAUDIO_FORMAT_WMAUDIO2: u16 = 0x0161;
pub const FAUDIO_FORMAT_WMAUDIO3: u16 = 0x0162;
pub const FAUDIO_FORMAT_WMAUDIO_LOSSLESS: u16 = 0x0163;
pub const FAUDIO_FORMAT_XMAUDIO2: u16 = 0x0166;
pub const FAUDIO_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

pub const SPEAKER_FRONT_LEFT: u32 = 0x1;
pub const SPEAKER_FRONT_RIGHT: u32 = 0x2;
pub const SPEAKER_FRONT_CENTER: u32 = 0x4;
pub const SPEAKER_LOW_FREQUENCY: u32 = 0x8;
pub const SPEAKER_BACK_LEFT: u32 = 0x10;
pub const SPEAKER_BACK_RIGHT: u32 = 0x20;
pub const SPEAKER_SIDE_LEFT: u32 = 0x200;
pub const SPEAKER_SIDE_RIGHT: u32 = 0x400;
pub const SPEAKER_MONO: u32 = SPEAKER_FRONT_CENTER;
pub const SPEAKER_STEREO: u32 = SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT;
pub const SPEAKER_2POINT1: u32 = SPEAKER_STEREO | SPEAKER_LOW_FREQUENCY;
pub const SPEAKER_QUAD: u32 = SPEAKER_STEREO | SPEAKER_BACK_LEFT | SPEAKER_BACK_RIGHT;
pub const SPEAKER_4POINT1: u32 = SPEAKER_QUAD | SPEAKER_LOW_FREQUENCY;
pub const SPEAKER_5POINT1: u32 = SPEAKER_4POINT1 | SPEAKER_FRONT_CENTER;
pub const SPEAKER_7POINT1_SURROUND: u32 = SPEAKER_5POINT1 | SPEAKER_SIDE_LEFT | SPEAKER_SIDE_RIGHT;

pub const F3DAUDIO_HANDLE_BYTESIZE: usize = 20;
/// `F3DAUDIO_HANDLE`.
pub type F3DAUDIO_HANDLE = [u8; F3DAUDIO_HANDLE_BYTESIZE];

// FAudio.h, inside `#pragma pack(push, 1)`.

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FAudioGUID {
    pub Data1: u32,
    pub Data2: u16,
    pub Data3: u16,
    pub Data4: [u8; 8],
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FAudioWaveFormatEx {
    pub wFormatTag: u16,
    pub nChannels: u16,
    pub nSamplesPerSec: u32,
    pub nAvgBytesPerSec: u32,
    pub nBlockAlign: u16,
    pub wBitsPerSample: u16,
    pub cbSize: u16,
}

/// `FAudioWaveFormatExtensible`; `Samples` is the header's union of
/// `wValidBitsPerSample`, `wSamplesPerBlock` and `wReserved`.
#[repr(C, packed)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FAudioWaveFormatExtensible {
    pub Format: FAudioWaveFormatEx,
    pub Samples: u16,
    pub dwChannelMask: u32,
    pub SubFormat: FAudioGUID,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FAudioADPCMCoefSet {
    pub iCoef1: i16,
    pub iCoef2: i16,
}

/// `FAudioADPCMWaveFormat` without its flexible `aCoef[]` array, which
/// follows it in memory (`wNumCoef` pairs).
#[repr(C, packed)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FAudioADPCMWaveFormat {
    pub wfx: FAudioWaveFormatEx,
    pub wSamplesPerBlock: u16,
    pub wNumCoef: u16,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct FAudioDeviceDetails {
    pub DeviceID: [i16; 256],
    pub DisplayName: [i16; 256],
    pub Role: FAudioDeviceRole,
    pub OutputFormat: FAudioWaveFormatExtensible,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FAudioVoiceDetails {
    pub CreationFlags: u32,
    pub ActiveFlags: u32,
    pub InputChannels: u32,
    pub InputSampleRate: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct FAudioSendDescriptor {
    pub Flags: u32,
    pub pOutputVoice: *mut FAudioVoice,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct FAudioVoiceSends {
    pub SendCount: u32,
    pub pSends: *mut FAudioSendDescriptor,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct FAudioEffectDescriptor {
    pub pEffect: *mut FAPO,
    pub InitialState: i32,
    pub OutputChannels: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct FAudioEffectChain {
    pub EffectCount: u32,
    pub pEffectDescriptors: *mut FAudioEffectDescriptor,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FAudioFilterParameters {
    pub Type: FAudioFilterType,
    pub Frequency: f32,
    pub OneOverQ: f32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FAudioFilterParametersEXT {
    pub Type: FAudioFilterType,
    pub Frequency: f32,
    pub OneOverQ: f32,
    pub WetDryMix: f32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct FAudioBuffer {
    pub Flags: u32,
    pub AudioBytes: u32,
    pub pAudioData: *const u8,
    pub PlayBegin: u32,
    pub PlayLength: u32,
    pub LoopBegin: u32,
    pub LoopLength: u32,
    pub LoopCount: u32,
    pub pContext: *mut c_void,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct FAudioBufferWMA {
    pub pDecodedPacketCumulativeBytes: *const u32,
    pub PacketCount: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct FAudioVoiceState {
    pub pCurrentBufferContext: *mut c_void,
    pub BuffersQueued: u32,
    pub SamplesPlayed: u64,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FAudioPerformanceData {
    pub AudioCyclesSinceLastQuery: u64,
    pub TotalCyclesSinceLastQuery: u64,
    pub MinimumCyclesPerQuantum: u32,
    pub MaximumCyclesPerQuantum: u32,
    pub MemoryUsageInBytes: u32,
    pub CurrentLatencyInSamples: u32,
    pub GlitchesSinceEngineStarted: u32,
    pub ActiveSourceVoiceCount: u32,
    pub TotalSourceVoiceCount: u32,
    pub ActiveSubmixVoiceCount: u32,
    pub ActiveResamplerCount: u32,
    pub ActiveMatrixMixCount: u32,
    pub ActiveXmaSourceVoices: u32,
    pub ActiveXmaStreams: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FAudioDebugConfiguration {
    pub TraceMask: u32,
    pub BreakMask: u32,
    pub LogThreadID: i32,
    pub LogFileline: i32,
    pub LogFunctionName: i32,
    pub LogTiming: i32,
}

// FAudio.h, outside the packed region: the callback tables.

pub type OnCriticalErrorFunc = unsafe extern "C" fn(callback: *mut FAudioEngineCallback, error: u32);
pub type OnProcessingPassEndFunc = unsafe extern "C" fn(callback: *mut FAudioEngineCallback);
pub type OnProcessingPassStartFunc = unsafe extern "C" fn(callback: *mut FAudioEngineCallback);

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FAudioEngineCallback {
    pub OnCriticalError: Option<OnCriticalErrorFunc>,
    pub OnProcessingPassEnd: Option<OnProcessingPassEndFunc>,
    pub OnProcessingPassStart: Option<OnProcessingPassStartFunc>,
}

pub type OnBufferEndFunc = unsafe extern "C" fn(callback: *mut FAudioVoiceCallback, context: *mut c_void);
pub type OnBufferStartFunc = unsafe extern "C" fn(callback: *mut FAudioVoiceCallback, context: *mut c_void);
pub type OnLoopEndFunc = unsafe extern "C" fn(callback: *mut FAudioVoiceCallback, context: *mut c_void);
pub type OnStreamEndFunc = unsafe extern "C" fn(callback: *mut FAudioVoiceCallback);
pub type OnVoiceErrorFunc = unsafe extern "C" fn(callback: *mut FAudioVoiceCallback, context: *mut c_void, error: u32);
pub type OnVoiceProcessingPassEndFunc = unsafe extern "C" fn(callback: *mut FAudioVoiceCallback);
pub type OnVoiceProcessingPassStartFunc = unsafe extern "C" fn(callback: *mut FAudioVoiceCallback, bytes_required: u32);

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FAudioVoiceCallback {
    pub OnBufferEnd: Option<OnBufferEndFunc>,
    pub OnBufferStart: Option<OnBufferStartFunc>,
    pub OnLoopEnd: Option<OnLoopEndFunc>,
    pub OnStreamEnd: Option<OnStreamEndFunc>,
    pub OnVoiceError: Option<OnVoiceErrorFunc>,
    pub OnVoiceProcessingPassEnd: Option<OnVoiceProcessingPassEndFunc>,
    pub OnVoiceProcessingPassStart: Option<OnVoiceProcessingPassStartFunc>,
}

// FAPO.h: the effect object's function table (outside its packed region).

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FAPO {
    pub AddRef: Option<unsafe extern "C" fn(fapo: *mut c_void) -> i32>,
    pub Release: Option<unsafe extern "C" fn(fapo: *mut c_void) -> i32>,
    pub GetRegistrationProperties: Option<unsafe extern "C" fn(fapo: *mut c_void, props: *mut *mut c_void) -> u32>,
    pub IsInputFormatSupported: Option<
        unsafe extern "C" fn(
            fapo: *mut c_void,
            output: *const FAudioWaveFormatEx,
            requested: *const FAudioWaveFormatEx,
            supported: *mut *mut FAudioWaveFormatEx,
        ) -> u32,
    >,
    pub IsOutputFormatSupported: Option<
        unsafe extern "C" fn(
            fapo: *mut c_void,
            input: *const FAudioWaveFormatEx,
            requested: *const FAudioWaveFormatEx,
            supported: *mut *mut FAudioWaveFormatEx,
        ) -> u32,
    >,
    pub Initialize: Option<unsafe extern "C" fn(fapo: *mut c_void, data: *const c_void, size: u32) -> u32>,
    pub Reset: Option<unsafe extern "C" fn(fapo: *mut c_void)>,
    pub LockForProcess: Option<
        unsafe extern "C" fn(
            fapo: *mut c_void,
            input_count: u32,
            input: *const c_void,
            output_count: u32,
            output: *const c_void,
        ) -> u32,
    >,
    pub UnlockForProcess: Option<unsafe extern "C" fn(fapo: *mut c_void)>,
    pub Process: Option<
        unsafe extern "C" fn(
            fapo: *mut c_void,
            input_count: u32,
            input: *const c_void,
            output_count: u32,
            output: *mut c_void,
            enabled: i32,
        ),
    >,
    pub CalcInputFrames: Option<unsafe extern "C" fn(fapo: *mut c_void, output_frames: u32) -> u32>,
    pub CalcOutputFrames: Option<unsafe extern "C" fn(fapo: *mut c_void, input_frames: u32) -> u32>,
    pub SetParameters: Option<unsafe extern "C" fn(fapo: *mut c_void, params: *const c_void, size: u32)>,
    pub GetParameters: Option<unsafe extern "C" fn(fapo: *mut c_void, params: *mut c_void, size: u32)>,
}

// FAudioFX.h, inside `#pragma pack(push, 1)`.

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct FAudioFXVolumeMeterLevels {
    pub pPeakLevels: *mut f32,
    pub pRMSLevels: *mut f32,
    pub ChannelCount: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FAudioFXReverbParameters {
    pub WetDryMix: f32,
    pub ReflectionsDelay: u32,
    pub ReverbDelay: u8,
    pub RearDelay: u8,
    pub PositionLeft: u8,
    pub PositionRight: u8,
    pub PositionMatrixLeft: u8,
    pub PositionMatrixRight: u8,
    pub EarlyDiffusion: u8,
    pub LateDiffusion: u8,
    pub LowEQGain: u8,
    pub LowEQCutoff: u8,
    pub HighEQGain: u8,
    pub HighEQCutoff: u8,
    pub RoomFilterFreq: f32,
    pub RoomFilterMain: f32,
    pub RoomFilterHF: f32,
    pub ReflectionsGain: f32,
    pub ReverbGain: f32,
    pub DecayTime: f32,
    pub Density: f32,
    pub RoomSize: f32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FAudioFXReverbParameters9 {
    pub WetDryMix: f32,
    pub ReflectionsDelay: u32,
    pub ReverbDelay: u8,
    pub RearDelay: u8,
    pub SideDelay: u8,
    pub PositionLeft: u8,
    pub PositionRight: u8,
    pub PositionMatrixLeft: u8,
    pub PositionMatrixRight: u8,
    pub EarlyDiffusion: u8,
    pub LateDiffusion: u8,
    pub LowEQGain: u8,
    pub LowEQCutoff: u8,
    pub HighEQGain: u8,
    pub HighEQCutoff: u8,
    pub RoomFilterFreq: f32,
    pub RoomFilterMain: f32,
    pub RoomFilterHF: f32,
    pub ReflectionsGain: f32,
    pub ReverbGain: f32,
    pub DecayTime: f32,
    pub Density: f32,
    pub RoomSize: f32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FAudioFXReverbI3DL2Parameters {
    pub WetDryMix: f32,
    pub Room: i32,
    pub RoomHF: i32,
    pub RoomRolloffFactor: f32,
    pub DecayTime: f32,
    pub DecayHFRatio: f32,
    pub Reflections: i32,
    pub ReflectionsDelay: f32,
    pub Reverb: i32,
    pub ReverbDelay: f32,
    pub Diffusion: f32,
    pub Density: f32,
    pub HFReference: f32,
}

// FAPOFX.h, inside `#pragma pack(push, 1)`.

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FAPOFXEQParameters {
    pub FrequencyCenter0: f32,
    pub Gain0: f32,
    pub Bandwidth0: f32,
    pub FrequencyCenter1: f32,
    pub Gain1: f32,
    pub Bandwidth1: f32,
    pub FrequencyCenter2: f32,
    pub Gain2: f32,
    pub Bandwidth2: f32,
    pub FrequencyCenter3: f32,
    pub Gain3: f32,
    pub Bandwidth3: f32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FAPOFXMasteringLimiterParameters {
    pub Release: u32,
    pub Loudness: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FAPOFXReverbParameters {
    pub Diffusion: f32,
    pub RoomSize: f32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FAPOFXEchoParameters {
    pub WetDryMix: f32,
    pub Feedback: f32,
    pub Delay: f32,
}

// F3DAudio.h, inside `#pragma pack(push, 1)`.

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct F3DAUDIO_VECTOR {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct F3DAUDIO_DISTANCE_CURVE_POINT {
    pub Distance: f32,
    pub DSPSetting: f32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct F3DAUDIO_DISTANCE_CURVE {
    pub pPoints: *mut F3DAUDIO_DISTANCE_CURVE_POINT,
    pub PointCount: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct F3DAUDIO_CONE {
    pub InnerAngle: f32,
    pub OuterAngle: f32,
    pub InnerVolume: f32,
    pub OuterVolume: f32,
    pub InnerLPF: f32,
    pub OuterLPF: f32,
    pub InnerReverb: f32,
    pub OuterReverb: f32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct F3DAUDIO_LISTENER {
    pub OrientFront: F3DAUDIO_VECTOR,
    pub OrientTop: F3DAUDIO_VECTOR,
    pub Position: F3DAUDIO_VECTOR,
    pub Velocity: F3DAUDIO_VECTOR,
    pub pCone: *mut F3DAUDIO_CONE,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct F3DAUDIO_EMITTER {
    pub pCone: *mut F3DAUDIO_CONE,
    pub OrientFront: F3DAUDIO_VECTOR,
    pub OrientTop: F3DAUDIO_VECTOR,
    pub Position: F3DAUDIO_VECTOR,
    pub Velocity: F3DAUDIO_VECTOR,
    pub InnerRadius: f32,
    pub InnerRadiusAngle: f32,
    pub ChannelCount: u32,
    pub ChannelRadius: f32,
    pub pChannelAzimuths: *mut f32,
    pub pVolumeCurve: *mut F3DAUDIO_DISTANCE_CURVE,
    pub pLFECurve: *mut F3DAUDIO_DISTANCE_CURVE,
    pub pLPFDirectCurve: *mut F3DAUDIO_DISTANCE_CURVE,
    pub pLPFReverbCurve: *mut F3DAUDIO_DISTANCE_CURVE,
    pub pReverbCurve: *mut F3DAUDIO_DISTANCE_CURVE,
    pub CurveDistanceScaler: f32,
    pub DopplerScaler: f32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct F3DAUDIO_DSP_SETTINGS {
    pub pMatrixCoefficients: *mut f32,
    pub pDelayTimes: *mut f32,
    pub SrcChannelCount: u32,
    pub DstChannelCount: u32,
    pub LPFDirectCoefficient: f32,
    pub LPFReverbCoefficient: f32,
    pub ReverbLevel: f32,
    pub DopplerFactor: f32,
    pub EmitterToListenerAngle: f32,
    pub EmitterToListenerDistance: f32,
    pub EmitterVelocityComponent: f32,
    pub ListenerVelocityComponent: f32,
}

// SAFETY: every declaration below matches the pinned FAudio 26.11 headers
// named in this module's documentation (checked function by function when
// written; the structures by `tests/faudio_layout.rs`), and the symbols come
// from `libFAudio-core.a`, linked by this crate's build script.
unsafe extern "C" {
    // FAudio.h: the engine.
    pub fn FAudioLinkedVersion() -> u32;
    pub fn FAudioCreate(ppFAudio: *mut *mut FAudio, Flags: u32, XAudio2Processor: FAudioProcessor) -> u32;
    pub fn FAudio_AddRef(audio: *mut FAudio) -> u32;
    pub fn FAudio_Release(audio: *mut FAudio) -> u32;
    pub fn FAudio_RegisterForCallbacks(audio: *mut FAudio, pCallback: *mut FAudioEngineCallback) -> u32;
    pub fn FAudio_UnregisterForCallbacks(audio: *mut FAudio, pCallback: *mut FAudioEngineCallback);
    pub fn FAudio_CreateSourceVoice(
        audio: *mut FAudio,
        ppSourceVoice: *mut *mut FAudioSourceVoice,
        pSourceFormat: *const FAudioWaveFormatEx,
        Flags: u32,
        MaxFrequencyRatio: f32,
        pCallback: *mut FAudioVoiceCallback,
        pSendList: *const FAudioVoiceSends,
        pEffectChain: *const FAudioEffectChain,
    ) -> u32;
    pub fn FAudio_CreateSubmixVoice(
        audio: *mut FAudio,
        ppSubmixVoice: *mut *mut FAudioSubmixVoice,
        InputChannels: u32,
        InputSampleRate: u32,
        Flags: u32,
        ProcessingStage: u32,
        pSendList: *const FAudioVoiceSends,
        pEffectChain: *const FAudioEffectChain,
    ) -> u32;
    pub fn FAudio_CreateMasteringVoice(
        audio: *mut FAudio,
        ppMasteringVoice: *mut *mut FAudioMasteringVoice,
        InputChannels: u32,
        InputSampleRate: u32,
        Flags: u32,
        DeviceIndex: u32,
        pEffectChain: *const FAudioEffectChain,
    ) -> u32;
    pub fn FAudio_StartEngine(audio: *mut FAudio) -> u32;
    pub fn FAudio_StopEngine(audio: *mut FAudio);
    pub fn FAudio_CommitOperationSet(audio: *mut FAudio, OperationSet: u32) -> u32;
    pub fn FAudio_GetPerformanceData(audio: *mut FAudio, pPerfData: *mut FAudioPerformanceData);
    pub fn FAudio_SetDebugConfiguration(
        audio: *mut FAudio,
        pDebugConfiguration: *mut FAudioDebugConfiguration,
        pReserved: *mut c_void,
    );
    pub fn FAudio_GetProcessingQuantum(audio: *mut FAudio, quantumNumerator: *mut u32, quantumDenominator: *mut u32);

    // FAudio.h: every voice.
    pub fn FAudioVoice_GetVoiceDetails(voice: *mut FAudioVoice, pVoiceDetails: *mut FAudioVoiceDetails);
    pub fn FAudioVoice_SetOutputVoices(voice: *mut FAudioVoice, pSendList: *const FAudioVoiceSends) -> u32;
    pub fn FAudioVoice_SetEffectChain(voice: *mut FAudioVoice, pEffectChain: *const FAudioEffectChain) -> u32;
    pub fn FAudioVoice_EnableEffect(voice: *mut FAudioVoice, EffectIndex: u32, OperationSet: u32) -> u32;
    pub fn FAudioVoice_DisableEffect(voice: *mut FAudioVoice, EffectIndex: u32, OperationSet: u32) -> u32;
    pub fn FAudioVoice_GetEffectState(voice: *mut FAudioVoice, EffectIndex: u32, pEnabled: *mut i32);
    pub fn FAudioVoice_SetEffectParameters(
        voice: *mut FAudioVoice,
        EffectIndex: u32,
        pParameters: *const c_void,
        ParametersByteSize: u32,
        OperationSet: u32,
    ) -> u32;
    pub fn FAudioVoice_GetEffectParameters(
        voice: *mut FAudioVoice,
        EffectIndex: u32,
        pParameters: *mut c_void,
        ParametersByteSize: u32,
    ) -> u32;
    pub fn FAudioVoice_SetFilterParameters(
        voice: *mut FAudioVoice,
        pParameters: *const FAudioFilterParameters,
        OperationSet: u32,
    ) -> u32;
    pub fn FAudioVoice_GetFilterParameters(voice: *mut FAudioVoice, pParameters: *mut FAudioFilterParameters);
    pub fn FAudioVoice_SetOutputFilterParameters(
        voice: *mut FAudioVoice,
        pDestinationVoice: *mut FAudioVoice,
        pParameters: *const FAudioFilterParameters,
        OperationSet: u32,
    ) -> u32;
    pub fn FAudioVoice_GetOutputFilterParameters(
        voice: *mut FAudioVoice,
        pDestinationVoice: *mut FAudioVoice,
        pParameters: *mut FAudioFilterParameters,
    );
    pub fn FAudioVoice_SetVolume(voice: *mut FAudioVoice, Volume: f32, OperationSet: u32) -> u32;
    pub fn FAudioVoice_GetVolume(voice: *mut FAudioVoice, pVolume: *mut f32);
    pub fn FAudioVoice_SetChannelVolumes(
        voice: *mut FAudioVoice,
        Channels: u32,
        pVolumes: *const f32,
        OperationSet: u32,
    ) -> u32;
    pub fn FAudioVoice_GetChannelVolumes(voice: *mut FAudioVoice, Channels: u32, pVolumes: *mut f32);
    pub fn FAudioVoice_SetOutputMatrix(
        voice: *mut FAudioVoice,
        pDestinationVoice: *mut FAudioVoice,
        SourceChannels: u32,
        DestinationChannels: u32,
        pLevelMatrix: *const f32,
        OperationSet: u32,
    ) -> u32;
    pub fn FAudioVoice_GetOutputMatrix(
        voice: *mut FAudioVoice,
        pDestinationVoice: *mut FAudioVoice,
        SourceChannels: u32,
        DestinationChannels: u32,
        pLevelMatrix: *mut f32,
    );
    pub fn FAudioVoice_DestroyVoice(voice: *mut FAudioVoice);
    pub fn FAudioVoice_DestroyVoiceSafeEXT(voice: *mut FAudioVoice) -> u32;

    // FAudio.h: source voices.
    pub fn FAudioSourceVoice_Start(voice: *mut FAudioSourceVoice, Flags: u32, OperationSet: u32) -> u32;
    pub fn FAudioSourceVoice_Stop(voice: *mut FAudioSourceVoice, Flags: u32, OperationSet: u32) -> u32;
    pub fn FAudioSourceVoice_SubmitSourceBuffer(
        voice: *mut FAudioSourceVoice,
        pBuffer: *const FAudioBuffer,
        pBufferWMA: *const FAudioBufferWMA,
    ) -> u32;
    pub fn FAudioSourceVoice_FlushSourceBuffers(voice: *mut FAudioSourceVoice) -> u32;
    pub fn FAudioSourceVoice_Discontinuity(voice: *mut FAudioSourceVoice) -> u32;
    pub fn FAudioSourceVoice_ExitLoop(voice: *mut FAudioSourceVoice, OperationSet: u32) -> u32;
    pub fn FAudioSourceVoice_GetState(voice: *mut FAudioSourceVoice, pVoiceState: *mut FAudioVoiceState, Flags: u32);
    pub fn FAudioSourceVoice_SetFrequencyRatio(voice: *mut FAudioSourceVoice, Ratio: f32, OperationSet: u32) -> u32;
    pub fn FAudioSourceVoice_GetFrequencyRatio(voice: *mut FAudioSourceVoice, pRatio: *mut f32);
    pub fn FAudioSourceVoice_SetSourceSampleRate(voice: *mut FAudioSourceVoice, NewSourceSampleRate: u32) -> u32;

    // FAudio.h: the mastering voice.
    pub fn FAudioMasteringVoice_GetChannelMask(voice: *mut FAudioMasteringVoice, pChannelMask: *mut u32) -> u32;

    // FAudioFX.h.
    pub static FAudioFX_CLSID_AudioVolumeMeter: FAudioGUID;
    pub static FAudioFX_CLSID_AudioReverb: FAudioGUID;
    pub fn FAudioCreateVolumeMeter(ppApo: *mut *mut FAPO, Flags: u32) -> u32;
    pub fn FAudioCreateReverb(ppApo: *mut *mut FAPO, Flags: u32) -> u32;
    pub fn FAudioCreateReverb9(ppApo: *mut *mut FAPO, Flags: u32) -> u32;
    pub fn ReverbConvertI3DL2ToNative(
        pI3DL2: *const FAudioFXReverbI3DL2Parameters,
        pNative: *mut FAudioFXReverbParameters,
    );
    pub fn ReverbConvertI3DL2ToNative9(
        pI3DL2: *const FAudioFXReverbI3DL2Parameters,
        pNative: *mut FAudioFXReverbParameters9,
        sevenDotOneReverb: i32,
    );

    // FAPOFX.h.
    pub static FAPOFX_CLSID_FXEQ: FAudioGUID;
    pub static FAPOFX_CLSID_FXMasteringLimiter: FAudioGUID;
    pub static FAPOFX_CLSID_FXReverb: FAudioGUID;
    pub static FAPOFX_CLSID_FXEcho: FAudioGUID;
    pub fn FAPOFX_CreateFX(
        clsid: *const FAudioGUID,
        pEffect: *mut *mut FAPO,
        pInitData: *const c_void,
        InitDataByteSize: u32,
    ) -> u32;

    // F3DAudio.h.
    pub fn F3DAudioInitialize8(SpeakerChannelMask: u32, SpeedOfSound: f32, Instance: *mut u8) -> u32;
    pub fn F3DAudioCalculate(
        Instance: *const u8,
        pListener: *const F3DAUDIO_LISTENER,
        pEmitter: *const F3DAUDIO_EMITTER,
        Flags: u32,
        pDSPSettings: *mut F3DAUDIO_DSP_SETTINGS,
    );

    // src/FAudio_internal.h: the platform contract (D550 item 4 and 5).
    /// One engine pass of `updateSize` frames into `output` (interleaved
    /// float at the mix format's channels), which FAudio mixes into: the
    /// caller zeroes it first, as FAudio's own platforms do.
    pub fn FAudio_INTERNAL_UpdateEngine(audio: *mut FAudio, output: *mut f32);
    pub fn FAudio_INTERNAL_InitSIMDFunctions(hasSSE2: u8, hasNEON: u8);
}
