//! The vtables of `mmdeviceapi.h`'s device interfaces (D688 rule 5; the
//! step 7 audit's §F units 4 and 9): `IMMDeviceEnumerator`,
//! `IMMDeviceCollection`, `IMMDevice`, `IActivateAudioInterfaceAsyncOperation`
//! and `IActivateAudioInterfaceCompletionHandler`, on x64, which winmm.dll
//! and xaudio2_9.dll call (and winmm implements the completion handler).
//!
//! Each slot is a literal from the SDK header, checked with `offsetof`
//! against mingw-w64's and against the slot numbers minwine's code called
//! before (named at each struct). A vtable is read by method name, through
//! guest-common's `vtbl` and `field!`, as `ole`'s are.

use super::IUnknownVtbl;

crate::abi_struct! {
    #[layout(size = 64, no_padding, plain)]
    /// `IMMDeviceEnumeratorVtbl`. Before: winmm `com.rs`'s and xaudio2_9
    /// `com.rs`'s `method(e, 3)` (`EnumAudioEndpoints`), 4
    /// (`GetDefaultAudioEndpoint`) and 5 (`GetDevice`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IMMDeviceEnumeratorVtbl {
        pub unknown: IUnknownVtbl = 0,
        pub enum_audio_endpoints: u64 = 24,
        pub get_default_audio_endpoint: u64 = 32,
        pub get_device: u64 = 40,
        pub register_endpoint_notification_callback: u64 = 48,
        pub unregister_endpoint_notification_callback: u64 = 56,
    }
}

crate::abi_struct! {
    #[layout(size = 40, no_padding, plain)]
    /// `IMMDeviceCollectionVtbl`. Before: winmm `com.rs`'s
    /// `method(coll, 3)` (`GetCount`) and 4 (`Item`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IMMDeviceCollectionVtbl {
        pub unknown: IUnknownVtbl = 0,
        pub get_count: u64 = 24,
        pub item: u64 = 32,
    }
}

crate::abi_struct! {
    #[layout(size = 56, no_padding, plain)]
    /// `IMMDeviceVtbl`. Before: winmm `com.rs`'s and xaudio2_9 `com.rs`'s
    /// `method(dev, 3)` (`Activate`), 4 (`OpenPropertyStore`) and 5
    /// (`GetId`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IMMDeviceVtbl {
        pub unknown: IUnknownVtbl = 0,
        pub activate: u64 = 24,
        pub open_property_store: u64 = 32,
        pub get_id: u64 = 40,
        pub get_state: u64 = 48,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `IActivateAudioInterfaceAsyncOperationVtbl`. Before: winmm's and
    /// xaudio2_9's `method(op, 3)` (`GetActivateResult`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IActivateAudioInterfaceAsyncOperationVtbl {
        pub unknown: IUnknownVtbl = 0,
        pub get_activate_result: u64 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `IActivateAudioInterfaceCompletionHandlerVtbl`. Before: winmm
    /// `com.rs` `make_handler`'s four slots, written at `8 * i`; mmdevapi
    /// `activate.rs`'s `ACTIVATE_COMPLETED` (3).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IActivateAudioInterfaceCompletionHandlerVtbl {
        pub unknown: IUnknownVtbl = 0,
        pub activate_completed: u64 = 24,
    }
}

#[cfg(test)]
mod tests {
    use core::mem::offset_of;

    use super::*;

    #[test]
    fn the_device_vtables_slots_are_the_ones_used_before() {
        let slot = |off: usize| off / 8;
        assert_eq!(slot(offset_of!(IMMDeviceEnumeratorVtbl, enum_audio_endpoints)), 3);
        assert_eq!(slot(offset_of!(IMMDeviceEnumeratorVtbl, get_default_audio_endpoint)), 4);
        assert_eq!(slot(offset_of!(IMMDeviceEnumeratorVtbl, get_device)), 5);
        assert_eq!(slot(offset_of!(IMMDeviceCollectionVtbl, get_count)), 3);
        assert_eq!(slot(offset_of!(IMMDeviceCollectionVtbl, item)), 4);
        assert_eq!(slot(offset_of!(IMMDeviceVtbl, activate)), 3);
        assert_eq!(slot(offset_of!(IMMDeviceVtbl, open_property_store)), 4);
        assert_eq!(slot(offset_of!(IMMDeviceVtbl, get_id)), 5);
        assert_eq!(slot(offset_of!(IActivateAudioInterfaceAsyncOperationVtbl, get_activate_result)), 3);
        assert_eq!(slot(offset_of!(IActivateAudioInterfaceCompletionHandlerVtbl, activate_completed)), 3);
    }
}
