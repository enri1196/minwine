//! The FAudio structures of `sys::faudio::ffi` against the host C compiler's
//! reading of the pinned headers (M9 Task 34, D550 item 5): a C program
//! compiled against `target/deps/faudio-26.11/include` prints each
//! structure's size and each field's offset, and Rust's `size_of` and
//! `offset_of!` must print the same lines. `#pragma pack(push, 1)` regions
//! are where a hand-written binding goes wrong; this is their check.

use std::path::PathBuf;
use std::process::Command;

use sys::faudio::ffi;

macro_rules! layout {
    ($($ty:ident { $($field:ident),* $(,)? })*) => {{
        let mut c = String::new();
        let mut rust = String::new();
        $(
            c.push_str(&format!(
                "    printf(\"{0} %zu\\n\", sizeof({0}));\n",
                stringify!($ty)
            ));
            rust.push_str(&format!("{} {}\n", stringify!($ty), std::mem::size_of::<ffi::$ty>()));
            $(
                c.push_str(&format!(
                    "    printf(\"{0}.{1} %zu\\n\", offsetof({0}, {1}));\n",
                    stringify!($ty),
                    stringify!($field)
                ));
                rust.push_str(&format!(
                    "{}.{} {}\n",
                    stringify!($ty),
                    stringify!($field),
                    std::mem::offset_of!(ffi::$ty, $field)
                ));
            )*
        )*
        (c, rust)
    }};
}

