//! Our mfreadwrite.dll (M11, D945, D1005): the source reader
//! (`MFCreateSourceReaderFromByteStream`) over the program's own
//! `IMFByteStream`. Containers are read and decoded on the host by the
//! media extension (`crates/media`, `mfcore::bridge`): when it needs bytes
//! of the stream, this DLL reads them from the byte stream and hands them
//! over. Samples are system-memory `IMFSample`s from mfplat.
//!
//! Output types: video as NV12, YUY2, RGB32, ARGB32, I420 or IYUV; audio as
//! 16-bit PCM or float, at the stream's own rate and channels. A compressed
//! output, a DXGI surface or anything else fails visibly.

#![no_std]
#![allow(non_snake_case)]

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::com::{
    ID3D11Device, ID3D11Texture2D, IMFAttributes, IMFByteStream, IMFDXGIDeviceManager, IMFMediaBuffer, IMFMediaType,
    IMFSample, IMFSourceReader, IMFSourceReaderCallback, IUnknown, SubresourceData, Texture2dDesc,
};
use guest_common::log::Once;
use guest_common::ptr::{self, GuestPtr, PTR_BYTES, addr_of};
use guest_common::sync::LockedPtr;
use guest_common::{field, locked_field};
use mfcore::bridge::{self, op};
use mfcore::ids::*;
use mfcore::{Guid, hr};
use nt_types::{NtStatus, Ptr, RawCall, Sysno};

mod imports;
use imports::{self as k, GuestMutex, GuestMutexGuard, HeapBlock};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

const DLL_PROCESS_ATTACH: u32 = 1;

extern "system" fn dll_main(_instance: nt_types::Ptr, reason: u32, _reserved: nt_types::Ptr) -> u32 {
    if reason != DLL_PROCESS_ATTACH {
        return 1;
    }
    u32::from(init())
}

guest_common::dll_entry!(dll_main);

/// Where a function stores the interface `T` that it hands out.
type Out<T> = GuestPtr<GuestPtr<T>>;

static NOTED: Once = Once::new();

fn once(bit: u64, parts: &[&[u8]]) {
    NOTED.log(bit, parts);
}

// ------------------------------------------------------------ the bridge

/// One call of the media extension; the reply in `reply`.
fn bridge_call(operation: u64, args: &[u64], reply: &mut [u64; bridge::REPLY_SLOTS]) -> Result<u64, NtStatus> {
    let mut block = [0u64; bridge::SLOTS];
    block[..args.len()].copy_from_slice(args);
    block[bridge::REPLY] = addr_of(reply) as u64;
    let mut result = 0u64;
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineExtension,
        &[
            u64::from(bridge::EXTENSION_ID),
            operation,
            addr_of(&mut block),
            bridge::BLOCK_SIZE as u64,
            addr_of(&mut result),
        ],
    ));
    if status == NtStatus::SUCCESS { Ok(result) } else { Err(status) }
}

// ------------------------------------------------------------ attributes and types

/// The interface `T`, which `iid` names, of the object under `key`, with a
/// reference; NULL when there is no object or it has no such interface.
fn get_unknown<T>(attributes: GuestPtr<IMFAttributes>, key: &Guid, iid: &Guid) -> GuestPtr<T> {
    let (mut key, mut iid, mut v) = (*key, *iid, GuestPtr::<T>::null());
    match attributes.get_unknown(GuestPtr::of(&mut key), GuestPtr::of(&mut iid), GuestPtr::of(&mut v).cast()) {
        hr::S_OK => v,
        hr::E_NOINTERFACE => {
            once(
                16,
                &[b"mfreadwrite: an object in the reader's attributes lacks the interface it is there for; ignored"],
            );
            GuestPtr::null()
        }
        _ => GuestPtr::null(),
    }
}

fn pair(hi: u32, lo: u32) -> u64 {
    u64::from(hi) << 32 | u64::from(lo)
}

/// A `PROPVARIANT`'s type and the 8 bytes of a scalar value: all of one on
/// x86; an x64 one is [`PROPVARIANT_SIZE`] long.
#[repr(C)]
pub struct PropVariant {
    pub vt: u16,
    pub reserved: [u16; 3],
    pub value: u64,
}

const PROPVARIANT_SIZE: u64 = 8 + 2 * PTR_BYTES;

// ------------------------------------------------------------ the reader

/// The most streams a reader exposes.
const MAX_STREAMS: usize = 8;

const FIRST_VIDEO: u32 = 0xFFFF_FFFC;
const FIRST_AUDIO: u32 = 0xFFFF_FFFD;
const ANY_STREAM: u32 = 0xFFFF_FFFE;
const MEDIASOURCE: u32 = 0xFFFF_FFFF;

const READERF_ERROR: u32 = 0x1;
const READERF_ENDOFSTREAM: u32 = 0x2;

/// What a stream is, set before the program has the reader.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Stream {
    pub kind: u32,
    pub codec: u32,
    pub width: u32,
    pub height: u32,
    pub rate_num: u32,
    pub rate_den: u32,
    pub sample_rate: u32,
    pub channels: u32,
    pub bit_rate: u64,
}

