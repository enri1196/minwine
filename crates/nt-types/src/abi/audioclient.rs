//! The WASAPI structures programs pass mmdevapi (D688 rule 5; the step 7
//! audit's part 2 §J unit 8): `audioclient.h`'s `AudioClientProperties`
//! and `audioclientactivationparams.h`'s `AUDIOCLIENT_ACTIVATION_PARAMS`,
//! on x64, with no `#pragma pack` and no hole.
//!
//! Each size and offset is a literal from the SDK header, cross-checked
//! against the constants and offsets wasapi and mmdevapi used before (named
//! at each struct).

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
