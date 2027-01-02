//! The Media Foundation interfaces that mfplat.dll, mfreadwrite.dll,
//! mfmediaengine.dll and wmadmod.dll call or implement, and the Direct3D 11
//! ones. The order of the methods and their arguments are Microsoft's: its
//! `windows` crate 0.62.2, generated from the SDK's headers (D1334).

use nt_types::Ptr;
use nt_types::abi::PropVariant;

use super::{Com, Guid, IUnknown, Identified, iid, interface, received};
use crate::ptr::GuestPtr;

const S_OK: u32 = 0;

interface! {
    /// `IMFAttributes` (`mfobjects.h`).
    IMFAttributes(IMFAttributesVtbl): IUnknown {
        3 => get_item(key: GuestPtr<Guid>, value: GuestPtr<PropVariant>);
        4 => get_item_type;
        5 => compare_item(key: GuestPtr<Guid>, value: GuestPtr<PropVariant>, equal: GuestPtr<u32>);
        6 => compare;
        7 => get_uint32(key: GuestPtr<Guid>, value: GuestPtr<u32>);
        8 => get_uint64(key: GuestPtr<Guid>, value: GuestPtr<u64>);
        9 => get_double;
        10 => get_guid(key: GuestPtr<Guid>, value: GuestPtr<Guid>);
        11 => get_string_length;
        12 => get_string;
        13 => get_allocated_string;
        14 => get_blob_size;
        15 => get_blob(key: GuestPtr<Guid>, data: GuestPtr<u8>, room: u32, size: GuestPtr<u32>);
        16 => get_allocated_blob;
        17 => get_unknown(key: GuestPtr<Guid>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>);
        18 => set_item(key: GuestPtr<Guid>, value: GuestPtr<PropVariant>);
        19 => delete_item;
        20 => delete_all_items();
        21 => set_uint32(key: GuestPtr<Guid>, value: u32);
        22 => set_uint64(key: GuestPtr<Guid>, value: u64);
        23 => set_double;
        24 => set_guid(key: GuestPtr<Guid>, value: GuestPtr<Guid>);
        25 => set_string;
        26 => set_blob(key: GuestPtr<Guid>, data: GuestPtr<u8>, size: u32);
        27 => set_unknown;
        28 => lock_store;
        29 => unlock_store;
        30 => get_count(count: GuestPtr<u32>);
        31 => get_item_by_index(index: u32, key: GuestPtr<Guid>, value: GuestPtr<PropVariant>);
        32 => copy_all_items;
    }

    /// `IMFMediaType` (`mfobjects.h`).
    IMFMediaType(IMFMediaTypeVtbl): IMFAttributes {
        33 => get_major_type;
        34 => is_compressed_format;
        35 => is_equal;
        36 => get_representation;
        37 => free_representation;
    }

    /// `IMFSample` (`mfobjects.h`).
    IMFSample(IMFSampleVtbl): IMFAttributes {
        33 => get_sample_flags;
        34 => set_sample_flags;
        35 => get_sample_time(time: GuestPtr<i64>);
        36 => set_sample_time(time: i64);
        37 => get_sample_duration(duration: GuestPtr<i64>);
        38 => set_sample_duration(duration: i64);
        39 => get_buffer_count;
        40 => get_buffer_by_index;
        41 => convert_to_contiguous_buffer(buffer: GuestPtr<GuestPtr<IMFMediaBuffer>>);
        42 => add_buffer(buffer: GuestPtr<IMFMediaBuffer>);
        43 => remove_buffer_by_index;
        44 => remove_all_buffers;
        45 => get_total_length;
        46 => copy_to_buffer;
    }

    /// `IMFMediaBuffer` (`mfobjects.h`).
    IMFMediaBuffer(IMFMediaBufferVtbl): IUnknown {
        3 => lock(data: GuestPtr<GuestPtr<u8>>, max: GuestPtr<u32>, current: GuestPtr<u32>);
        4 => unlock();
        5 => get_current_length(length: GuestPtr<u32>);
        6 => set_current_length(length: u32);
        7 => get_max_length;
    }