/// What the program asked of a stream, and how far it was read.
#[repr(C)]
pub struct StreamState {
    pub selected: u32,
    /// The bridge's output format, 0 before SetCurrentMediaType.
    pub format: u32,
    pub ended: u32,
    pub _pad: u32,
    /// The current media type (ours, referenced), NULL before one is set.
    pub current: GuestPtr<IMFMediaType>,
    /// The last sample's time, for ANY_STREAM.
    pub last: i64,
}

/// What of a reader changes after the program has it.
#[repr(C)]
pub struct State {
    /// The requests waiting for the asynchronous worker: a ring of stream
    /// indices.
    pub pending: [u32; 64],
    pub head: u32,
    pub len: u32,
    pub streams: [StreamState; MAX_STREAMS],
}

/// A source reader: a zeroed process-heap block the program holds. Its fields
/// are set before the program has it and only read after, except `refs`,
/// which changes atomically, and `state`, which needs its lock (D1331).
#[repr(C)]
pub struct Reader {
    pub vtbl: u64,
    pub refs: u32,
    pub count: u32,
    pub byte_stream: GuestPtr<IMFByteStream>,
    pub session: u64,
    pub duration: u64,
    /// NULL for a synchronous reader.
    pub callback: GuestPtr<IMFSourceReaderCallback>,
    /// The device of MF_SOURCE_READER_D3D_MANAGER (referenced): video samples
    /// are then textures on it (D1006); NULL for system memory.
    pub device: GuestPtr<ID3D11Device>,
    /// Keeps the block's size, from when each pointer took 8 bytes.
    #[cfg(target_arch = "x86")]
    pub _pad: [u32; 2],
    /// The asynchronous worker's wake event.
    pub wake: u64,
    pub streams: [Stream; MAX_STREAMS],
    pub state: GuestMutex<State>,
}

/// The program can see the block's size (D688 rule 3).
const _: () = assert!(size_of::<Reader>() == 944);

fn stream_at(this: GuestPtr<Reader>, i: usize) -> GuestPtr<Stream> {
    field!(this, Reader.streams).cast::<Stream>().add(i)
}

static VTBL: AtomicU64 = AtomicU64::new(0);

fn init() -> bool {
    let fns = [
        guest_common::fn_addr!(query_interface),
        guest_common::fn_addr!(reader_add_ref),
        guest_common::fn_addr!(reader_release),
        guest_common::fn_addr!(get_stream_selection),
        guest_common::fn_addr!(set_stream_selection),
        guest_common::fn_addr!(get_native_media_type),
        guest_common::fn_addr!(get_current_media_type),
        guest_common::fn_addr!(set_current_media_type),
        guest_common::fn_addr!(set_current_position),
        guest_common::fn_addr!(read_sample),
        guest_common::fn_addr!(flush),
        guest_common::fn_addr!(get_service_for_stream),
        guest_common::fn_addr!(get_presentation_attribute),
    ];
    let Some(v) = HeapBlock::new_zeroed(PTR_BYTES * fns.len() as u64) else { return false };
    for (i, f) in fns.iter().enumerate() {
        ptr::write_ptr(v.addr() + PTR_BYTES * i as u64, *f);
    }
    VTBL.store(v.into_raw(), Ordering::Release);
    true
}

/// Stream `i` of a locked state.
fn state_at(state: &GuestMutexGuard<State>, i: usize) -> LockedPtr<'_, StreamState> {
    locked_field!(state, State.streams).element(i)
}

/// Run a bridge operation to its end, answering each NEED from the byte
/// stream. `read` is the READ's buffer and capacity, when it is one.
fn drive(
    this: GuestPtr<Reader>,
    operation: u64,
    args: &[u64],
    read: (u64, u64),
    reply: &mut [u64; bridge::REPLY_SLOTS],
) -> Result<u64, NtStatus> {
    let session = field!(this, Reader.session).read();
    let mut r = bridge_call(operation, args, reply)?;
    let mut chunk: Option<HeapBlock> = None;
    let mut chunk_len = 0u64;
    while r == bridge::NEED {
        let (offset, len) = (reply[0], reply[1].min(16 << 20));
        if chunk.is_none() || chunk_len < len {
            chunk = HeapBlock::new(len.max(1));
            chunk_len = len;
        }
        let Some(c) = chunk.as_ref() else { return Err(NtStatus::NO_MEMORY) };
        let stream = field!(this, Reader.byte_stream).read();
        let mut got = 0u32;
        let ok = stream.set_current_position(offset) == hr::S_OK
            && stream.read_bytes(GuestPtr::new(c.addr()), len as u32, GuestPtr::of(&mut got)) == hr::S_OK;
        let got = if ok { u64::from(got) } else { 0 };
        r = bridge_call(op::FEED, &[session, c.addr(), got, read.0, read.1], reply)?;
    }
    Ok(r)
}

