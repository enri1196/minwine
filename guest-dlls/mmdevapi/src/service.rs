//! The audio client's services (D485, D486, D488): IAudioRenderClient,
//! IAudioCaptureClient, IAudioClock with IAudioClock2, and
//! IAudioStreamVolume. Each holds one reference on its client, released
//! with its own last reference (D486 item 2); the work is the client's
//! (`client`), under the client's lock. The render and capture clients are
//! one object per client while alive (D517, `client::get_service`); the
//! others are new objects.

use core::mem::offset_of;
use core::sync::atomic::{AtomicU64, Ordering};
use nt_types::Ptr;

use guest_common::field;
use nt_types::abi::IAudioRenderClientVtbl;
use wasapi::client::Service;
use wasapi::guid::{
    IID_IAUDIOCAPTURECLIENT, IID_IAUDIOCLOCK, IID_IAUDIOCLOCK2, IID_IAUDIORENDERCLIENT, IID_IAUDIOSTREAMVOLUME,
    IID_IUNKNOWN,
};
use wasapi::hr;

use crate::base::{self, read_guid};
use crate::imports::HeapBlock;
use crate::ptr::{self, GuestPtr, write_ptr, write_u32};
use crate::{client, f};

nt_types::abi_struct! {
    // Before: `SECOND` 8, `REFS` 16, `KIND` 20, `CLIENT` 24 and `SIZE` 32.
    #[layout(size = 32, no_padding)]
    /// A service: a zeroed 32-byte process-heap block whose address the
    /// program holds as its interface pointer, and plus 8 as the clock's
    /// IAudioClock2 (the head, in this order: [`object`] finds the service
    /// at `this - 8`). The program may hold it, so it is reached only
    /// through `GuestPtr` projections; `refs` changes only atomically,
    /// through its field's address.
    #[repr(C)]
    pub struct ClientService {
        /// The service's vtable (its interface pointer).
        pub vtbl: u64 = 0,
        /// IAudioClock2's vtable (the clock's second pointer; written for
        /// every kind, as before).
        pub vt_clock2: u64 = 8,
        pub refs: u32 = 16,
        /// What it is: [`RENDER`], [`CLOCK`], [`VOLUME`] or [`CAPTURE`].
        pub kind: u32 = 20,
        /// The client, one reference held.
        pub client: u64 = 24,
    }
}

/// The IAudioClock2 pointer's offset in the head.
const SECOND: u64 = offset_of!(ClientService, vt_clock2) as u64;

const RENDER: u32 = 1;
const CLOCK: u32 = 2;
const VOLUME: u32 = 3;
const CAPTURE: u32 = 4;

static VT_RENDER: AtomicU64 = AtomicU64::new(0);
static VT_CLOCK: AtomicU64 = AtomicU64::new(0);
static VT_CLOCK2: AtomicU64 = AtomicU64::new(0);
static VT_VOLUME: AtomicU64 = AtomicU64::new(0);
static VT_CAPTURE: AtomicU64 = AtomicU64::new(0);

/// Service `o`'s fields.
fn at(o: u64) -> GuestPtr<ClientService> {
    GuestPtr::new(o)
}

/// The reference count's address, for its atomic updates.
fn refs(o: u64) -> u64 {
    field!(at(o), ClientService.refs).addr()
}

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
    let Some(object) = HeapBlock::new_zeroed(size_of::<ClientService>() as u64) else {
        return hr::E_OUTOFMEMORY;
    };
    let o = at(object.addr());
    field!(o, ClientService.vtbl).write(vt.load(Ordering::Acquire));
    field!(o, ClientService.vt_clock2).write(VT_CLOCK2.load(Ordering::Acquire));
    field!(o, ClientService.refs).write(1);
    field!(o, ClientService.kind).write(kind);
    client::add_ref(nt_types::narrow(c));
    field!(o, ClientService.client).write(c);
    write_ptr(out, base::counted(object));
    hr::S_OK
}

/// One more reference on `o`, unless its last one went (count 0): never
/// revives a service on its way out.
pub fn try_add_ref(o: u64) -> bool {
    loop {
        let n = ptr::load_u32(refs(o));
        if n == 0 {
            return false;
        }
        if ptr::cas_u32(refs(o), n, n + 1) {
            return true;
        }
    }
}

/// The object an interface pointer belongs to (the clock's second
/// interface is 8 bytes in).
fn object(this: u64) -> u64 {
    if GuestPtr::<u64>::new(this).read() == VT_CLOCK2.load(Ordering::Acquire) { this - SECOND } else { this }
}

fn client_of(this: u64) -> u64 {
    field!(at(object(this)), ClientService.client).read()
}