    /// `IMFByteStream` (`mfobjects.h`). `read_bytes` is `Read`, whose name
    /// `GuestPtr` has for itself.
    IMFByteStream(IMFByteStreamVtbl): IUnknown {
        3 => get_capabilities;
        4 => get_length(length: GuestPtr<u64>);
        5 => set_length;
        6 => get_current_position;
        7 => set_current_position(position: u64);
        8 => is_end_of_stream;
        9 => read_bytes(data: GuestPtr<u8>, length: u32, got: GuestPtr<u32>);
        10 => begin_read;
        11 => end_read;
        12 => write;
        13 => begin_write;
        14 => end_write;
        15 => seek;
        16 => flush;
        17 => close;
    }

    /// `IMFAsyncResult` (`mfobjects.h`).
    IMFAsyncResult(IMFAsyncResultVtbl): IUnknown {
        3 => get_state;
        4 => get_status;
        5 => set_status;
        6 => get_object;
        7 => get_state_no_add_ref;
    }

    /// `IMFAsyncCallback` (`mfobjects.h`).
    IMFAsyncCallback(IMFAsyncCallbackVtbl): IUnknown {
        3 => get_parameters;
        4 => invoke(result: GuestPtr<IMFAsyncResult>);
    }

    /// `IMFDXGIDeviceManager` (`mfobjects.h`). A device handle is a `Ptr`.
    IMFDXGIDeviceManager(IMFDXGIDeviceManagerVtbl): IUnknown {
        3 => close_device_handle(device: Ptr);
        4 => get_video_service(device: Ptr, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<ID3D11Device>>);
        5 => lock_device;
        6 => open_device_handle(device: GuestPtr<Ptr>);
        7 => reset_device;
        8 => test_device;
        9 => unlock_device;
    }

    /// `IMFTransform` (`mftransform.h`) (D1602).
    IMFTransform(IMFTransformVtbl): IUnknown = iid::IID_IMFTRANSFORM {
        3 => get_stream_limits(
            in_min: GuestPtr<u32>,
            in_max: GuestPtr<u32>,
            out_min: GuestPtr<u32>,
            out_max: GuestPtr<u32>,
        );
        4 => get_stream_count(inputs: GuestPtr<u32>, outputs: GuestPtr<u32>);
        5 => get_stream_ids(in_room: u32, inputs: GuestPtr<u32>, out_room: u32, outputs: GuestPtr<u32>);
        6 => get_input_stream_info(stream: u32, info: GuestPtr<MftInputStreamInfo>);
        7 => get_output_stream_info(stream: u32, info: GuestPtr<MftOutputStreamInfo>);
        8 => get_attributes(out: GuestPtr<GuestPtr<IMFAttributes>>);
        9 => get_input_stream_attributes(stream: u32, out: GuestPtr<GuestPtr<IMFAttributes>>);
        10 => get_output_stream_attributes(stream: u32, out: GuestPtr<GuestPtr<IMFAttributes>>);
        11 => delete_input_stream(stream: u32);
        12 => add_input_streams(count: u32, ids: GuestPtr<u32>);
        13 => get_input_available_type(stream: u32, index: u32, out: GuestPtr<GuestPtr<IMFMediaType>>);
        14 => get_output_available_type(stream: u32, index: u32, out: GuestPtr<GuestPtr<IMFMediaType>>);
        15 => set_input_type(stream: u32, media_type: GuestPtr<IMFMediaType>, flags: u32);
        16 => set_output_type(stream: u32, media_type: GuestPtr<IMFMediaType>, flags: u32);
        17 => get_input_current_type(stream: u32, out: GuestPtr<GuestPtr<IMFMediaType>>);
        18 => get_output_current_type(stream: u32, out: GuestPtr<GuestPtr<IMFMediaType>>);
        19 => get_input_status(stream: u32, flags: GuestPtr<u32>);
        20 => get_output_status(flags: GuestPtr<u32>);
        21 => set_output_bounds(lower: i64, upper: i64);
        22 => process_event(stream: u32, event: GuestPtr<IUnknown>);
        23 => process_message(message: u32, param: usize);
        24 => process_input(stream: u32, sample: GuestPtr<IMFSample>, flags: u32);
        25 => process_output(flags: u32, count: u32, buffers: GuestPtr<MftOutputDataBuffer>, status: GuestPtr<u32>);
    }

