//! The audio client's services (D485, D486, D488): IAudioRenderClient,
//! IAudioCaptureClient, IAudioClock with IAudioClock2, and
//! IAudioStreamVolume. Each holds one reference on its client, released
//! with its own last reference (D486 item 2); the work is the client's
//! (`client`), under the client's lock. The render and capture clients are
//! one object per client while alive (D517, `client::get_service`); the
//! others are new objects.
//!
//! Layout (heap): the vtable at 0, a second vtable at 8 (the clock's
//! IAudioClock2), the reference count at 16, what it is at 20, the client
//! at 24.

use core::sync::atomic::{AtomicU64, Ordering};

use wasapi::client::Service;
use wasapi::guid::{
    IID_IAUDIOCAPTURECLIENT, IID_IAUDIOCLOCK, IID_IAUDIOCLOCK2, IID_IAUDIORENDERCLIENT, IID_IAUDIOSTREAMVOLUME,
    IID_IUNKNOWN,
};
use wasapi::hr;

use crate::base::{self, read_guid};
use crate::imports::HeapBlock;
use crate::ptr::{self, read_u32, read_u64, write_u32, write_u64};
use crate::{client, f};

const SECOND: u64 = 8;
const REFS: u64 = 16;
const KIND: u64 = 20;
const CLIENT: u64 = 24;
const SIZE: u64 = 32;

const RENDER: u32 = 1;
const CLOCK: u32 = 2;
const VOLUME: u32 = 3;
const CAPTURE: u32 = 4;

static VT_RENDER: AtomicU64 = AtomicU64::new(0);
static VT_CLOCK: AtomicU64 = AtomicU64::new(0);
static VT_CLOCK2: AtomicU64 = AtomicU64::new(0);
static VT_VOLUME: AtomicU64 = AtomicU64::new(0);
static VT_CAPTURE: AtomicU64 = AtomicU64::new(0);

/// A new service object of client `c` into `out`, holding a reference on
/// it.
pub fn create(what: Service, c: u64, out: u64) -> u32 {
    let (kind, vt) = match what {
        Service::Render => (RENDER, &VT_RENDER),
        Service::Clock => (CLOCK, &VT_CLOCK),
        Service::StreamVolume => (VOLUME, &VT_VOLUME),
        Service::Capture => (CAPTURE, &VT_CAPTURE),
        // The session's objects are `sessobj`'s.
        Service::SimpleVolume | Service::ChannelVolume | Service::SessionControl => return hr::E_NOINTERFACE,
    };
    let Some(object) = HeapBlock::new_zeroed(SIZE) else {
        return hr::E_OUTOFMEMORY;
    };
    let o = object.addr();
    write_u64(o, vt.load(Ordering::Acquire));
    write_u64(o + SECOND, VT_CLOCK2.load(Ordering::Acquire));
    write_u32(o + REFS, 1);
    write_u32(o + KIND, kind);
    client::add_ref(c);
    write_u64(o + CLIENT, c);
    write_u64(out, base::counted(object));
    hr::S_OK
}

/// One more reference on `o`, unless its last one went (count 0): never
/// revives a service on its way out.
pub fn try_add_ref(o: u64) -> bool {
    loop {
        let n = ptr::load_u32(o + REFS);
        if n == 0 {
            return false;
        }
        if ptr::cas_u32(o + REFS, n, n + 1) {
            return true;
        }
    }
}

/// The object an interface pointer belongs to (the clock's second
/// interface is 8 bytes in).
fn object(this: u64) -> u64 {
    if read_u64(this) == VT_CLOCK2.load(Ordering::Acquire) { this - SECOND } else { this }
}

fn client_of(this: u64) -> u64 {
    read_u64(object(this) + CLIENT)
}

extern "system" fn query_interface(this: u64, iid: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    if iid == 0 {
        write_u64(out, 0);
        return hr::E_POINTER;
    }
    let o = object(this);
    let g = read_guid(iid);
    let p = match (read_u32(o + KIND), g) {
        (_, x) if x == IID_IUNKNOWN => o,
        (RENDER, x) if x == IID_IAUDIORENDERCLIENT => o,
        (CLOCK, x) if x == IID_IAUDIOCLOCK => o,
        (CLOCK, x) if x == IID_IAUDIOCLOCK2 => o + SECOND,
        (VOLUME, x) if x == IID_IAUDIOSTREAMVOLUME => o,
        (CAPTURE, x) if x == IID_IAUDIOCAPTURECLIENT => o,
        _ => {
            write_u64(out, 0);
            return hr::E_NOINTERFACE;
        }
    };
    ptr::fetch_add_u32(o + REFS, 1);
    write_u64(out, p);
    hr::S_OK
}

extern "system" fn add_ref(this: u64) -> u32 {
    ptr::fetch_add_u32(object(this) + REFS, 1).wrapping_add(1)
}