/// `HRESULT MFCreateSourceReaderFromByteStream(IMFByteStream *pByteStream,
/// IMFAttributes *pAttributes, IMFSourceReader **ppSourceReader)`.
#[unsafe(no_mangle)]
pub extern "system" fn MFCreateSourceReaderFromByteStream(
    stream: GuestPtr<IMFByteStream>,
    attributes: GuestPtr<IMFAttributes>,
    out: GuestPtr<GuestPtr<IMFSourceReader>>,
) -> u32 {
    if stream.is_null() || out.is_null() {
        return hr::E_POINTER;
    }
    out.write(GuestPtr::null());
    let mut len = 0u64;
    if stream.get_length(GuestPtr::of(&mut len)) != hr::S_OK {
        once(1, &[b"mfreadwrite: the byte stream has no length; MF_E_UNSUPPORTED_BYTESTREAM_TYPE (D1005)"]);
        return hr::MF_E_UNSUPPORTED_BYTESTREAM_TYPE;
    }
    let mut reply = [0u64; bridge::REPLY_SLOTS];
    let session = match bridge_call(op::CREATE, &[len], &mut reply) {
        Ok(h) => h,
        Err(_) => {
            once(2, &[b"mfreadwrite: the media host extension is not there (D1005); MF_E_UNSUPPORTED_BYTESTREAM_TYPE"]);
            return hr::MF_E_UNSUPPORTED_BYTESTREAM_TYPE;
        }
    };
    let Some(o) = HeapBlock::new_zeroed(size_of::<Reader>() as u64) else {
        let _ = bridge_call(op::CLOSE, &[session], &mut reply);
        return hr::E_OUTOFMEMORY;
    };
    let this = GuestPtr::<Reader>::new(o.into_raw());
    ptr::write_ptr(this.addr(), VTBL.load(Ordering::Acquire));
    field!(this, Reader.refs).write(1);
    field!(this, Reader.session).write(session);
    field!(this, Reader.byte_stream).write(stream);
    stream.add_ref();
    field!(this, Reader.state).init();
    let probed = drive(this, op::PROBE, &[session], (0, 0), &mut reply);
    if probed != Ok(bridge::DONE) {
        once(
            3,
            &[b"mfreadwrite: the host cannot read this stream's container (D1005); MF_E_UNSUPPORTED_BYTESTREAM_TYPE"],
        );
        reader_release(this);
        return hr::MF_E_UNSUPPORTED_BYTESTREAM_TYPE;
    }
    let count = (reply[0] as usize).min(MAX_STREAMS);
    field!(this, Reader.duration).write(reply[1]);
    field!(this, Reader.count).write(count as u32);
    let (mut video, mut audio) = (false, false);
    for i in 0..count {
        if drive(this, op::INFO, &[session, i as u64], (0, 0), &mut reply) != Ok(bridge::DONE) {
            continue;
        }
        let kind = reply[0] as u32;
        // The first video and the first audio stream are selected.
        let first = match kind as u64 {
            bridge::VIDEO => !core::mem::replace(&mut video, true),
            bridge::AUDIO => !core::mem::replace(&mut audio, true),
            _ => false,
        };
        stream_at(this, i).write(Stream {
            kind,
            codec: reply[1] as u32,
            width: reply[2] as u32,
            height: reply[3] as u32,
            rate_num: reply[4] as u32,
            rate_den: reply[5] as u32,
            sample_rate: reply[6] as u32,
            channels: reply[7] as u32,
            bit_rate: reply[8],
        });
        let state = field!(this, Reader.state).lock();
        locked_field!(state_at(&state, i), StreamState.selected).write(u32::from(first));
    }
    if !attributes.is_null() {
        let callback = get_unknown(attributes, &MF_SOURCE_READER_ASYNC_CALLBACK, &IID_IMFSOURCEREADERCALLBACK);
        if !callback.is_null() {
            field!(this, Reader.callback).write(callback);
            let ev = k::CreateEventW(0, 0, 0, 0);
            field!(this, Reader.wake).write(ev);
            reader_add_ref(this);
            let t = k::CreateThread(0, 0, guest_common::fn_addr!(worker), this.addr(), 0, 0);
            if t != 0 {
                k::CloseHandle(t);
            }
        }
        let manager = get_unknown(attributes, &MF_SOURCE_READER_D3D_MANAGER, &IID_IMFDXGIDEVICEMANAGER);
        if !manager.is_null() {
            let device = manager_device(manager);
            if device.is_null() {
                once(4, &[b"mfreadwrite: MF_SOURCE_READER_D3D_MANAGER has no device; samples stay in system memory (D1006)"]);
            }
            field!(this, Reader.device).write(device);
            manager.release();
        }
    }
    out.write(this.cast());
    hr::S_OK
}

extern "system" fn query_interface(
    this: GuestPtr<Reader>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let want = iid.read();
    if want == IID_IUNKNOWN || want == IID_IMFSOURCEREADER {
        reader_add_ref(this);
        out.write(this.cast());
        hr::S_OK
    } else {
        out.write(GuestPtr::null());
        hr::E_NOINTERFACE
    }
}

extern "system" fn reader_add_ref(this: GuestPtr<Reader>) -> u32 {
    ptr::fetch_add_u32(field!(this, Reader.refs).addr(), 1).wrapping_add(1)
}