    /// `IMFSourceReader` (`mfreadwrite.h`).
    IMFSourceReader(IMFSourceReaderVtbl): IUnknown {
        3 => get_stream_selection;
        4 => set_stream_selection(stream: u32, selected: u32);
        5 => get_native_media_type(stream: u32, index: u32, out: GuestPtr<GuestPtr<IMFMediaType>>);
        6 => get_current_media_type(stream: u32, out: GuestPtr<GuestPtr<IMFMediaType>>);
        7 => set_current_media_type(stream: u32, reserved: GuestPtr<u32>, media_type: GuestPtr<IMFMediaType>);
        8 => set_current_position(format: GuestPtr<Guid>, position: GuestPtr<PropVariant>);
        9 => read_sample(
            stream: u32, controls: u32, actual: GuestPtr<u32>, flags: GuestPtr<u32>, time: GuestPtr<i64>,
            sample: GuestPtr<GuestPtr<IMFSample>>,
        );
        10 => flush;
        11 => get_service_for_stream;
        12 => get_presentation_attribute(stream: u32, key: GuestPtr<Guid>, value: GuestPtr<PropVariant>);
    }

    /// `IMFSourceReaderCallback` (`mfreadwrite.h`).
    IMFSourceReaderCallback(IMFSourceReaderCallbackVtbl): IUnknown {
        3 => on_read_sample(status: u32, stream: u32, flags: u32, time: i64, sample: GuestPtr<IMFSample>);
        4 => on_flush(stream: u32);
        5 => on_event;
    }

    /// `ID3D11Device` (`d3d11.h`), up to `GetImmediateContext`: the vtable
    /// goes on after it.
    ID3D11Device(ID3D11DeviceVtbl): IUnknown {
        3 => create_buffer;
        4 => create_texture_1d;
        5 => create_texture_2d(
            desc: GuestPtr<Texture2dDesc>,
            data: GuestPtr<SubresourceData>,
            texture: GuestPtr<GuestPtr<ID3D11Texture2D>>,
        );
        6 => create_texture_3d;
        7 => create_shader_resource_view;
        8 => create_unordered_access_view;
        9 => create_render_target_view;
        10 => create_depth_stencil_view;
        11 => create_input_layout;
        12 => create_vertex_shader;
        13 => create_geometry_shader;
        14 => create_geometry_shader_with_stream_output;
        15 => create_pixel_shader;
        16 => create_hull_shader;
        17 => create_domain_shader;
        18 => create_compute_shader;
        19 => create_class_linkage;
        20 => create_blend_state;
        21 => create_depth_stencil_state;
        22 => create_rasterizer_state;
        23 => create_sampler_state;
        24 => create_query;
        25 => create_predicate;
        26 => create_counter;
        27 => create_deferred_context;
        28 => open_shared_resource;
        29 => check_format_support;
        30 => check_multisample_quality_levels;
        31 => check_counter_info;
        32 => check_counter;
        33 => check_feature_support;
        34 => get_private_data;
        35 => set_private_data;
        36 => set_private_data_interface;
        37 => get_feature_level;
        38 => get_creation_flags;
        39 => get_device_removed_reason;
        40 => get_immediate_context(out: GuestPtr<GuestPtr<ID3D11DeviceContext>>) -> ();
    }

    /// `ID3D11DeviceChild` (`d3d11.h`) (D1660).
    ID3D11DeviceChild(ID3D11DeviceChildVtbl): IUnknown = iid::IID_ID3D11DEVICECHILD {
        3 => get_device(out: GuestPtr<GuestPtr<ID3D11Device>>) -> ();
        4 => get_private_data;
        5 => set_private_data;
        6 => set_private_data_interface;
    }

