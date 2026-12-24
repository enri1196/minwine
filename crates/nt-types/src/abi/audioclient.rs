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
    #[layout(size = 120, x86 = 0x3C, no_padding, plain)]
    /// `IAudioClientVtbl` (`audioclient.h`). Before: winmm `wave.rs`'s and
    /// xaudio2_9 `engine.rs`'s `AC_*` slots (`Initialize` 3,
    /// `GetBufferSize` 4, `GetCurrentPadding` 6, `GetMixFormat` 8, `Start`
    /// 10, `Stop` 11, `Reset` 12, `SetEventHandle` 13, `GetService` 14).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IAudioClientVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub initialize: crate::Ptr = 24 | 0xC,
        pub get_buffer_size: crate::Ptr = 32 | 0x10,
        pub get_stream_latency: crate::Ptr = 40 | 0x14,
        pub get_current_padding: crate::Ptr = 48 | 0x18,
        pub is_format_supported: crate::Ptr = 56 | 0x1C,
        pub get_mix_format: crate::Ptr = 64 | 0x20,
        pub get_device_period: crate::Ptr = 72 | 0x24,
        pub start: crate::Ptr = 80 | 0x28,
        pub stop: crate::Ptr = 88 | 0x2C,
        pub reset: crate::Ptr = 96 | 0x30,
        pub set_event_handle: crate::Ptr = 104 | 0x34,
        pub get_service: crate::Ptr = 112 | 0x38,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x14, no_padding, plain)]
    /// `IAudioRenderClientVtbl` (`audioclient.h`). Before: the `RC_*` slots
    /// of winmm and xaudio2_9 (`GetBuffer` 3, `ReleaseBuffer` 4).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IAudioRenderClientVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub get_buffer: crate::Ptr = 24 | 0xC,
        pub release_buffer: crate::Ptr = 32 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x1C, no_padding, plain)]
    /// `ISimpleAudioVolumeVtbl` (`audioclient.h`). Before: winmm's `SV_*`
    /// slots (`SetMasterVolume` 3, `GetMasterVolume` 4).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ISimpleAudioVolumeVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub set_master_volume: crate::Ptr = 24 | 0xC,
        pub get_master_volume: crate::Ptr = 32 | 0x10,
        pub set_mute: crate::Ptr = 40 | 0x14,
        pub get_mute: crate::Ptr = 48 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x20, no_padding, plain)]
    /// `IChannelAudioVolumeVtbl` (`audioclient.h`). Before: winmm's `CV_*`
    /// slots (`GetChannelCount` 3, `SetAllVolumes` 6, `GetAllVolumes` 7).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IChannelAudioVolumeVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub get_channel_count: crate::Ptr = 24 | 0xC,
        pub set_channel_volume: crate::Ptr = 32 | 0x10,
        pub get_channel_volume: crate::Ptr = 40 | 0x14,
        pub set_all_volumes: crate::Ptr = 48 | 0x18,
        pub get_all_volumes: crate::Ptr = 56 | 0x1C,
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