extern "system" fn reader_release(this: GuestPtr<Reader>) -> u32 {
    let n = ptr::fetch_add_u32(field!(this, Reader.refs).addr(), u32::MAX).wrapping_sub(1);
    if n == 1 && field!(this, Reader.wake).read() != 0 {
        // Only the worker's reference is left: it ends.
        k::SetEvent(field!(this, Reader.wake).read());
    }
    if n == 0 {
        let mut reply = [0u64; bridge::REPLY_SLOTS];
        let _ = bridge_call(op::CLOSE, &[field!(this, Reader.session).read()], &mut reply);
        let state = field!(this, Reader.state).lock();
        for i in 0..MAX_STREAMS {
            locked_field!(state_at(&state, i), StreamState.current).read().release();
        }
        drop(state);
        field!(this, Reader.byte_stream).read().release();
        field!(this, Reader.callback).read().release();
        field!(this, Reader.device).read().release();
        let ev = field!(this, Reader.wake).read();
        if ev != 0 {
            k::CloseHandle(ev);
        }
        field!(this, Reader.state).delete();
        drop(HeapBlock::from_raw(this.addr()));
    }
    n
}

/// The stream `index` names, resolving FIRST_VIDEO and FIRST_AUDIO.
fn resolve(this: GuestPtr<Reader>, index: u32) -> Option<usize> {
    let count = field!(this, Reader.count).read() as usize;
    let want = match index {
        FIRST_VIDEO => bridge::VIDEO as u32,
        FIRST_AUDIO => bridge::AUDIO as u32,
        i if (i as usize) < count => return Some(i as usize),
        _ => return None,
    };
    (0..count).find(|&i| field!(stream_at(this, i), Stream.kind).read() == want)
}

extern "system" fn get_stream_selection(this: GuestPtr<Reader>, index: u32, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let Some(i) = resolve(this, index) else { return hr::MF_E_INVALIDSTREAMNUMBER };
    let state = field!(this, Reader.state).lock();
    let selected = locked_field!(state_at(&state, i), StreamState.selected).read();
    drop(state);
    out.write(selected);
    hr::S_OK
}

extern "system" fn set_stream_selection(this: GuestPtr<Reader>, index: u32, selected: u32) -> u32 {
    let sel = u32::from(selected != 0);
    if index == ANY_STREAM {
        let state = field!(this, Reader.state).lock();
        for i in 0..field!(this, Reader.count).read() as usize {
            locked_field!(state_at(&state, i), StreamState.selected).write(sel);
        }
        return hr::S_OK;
    }
    let Some(i) = resolve(this, index) else { return hr::MF_E_INVALIDSTREAMNUMBER };
    let state = field!(this, Reader.state).lock();
    locked_field!(state_at(&state, i), StreamState.selected).write(sel);
    hr::S_OK
}

fn codec_subtype(codec: u64) -> Guid {
    subtype(match codec {
        bridge::CODEC_WMV2 => mfcore::fourcc(b"WMV2"),
        bridge::CODEC_H264 => mfcore::fourcc(b"H264"),
        bridge::CODEC_WMAV2 => 0x161,
        bridge::CODEC_AAC => 0x1610,
        _ => 0,
    })
}

/// A new media type for stream `s`: native (compressed) when `format` is 0,
/// else the uncompressed output `format`; NULL without memory.
fn media_type(s: &Stream, format: u64) -> GuestPtr<IMFMediaType> {
    let mut t = GuestPtr::null();
    if k::MFCreateMediaType(GuestPtr::of(&mut t)) != hr::S_OK {
        return GuestPtr::null();
    }
    let attributes = t.base();
    if s.kind as u64 == bridge::VIDEO {
        attributes.put_guid(&MF_MT_MAJOR_TYPE, &MFMEDIATYPE_VIDEO);
        attributes.put_uint64(&MF_MT_FRAME_SIZE, pair(s.width, s.height));
        if s.rate_num != 0 {
            attributes.put_uint64(&MF_MT_FRAME_RATE, pair(s.rate_num, s.rate_den));
        }
        attributes.put_uint64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1));
        attributes.put_uint32(&MF_MT_INTERLACE_MODE, 2);
        match video_subtype(format) {
            None => {
                attributes.put_guid(&MF_MT_SUBTYPE, &codec_subtype(u64::from(s.codec)));
                attributes.put_uint32(&MF_MT_COMPRESSED, 1);
                if s.bit_rate != 0 {
                    attributes.put_uint32(&MF_MT_AVG_BITRATE, s.bit_rate as u32);
                }
            }
            Some((sub, stride)) => {
                attributes.put_guid(&MF_MT_SUBTYPE, &sub);
                attributes.put_uint32(&MF_MT_DEFAULT_STRIDE, stride(s.width));
                attributes.put_uint32(&MF_MT_SAMPLE_SIZE, frame_size(format, s.width, s.height));
                attributes.put_uint32(&MF_MT_FIXED_SIZE_SAMPLES, 1);
                attributes.put_uint32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1);
            }
        }
    } else {
        attributes.put_guid(&MF_MT_MAJOR_TYPE, &MFMEDIATYPE_AUDIO);
        attributes.put_uint32(&MF_MT_AUDIO_NUM_CHANNELS, s.channels);
        attributes.put_uint32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, s.sample_rate);
        match format {
            bridge::PCM16 | bridge::FLOAT => {
                let bits = if format == bridge::PCM16 { 16 } else { 32 };
                let align = s.channels * bits / 8;
                attributes.put_guid(&MF_MT_SUBTYPE, &subtype(if format == bridge::PCM16 { 1 } else { 3 }));
                attributes.put_uint32(&MF_MT_AUDIO_BITS_PER_SAMPLE, bits);
                attributes.put_uint32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, align);
                attributes.put_uint32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, align * s.sample_rate);
                attributes.put_uint32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1);
            }
            _ => {
                attributes.put_guid(&MF_MT_SUBTYPE, &codec_subtype(u64::from(s.codec)));
                attributes.put_uint32(&MF_MT_COMPRESSED, 1);
                if s.bit_rate != 0 {
                    attributes.put_uint32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, (s.bit_rate / 8) as u32);
                }
            }
        }
    }
    t
}

