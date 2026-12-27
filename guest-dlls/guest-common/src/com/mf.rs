//! The Media Foundation interfaces that mfplat.dll and mfreadwrite.dll call,
//! and the Direct3D 11 one. The order of the methods and their arguments are
//! Microsoft's: its `windows` crate 0.62.2, generated from the SDK's headers
//! (D1334).

use nt_types::Ptr;
use nt_types::abi::PropVariant;

use super::{Guid, IUnknown, interface};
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
        8 => get_uint64;
        9 => get_double;
        10 => get_guid(key: GuestPtr<Guid>, value: GuestPtr<Guid>);
        11 => get_string_length;
        12 => get_string;
        13 => get_allocated_string;
        14 => get_blob_size;
        15 => get_blob;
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
        26 => set_blob;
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
        35 => get_sample_time;
        36 => set_sample_time(time: i64);
        37 => get_sample_duration;
        38 => set_sample_duration(duration: i64);
        39 => get_buffer_count;
        40 => get_buffer_by_index;
        41 => convert_to_contiguous_buffer;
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

    /// `IMFSourceReader` (`mfreadwrite.h`).
    IMFSourceReader(IMFSourceReaderVtbl): IUnknown {
        3 => get_stream_selection;
        4 => set_stream_selection;
        5 => get_native_media_type;
        6 => get_current_media_type;
        7 => set_current_media_type;
        8 => set_current_position;
        9 => read_sample;
        10 => flush;
        11 => get_service_for_stream;
        12 => get_presentation_attribute;
    }

    /// `IMFSourceReaderCallback` (`mfreadwrite.h`).
    IMFSourceReaderCallback(IMFSourceReaderCallbackVtbl): IUnknown {
        3 => on_read_sample(status: u32, stream: u32, flags: u32, time: i64, sample: GuestPtr<IMFSample>);
        4 => on_flush(stream: u32);
        5 => on_event;
    }

    /// `ID3D11Device` (`d3d11.h`), its first three methods of 40: the vtable
    /// goes on after them.
    ID3D11Device(ID3D11DeviceVtbl): IUnknown {
        3 => create_buffer;
        4 => create_texture_1d;
        5 => create_texture_2d(
            desc: GuestPtr<Texture2dDesc>,
            data: GuestPtr<SubresourceData>,
            texture: GuestPtr<GuestPtr<ID3D11Texture2D>>,
        );
    }

    /// `ID3D11Texture2D` (`d3d11.h`): only `IUnknown`'s methods are listed.
    ID3D11Texture2D(ID3D11Texture2DVtbl): IUnknown {}
}

/// `D3D11_TEXTURE2D_DESC` (`d3d11.h`), its `SampleDesc` inline.
#[repr(C)]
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

    /// How many items there are, or `GetCount`'s error.
    pub fn count(self) -> Result<u32, u32> {
        let mut n = 0;
        let r = self.get_count(GuestPtr::of(&mut n));
        if r == S_OK { Ok(n) } else { Err(r) }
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

    /// Store `v` under `key`.
    pub fn put_uint64(self, key: &Guid, v: u64) {
        let mut key = *key;
        self.set_uint64(GuestPtr::of(&mut key), v);
    }
}