extern "system" fn release(this: u64) -> u32 {
    let o = object(this);
    let n = ptr::fetch_add_u32(o + REFS, u32::MAX).wrapping_sub(1);
    if n == 0 {
        let c = read_u64(o + CLIENT);
        if matches!(read_u32(o + KIND), RENDER | CAPTURE | CLOCK) {
            client::kept_service_gone(c, o);
        }
        base::free_object(o);
        client::release(c);
    }
    n
}

// ------------------------------------------------------------ IAudioRenderClient (D485)

/// `HRESULT GetBuffer(UINT32, BYTE **)`.
extern "system" fn get_buffer(this: u64, frames: u32, out: u64) -> u32 {
    client::get_buffer(client_of(this), frames, out)
}

/// `HRESULT ReleaseBuffer(UINT32, DWORD)`.
extern "system" fn release_buffer(this: u64, frames: u32, flags: u32) -> u32 {
    client::release_buffer(client_of(this), frames, flags)
}

// ------------------------------------------------------------ IAudioCaptureClient (D488)

/// `HRESULT GetBuffer(BYTE **, UINT32 *, DWORD *, UINT64 *, UINT64 *)`.
extern "system" fn capture_get_buffer(this: u64, data: u64, frames: u64, flags: u64, position: u64, qpc: u64) -> u32 {
    client::capture_get_buffer(client_of(this), data, frames, flags, position, qpc)
}

/// `HRESULT ReleaseBuffer(UINT32)`.
extern "system" fn capture_release_buffer(this: u64, frames: u32) -> u32 {
    client::capture_release_buffer(client_of(this), frames)
}

/// `HRESULT GetNextPacketSize(UINT32 *)`.
extern "system" fn get_next_packet_size(this: u64, out: u64) -> u32 {
    client::next_packet_size(client_of(this), out)
}

// ------------------------------------------------------------ IAudioClock, IAudioClock2 (D486 item 3)

extern "system" fn get_frequency(this: u64, out: u64) -> u32 {
    client::clock_frequency(client_of(this), out)
}

extern "system" fn get_position(this: u64, out: u64, qpc: u64) -> u32 {
    client::clock_position(client_of(this), out, qpc)
}

/// "reserved for future use"; Windows writes 1,
/// `AUDIOCLOCK_CHARACTERISTIC_FIXED_FREQ` (D517: native run r4
/// `clock-characteristics 1`), and the frequency is fixed here too.
extern "system" fn get_characteristics(_this: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    write_u32(out, 1);
    hr::S_OK
}

extern "system" fn get_device_position(this: u64, out: u64, qpc: u64) -> u32 {
    client::device_position(client_of(this), out, qpc)
}

// ------------------------------------------------------------ IAudioStreamVolume (D486 item 4)

extern "system" fn get_channel_count(this: u64, out: u64) -> u32 {
    client::channel_count(client_of(this), out)
}

extern "system" fn set_channel_volume(this: u64, i: u32, level: f32) -> u32 {
    client::set_channel_volume(client_of(this), i, level)
}

extern "system" fn get_channel_volume(this: u64, i: u32, out: u64) -> u32 {
    client::channel_volume(client_of(this), i, out)
}

extern "system" fn set_all_volumes(this: u64, count: u32, levels: u64) -> u32 {
    client::set_all_volumes(client_of(this), count, levels)
}

extern "system" fn get_all_volumes(this: u64, count: u32, out: u64) -> u32 {
    client::all_volumes(client_of(this), count, out)
}

pub fn init() -> bool {
    let unknown = [f!(query_interface), f!(add_ref), f!(release)];
    let table = |rest: &[u64]| {
        let mut fns = [0u64; 8];
        fns[..3].copy_from_slice(&unknown);
        fns[3..3 + rest.len()].copy_from_slice(rest);
        base::vtable(&fns[..3 + rest.len()])
    };
    let r = table(&[f!(get_buffer), f!(release_buffer)]);
    let c = table(&[f!(get_frequency), f!(get_position), f!(get_characteristics)]);
    let c2 = table(&[f!(get_device_position)]);
    let v = table(&[
        f!(get_channel_count),
        f!(set_channel_volume),
        f!(get_channel_volume),
        f!(set_all_volumes),
        f!(get_all_volumes),
    ]);
    VT_RENDER.store(r, Ordering::Release);
    VT_CLOCK.store(c, Ordering::Release);
    VT_CLOCK2.store(c2, Ordering::Release);
    let k = table(&[f!(capture_get_buffer), f!(capture_release_buffer), f!(get_next_packet_size)]);
    VT_VOLUME.store(v, Ordering::Release);
    VT_CAPTURE.store(k, Ordering::Release);
    r != 0 && c != 0 && c2 != 0 && v != 0 && k != 0
}