/// A video output format's subtype and default stride.
type Stride = fn(u32) -> u32;

fn video_subtype(format: u64) -> Option<(Guid, Stride)> {
    Some(match format {
        bridge::NV12 => (subtype(mfcore::fourcc(b"NV12")), |w| w),
        bridge::YUY2 => (subtype(mfcore::fourcc(b"YUY2")), |w| w.div_ceil(2) * 4),
        bridge::RGB32 => (subtype(22), |w| w * 4),
        bridge::ARGB32 => (subtype(21), |w| w * 4),
        bridge::I420 => (subtype(mfcore::fourcc(b"I420")), |w| w),
        _ => return None,
    })
}

fn frame_size(format: u64, w: u32, h: u32) -> u32 {
    match format {
        bridge::NV12 | bridge::I420 => w * h + 2 * (w.div_ceil(2) * h.div_ceil(2)),
        bridge::YUY2 => w.div_ceil(2) * 4 * h,
        _ => w * h * 4,
    }
}

/// The bridge format of a requested output subtype for a stream of `kind`.
fn format_of(kind: u32, sub: &Guid) -> Option<u64> {
    let tag = u32::from_le_bytes([sub[0], sub[1], sub[2], sub[3]]);
    if *sub != subtype(tag) {
        return None;
    }
    if kind as u64 == bridge::VIDEO {
        Some(match tag {
            t if t == mfcore::fourcc(b"NV12") => bridge::NV12,
            t if t == mfcore::fourcc(b"YUY2") => bridge::YUY2,
            22 => bridge::RGB32,
            21 => bridge::ARGB32,
            t if t == mfcore::fourcc(b"I420") || t == mfcore::fourcc(b"IYUV") => bridge::I420,
            _ => return None,
        })
    } else {
        Some(match tag {
            1 => bridge::PCM16,
            3 => bridge::FLOAT,
            _ => return None,
        })
    }
}

extern "system" fn get_native_media_type(
    this: GuestPtr<Reader>,
    index: u32,
    type_index: u32,
    out: GuestPtr<GuestPtr<IMFMediaType>>,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let Some(i) = resolve(this, index) else { return hr::MF_E_INVALIDSTREAMNUMBER };
    if type_index != 0 {
        return hr::MF_E_NO_MORE_TYPES;
    }
    let t = media_type(&stream_at(this, i).read(), 0);
    out.write(t);
    if t.is_null() { hr::E_OUTOFMEMORY } else { hr::S_OK }
}

extern "system" fn get_current_media_type(
    this: GuestPtr<Reader>,
    index: u32,
    out: GuestPtr<GuestPtr<IMFMediaType>>,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let Some(i) = resolve(this, index) else { return hr::MF_E_INVALIDSTREAMNUMBER };
    let current = {
        // The reference is added under the lock: SetCurrentMediaType on
        // another thread releases the type it replaces.
        let state = field!(this, Reader.state).lock();
        let current = locked_field!(state_at(&state, i), StreamState.current).read();
        current.add_ref();
        current
    };
    let t = if !current.is_null() { current } else { media_type(&stream_at(this, i).read(), 0) };
    out.write(t);
    if t.is_null() { hr::E_OUTOFMEMORY } else { hr::S_OK }
}

