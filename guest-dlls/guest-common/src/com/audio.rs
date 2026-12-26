//! The Core Audio interfaces (D1335): the ones mmdevapi.dll calls on the
//! program's objects, and those it hands out, with the arguments of the
//! methods that dsound.dll (D1336), xaudio2_9.dll (D1337) and winmm.dll
//! (D1338) call on them. The order of the methods and their arguments are
//! Microsoft's: its `windows` crate 0.62.2, generated from the SDK's headers
//! (D1334).

use nt_types::abi::{PropVariant, PropertyKey, WaveFormatEx};

use super::{Guid, IUnknown, interface};
use crate::handle::Handle;
use crate::ptr::GuestPtr;

interface! {
    /// `IMMNotificationClient` (`mmdeviceapi.h`), the program's.
    IMMNotificationClient(IMMNotificationClientVtbl): IUnknown {
        3 => on_device_state_changed(id: GuestPtr<u16>, state: u32);
        4 => on_device_added(id: GuestPtr<u16>);
        5 => on_device_removed;
        6 => on_default_device_changed(flow: u32, role: u32, id: GuestPtr<u16>);
        7 => on_property_value_changed(id: GuestPtr<u16>, key: PropertyKey);
    }

    /// `IAudioSessionEvents` (`audiopolicy.h`), the program's.
    IAudioSessionEvents(IAudioSessionEventsVtbl): IUnknown {
        3 => on_display_name_changed(name: GuestPtr<u16>, context: GuestPtr<Guid>);
        4 => on_icon_path_changed(path: GuestPtr<u16>, context: GuestPtr<Guid>);
        5 => on_simple_volume_changed(volume: f32, mute: u32, context: GuestPtr<Guid>);
        6 => on_channel_volume_changed(count: u32, volumes: GuestPtr<f32>, changed: u32, context: GuestPtr<Guid>);
        7 => on_grouping_param_changed(param: GuestPtr<Guid>, context: GuestPtr<Guid>);
        8 => on_state_changed(state: u32);
        9 => on_session_disconnected(reason: u32);
    }

    /// `IActivateAudioInterfaceCompletionHandler` (`mmdeviceapi.h`), the
    /// program's.
    IActivateAudioInterfaceCompletionHandler(IActivateAudioInterfaceCompletionHandlerVtbl): IUnknown {
        3 => activate_completed(operation: GuestPtr<IActivateAudioInterfaceAsyncOperation>);
    }

    /// `IActivateAudioInterfaceAsyncOperation` (`mmdeviceapi.h`).
    IActivateAudioInterfaceAsyncOperation(IActivateAudioInterfaceAsyncOperationVtbl): IUnknown {
        // `out` gets the activated interface, which the call named.
        3 => get_activate_result(result: GuestPtr<u32>, out: GuestPtr<GuestPtr<IUnknown>>);
    }

    /// `IMMDeviceEnumerator` (`mmdeviceapi.h`).
    IMMDeviceEnumerator(IMMDeviceEnumeratorVtbl): IUnknown {
        3 => enum_audio_endpoints(flow: u32, states: u32, devices: GuestPtr<GuestPtr<IMMDeviceCollection>>);
        4 => get_default_audio_endpoint(flow: u32, role: u32, device: GuestPtr<GuestPtr<IMMDevice>>);
        5 => get_device(id: GuestPtr<u16>, device: GuestPtr<GuestPtr<IMMDevice>>);
        6 => register_endpoint_notification_callback;
        7 => unregister_endpoint_notification_callback;
    }

    /// `IMMDeviceCollection` (`mmdeviceapi.h`).
    IMMDeviceCollection(IMMDeviceCollectionVtbl): IUnknown {
        3 => get_count(count: GuestPtr<u32>);
        4 => item(index: u32, device: GuestPtr<GuestPtr<IMMDevice>>);
    }

    /// `IMMDevice` (`mmdeviceapi.h`).
    IMMDevice(IMMDeviceVtbl): IUnknown {
        // The activation parameters are a `PROPVARIANT`; the last argument is
        // the interface that `iid` names.
        3 => activate(
            iid: GuestPtr<Guid>, context: u32, params: GuestPtr<u8>, out: GuestPtr<GuestPtr<IUnknown>>,
        );
        4 => open_property_store(access: u32, store: GuestPtr<GuestPtr<IPropertyStore>>);
        // The caller frees the string with `CoTaskMemFree`.
        5 => get_id(id: GuestPtr<GuestPtr<u16>>);
        6 => get_state;
    }

