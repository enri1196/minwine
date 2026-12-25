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

use guest_common::log::Once;
use guest_common::ptr::{self, Arg64, GuestFn, GuestPtr, PTR_BYTES, addr_of, call1, call2, call3, call4};
use guest_common::sync::LockedPtr;
use guest_common::{field, locked_field};
use mfcore::bridge::{self, op};
use mfcore::ids::*;
use mfcore::{Guid, hr};
use nt_types::{NtStatus, Ptr, RawCall, Sysno, narrow};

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

// ------------------------------------------------------------ COM helpers

fn method(o: u64, slot: u64) -> u64 {
    ptr::read_ptr(ptr::read_ptr(o) + PTR_BYTES * slot)
}

/// A method called with a 64-bit value after `this` (`SetSampleTime`,
/// `SetCurrentPosition`): one slot on x64, two on x86.
fn call_64(f: u64, o: u64, v: u64) -> u32 {
    GuestFn::<extern "system" fn(Ptr, Arg64) -> u32>::new(f).call((narrow(o), Arg64(v)))
}

fn add_ref(o: u64) {
    if o != 0 {
        call1(method(o, 1), o);
    }
}

fn release(o: u64) {
    if o != 0 {
        call1(method(o, 2), o);
    }
}

fn read_guid(addr: u64) -> Guid {
    let mut g = [0u8; 16];
    g.copy_from_slice(ptr::bytes(addr, 16));
    g
}

/// `IMFAttributes::GetGUID`.
fn get_guid(o: u64, key: &Guid) -> Option<Guid> {
    let (mut k_, mut v) = (*key, [0u8; 16]);
    (call3(method(o, 10), o, addr_of(&mut k_), addr_of(&mut v)) as u32 == hr::S_OK).then_some(v)
}

/// `IMFAttributes::GetUINT32`.
fn get_u32(o: u64, key: &Guid) -> Option<u32> {
    let (mut k_, mut v) = (*key, 0u32);
    (call3(method(o, 7), o, addr_of(&mut k_), addr_of(&mut v)) as u32 == hr::S_OK).then_some(v)
}

/// `IMFAttributes::GetUnknown(key, IID_IUnknown)`: a referenced pointer.
fn get_unknown(o: u64, key: &Guid) -> u64 {
    let (mut k_, mut iid, mut v) = (*key, IID_IUNKNOWN, 0u64);
    if call4(method(o, 17), o, addr_of(&mut k_), addr_of(&mut iid), addr_of(&mut v)) as u32 == hr::S_OK { v } else { 0 }
}

fn set_guid(o: u64, key: &Guid, v: &Guid) {
    let (mut k_, mut v) = (*key, *v);
    call3(method(o, 24), o, addr_of(&mut k_), addr_of(&mut v));
}

fn set_u32(o: u64, key: &Guid, v: u32) {
    let mut k_ = *key;
    call3(method(o, 21), o, addr_of(&mut k_), u64::from(v));
}

fn set_u64(o: u64, key: &Guid, v: u64) {
    let mut k_ = *key;
    type SetUint64 = extern "system" fn(Ptr, Ptr, Arg64) -> u32;
    GuestFn::<SetUint64>::new(method(o, 22)).call((narrow(o), narrow(addr_of(&mut k_)), Arg64(v)));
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
    /// The current media type (ours, referenced), 0 before one is set.
    pub current: u64,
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
    pub byte_stream: u64,
    pub session: u64,
    pub duration: u64,
    /// IMFSourceReaderCallback, 0 for a synchronous reader.
    pub callback: u64,
    /// The ID3D11Device of MF_SOURCE_READER_D3D_MANAGER (referenced): video
    /// samples are then textures on it (D1006); 0 for system memory.
    pub device: u64,
    /// The asynchronous worker's wake event.
    pub wake: u64,
    pub streams: [Stream; MAX_STREAMS],
    pub state: GuestMutex<State>,
}

/// The program can see the block's size (D688 rule 3).
const _: () = assert!(size_of::<Reader>() == 944);

fn at(o: u64) -> GuestPtr<Reader> {
    GuestPtr::new(o)
}