extern "system" fn set_current_media_type(
    this: GuestPtr<Reader>,
    index: u32,
    _reserved: GuestPtr<u32>,
    media: GuestPtr<IMFMediaType>,
) -> u32 {
    if media.is_null() {
        return hr::E_POINTER;
    }
    let Some(i) = resolve(this, index) else { return hr::MF_E_INVALIDSTREAMNUMBER };
    let s = stream_at(this, i);
    let kind = field!(s, Stream.kind).read();
    let attributes = media.base();
    let Some(sub) = attributes.guid(&MF_MT_SUBTYPE) else { return hr::MF_E_INVALIDMEDIATYPE };
    let format = match format_of(kind, &sub) {
        Some(f) => f,
        None => {
            once(5, &[b"mfreadwrite: SetCurrentMediaType asks for an output the host does not make (D1005); MF_E_INVALIDMEDIATYPE"]);
            return hr::MF_E_INVALIDMEDIATYPE;
        }
    };
    if format == bridge::PCM16 && attributes.uint32(&MF_MT_AUDIO_BITS_PER_SAMPLE).is_some_and(|b| b != 16) {
        return hr::MF_E_INVALIDMEDIATYPE;
    }
    let new = media_type(&s.read(), format);
    if new.is_null() {
        return hr::E_OUTOFMEMORY;
    }
    let state = field!(this, Reader.state).lock();
    let s = state_at(&state, i);
    locked_field!(s, StreamState.current).read().release();
    locked_field!(s, StreamState.current).write(new);
    locked_field!(s, StreamState.format).write(format as u32);
    hr::S_OK
}

extern "system" fn set_current_position(
    this: GuestPtr<Reader>,
    format: GuestPtr<Guid>,
    pv: GuestPtr<PropVariant>,
) -> u32 {
    if pv.is_null() {
        return hr::E_POINTER;
    }
    if !format.is_null() && format.read() != [0u8; 16] {
        return hr::MF_E_UNSUPPORTED_TIME_FORMAT;
    }
    // VT_I8, the time in 100-ns units.
    if field!(pv, PropVariant.vt).read() != 20 {
        return hr::E_INVALIDARG;
    }
    let time = field!(pv, PropVariant.value).read();
    let mut reply = [0u64; bridge::REPLY_SLOTS];
    let state = field!(this, Reader.state).lock();
    let session = field!(this, Reader.session).read();
    let r = drive(this, op::SEEK, &[session, time], (0, 0), &mut reply);
    for i in 0..field!(this, Reader.count).read() as usize {
        locked_field!(state_at(&state, i), StreamState.ended).write(0);
        locked_field!(state_at(&state, i), StreamState.last).write(time as i64);
    }
    drop(state);
    if r == Ok(bridge::DONE) { hr::S_OK } else { hr::E_FAIL }
}

const IID_ID3D11DEVICE: Guid = mfcore::ids::IID_ID3D11DEVICE;
const IID_ID3D11TEXTURE2D: Guid =
    mfcore::guid(0x6f15aaf2, 0xd208, 0x4e89, [0x9a, 0xb4, 0x48, 0x95, 0x35, 0xd3, 0x4f, 0x9c]);

/// The manager's device (referenced), through a device handle held for the
/// call only; NULL when it has none.
fn manager_device(manager: GuestPtr<IMFDXGIDeviceManager>) -> GuestPtr<ID3D11Device> {
    let mut handle: Ptr = 0;
    if manager.open_device_handle(GuestPtr::of(&mut handle)) != hr::S_OK {
        return GuestPtr::null();
    }
    let (mut iid, mut device) = (IID_ID3D11DEVICE, GuestPtr::null());
    let r = manager.get_video_service(handle, GuestPtr::of(&mut iid), GuestPtr::of(&mut device));
    manager.close_device_handle(handle);
    if r == hr::S_OK { device } else { GuestPtr::null() }
}

/// The DXGI format of a video output format; 0 for one with no texture.
fn dxgi_format(format: u64) -> u32 {
    match format {
        bridge::NV12 => 103,
        bridge::YUY2 => 107,
        bridge::RGB32 => 88,
        bridge::ARGB32 => 87,
        _ => 0,
    }
}

/// The row pitch of a tightly packed frame's first plane.
fn pitch(format: u64, w: u32) -> u32 {
    match format {
        bridge::NV12 | bridge::I420 => w,
        bridge::YUY2 => w.div_ceil(2) * 4,
        _ => w * 4,
    }
}

/// A sample whose one buffer is a new shader-readable texture on `device`
/// holding the frame at `data`; NULL on failure.
fn texture_sample(
    device: GuestPtr<ID3D11Device>,
    format: u64,
    w: u32,
    h: u32,
    data: GuestPtr<u8>,
    len: u32,
) -> GuestPtr<IMFSample> {
    let fmt = dxgi_format(format);
    if fmt == 0 {
        once(
            7,
            &[b"mfreadwrite: a D3D reader's output format has no texture format; I420 frames stay in memory (D1006)"],
        );
        return GuestPtr::null();
    }
    let mut desc = Texture2dDesc {
        width: w,
        height: h,
        mip_levels: 1,
        array_size: 1,
        format: fmt,
        sample_count: 1,
        sample_quality: 0,
        usage: 0,      // D3D11_USAGE_DEFAULT
        bind_flags: 8, // D3D11_BIND_SHADER_RESOURCE
        cpu_access_flags: 0,
        misc_flags: 0,
    };
    let mut init = SubresourceData { sys_mem: data, pitch: pitch(format, w), slice_pitch: len };
    let mut texture = GuestPtr::<ID3D11Texture2D>::null();
    let r = device.create_texture_2d(GuestPtr::of(&mut desc), GuestPtr::of(&mut init), GuestPtr::of(&mut texture));
    if r != hr::S_OK || texture.is_null() {
        once(8, &[b"mfreadwrite: CreateTexture2D for a video frame failed (D1006)"]);
        return GuestPtr::null();
    }
    let (mut iid, mut buffer) = (IID_ID3D11TEXTURE2D, GuestPtr::<IMFMediaBuffer>::null());
    let r = k::MFCreateDXGISurfaceBuffer(GuestPtr::of(&mut iid), texture.cast(), 0, 0, GuestPtr::of(&mut buffer));
    texture.release();
    if r != hr::S_OK {
        return GuestPtr::null();
    }
    buffer.set_current_length(len);
    let mut sample = GuestPtr::<IMFSample>::null();
    if k::MFCreateSample(GuestPtr::of(&mut sample)) != hr::S_OK {
        buffer.release();
        return GuestPtr::null();
    }
    sample.add_buffer(buffer);
    buffer.release();
    sample
}