    /// `IMMEndpoint` (`mmdeviceapi.h`).
    IMMEndpoint(IMMEndpointVtbl): IUnknown {
        3 => get_data_flow;
    }

    /// `IPropertyStore` (`propsys.h`).
    IPropertyStore(IPropertyStoreVtbl): IUnknown {
        3 => get_count;
        4 => get_at;
        5 => get_value(key: GuestPtr<PropertyKey>, value: GuestPtr<PropVariant>);
        6 => set_value;
        7 => commit;
    }

    /// `IAudioClient` (`audioclient.h`).
    IAudioClient(IAudioClientVtbl): IUnknown {
        3 => initialize(
            share_mode: u32, flags: u32, duration: i64, periodicity: i64,
            format: GuestPtr<WaveFormatEx>, session: GuestPtr<Guid>,
        );
        4 => get_buffer_size(frames: GuestPtr<u32>);
        5 => get_stream_latency;
        6 => get_current_padding(frames: GuestPtr<u32>);
        7 => is_format_supported;
        8 => get_mix_format(format: GuestPtr<GuestPtr<WaveFormatEx>>);
        9 => get_device_period;
        10 => start();
        11 => stop();
        12 => reset();
        13 => set_event_handle(event: Handle);
        14 => get_service(iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>);
    }

    /// `IAudioClient2` (`audioclient.h`).
    IAudioClient2(IAudioClient2Vtbl): IAudioClient {
        15 => is_offload_capable;
        16 => set_client_properties;
        17 => get_buffer_size_limits;
    }

    /// `IAudioClient3` (`audioclient.h`).
    IAudioClient3(IAudioClient3Vtbl): IAudioClient2 {
        18 => get_shared_mode_engine_period;
        19 => get_current_shared_mode_engine_period;
        20 => initialize_shared_audio_stream;
    }

    /// `IAudioRenderClient` (`audioclient.h`).
    IAudioRenderClient(IAudioRenderClientVtbl): IUnknown {
        3 => get_buffer(frames: u32, data: GuestPtr<GuestPtr<u8>>);
        4 => release_buffer(frames: u32, flags: u32);
    }

    /// `IAudioCaptureClient` (`audioclient.h`).
    IAudioCaptureClient(IAudioCaptureClientVtbl): IUnknown {
        3 => get_buffer;
        4 => release_buffer;
        5 => get_next_packet_size;
    }

    /// `IAudioClock` (`audioclient.h`).
    IAudioClock(IAudioClockVtbl): IUnknown {
        3 => get_frequency;
        4 => get_position;
        5 => get_characteristics;
    }

    /// `IAudioClock2` (`audioclient.h`).
    IAudioClock2(IAudioClock2Vtbl): IUnknown {
        3 => get_device_position;
    }

    /// `IAudioStreamVolume` (`audioclient.h`).
    IAudioStreamVolume(IAudioStreamVolumeVtbl): IUnknown {
        3 => get_channel_count;
        4 => set_channel_volume;
        5 => get_channel_volume;
        6 => set_all_volumes;
        7 => get_all_volumes;
    }

    /// `IAudioSessionControl` (`audiopolicy.h`).
    IAudioSessionControl(IAudioSessionControlVtbl): IUnknown {
        3 => get_state;
        4 => get_display_name;
        5 => set_display_name;
        6 => get_icon_path;
        7 => set_icon_path;
        8 => get_grouping_param;
        9 => set_grouping_param;
        10 => register_audio_session_notification;
        11 => unregister_audio_session_notification;
    }

    /// `ISimpleAudioVolume` (`audioclient.h`).
    ISimpleAudioVolume(ISimpleAudioVolumeVtbl): IUnknown {
        3 => set_master_volume(level: f32, context: GuestPtr<Guid>);
        4 => get_master_volume(level: GuestPtr<f32>);
        5 => set_mute;
        6 => get_mute;
    }

    /// `IChannelAudioVolume` (`audioclient.h`).
    IChannelAudioVolume(IChannelAudioVolumeVtbl): IUnknown {
        3 => get_channel_count(count: GuestPtr<u32>);
        4 => set_channel_volume;
        5 => get_channel_volume;
        6 => set_all_volumes(count: u32, levels: GuestPtr<f32>, context: GuestPtr<Guid>);
        7 => get_all_volumes(count: u32, levels: GuestPtr<f32>);
    }
}