#[test]
fn structures_match_the_pinned_headers() {
    let (body, rust) = layout! {
        FAudioGUID { Data1, Data2, Data3, Data4 }
        FAudioWaveFormatEx { wFormatTag, nChannels, nSamplesPerSec, nAvgBytesPerSec, nBlockAlign, wBitsPerSample, cbSize }
        FAudioWaveFormatExtensible { Format, Samples, dwChannelMask, SubFormat }
        FAudioADPCMCoefSet { iCoef1, iCoef2 }
        FAudioADPCMWaveFormat { wfx, wSamplesPerBlock, wNumCoef }
        FAudioDeviceDetails { DeviceID, DisplayName, Role, OutputFormat }
        FAudioVoiceDetails { CreationFlags, ActiveFlags, InputChannels, InputSampleRate }
        FAudioSendDescriptor { Flags, pOutputVoice }
        FAudioVoiceSends { SendCount, pSends }
        FAudioEffectDescriptor { pEffect, InitialState, OutputChannels }
        FAudioEffectChain { EffectCount, pEffectDescriptors }
        FAudioFilterParameters { Type, Frequency, OneOverQ }
        FAudioFilterParametersEXT { Type, Frequency, OneOverQ, WetDryMix }
        FAudioBuffer { Flags, AudioBytes, pAudioData, PlayBegin, PlayLength, LoopBegin, LoopLength, LoopCount, pContext }
        FAudioBufferWMA { pDecodedPacketCumulativeBytes, PacketCount }
        FAudioVoiceState { pCurrentBufferContext, BuffersQueued, SamplesPlayed }
        FAudioPerformanceData {
            AudioCyclesSinceLastQuery, TotalCyclesSinceLastQuery, MinimumCyclesPerQuantum, MaximumCyclesPerQuantum,
            MemoryUsageInBytes, CurrentLatencyInSamples, GlitchesSinceEngineStarted, ActiveSourceVoiceCount,
            TotalSourceVoiceCount, ActiveSubmixVoiceCount, ActiveResamplerCount, ActiveMatrixMixCount,
            ActiveXmaSourceVoices, ActiveXmaStreams,
        }
        FAudioDebugConfiguration { TraceMask, BreakMask, LogThreadID, LogFileline, LogFunctionName, LogTiming }
        FAudioEngineCallback { OnCriticalError, OnProcessingPassEnd, OnProcessingPassStart }
        FAudioVoiceCallback {
            OnBufferEnd, OnBufferStart, OnLoopEnd, OnStreamEnd, OnVoiceError, OnVoiceProcessingPassEnd,
            OnVoiceProcessingPassStart,
        }
        FAPO {
            AddRef, Release, GetRegistrationProperties, IsInputFormatSupported, IsOutputFormatSupported, Initialize,
            Reset, LockForProcess, UnlockForProcess, Process, CalcInputFrames, CalcOutputFrames, SetParameters,
            GetParameters,
        }
        FAudioFXVolumeMeterLevels { pPeakLevels, pRMSLevels, ChannelCount }
        FAudioFXReverbParameters {
            WetDryMix, ReflectionsDelay, ReverbDelay, RearDelay, PositionLeft, PositionRight, PositionMatrixLeft,
            PositionMatrixRight, EarlyDiffusion, LateDiffusion, LowEQGain, LowEQCutoff, HighEQGain, HighEQCutoff,
            RoomFilterFreq, RoomFilterMain, RoomFilterHF, ReflectionsGain, ReverbGain, DecayTime, Density, RoomSize,
        }
        FAudioFXReverbParameters9 {
            WetDryMix, ReflectionsDelay, ReverbDelay, RearDelay, SideDelay, PositionLeft, PositionRight,
            PositionMatrixLeft, PositionMatrixRight, EarlyDiffusion, LateDiffusion, LowEQGain, LowEQCutoff,
            HighEQGain, HighEQCutoff, RoomFilterFreq, RoomFilterMain, RoomFilterHF, ReflectionsGain, ReverbGain,
            DecayTime, Density, RoomSize,
        }
        FAudioFXReverbI3DL2Parameters {
            WetDryMix, Room, RoomHF, RoomRolloffFactor, DecayTime, DecayHFRatio, Reflections, ReflectionsDelay,
            Reverb, ReverbDelay, Diffusion, Density, HFReference,
        }
        FAPOFXEQParameters {
            FrequencyCenter0, Gain0, Bandwidth0, FrequencyCenter1, Gain1, Bandwidth1, FrequencyCenter2, Gain2,
            Bandwidth2, FrequencyCenter3, Gain3, Bandwidth3,
        }
        FAPOFXMasteringLimiterParameters { Release, Loudness }
        FAPOFXReverbParameters { Diffusion, RoomSize }
        FAPOFXEchoParameters { WetDryMix, Feedback, Delay }
        F3DAUDIO_VECTOR { x, y, z }
        F3DAUDIO_DISTANCE_CURVE_POINT { Distance, DSPSetting }
        F3DAUDIO_DISTANCE_CURVE { pPoints, PointCount }
        F3DAUDIO_CONE { InnerAngle, OuterAngle, InnerVolume, OuterVolume, InnerLPF, OuterLPF, InnerReverb, OuterReverb }
        F3DAUDIO_LISTENER { OrientFront, OrientTop, Position, Velocity, pCone }
        F3DAUDIO_EMITTER {
            pCone, OrientFront, OrientTop, Position, Velocity, InnerRadius, InnerRadiusAngle, ChannelCount,
            ChannelRadius, pChannelAzimuths, pVolumeCurve, pLFECurve, pLPFDirectCurve, pLPFReverbCurve,
            pReverbCurve, CurveDistanceScaler, DopplerScaler,
        }
        F3DAUDIO_DSP_SETTINGS {
            pMatrixCoefficients, pDelayTimes, SrcChannelCount, DstChannelCount, LPFDirectCoefficient,
            LPFReverbCoefficient, ReverbLevel, DopplerFactor, EmitterToListenerAngle, EmitterToListenerDistance,
            EmitterVelocityComponent, ListenerVelocityComponent,
        }
    };
    let include = PathBuf::from(env!("MINWINE_FAUDIO_LIBDIR")).join("../include");
    assert!(include.join("FAudio.h").is_file(), "{}: run `cargo xtask faudio-build`", include.display());
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("faudio-layout");
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("layout.c");
    let exe = dir.join("layout");
    let program = format!(
        "#include <stddef.h>\n#include <stdio.h>\n#include \"FAudio.h\"\n#include \"FAudioFX.h\"\n#include \"FAPO.h\"\n\
         #include \"FAPOFX.h\"\n#include \"F3DAudio.h\"\nint main(void) {{\n{body}    return 0;\n}}\n"
    );
    std::fs::write(&src, program).unwrap();
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let st = Command::new(&cc).arg("-I").arg(&include).arg(&src).arg("-o").arg(&exe).status().unwrap();
    assert!(st.success(), "{cc} could not compile {}", src.display());
    let out = Command::new(&exe).output().unwrap();
    assert!(out.status.success());
    let c = String::from_utf8(out.stdout).unwrap();
    let mismatches: Vec<String> =
        c.lines().zip(rust.lines()).filter(|(a, b)| a != b).map(|(a, b)| format!("C {a:?} / Rust {b:?}")).collect();
    assert_eq!(c.lines().count(), rust.lines().count());
    assert!(mismatches.is_empty(), "layout differences:\n{}", mismatches.join("\n"));
    // The packed layouts that matter most, stated outright.
    assert_eq!(std::mem::size_of::<ffi::FAudioBuffer>(), 44);
    assert_eq!(std::mem::offset_of!(ffi::FAudioBuffer, pContext), 36);
    assert_eq!(std::mem::size_of::<ffi::FAudioWaveFormatEx>(), 18);
    assert_eq!(std::mem::size_of::<ffi::FAudioWaveFormatExtensible>(), 40);
    assert_eq!(std::mem::size_of::<ffi::FAudioVoiceState>(), 20);
}