/// What [`read_one`] read: the stream, its flags, the sample's time and the
/// sample, NULL at the stream's end or on an error.
type Read = (u32, u32, i64, GuestPtr<IMFSample>);

/// One sample of `index`.
/// The caller keeps `this` locked, as `state`, so one sample is read at a time.
fn read_one(this: GuestPtr<Reader>, state: &GuestMutexGuard<State>, index: u32) -> Result<Read, u32> {
    let count = field!(this, Reader.count).read() as usize;
    let i = if index == ANY_STREAM {
        // The selected stream that is furthest behind.
        (0..count)
            .filter(|&i| {
                let s = state_at(state, i);
                locked_field!(s, StreamState.selected).read() != 0 && locked_field!(s, StreamState.ended).read() == 0
            })
            .min_by_key(|&i| locked_field!(state_at(state, i), StreamState.last).read())
            .or_else(|| (0..count).find(|&i| locked_field!(state_at(state, i), StreamState.selected).read() != 0))
            .ok_or(hr::MF_E_INVALIDREQUEST)?
    } else {
        resolve(this, index).ok_or(hr::MF_E_INVALIDSTREAMNUMBER)?
    };
    let s = state_at(state, i);
    if locked_field!(s, StreamState.selected).read() == 0 {
        return Err(hr::MF_E_INVALIDREQUEST);
    }
    if locked_field!(s, StreamState.ended).read() != 0 {
        return Ok((i as u32, READERF_ENDOFSTREAM, locked_field!(s, StreamState.last).read(), GuestPtr::null()));
    }
    let format = u64::from(locked_field!(s, StreamState.format).read());
    if format == 0 {
        once(
            6,
            &[b"mfreadwrite: ReadSample on a stream whose output is still compressed; no compressed samples (D1005)"],
        );
        return Ok((i as u32, READERF_ERROR, 0, GuestPtr::null()));
    }
    let st = stream_at(this, i).read();
    let mut cap = if st.kind as u64 == bridge::VIDEO { frame_size(format, st.width, st.height) } else { 1 << 16 };
    let session = field!(this, Reader.session).read();
    let mut reply = [0u64; bridge::REPLY_SLOTS];
    loop {
        let mut buffer = GuestPtr::<IMFMediaBuffer>::null();
        if k::MFCreateMemoryBuffer(cap, GuestPtr::of(&mut buffer)) != hr::S_OK {
            return Err(hr::E_OUTOFMEMORY);
        }
        let mut data = GuestPtr::null();
        buffer.lock(GuestPtr::of(&mut data), GuestPtr::null(), GuestPtr::null());
        buffer.unlock();
        let r = drive(
            this,
            op::READ,
            &[session, i as u64, format, data.addr(), u64::from(cap)],
            (data.addr(), u64::from(cap)),
            &mut reply,
        );
        match r {
            Ok(bridge::SMALL) => {
                buffer.release();
                cap = reply[0] as u32;
            }
            Ok(bridge::DONE) if reply[3] & bridge::END_OF_STREAM != 0 => {
                buffer.release();
                locked_field!(s, StreamState.ended).write(1);
                return Ok((
                    i as u32,
                    READERF_ENDOFSTREAM,
                    locked_field!(s, StreamState.last).read(),
                    GuestPtr::null(),
                ));
            }
            Ok(bridge::DONE) => {
                buffer.set_current_length(reply[0] as u32);
                let device = field!(this, Reader.device).read();
                let mut sample = GuestPtr::null();
                if !device.is_null() && st.kind as u64 == bridge::VIDEO {
                    sample = texture_sample(device, format, st.width, st.height, data, reply[0] as u32);
                }
                if sample.is_null() {
                    if k::MFCreateSample(GuestPtr::of(&mut sample)) != hr::S_OK {
                        buffer.release();
                        return Err(hr::E_OUTOFMEMORY);
                    }
                    sample.add_buffer(buffer);
                }
                buffer.release();
                let (time, duration) = (reply[1] as i64, reply[2] as i64);
                sample.set_sample_time(time);
                sample.set_sample_duration(duration);
                locked_field!(s, StreamState.last).write(time);
                return Ok((i as u32, 0, time, sample));
            }
            _ => {
                buffer.release();
                return Ok((i as u32, READERF_ERROR, 0, GuestPtr::null()));
            }
        }
    }
}