fn stream_at(o: u64, i: usize) -> GuestPtr<Stream> {
    GuestPtr::<Stream>::new(field!(at(o), Reader.streams).addr()).add(i)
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

/// Reader `o`'s state, locked until the guard drops.
fn lock(o: u64) -> GuestMutexGuard<State> {
    field!(at(o), Reader.state).lock()
}

/// Stream `i` of a locked state.
fn state_at(state: &GuestMutexGuard<State>, i: usize) -> LockedPtr<'_, StreamState> {
    locked_field!(state, State.streams).element(i)
}

/// Run a bridge operation to its end, answering each NEED from the byte
/// stream. `read` is the READ's buffer and capacity, when it is one.
fn drive(
    o: u64,
    operation: u64,
    args: &[u64],
    read: (u64, u64),
    reply: &mut [u64; bridge::REPLY_SLOTS],
) -> Result<u64, NtStatus> {
    let session = field!(at(o), Reader.session).read();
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
        let bs = field!(at(o), Reader.byte_stream).read();
        let mut got = 0u32;
        let ok = call_64(method(bs, 7), bs, offset) == hr::S_OK
            && call4(method(bs, 9), bs, c.addr(), len, addr_of(&mut got)) as u32 == hr::S_OK;
        let got = if ok { u64::from(got) } else { 0 };
        r = bridge_call(op::FEED, &[session, c.addr(), got, read.0, read.1], reply)?;
    }
    Ok(r)
}