    /// `ID3D11Resource` (`d3d11.h`).
    ID3D11Resource(ID3D11ResourceVtbl): ID3D11DeviceChild = iid::IID_ID3D11RESOURCE {
        7 => get_type;
        8 => set_eviction_priority;
        9 => get_eviction_priority;
    }

    /// `ID3D11Texture2D` (`d3d11.h`).
    ID3D11Texture2D(ID3D11Texture2DVtbl): ID3D11Resource = iid::IID_ID3D11TEXTURE2D {
        10 => get_desc(desc: GuestPtr<Texture2dDesc>) -> ();
    }

    /// `ID3D11DeviceContext` (`d3d11.h`), up to `UpdateSubresource`: the vtable
    /// goes on after it. `region` is a `D3D11_BOX`.
    ID3D11DeviceContext(ID3D11DeviceContextVtbl): ID3D11DeviceChild {
        7 => vs_set_constant_buffers;
        8 => ps_set_shader_resources;
        9 => ps_set_shader;
        10 => ps_set_samplers;
        11 => vs_set_shader;
        12 => draw_indexed;
        13 => draw;
        14 => map;
        15 => unmap;
        16 => ps_set_constant_buffers;
        17 => ia_set_input_layout;
        18 => ia_set_vertex_buffers;
        19 => ia_set_index_buffer;
        20 => draw_indexed_instanced;
        21 => draw_instanced;
        22 => gs_set_constant_buffers;
        23 => gs_set_shader;
        24 => ia_set_primitive_topology;
        25 => vs_set_shader_resources;
        26 => vs_set_samplers;
        27 => begin;
        28 => end;
        29 => get_data;
        30 => set_predication;
        31 => gs_set_shader_resources;
        32 => gs_set_samplers;
        33 => om_set_render_targets;
        34 => om_set_render_targets_and_unordered_access_views;
        35 => om_set_blend_state;
        36 => om_set_depth_stencil_state;
        37 => so_set_targets;
        38 => draw_auto;
        39 => draw_indexed_instanced_indirect;
        40 => draw_instanced_indirect;
        41 => dispatch;
        42 => dispatch_indirect;
        43 => rs_set_state;
        44 => rs_set_viewports;
        45 => rs_set_scissor_rects;
        46 => copy_subresource_region;
        47 => copy_resource;
        48 => update_subresource(
            resource: GuestPtr<ID3D11Resource>, subresource: u32, region: GuestPtr<[u32; 6]>, data: GuestPtr<u8>,
            pitch: u32, slice_pitch: u32,
        ) -> ();
    }

    /// `IMFMediaEngineNotify` (`mfmediaengine.h`), the program's (D1660).
    IMFMediaEngineNotify(IMFMediaEngineNotifyVtbl): IUnknown = iid::IID_IMFMEDIAENGINENOTIFY {
        3 => event_notify(event: u32, param1: usize, param2: u32);
    }

    /// `IMFMediaEngineClassFactory` (`mfmediaengine.h`).
    IMFMediaEngineClassFactory(IMFMediaEngineClassFactoryVtbl): IUnknown = iid::IID_IMFMEDIAENGINECLASSFACTORY {
        3 => create_instance(flags: u32, attributes: GuestPtr<IMFAttributes>, out: GuestPtr<GuestPtr<IMFMediaEngine>>);
        4 => create_time_range(out: GuestPtr<GuestPtr<IMFMediaTimeRange>>);
        5 => create_error(out: GuestPtr<GuestPtr<IMFMediaError>>);
    }

    /// `IMFMediaEngineClassFactoryEx` (`mfmediaengine.h`). What methods 6 and 7
    /// make is not built.
    IMFMediaEngineClassFactoryEx(IMFMediaEngineClassFactoryExVtbl): IMFMediaEngineClassFactory
        = iid::IID_IMFMEDIAENGINECLASSFACTORYEX {
        6 => create_media_source_extension(flags: u32, attributes: GuestPtr<IMFAttributes>, out: GuestPtr<GuestPtr<IUnknown>>);
        7 => create_media_keys(system: GuestPtr<u16>, store: GuestPtr<u16>, out: GuestPtr<GuestPtr<IUnknown>>);
        8 => is_type_supported(kind: GuestPtr<u16>, system: GuestPtr<u16>, answer: GuestPtr<u32>);
    }

