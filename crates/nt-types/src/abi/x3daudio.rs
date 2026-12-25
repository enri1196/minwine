//! X3DAudio's structures (`x3daudio.h`; D688 rules 5 and 6; the step 7
//! audit's part 2 §J unit 11), which the program passes to our
//! xaudio2_9.dll's X3DAudioCalculate and which the runtime's operation 115
//! (`crates/runtime/src/xaudio2/fx.rs`) reads on its guarded host copies
//! and writes the outputs of. `x3daudio.h` declares them under
//! `#pragma pack(push, 1)`, so they are packed: a plain `#[repr(C)]` would
//! move the emitter's `pChannelAzimuths` and every curve pointer after it.
//! Fields are copied out by value, never borrowed.
//!
//! Each size and offset is a literal from `x3daudio.h` (F3DAudio's
//! `F3DAudio.h` has the same packed layouts), cross-checked against the
//! constants of `crates/xaudio2`'s `x3d.rs` that these replace (named at
//! each struct). Pointers are [`crate::Ptr`]: the program's addresses; the
//! x86 layouts have 4-byte ones (D1185). None has a hole. `X3DAUDIO_HANDLE`, a 20-byte array in `x3daudio.h`, is
//! [`X3dAudioHandle`]: the interior native run r1 shows, which is F3DAudio's
//! (D717).

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `X3DAUDIO_VECTOR` (`D3DVECTOR`). Before: `x3d::VECTOR_SIZE` 12.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct X3dAudioVector {
        pub x: f32 = 0,
        pub y: f32 = 4,
        pub z: f32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `X3DAUDIO_DISTANCE_CURVE_POINT`. Before: `x3d::curve::POINT_SIZE` 8
    /// (Distance, DSPSetting).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct X3dAudioDistanceCurvePoint {
        /// `Distance`, normalized.
        pub distance: f32 = 0,
        /// `DSPSetting`.
        pub dsp_setting: f32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 12, x86 = 8, no_padding, plain)]
    /// `X3DAUDIO_DISTANCE_CURVE`. Before: `x3d::curve` (`POINTS` 0,
    /// `COUNT` 8, `SIZE` 12).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct X3dAudioDistanceCurve {
        /// `pPoints`: `point_count` [`X3dAudioDistanceCurvePoint`]s.
        pub points: crate::Ptr = 0 | 0,
        /// `PointCount`.
        pub point_count: u32 = 8 | 4,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `X3DAUDIO_CONE`: eight floats. Before: `x3d::CONE_SIZE` 32.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct X3dAudioCone {
        pub inner_angle: f32 = 0,
        pub outer_angle: f32 = 4,
        pub inner_volume: f32 = 8,
        pub outer_volume: f32 = 12,
        pub inner_lpf: f32 = 16,
        pub outer_lpf: f32 = 20,
        pub inner_reverb: f32 = 24,
        pub outer_reverb: f32 = 28,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 52, no_padding, plain)]
    /// `X3DAUDIO_LISTENER`. Before: `x3d::listener` (`CONE` 48, `SIZE`
    /// 56).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct X3dAudioListener {
        pub orient_front: X3dAudioVector = 0 | 0,
        pub orient_top: X3dAudioVector = 12 | 12,
        pub position: X3dAudioVector = 24 | 24,
        pub velocity: X3dAudioVector = 36 | 36,
        /// `pCone`: an [`X3dAudioCone`], or NULL for an omnidirectional
        /// listener.
        pub cone: crate::Ptr = 48 | 48,
    }
}