extern "system" fn query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    if iid == 0 {
        write_ptr(out, 0);
        return hr::E_POINTER;
    }
    let o = object(this);
    let g = read_guid(iid);
    let p = match (field!(at(o), ClientService.kind).read(), g) {
        (_, x) if x == IID_IUNKNOWN => o,
        (RENDER, x) if x == IID_IAUDIORENDERCLIENT => o,
        (CLOCK, x) if x == IID_IAUDIOCLOCK => o,
        (CLOCK, x) if x == IID_IAUDIOCLOCK2 => field!(at(o), ClientService.vt_clock2).addr(),
        (VOLUME, x) if x == IID_IAUDIOSTREAMVOLUME => o,
        (CAPTURE, x) if x == IID_IAUDIOCAPTURECLIENT => o,
        _ => {
            write_ptr(out, 0);
            return hr::E_NOINTERFACE;
        }
    };
    ptr::fetch_add_u32(refs(o), 1);
    write_ptr(out, p);
    hr::S_OK
}

extern "system" fn add_ref(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    ptr::fetch_add_u32(refs(object(this)), 1).wrapping_add(1)
}

extern "system" fn release(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let o = object(this);
    let n = ptr::fetch_add_u32(refs(o), u32::MAX).wrapping_sub(1);
    if n == 0 {
        let c = field!(at(o), ClientService.client).read();
        if matches!(field!(at(o), ClientService.kind).read(), RENDER | CAPTURE | CLOCK) {
            client::kept_service_gone(c, o);
        }
        base::free_object(o);
        client::release(nt_types::narrow(c));
    }
    n
}

// ------------------------------------------------------------ IAudioRenderClient (D485)

/// `HRESULT GetBuffer(UINT32, BYTE **)`.
extern "system" fn get_buffer(this: Ptr, frames: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    client::get_buffer(client_of(this), frames, out)
}

/// `HRESULT ReleaseBuffer(UINT32, DWORD)`.
extern "system" fn release_buffer(this: Ptr, frames: u32, flags: u32) -> u32 {
    let this = nt_types::wide(this);
    client::release_buffer(client_of(this), frames, flags)
}

// ------------------------------------------------------------ IAudioCaptureClient (D488)

/// `HRESULT GetBuffer(BYTE **, UINT32 *, DWORD *, UINT64 *, UINT64 *)`.
extern "system" fn capture_get_buffer(this: Ptr, data: Ptr, frames: Ptr, flags: Ptr, position: Ptr, qpc: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let data = nt_types::wide(data);
    let frames = nt_types::wide(frames);
    let flags = nt_types::wide(flags);
    let position = nt_types::wide(position);
    let qpc = nt_types::wide(qpc);
    client::capture_get_buffer(client_of(this), data, frames, flags, position, qpc)
}

/// `HRESULT ReleaseBuffer(UINT32)`.
extern "system" fn capture_release_buffer(this: Ptr, frames: u32) -> u32 {
    let this = nt_types::wide(this);
    client::capture_release_buffer(client_of(this), frames)
}

/// `HRESULT GetNextPacketSize(UINT32 *)`.
extern "system" fn get_next_packet_size(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    client::next_packet_size(client_of(this), out)
}

// ------------------------------------------------------------ IAudioClock, IAudioClock2 (D486 item 3)

extern "system" fn get_frequency(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    client::clock_frequency(client_of(this), out)
}

extern "system" fn get_position(this: Ptr, out: Ptr, qpc: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    let qpc = nt_types::wide(qpc);
    client::clock_position(client_of(this), out, qpc)
}

/// "reserved for future use"; Windows writes 1,
/// `AUDIOCLOCK_CHARACTERISTIC_FIXED_FREQ` (D517: native run r4
/// `clock-characteristics 1`), and the frequency is fixed here too.
extern "system" fn get_characteristics(_this: Ptr, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    write_u32(out, 1);
    hr::S_OK
}

extern "system" fn get_device_position(this: Ptr, out: Ptr, qpc: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    let qpc = nt_types::wide(qpc);
    client::device_position(client_of(this), out, qpc)
}

// ------------------------------------------------------------ IAudioStreamVolume (D486 item 4)

extern "system" fn get_channel_count(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    client::channel_count(client_of(this), out)
}

extern "system" fn set_channel_volume(this: Ptr, i: u32, level: f32) -> u32 {
    let this = nt_types::wide(this);
    client::set_channel_volume(client_of(this), i, level)
}

extern "system" fn get_channel_volume(this: Ptr, i: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    client::channel_volume(client_of(this), i, out)
}

extern "system" fn set_all_volumes(this: Ptr, count: u32, levels: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let levels = nt_types::wide(levels);
    client::set_all_volumes(client_of(this), count, levels)
}

extern "system" fn get_all_volumes(this: Ptr, count: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    client::all_volumes(client_of(this), count, out)
}

pub fn init() -> bool {
    let unknown = base::unknown(f!(query_interface), f!(add_ref), f!(release));
    let table = |rest: &[u64]| {
        let mut fns = [0u64; 8];
        fns[..3].copy_from_slice(&[unknown.query_interface, unknown.add_ref, unknown.release].map(nt_types::wide));
        fns[3..3 + rest.len()].copy_from_slice(rest);
        base::vtable(&fns[..3 + rest.len()])
    };
    let r = base::vtable_of(IAudioRenderClientVtbl {
        unknown,
        get_buffer: nt_types::narrow(f!(get_buffer)),
        release_buffer: nt_types::narrow(f!(release_buffer)),
    });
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