    /// `IMFMediaEngineClassFactory2` (`mfmediaengine.h`). What its method makes
    /// is not built.
    IMFMediaEngineClassFactory2(IMFMediaEngineClassFactory2Vtbl): IUnknown = iid::IID_IMFMEDIAENGINECLASSFACTORY2 {
        3 => create_media_keys2(
            system: GuestPtr<u16>,
            store: GuestPtr<u16>,
            private_store: GuestPtr<u16>,
            out: GuestPtr<GuestPtr<IUnknown>>,
        );
    }

    /// `IMFMediaTimeRange` (`mfmediaengine.h`).
    IMFMediaTimeRange(IMFMediaTimeRangeVtbl): IUnknown = iid::IID_IMFMEDIATIMERANGE {
        3 => get_length() -> u32;
        4 => get_start(index: u32, start: GuestPtr<f64>);
        5 => get_end(index: u32, end: GuestPtr<f64>);
        6 => contains_time(time: f64) -> u32;
        7 => add_range(start: f64, end: f64);
        8 => clear();
    }

    /// `IMFMediaError` (`mfmediaengine.h`).
    IMFMediaError(IMFMediaErrorVtbl): IUnknown = iid::IID_IMFMEDIAERROR {
        3 => get_error_code() -> u32;
        4 => get_extended_error_code();
        5 => set_error_code(code: i32);
        6 => set_extended_error_code(error: u32);
    }

    /// `IMFMediaEngine` (`mfmediaengine.h`). The states are `USHORT`s, here
    /// with the rest of their register zero. A rectangle of a video is an
    /// `MFVideoNormalizedRect`, one of a surface a `RECT`, a color an `MFARGB`:
    /// blue, green, red, alpha.
    IMFMediaEngine(IMFMediaEngineVtbl): IUnknown = iid::IID_IMFMEDIAENGINE {
        3 => get_error(out: GuestPtr<GuestPtr<IMFMediaError>>);
        4 => set_error_code(code: i32);
        5 => set_source_elements(elements: GuestPtr<IUnknown>);
        6 => set_source(url: GuestPtr<u16>);
        7 => get_current_source(url: GuestPtr<GuestPtr<u16>>);
        8 => get_network_state() -> u32;
        9 => get_preload() -> i32;
        10 => set_preload(preload: i32);
        11 => get_buffered(out: GuestPtr<GuestPtr<IMFMediaTimeRange>>);
        // `Load`, a name that `GuestPtr` has for itself.
        12 => load_source();
        13 => can_play_type(kind: GuestPtr<u16>, answer: GuestPtr<i32>);
        14 => get_ready_state() -> u32;
        15 => is_seeking() -> u32;
        16 => get_current_time() -> f64;
        17 => set_current_time(time: f64);
        18 => get_start_time() -> f64;
        19 => get_duration() -> f64;
        20 => is_paused() -> u32;
        21 => get_default_playback_rate() -> f64;
        22 => set_default_playback_rate(rate: f64);
        23 => get_playback_rate() -> f64;
        24 => set_playback_rate(rate: f64);
        25 => get_played(out: GuestPtr<GuestPtr<IMFMediaTimeRange>>);
        26 => get_seekable(out: GuestPtr<GuestPtr<IMFMediaTimeRange>>);
        27 => is_ended() -> u32;
        28 => get_auto_play() -> u32;
        29 => set_auto_play(on: u32);
        30 => get_loop() -> u32;
        31 => set_loop(on: u32);
        32 => play();
        33 => pause();
        34 => get_muted() -> u32;
        35 => set_muted(on: u32);
        36 => get_volume() -> f64;
        37 => set_volume(volume: f64);
        38 => has_video() -> u32;
        39 => has_audio() -> u32;
        40 => get_native_video_size(width: GuestPtr<u32>, height: GuestPtr<u32>);
        41 => get_video_aspect_ratio(x: GuestPtr<u32>, y: GuestPtr<u32>);
        42 => shutdown();
        43 => transfer_video_frame(
            to: GuestPtr<IUnknown>, source: GuestPtr<[f32; 4]>, target: GuestPtr<[i32; 4]>, border: GuestPtr<[u8; 4]>,
        );
        44 => on_video_stream_tick(time: GuestPtr<i64>);
    }