crate::abi_struct! {
    #[layout(size = 128, x86 = 100, no_padding, plain)]
    /// `X3DAUDIO_EMITTER`. Before: `x3d::emitter` (`CONE` 0,
    /// `CHANNEL_COUNT` 64, `AZIMUTHS` 72, `CURVES` 80, 88, 96, 104 and 112,
    /// `SIZE` 128).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct X3dAudioEmitter {
        /// `pCone`: an [`X3dAudioCone`], or NULL.
        pub cone: crate::Ptr = 0 | 0,
        pub orient_front: X3dAudioVector = 8 | 4,
        pub orient_top: X3dAudioVector = 20 | 16,
        pub position: X3dAudioVector = 32 | 28,
        pub velocity: X3dAudioVector = 44 | 40,
        pub inner_radius: f32 = 56 | 52,
        pub inner_radius_angle: f32 = 60 | 56,
        /// `ChannelCount`.
        pub channel_count: u32 = 64 | 60,
        pub channel_radius: f32 = 68 | 64,
        /// `pChannelAzimuths`: `channel_count` floats, or NULL.
        pub channel_azimuths: crate::Ptr = 72 | 68,
        /// `pVolumeCurve`: an [`X3dAudioDistanceCurve`], or NULL; the four
        /// curves after it likewise.
        pub volume_curve: crate::Ptr = 80 | 72,
        pub lfe_curve: crate::Ptr = 88 | 76,
        pub lpf_direct_curve: crate::Ptr = 96 | 80,
        pub lpf_reverb_curve: crate::Ptr = 104 | 84,
        pub reverb_curve: crate::Ptr = 112 | 88,
        pub curve_distance_scaler: f32 = 120 | 92,
        pub doppler_scaler: f32 = 124 | 96,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 48, no_padding, plain)]
    /// `X3DAUDIO_DSP_SETTINGS`. Before: `x3d::dsp` (`MATRIX` 0, `DELAYS` 8,
    /// `SRC_CHANNELS` 16, `DST_CHANNELS` 20, `OUTPUTS` 24: the eight floats
    /// from `LPFDirectCoefficient` to `ListenerVelocityComponent`, `SIZE`
    /// 56).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct X3dAudioDspSettings {
        /// `pMatrixCoefficients`: source times destination floats.
        pub matrix_coefficients: crate::Ptr = 0 | 0,
        /// `pDelayTimes`: destination floats, or NULL.
        pub delay_times: crate::Ptr = 8 | 4,
        /// `SrcChannelCount`.
        pub src_channel_count: u32 = 16 | 8,
        /// `DstChannelCount`.
        pub dst_channel_count: u32 = 20 | 12,
        pub lpf_direct_coefficient: f32 = 24 | 16,
        pub lpf_reverb_coefficient: f32 = 28 | 20,
        pub reverb_level: f32 = 32 | 24,
        pub doppler_factor: f32 = 36 | 28,
        pub emitter_to_listener_angle: f32 = 40 | 32,
        pub emitter_to_listener_distance: f32 = 44 | 36,
        pub emitter_velocity_component: f32 = 48 | 40,
        pub listener_velocity_component: f32 = 52 | 44,
    }
}

crate::abi_struct! {
    #[layout(size = 20, no_padding, plain)]
    /// `X3DAUDIO_HANDLE` (`x3daudio.h`: `BYTE[X3DAUDIO_HANDLE_BYTESIZE]`,
    /// 20, so alignment 1), as X3DAudioInitialize fills it: native run r1's
    /// `x3d-init-*` bytes and FAudio's `F3DAudio.c` (`SPEAKERMASK` 0,
    /// `SPEAKERCOUNT` 4, `SPEAKER_LF_INDEX` 8, `SPEEDOFSOUND` 12,
    /// `SPEEDOFSOUNDEPSILON` 16; D717). Before: `crates/xaudio2`'s
    /// `x3d::HANDLE_SIZE` 20 and the runtime's mask at 0 and count at 4.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct X3dAudioHandle {
        /// `SpeakerChannelMask` as given.
        pub speaker_mask: u32 = 0,
        /// The mask's bit count, 1 for mask 0 (r1 `x3d-init-mask-0`).
        pub channel_count: u32 = 4,
        /// The LFE channel's index (3 with a front centre, 2 without), or
        /// `0xFFFFFFFF` for none.
        pub lfe_index: u32 = 8,
        /// `SpeedOfSound` as given.
        pub speed_of_sound: f32 = 12,
        /// The speed's bits minus one (r1 `x3d-init-speed-0`: `0xFFFFFFFF`).
        pub speed_epsilon: f32 = 16,
    }
}

impl X3dAudioCone {
    /// The cone's eight values in `x3daudio.h`'s order.
    pub fn values(&self) -> [f32; 8] {
        [
            self.inner_angle,
            self.outer_angle,
            self.inner_volume,
            self.outer_volume,
            self.inner_lpf,
            self.outer_lpf,
            self.inner_reverb,
            self.outer_reverb,
        ]
    }
}

impl X3dAudioEmitter {
    /// The five curve pointers: volume, LFE, LPF direct, LPF reverb and
    /// reverb, in `x3daudio.h`'s order.
    pub fn curves(&self) -> [u64; 5] {
        [self.volume_curve, self.lfe_curve, self.lpf_direct_curve, self.lpf_reverb_curve, self.reverb_curve]
            .map(crate::wide)
    }
}

impl X3dAudioDspSettings {
    /// The eight outputs X3DAudioCalculate writes, from
    /// `LPFDirectCoefficient` to `ListenerVelocityComponent`.
    pub fn outputs(&self) -> [f32; 8] {
        [
            self.lpf_direct_coefficient,
            self.lpf_reverb_coefficient,
            self.reverb_level,
            self.doppler_factor,
            self.emitter_to_listener_angle,
            self.emitter_to_listener_distance,
            self.emitter_velocity_component,
            self.listener_velocity_component,
        ]
    }
}
