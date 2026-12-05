//! The WASAPI structures programs pass mmdevapi (D688 rule 5; the step 7
//! audit's part 2 §J unit 8): `audioclient.h`'s `AudioClientProperties`
//! and `audioclientactivationparams.h`'s `AUDIOCLIENT_ACTIVATION_PARAMS`,
//! on x64, with no `#pragma pack` and no hole; and the vtables of
//! `audioclient.h`'s `IAudioClient`, `IAudioRenderClient`,
//! `ISimpleAudioVolume` and `IChannelAudioVolume`, which winmm.dll and
//! xaudio2_9.dll call (the step 7 audit's §F units 4 and 9: one set of
//! slots for both).
//!
//! Each size and offset is a literal from the SDK header, cross-checked
//! against the constants and offsets wasapi and mmdevapi used before (named
//! at each struct); the vtables' slots also with `offsetof` against
//! mingw-w64's headers. A vtable is read by method name, through
//! guest-common's `vtbl` and `field!`, as `ole`'s are.

use super::IUnknownVtbl;

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `AudioClientProperties` (`audioclient.h`), for
    /// `IAudioClient2::SetClientProperties`. Windows 8's form ends before
    /// `Options` (12 bytes); the program says which in `cbSize`. Before:
    /// wasapi `client.rs` `PROPERTIES_SIZE` 16 and `PROPERTIES_SIZE_V1` 12;
    /// mmdevapi `client.rs` `set_client_properties` (`bIsOffload` 4,
    /// `eCategory` 8, `Options` 12).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AudioClientProperties {
        /// `cbSize`: 12 or 16.
        pub cb_size: u32 = 0,
        /// `bIsOffload` (`BOOL`).
        pub is_offload: i32 = 4,
        /// `eCategory` (`AUDIO_STREAM_CATEGORY`).
        pub category: u32 = 8,
        /// `Options` (`AUDCLNT_STREAMOPTIONS_*`), not in Windows 8's form.
        pub options: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `AUDIOCLIENT_ACTIVATION_PARAMS` (`audioclientactivationparams.h`),
    /// the `VT_BLOB` `ActivateAudioInterfaceAsync` takes: the activation
    /// type, then its union's one arm, `AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS`.
    /// Before: wasapi `activate.rs` `ACTIVATION_PARAMS_SIZE` 12; mmdevapi
    /// `activate.rs` `copy_params` (the type at 0).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AudioClientActivationParams {
        /// `ActivationType` (`AUDIOCLIENT_ACTIVATION_TYPE_*`).
        pub activation_type: u32 = 0,
        /// `ProcessLoopbackParams.TargetProcessId`.
        pub target_process_id: u32 = 4,
        /// `ProcessLoopbackParams.ProcessLoopbackMode`.
        pub process_loopback_mode: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 120, no_padding, plain)]
    /// `IAudioClientVtbl` (`audioclient.h`). Before: winmm `wave.rs`'s and
    /// xaudio2_9 `engine.rs`'s `AC_*` slots (`Initialize` 3,
    /// `GetBufferSize` 4, `GetCurrentPadding` 6, `GetMixFormat` 8, `Start`
    /// 10, `Stop` 11, `Reset` 12, `SetEventHandle` 13, `GetService` 14).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IAudioClientVtbl {
        pub unknown: IUnknownVtbl = 0,
        pub initialize: u64 = 24,
        pub get_buffer_size: u64 = 32,
        pub get_stream_latency: u64 = 40,
        pub get_current_padding: u64 = 48,
        pub is_format_supported: u64 = 56,
        pub get_mix_format: u64 = 64,
        pub get_device_period: u64 = 72,
        pub start: u64 = 80,
        pub stop: u64 = 88,
        pub reset: u64 = 96,
        pub set_event_handle: u64 = 104,
        pub get_service: u64 = 112,
    }
}

crate::abi_struct! {
    #[layout(size = 40, no_padding, plain)]
    /// `IAudioRenderClientVtbl` (`audioclient.h`). Before: the `RC_*` slots
    /// of winmm and xaudio2_9 (`GetBuffer` 3, `ReleaseBuffer` 4).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IAudioRenderClientVtbl {
        pub unknown: IUnknownVtbl = 0,
        pub get_buffer: u64 = 24,
        pub release_buffer: u64 = 32,
    }
}

crate::abi_struct! {
    #[layout(size = 56, no_padding, plain)]
    /// `ISimpleAudioVolumeVtbl` (`audioclient.h`). Before: winmm's `SV_*`
    /// slots (`SetMasterVolume` 3, `GetMasterVolume` 4).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ISimpleAudioVolumeVtbl {
        pub unknown: IUnknownVtbl = 0,
        pub set_master_volume: u64 = 24,
        pub get_master_volume: u64 = 32,
        pub set_mute: u64 = 40,
        pub get_mute: u64 = 48,
    }
}

crate::abi_struct! {
    #[layout(size = 64, no_padding, plain)]
    /// `IChannelAudioVolumeVtbl` (`audioclient.h`). Before: winmm's `CV_*`
    /// slots (`GetChannelCount` 3, `SetAllVolumes` 6, `GetAllVolumes` 7).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IChannelAudioVolumeVtbl {
        pub unknown: IUnknownVtbl = 0,
        pub get_channel_count: u64 = 24,
        pub set_channel_volume: u64 = 32,
        pub get_channel_volume: u64 = 40,
        pub set_all_volumes: u64 = 48,
        pub get_all_volumes: u64 = 56,
    }
}

#[cfg(test)]
mod tests {
    use core::mem::offset_of;

    use super::*;

    #[test]
    fn the_audio_vtables_slots_are_the_ones_used_before() {
        let slot = |off: usize| off / 8;
        assert_eq!(slot(offset_of!(IAudioClientVtbl, initialize)), 3);
        assert_eq!(slot(offset_of!(IAudioClientVtbl, get_buffer_size)), 4);
        assert_eq!(slot(offset_of!(IAudioClientVtbl, get_current_padding)), 6);
        assert_eq!(slot(offset_of!(IAudioClientVtbl, get_mix_format)), 8);
        assert_eq!(slot(offset_of!(IAudioClientVtbl, start)), 10);
        assert_eq!(slot(offset_of!(IAudioClientVtbl, stop)), 11);
        assert_eq!(slot(offset_of!(IAudioClientVtbl, reset)), 12);
        assert_eq!(slot(offset_of!(IAudioClientVtbl, set_event_handle)), 13);
        assert_eq!(slot(offset_of!(IAudioClientVtbl, get_service)), 14);
        assert_eq!(slot(offset_of!(IAudioRenderClientVtbl, get_buffer)), 3);
        assert_eq!(slot(offset_of!(IAudioRenderClientVtbl, release_buffer)), 4);
        assert_eq!(slot(offset_of!(ISimpleAudioVolumeVtbl, set_master_volume)), 3);
        assert_eq!(slot(offset_of!(ISimpleAudioVolumeVtbl, get_master_volume)), 4);
        assert_eq!(slot(offset_of!(IChannelAudioVolumeVtbl, get_channel_count)), 3);
        assert_eq!(slot(offset_of!(IChannelAudioVolumeVtbl, set_all_volumes)), 6);
        assert_eq!(slot(offset_of!(IChannelAudioVolumeVtbl, get_all_volumes)), 7);
    }
}