extern "system" fn read_sample(
    this: GuestPtr<Reader>,
    index: u32,
    _flags: u32,
    actual: GuestPtr<u32>,
    stream_flags: GuestPtr<u32>,
    timestamp: GuestPtr<i64>,
    sample: GuestPtr<GuestPtr<IMFSample>>,
) -> u32 {
    if !field!(this, Reader.callback).read().is_null() {
        if !actual.is_null() || !stream_flags.is_null() || !timestamp.is_null() || !sample.is_null() {
            return hr::E_INVALIDARG;
        }
        let state = field!(this, Reader.state).lock();
        let len = locked_field!(state, State.len).read();
        if len == 64 {
            return hr::MF_E_NOTACCEPTING;
        }
        let slot = ((locked_field!(state, State.head).read() + len) % 64) as usize;
        locked_field!(state, State.pending).element(slot).write(index);
        locked_field!(state, State.len).write(len + 1);
        drop(state);
        k::SetEvent(field!(this, Reader.wake).read());
        return hr::S_OK;
    }
    if sample.is_null() {
        return hr::E_POINTER;
    }
    let state = field!(this, Reader.state).lock();
    let r = read_one(this, &state, index);
    drop(state);
    match r {
        Ok((i, f, t, s)) => {
            if !timestamp.is_null() {
                timestamp.write(t);
            }
            if !actual.is_null() {
                actual.write(i);
            }
            if !stream_flags.is_null() {
                stream_flags.write(f);
            }
            sample.write(s);
            hr::S_OK
        }
        Err(e) => {
            sample.write(GuestPtr::null());
            e
        }
    }
}

/// The asynchronous reader's thread: each queued ReadSample, answered
/// through IMFSourceReaderCallback::OnReadSample in order.
extern "system" fn worker(this: GuestPtr<Reader>) -> u32 {
    loop {
        k::WaitForSingleObject(field!(this, Reader.wake).read(), u32::MAX);
        loop {
            if field!(this, Reader.refs).read() == 1 {
                reader_release(this);
                return 0;
            }
            let state = field!(this, Reader.state).lock();
            let len = locked_field!(state, State.len).read();
            if len == 0 {
                break;
            }
            let head = locked_field!(state, State.head).read();
            let index = locked_field!(state, State.pending).element(head as usize).read();
            locked_field!(state, State.head).write((head + 1) % 64);
            locked_field!(state, State.len).write(len - 1);
            let r = read_one(this, &state, index);
            // The program's callback runs without the lock.
            drop(state);
            let (status, (stream, flags, time, sample)) = match r {
                Ok(read) => (hr::S_OK, read),
                Err(e) => (e, (index, READERF_ERROR, 0, GuestPtr::null())),
            };
            field!(this, Reader.callback).read().on_read_sample(status, stream, flags, time, sample);
            sample.release();
        }
    }
}

extern "system" fn flush(this: GuestPtr<Reader>, index: u32) -> u32 {
    let callback = field!(this, Reader.callback).read();
    let state = field!(this, Reader.state).lock();
    locked_field!(state, State.len).write(0);
    drop(state);
    if !callback.is_null() {
        callback.on_flush(index);
    }
    hr::S_OK
}

extern "system" fn get_service_for_stream(
    _this: GuestPtr<Reader>,
    _index: u32,
    _service: GuestPtr<Guid>,
    _iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if !out.is_null() {
        out.write(GuestPtr::null());
    }
    hr::MF_E_UNSUPPORTED_SERVICE
}

extern "system" fn get_presentation_attribute(
    this: GuestPtr<Reader>,
    index: u32,
    key: GuestPtr<Guid>,
    pv: GuestPtr<PropVariant>,
) -> u32 {
    if key.is_null() || pv.is_null() {
        return hr::E_POINTER;
    }
    let k_ = key.read();
    if index == MEDIASOURCE {
        ptr::fill(pv.addr(), PROPVARIANT_SIZE, 0);
        if k_ == MF_PD_DURATION {
            field!(pv, PropVariant.vt).write(21); // VT_UI8
            field!(pv, PropVariant.value).write(field!(this, Reader.duration).read());
            return hr::S_OK;
        }
        if k_ == MF_SOURCE_READER_MEDIASOURCE_CHARACTERISTICS {
            field!(pv, PropVariant.vt).write(19); // VT_UI4
            // MFMEDIASOURCE_CAN_SEEK | MFMEDIASOURCE_CAN_PAUSE.
            field!(pv, PropVariant.value).write(0x2 | 0x4);
            return hr::S_OK;
        }
        return hr::MF_E_ATTRIBUTENOTFOUND;
    }
    if resolve(this, index).is_none() {
        return hr::MF_E_INVALIDSTREAMNUMBER;
    }
    hr::MF_E_ATTRIBUTENOTFOUND
}