/// `HRESULT MFCreateSourceReaderFromByteStream(IMFByteStream *pByteStream,
/// IMFAttributes *pAttributes, IMFSourceReader **ppSourceReader)`.
#[unsafe(no_mangle)]
pub extern "system" fn MFCreateSourceReaderFromByteStream(
    stream: nt_types::Ptr,
    attributes: nt_types::Ptr,
    out: nt_types::Ptr,
) -> u32 {
    let (stream, attributes, out) = (nt_types::wide(stream), nt_types::wide(attributes), nt_types::wide(out));
    if stream == 0 || out == 0 {
        return hr::E_POINTER;
    }
    ptr::write_ptr(out, 0);
    let mut len = 0u64;
    if call2(method(stream, 4), stream, addr_of(&mut len)) as u32 != hr::S_OK {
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
    let o = o.into_raw();
    ptr::write_ptr(o, VTBL.load(Ordering::Acquire));
    field!(at(o), Reader.refs).write(1);
    field!(at(o), Reader.session).write(session);
    field!(at(o), Reader.byte_stream).write(stream);
    add_ref(stream);
    field!(at(o), Reader.state).init();
    let probed = drive(o, op::PROBE, &[session], (0, 0), &mut reply);
    if probed != Ok(bridge::DONE) {
        once(
            3,
            &[b"mfreadwrite: the host cannot read this stream's container (D1005); MF_E_UNSUPPORTED_BYTESTREAM_TYPE"],
        );
        reader_release(narrow(o));
        return hr::MF_E_UNSUPPORTED_BYTESTREAM_TYPE;
    }
    let count = (reply[0] as usize).min(MAX_STREAMS);
    field!(at(o), Reader.duration).write(reply[1]);
    field!(at(o), Reader.count).write(count as u32);
    let (mut video, mut audio) = (false, false);
    for i in 0..count {
        if drive(o, op::INFO, &[session, i as u64], (0, 0), &mut reply) != Ok(bridge::DONE) {
            continue;
        }
        let kind = reply[0] as u32;
        // The first video and the first audio stream are selected.
        let first = match kind as u64 {
            bridge::VIDEO => !core::mem::replace(&mut video, true),
            bridge::AUDIO => !core::mem::replace(&mut audio, true),
            _ => false,
        };
        stream_at(o, i).write(Stream {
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
        locked_field!(state_at(&lock(o), i), StreamState.selected).write(u32::from(first));
    }
    if attributes != 0 {
        let cb = get_unknown(attributes, &MF_SOURCE_READER_ASYNC_CALLBACK);
        if cb != 0 {
            field!(at(o), Reader.callback).write(cb);
            let ev = k::CreateEventW(0, 0, 0, 0);
            field!(at(o), Reader.wake).write(ev);
            reader_add_ref(narrow(o));
            let t = k::CreateThread(0, 0, guest_common::fn_addr!(worker), o, 0, 0);
            if t != 0 {
                k::CloseHandle(t);
            }
        }
        let d3d = get_unknown(attributes, &MF_SOURCE_READER_D3D_MANAGER);
        if d3d != 0 {
            let device = manager_device(d3d);
            if device == 0 {
                once(4, &[b"mfreadwrite: MF_SOURCE_READER_D3D_MANAGER has no device; samples stay in system memory (D1006)"]);
            }
            field!(at(o), Reader.device).write(device);
            release(d3d);
        }
    }
    ptr::write_ptr(out, o);
    hr::S_OK
}

extern "system" fn query_interface(this: nt_types::Ptr, iid: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, iid, out) = (nt_types::wide(this), nt_types::wide(iid), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    let want = read_guid(iid);
    if want == IID_IUNKNOWN || want == IID_IMFSOURCEREADER {
        reader_add_ref(narrow(this));
        ptr::write_ptr(out, this);
        hr::S_OK
    } else {
        ptr::write_ptr(out, 0);
        hr::E_NOINTERFACE
    }
}

extern "system" fn reader_add_ref(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    ptr::fetch_add_u32(field!(at(this), Reader.refs).addr(), 1).wrapping_add(1)
}

extern "system" fn reader_release(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    let n = ptr::fetch_add_u32(field!(at(this), Reader.refs).addr(), u32::MAX).wrapping_sub(1);
    if n == 1 && field!(at(this), Reader.wake).read() != 0 {
        // Only the worker's reference is left: it ends.
        k::SetEvent(field!(at(this), Reader.wake).read());
    }
    if n == 0 {
        let mut reply = [0u64; bridge::REPLY_SLOTS];
        let _ = bridge_call(op::CLOSE, &[field!(at(this), Reader.session).read()], &mut reply);
        let state = lock(this);
        for i in 0..MAX_STREAMS {
            release(locked_field!(state_at(&state, i), StreamState.current).read());
        }
        drop(state);
        release(field!(at(this), Reader.byte_stream).read());
        release(field!(at(this), Reader.callback).read());
        release(field!(at(this), Reader.device).read());
        let ev = field!(at(this), Reader.wake).read();
        if ev != 0 {
            k::CloseHandle(ev);
        }
        field!(at(this), Reader.state).delete();
        drop(HeapBlock::from_raw(this));
    }
    n
}

/// The stream `index` names, resolving FIRST_VIDEO and FIRST_AUDIO.
fn resolve(this: u64, index: u32) -> Option<usize> {
    let count = field!(at(this), Reader.count).read() as usize;
    let want = match index {
        FIRST_VIDEO => bridge::VIDEO as u32,
        FIRST_AUDIO => bridge::AUDIO as u32,
        i if (i as usize) < count => return Some(i as usize),
        _ => return None,
    };
    (0..count).find(|&i| field!(stream_at(this, i), Stream.kind).read() == want)
}

extern "system" fn get_stream_selection(this: nt_types::Ptr, index: u32, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    let Some(i) = resolve(this, index) else { return hr::MF_E_INVALIDSTREAMNUMBER };
    let selected = locked_field!(state_at(&lock(this), i), StreamState.selected).read();
    ptr::write_u32(out, selected);
    hr::S_OK
}

extern "system" fn set_stream_selection(this: nt_types::Ptr, index: u32, selected: u32) -> u32 {
    let this = nt_types::wide(this);
    let sel = u32::from(selected != 0);
    if index == ANY_STREAM {
        let state = lock(this);
        for i in 0..field!(at(this), Reader.count).read() as usize {
            locked_field!(state_at(&state, i), StreamState.selected).write(sel);
        }
        return hr::S_OK;
    }
    let Some(i) = resolve(this, index) else { return hr::MF_E_INVALIDSTREAMNUMBER };
    locked_field!(state_at(&lock(this), i), StreamState.selected).write(sel);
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
/// else the uncompressed output `format`.
fn media_type(s: &Stream, format: u64) -> u64 {
    let mut t = 0u64;
    if k::MFCreateMediaType(addr_of(&mut t)) != hr::S_OK {
        return 0;
    }
    if s.kind as u64 == bridge::VIDEO {
        set_guid(t, &MF_MT_MAJOR_TYPE, &MFMEDIATYPE_VIDEO);
        set_u64(t, &MF_MT_FRAME_SIZE, pair(s.width, s.height));
        if s.rate_num != 0 {
            set_u64(t, &MF_MT_FRAME_RATE, pair(s.rate_num, s.rate_den));
        }
        set_u64(t, &MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1));
        set_u32(t, &MF_MT_INTERLACE_MODE, 2);
        match video_subtype(format) {
            None => {
                set_guid(t, &MF_MT_SUBTYPE, &codec_subtype(u64::from(s.codec)));
                set_u32(t, &MF_MT_COMPRESSED, 1);
                if s.bit_rate != 0 {
                    set_u32(t, &MF_MT_AVG_BITRATE, s.bit_rate as u32);
                }
            }
            Some((sub, stride)) => {
                set_guid(t, &MF_MT_SUBTYPE, &sub);
                set_u32(t, &MF_MT_DEFAULT_STRIDE, stride(s.width));
                set_u32(t, &MF_MT_SAMPLE_SIZE, frame_size(format, s.width, s.height));
                set_u32(t, &MF_MT_FIXED_SIZE_SAMPLES, 1);
                set_u32(t, &MF_MT_ALL_SAMPLES_INDEPENDENT, 1);
            }
        }
    } else {
        set_guid(t, &MF_MT_MAJOR_TYPE, &MFMEDIATYPE_AUDIO);
        set_u32(t, &MF_MT_AUDIO_NUM_CHANNELS, s.channels);
        set_u32(t, &MF_MT_AUDIO_SAMPLES_PER_SECOND, s.sample_rate);
        match format {
            bridge::PCM16 | bridge::FLOAT => {
                let bits = if format == bridge::PCM16 { 16 } else { 32 };
                let align = s.channels * bits / 8;
                set_guid(t, &MF_MT_SUBTYPE, &subtype(if format == bridge::PCM16 { 1 } else { 3 }));
                set_u32(t, &MF_MT_AUDIO_BITS_PER_SAMPLE, bits);
                set_u32(t, &MF_MT_AUDIO_BLOCK_ALIGNMENT, align);
                set_u32(t, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, align * s.sample_rate);
                set_u32(t, &MF_MT_ALL_SAMPLES_INDEPENDENT, 1);
            }
            _ => {
                set_guid(t, &MF_MT_SUBTYPE, &codec_subtype(u64::from(s.codec)));
                set_u32(t, &MF_MT_COMPRESSED, 1);
                if s.bit_rate != 0 {
                    set_u32(t, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, (s.bit_rate / 8) as u32);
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

extern "system" fn get_native_media_type(this: nt_types::Ptr, index: u32, type_index: u32, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    let Some(i) = resolve(this, index) else { return hr::MF_E_INVALIDSTREAMNUMBER };
    if type_index != 0 {
        return hr::MF_E_NO_MORE_TYPES;
    }
    let t = media_type(&stream_at(this, i).read(), 0);
    ptr::write_ptr(out, t);
    if t == 0 { hr::E_OUTOFMEMORY } else { hr::S_OK }
}

extern "system" fn get_current_media_type(this: nt_types::Ptr, index: u32, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    let Some(i) = resolve(this, index) else { return hr::MF_E_INVALIDSTREAMNUMBER };
    let current = {
        // The reference is added under the lock: SetCurrentMediaType on
        // another thread releases the type it replaces.
        let state = lock(this);
        let current = locked_field!(state_at(&state, i), StreamState.current).read();
        add_ref(current);
        current
    };
    let t = if current != 0 { current } else { media_type(&stream_at(this, i).read(), 0) };
    ptr::write_ptr(out, t);
    if t == 0 { hr::E_OUTOFMEMORY } else { hr::S_OK }
}

extern "system" fn set_current_media_type(
    this: nt_types::Ptr,
    index: u32,
    _reserved: nt_types::Ptr,
    t: nt_types::Ptr,
) -> u32 {
    let (this, t) = (nt_types::wide(this), nt_types::wide(t));
    if t == 0 {
        return hr::E_POINTER;
    }
    let Some(i) = resolve(this, index) else { return hr::MF_E_INVALIDSTREAMNUMBER };
    let s = stream_at(this, i);
    let kind = field!(s, Stream.kind).read();
    let Some(sub) = get_guid(t, &MF_MT_SUBTYPE) else { return hr::MF_E_INVALIDMEDIATYPE };
    let format = match format_of(kind, &sub) {
        Some(f) => f,
        None => {
            once(5, &[b"mfreadwrite: SetCurrentMediaType asks for an output the host does not make (D1005); MF_E_INVALIDMEDIATYPE"]);
            return hr::MF_E_INVALIDMEDIATYPE;
        }
    };
    if format == bridge::PCM16 && get_u32(t, &MF_MT_AUDIO_BITS_PER_SAMPLE).is_some_and(|b| b != 16) {
        return hr::MF_E_INVALIDMEDIATYPE;
    }
    let new = media_type(&s.read(), format);
    if new == 0 {
        return hr::E_OUTOFMEMORY;
    }
    let state = lock(this);
    let s = state_at(&state, i);
    release(locked_field!(s, StreamState.current).read());
    locked_field!(s, StreamState.current).write(new);
    locked_field!(s, StreamState.format).write(format as u32);
    hr::S_OK
}

extern "system" fn set_current_position(this: nt_types::Ptr, format: nt_types::Ptr, pv: nt_types::Ptr) -> u32 {
    let (this, format, pv) = (nt_types::wide(this), nt_types::wide(format), nt_types::wide(pv));
    if pv == 0 {
        return hr::E_POINTER;
    }
    if format != 0 && read_guid(format) != [0u8; 16] {
        return hr::MF_E_UNSUPPORTED_TIME_FORMAT;
    }
    // VT_I8, the time in 100-ns units.
    if ptr::read_u16(pv) != 20 {
        return hr::E_INVALIDARG;
    }
    let time = field!(GuestPtr::<PropVariant>::new(pv), PropVariant.value).read();
    let mut reply = [0u64; bridge::REPLY_SLOTS];
    let state = lock(this);
    let session = field!(at(this), Reader.session).read();
    let r = drive(this, op::SEEK, &[session, time], (0, 0), &mut reply);
    for i in 0..field!(at(this), Reader.count).read() as usize {
        locked_field!(state_at(&state, i), StreamState.ended).write(0);
        locked_field!(state_at(&state, i), StreamState.last).write(time as i64);
    }
    drop(state);
    if r == Ok(bridge::DONE) { hr::S_OK } else { hr::E_FAIL }
}

const IID_ID3D11DEVICE: Guid = mfcore::ids::IID_ID3D11DEVICE;
const IID_ID3D11TEXTURE2D: Guid =
    mfcore::guid(0x6f15aaf2, 0xd208, 0x4e89, [0x9a, 0xb4, 0x48, 0x95, 0x35, 0xd3, 0x4f, 0x9c]);

/// The manager's ID3D11Device (referenced), through a device handle held
/// for the call only; 0 when it has none.
fn manager_device(m: u64) -> u64 {
    let mut h = 0u64;
    // IMFDXGIDeviceManager::OpenDeviceHandle, GetVideoService, CloseDeviceHandle.
    if call2(method(m, 6), m, addr_of(&mut h)) as u32 != hr::S_OK {
        return 0;
    }
    let (mut iid, mut d) = (IID_ID3D11DEVICE, 0u64);
    let r = call4(method(m, 4), m, h, addr_of(&mut iid), addr_of(&mut d)) as u32;
    call2(method(m, 3), m, h);
    if r == hr::S_OK { d } else { 0 }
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

/// `D3D11_SUBRESOURCE_DATA`.
#[repr(C)]
struct SubresourceData {
    sys_mem: Ptr,
    pitch: u32,
    slice_pitch: u32,
}

/// A sample whose one buffer is a new shader-readable texture on `device`
/// holding the frame at `data`; 0 on failure.
fn texture_sample(device: u64, format: u64, w: u32, h: u32, data: u64, len: u32) -> u64 {
    let fmt = dxgi_format(format);
    if fmt == 0 {
        once(
            7,
            &[b"mfreadwrite: a D3D reader's output format has no texture format; I420 frames stay in memory (D1006)"],
        );
        return 0;
    }
    // D3D11_TEXTURE2D_DESC: Width, Height, MipLevels, ArraySize, Format,
    // SampleDesc {1, 0}, Usage DEFAULT, BindFlags SHADER_RESOURCE, 0, 0.
    let mut desc: [u32; 11] = [w, h, 1, 1, fmt, 1, 0, 0, 8, 0, 0];
    let mut init = SubresourceData { sys_mem: narrow(data), pitch: pitch(format, w), slice_pitch: len };
    let mut tex = 0u64;
    let r = call4(method(device, 5), device, addr_of(&mut desc), addr_of(&mut init), addr_of(&mut tex)) as u32;
    if r != hr::S_OK || tex == 0 {
        once(8, &[b"mfreadwrite: CreateTexture2D for a video frame failed (D1006)"]);
        return 0;
    }
    let (mut iid, mut buffer) = (IID_ID3D11TEXTURE2D, 0u64);
    let r = k::MFCreateDXGISurfaceBuffer(addr_of(&mut iid), tex, 0, 0, addr_of(&mut buffer));
    release(tex);
    if r != hr::S_OK {
        return 0;
    }
    call2(method(buffer, 6), buffer, u64::from(len));
    let mut sample = 0u64;
    if k::MFCreateSample(addr_of(&mut sample)) != hr::S_OK {
        release(buffer);
        return 0;
    }
    call2(method(sample, 42), sample, buffer);
    release(buffer);
    sample
}

/// One sample of `index`: (the stream read, its flags, its time, the sample).
/// The caller keeps `this` locked, as `state`, so one sample is read at a time.
fn read_one(this: u64, state: &GuestMutexGuard<State>, index: u32) -> Result<(u32, u32, i64, u64), u32> {
    let count = field!(at(this), Reader.count).read() as usize;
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
        return Ok((i as u32, READERF_ENDOFSTREAM, locked_field!(s, StreamState.last).read(), 0));
    }
    let format = u64::from(locked_field!(s, StreamState.format).read());
    if format == 0 {
        once(
            6,
            &[b"mfreadwrite: ReadSample on a stream whose output is still compressed; no compressed samples (D1005)"],
        );
        return Ok((i as u32, READERF_ERROR, 0, 0));
    }
    let st = stream_at(this, i).read();
    let mut cap = if st.kind as u64 == bridge::VIDEO { frame_size(format, st.width, st.height) } else { 1 << 16 };
    let session = field!(at(this), Reader.session).read();
    let mut reply = [0u64; bridge::REPLY_SLOTS];
    loop {
        let mut buffer = 0u64;
        if k::MFCreateMemoryBuffer(cap, addr_of(&mut buffer)) != hr::S_OK {
            return Err(hr::E_OUTOFMEMORY);
        }
        let mut data = 0u64;
        call4(method(buffer, 3), buffer, addr_of(&mut data), 0, 0);
        call1(method(buffer, 4), buffer);
        let r = drive(
            this,
            op::READ,
            &[session, i as u64, format, data, u64::from(cap)],
            (data, u64::from(cap)),
            &mut reply,
        );
        match r {
            Ok(bridge::SMALL) => {
                release(buffer);
                cap = reply[0] as u32;
            }
            Ok(bridge::DONE) if reply[3] & bridge::END_OF_STREAM != 0 => {
                release(buffer);
                locked_field!(s, StreamState.ended).write(1);
                return Ok((i as u32, READERF_ENDOFSTREAM, locked_field!(s, StreamState.last).read(), 0));
            }
            Ok(bridge::DONE) => {
                call2(method(buffer, 6), buffer, reply[0]);
                let device = field!(at(this), Reader.device).read();
                let mut sample = 0u64;
                if device != 0 && st.kind as u64 == bridge::VIDEO {
                    sample = texture_sample(device, format, st.width, st.height, data, reply[0] as u32);
                }
                if sample == 0 {
                    if k::MFCreateSample(addr_of(&mut sample)) != hr::S_OK {
                        release(buffer);
                        return Err(hr::E_OUTOFMEMORY);
                    }
                    call2(method(sample, 42), sample, buffer);
                }
                release(buffer);
                let (time, duration) = (reply[1] as i64, reply[2] as i64);
                call_64(method(sample, 36), sample, time as u64);
                call_64(method(sample, 38), sample, duration as u64);
                locked_field!(s, StreamState.last).write(time);
                return Ok((i as u32, 0, time, sample));
            }
            _ => {
                release(buffer);
                return Ok((i as u32, READERF_ERROR, 0, 0));
            }
        }
    }
}

extern "system" fn read_sample(
    this: nt_types::Ptr,
    index: u32,
    _flags: u32,
    actual: nt_types::Ptr,
    stream_flags: nt_types::Ptr,
    timestamp: nt_types::Ptr,
    sample: nt_types::Ptr,
) -> u32 {
    let (this, actual, stream_flags, timestamp, sample) = (
        nt_types::wide(this),
        nt_types::wide(actual),
        nt_types::wide(stream_flags),
        nt_types::wide(timestamp),
        nt_types::wide(sample),
    );
    let cb = field!(at(this), Reader.callback).read();
    if cb != 0 {
        if actual != 0 || stream_flags != 0 || timestamp != 0 || sample != 0 {
            return hr::E_INVALIDARG;
        }
        let state = lock(this);
        let len = locked_field!(state, State.len).read();
        if len == 64 {
            return hr::MF_E_NOTACCEPTING;
        }
        let slot = ((locked_field!(state, State.head).read() + len) % 64) as usize;
        locked_field!(state, State.pending).element(slot).write(index);
        locked_field!(state, State.len).write(len + 1);
        drop(state);
        k::SetEvent(field!(at(this), Reader.wake).read());
        return hr::S_OK;
    }
    if sample == 0 {
        return hr::E_POINTER;
    }
    let r = read_one(this, &lock(this), index);
    match r {
        Ok((i, f, t, s)) => {
            if timestamp != 0 {
                ptr::write_u64(timestamp, t as u64);
            }
            if actual != 0 {
                ptr::write_u32(actual, i);
            }
            if stream_flags != 0 {
                ptr::write_u32(stream_flags, f);
            }
            ptr::write_ptr(sample, s);
            hr::S_OK
        }
        Err(e) => {
            ptr::write_ptr(sample, 0);
            e
        }
    }
}

/// The asynchronous reader's thread: each queued ReadSample, answered
/// through IMFSourceReaderCallback::OnReadSample in order.
extern "system" fn worker(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    loop {
        k::WaitForSingleObject(field!(at(this), Reader.wake).read(), u32::MAX);
        loop {
            if field!(at(this), Reader.refs).read() == 1 {
                reader_release(narrow(this));
                return 0;
            }
            let state = lock(this);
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
            let cb = field!(at(this), Reader.callback).read();
            let (status, i, f, t, s) = match r {
                Ok((i, f, t, s)) => (hr::S_OK, i, f, t, s),
                Err(e) => (e, index, READERF_ERROR, 0, 0),
            };
            type OnReadSample = extern "system" fn(Ptr, u32, u32, u32, Arg64, Ptr) -> u32;
            GuestFn::<OnReadSample>::new(method(cb, 3)).call((narrow(cb), status, i, f, Arg64(t as u64), narrow(s)));
            release(s);
        }
    }
}

extern "system" fn flush(this: nt_types::Ptr, index: u32) -> u32 {
    let this = nt_types::wide(this);
    let cb = field!(at(this), Reader.callback).read();
    locked_field!(lock(this), State.len).write(0);
    if cb != 0 {
        call2(method(cb, 4), cb, u64::from(index));
    }
    hr::S_OK
}

extern "system" fn get_service_for_stream(
    _this: nt_types::Ptr,
    _index: u32,
    _service: nt_types::Ptr,
    _iid: nt_types::Ptr,
    out: nt_types::Ptr,
) -> u32 {
    let out = nt_types::wide(out);
    if out != 0 {
        ptr::write_ptr(out, 0);
    }
    hr::MF_E_UNSUPPORTED_SERVICE
}

extern "system" fn get_presentation_attribute(
    this: nt_types::Ptr,
    index: u32,
    key: nt_types::Ptr,
    pv: nt_types::Ptr,
) -> u32 {
    let (this, key, pv) = (nt_types::wide(this), nt_types::wide(key), nt_types::wide(pv));
    if key == 0 || pv == 0 {
        return hr::E_POINTER;
    }
    let k_ = read_guid(key);
    if index == MEDIASOURCE {
        ptr::fill(pv, PROPVARIANT_SIZE, 0);
        if k_ == MF_PD_DURATION {
            ptr::write_u16(pv, 21); // VT_UI8
            field!(GuestPtr::<PropVariant>::new(pv), PropVariant.value).write(field!(at(this), Reader.duration).read());
            return hr::S_OK;
        }
        if k_ == MF_SOURCE_READER_MEDIASOURCE_CHARACTERISTICS {
            ptr::write_u16(pv, 19); // VT_UI4
            // MFMEDIASOURCE_CAN_SEEK | MFMEDIASOURCE_CAN_PAUSE.
            field!(GuestPtr::<PropVariant>::new(pv), PropVariant.value).write(0x2 | 0x4);
            return hr::S_OK;
        }
        return hr::MF_E_ATTRIBUTENOTFOUND;
    }
    if resolve(this, index).is_none() {
        return hr::MF_E_INVALIDSTREAMNUMBER;
    }
    hr::MF_E_ATTRIBUTENOTFOUND
}
