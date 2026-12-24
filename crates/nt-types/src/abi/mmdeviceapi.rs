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
    #[layout(size = 64, x86 = 0x20, no_padding, plain)]
    /// `IMMDeviceEnumeratorVtbl`. Before: winmm `com.rs`'s and xaudio2_9
    /// `com.rs`'s `method(e, 3)` (`EnumAudioEndpoints`), 4
    /// (`GetDefaultAudioEndpoint`) and 5 (`GetDevice`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IMMDeviceEnumeratorVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub enum_audio_endpoints: crate::Ptr = 24 | 0xC,
        pub get_default_audio_endpoint: crate::Ptr = 32 | 0x10,
        pub get_device: crate::Ptr = 40 | 0x14,
        pub register_endpoint_notification_callback: crate::Ptr = 48 | 0x18,
        pub unregister_endpoint_notification_callback: crate::Ptr = 56 | 0x1C,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x14, no_padding, plain)]
    /// `IMMDeviceCollectionVtbl`. Before: winmm `com.rs`'s
    /// `method(coll, 3)` (`GetCount`) and 4 (`Item`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IMMDeviceCollectionVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub get_count: crate::Ptr = 24 | 0xC,
        pub item: crate::Ptr = 32 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x1C, no_padding, plain)]
    /// `IMMDeviceVtbl`. Before: winmm `com.rs`'s and xaudio2_9 `com.rs`'s
    /// `method(dev, 3)` (`Activate`), 4 (`OpenPropertyStore`) and 5
    /// (`GetId`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IMMDeviceVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub activate: crate::Ptr = 24 | 0xC,
        pub open_property_store: crate::Ptr = 32 | 0x10,
        pub get_id: crate::Ptr = 40 | 0x14,
        pub get_state: crate::Ptr = 48 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x10, no_padding, plain)]
    /// `IActivateAudioInterfaceAsyncOperationVtbl`. Before: winmm's and
    /// xaudio2_9's `method(op, 3)` (`GetActivateResult`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IActivateAudioInterfaceAsyncOperationVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub get_activate_result: crate::Ptr = 24 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x10, no_padding, plain)]
    /// `IActivateAudioInterfaceCompletionHandlerVtbl`. Before: winmm
    /// `com.rs` `make_handler`'s four slots, written at `8 * i`; mmdevapi
    /// `activate.rs`'s `ACTIVATE_COMPLETED` (3).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IActivateAudioInterfaceCompletionHandlerVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub activate_completed: crate::Ptr = 24 | 0xC,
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