    /// `IMFMediaEngineEx` (`mfmediaengine.h`).
    IMFMediaEngineEx(IMFMediaEngineExVtbl): IMFMediaEngine = iid::IID_IMFMEDIAENGINEEX {
        45 => set_source_from_byte_stream(stream: GuestPtr<IMFByteStream>, url: GuestPtr<u16>);
        46 => get_statistics(id: i32, value: GuestPtr<PropVariant>);
        47 => update_video_stream(source: GuestPtr<[f32; 4]>, target: GuestPtr<[i32; 4]>, border: GuestPtr<[u8; 4]>);
        48 => get_balance() -> f64;
        49 => set_balance(balance: f64);
        50 => is_playback_rate_supported(rate: f64) -> u32;
        51 => frame_step(forward: u32);
        52 => get_resource_characteristics(flags: GuestPtr<u32>);
        53 => get_presentation_attribute(key: GuestPtr<Guid>, value: GuestPtr<PropVariant>);
        54 => get_number_of_streams(count: GuestPtr<u32>);
        55 => get_stream_attribute(stream: u32, key: GuestPtr<Guid>, value: GuestPtr<PropVariant>);
        56 => get_stream_selection(stream: u32, on: GuestPtr<u32>);
        57 => set_stream_selection(stream: u32, on: u32);
        58 => apply_stream_selections();
        59 => is_protected(on: GuestPtr<u32>);
        60 => insert_video_effect(effect: GuestPtr<IUnknown>, optional: u32);
        61 => insert_audio_effect(effect: GuestPtr<IUnknown>, optional: u32);
        62 => remove_all_effects();
        63 => set_timeline_marker_timer(time: f64);
        64 => get_timeline_marker_timer(time: GuestPtr<f64>);
        65 => cancel_timeline_marker_timer();
        66 => is_stereo_3d() -> u32;
        67 => get_stereo_3d_frame_packing_mode(mode: GuestPtr<i32>);
        68 => set_stereo_3d_frame_packing_mode(mode: i32);
        69 => get_stereo_3d_render_mode(mode: GuestPtr<i32>);
        70 => set_stereo_3d_render_mode(mode: i32);
        71 => enable_windowless_swapchain_mode(on: u32);
        72 => get_video_swapchain_handle(handle: GuestPtr<Ptr>);
        73 => enable_horizontal_mirror_mode(on: u32);
        74 => get_audio_stream_category(category: GuestPtr<u32>);
        75 => set_audio_stream_category(category: u32);
        76 => get_audio_endpoint_role(role: GuestPtr<u32>);
        77 => set_audio_endpoint_role(role: u32);
        78 => get_real_time_mode(on: GuestPtr<u32>);
        79 => set_real_time_mode(on: u32);
        80 => set_current_time_ex(time: f64, mode: i32);
        81 => enable_time_update_timer(on: u32);
    }
}

/// `MFT_INPUT_STREAM_INFO` (`mftransform.h`).
#[repr(C)]
pub struct MftInputStreamInfo {
    pub max_latency: i64,
    pub flags: u32,
    pub size: u32,
    pub max_lookahead: u32,
    pub alignment: u32,
}

/// `MFT_OUTPUT_STREAM_INFO` (`mftransform.h`).
#[repr(C)]
pub struct MftOutputStreamInfo {
    pub flags: u32,
    pub size: u32,
    pub alignment: u32,
}

/// `MFT_OUTPUT_DATA_BUFFER` (`mftransform.h`).
#[repr(C)]
pub struct MftOutputDataBuffer {
    pub stream: u32,
    pub sample: GuestPtr<IMFSample>,
    pub status: u32,
    /// An `IMFCollection`.
    pub events: GuestPtr<IUnknown>,
}

/// `D3D11_TEXTURE2D_DESC` (`d3d11.h`), its `SampleDesc` inline.
#[repr(C)]
#[derive(Default)]
pub struct Texture2dDesc {
    pub width: u32,
    pub height: u32,
    pub mip_levels: u32,
    pub array_size: u32,
    pub format: u32,
    pub sample_count: u32,
    pub sample_quality: u32,
    pub usage: u32,
    pub bind_flags: u32,
    pub cpu_access_flags: u32,
    pub misc_flags: u32,
}

/// `D3D11_SUBRESOURCE_DATA` (`d3d11.h`).
#[repr(C)]
pub struct SubresourceData {
    pub sys_mem: GuestPtr<u8>,
    pub pitch: u32,
    pub slice_pitch: u32,
}

/// Attributes one at a time, with the key as a Rust reference.
impl GuestPtr<IMFAttributes> {
    /// The GUID under `key`, if that is what is there.
    pub fn guid(self, key: &Guid) -> Option<Guid> {
        let (mut key, mut v) = (*key, [0; 16]);
        (self.get_guid(GuestPtr::of(&mut key), GuestPtr::of(&mut v)) == S_OK).then_some(v)
    }

    /// The `UINT32` under `key`, if that is what is there.
    pub fn uint32(self, key: &Guid) -> Option<u32> {
        let (mut key, mut v) = (*key, 0);
        (self.get_uint32(GuestPtr::of(&mut key), GuestPtr::of(&mut v)) == S_OK).then_some(v)
    }

    /// The bytes under `key` at the start of `to`, and how many: `None` when
    /// something else is there, or more than there is room for.
    pub fn blob<const N: usize>(self, key: &Guid, to: &mut [u8; N]) -> Option<usize> {
        let (mut key, mut n) = (*key, 0);
        let r = self.get_blob(GuestPtr::of(&mut key), GuestPtr::of(to).cast(), N as u32, GuestPtr::of(&mut n));
        (r == S_OK).then_some(n as usize)
    }

    /// How many items there are, or `GetCount`'s error.
    pub fn count(self) -> Result<u32, u32> {
        let mut n = 0;
        let r = self.get_count(GuestPtr::of(&mut n));
        if r == S_OK { Ok(n) } else { Err(r) }
    }

    /// The `UINT64` under `key`, if that is what is there.
    pub fn uint64(self, key: &Guid) -> Option<u64> {
        let (mut key, mut v) = (*key, 0);
        (self.get_uint64(GuestPtr::of(&mut key), GuestPtr::of(&mut v)) == S_OK).then_some(v)
    }

    /// The object under `key`, through the interface `I`.
    pub fn object<I: Identified>(self, key: &Guid) -> Result<Com<I>, u32> {
        let (mut key, mut iid) = (*key, I::IID);
        received(|out: GuestPtr<GuestPtr<I>>| {
            self.get_unknown(GuestPtr::of(&mut key), GuestPtr::of(&mut iid), out.cast())
        })
    }

    /// Store the GUID `v` under `key`.
    pub fn put_guid(self, key: &Guid, v: &Guid) {
        let (mut key, mut v) = (*key, *v);
        self.set_guid(GuestPtr::of(&mut key), GuestPtr::of(&mut v));
    }

    /// Store `v` under `key`.
    pub fn put_uint32(self, key: &Guid, v: u32) {
        let mut key = *key;
        self.set_uint32(GuestPtr::of(&mut key), v);
    }

    /// Store the bytes `v` under `key`.
    pub fn put_blob(self, key: &Guid, v: &[u8]) {
        let mut key = *key;
        self.set_blob(GuestPtr::of(&mut key), GuestPtr::new(v.as_ptr() as u64), v.len() as u32); // raw-address: it only reads them
    }

    /// Store `v` under `key`.
    pub fn put_uint64(self, key: &Guid, v: u64) {
        let mut key = *key;
        self.set_uint64(GuestPtr::of(&mut key), v);
    }
}
