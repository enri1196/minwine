//! The audio client's services (D485, D486, D488): IAudioRenderClient,
//! IAudioCaptureClient, IAudioClock with IAudioClock2, and
//! IAudioStreamVolume. Each holds one reference on its client, released
//! with its own last reference (D486 item 2); the work is the client's
//! (`client`), under the client's lock. The render and capture clients are
//! one object per client while alive (D517, `client::get_service`); the
//! others are new objects.

use core::mem::offset_of;
use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::com::{
    IAudioCaptureClient, IAudioClock, IAudioClock2, IAudioRenderClient, IAudioStreamVolume, IUnknown,
};
use guest_common::field;
use nt_types::abi::IAudioRenderClientVtbl;
use wasapi::client::Service;
use wasapi::guid::{
    Guid, IID_IAUDIOCAPTURECLIENT, IID_IAUDIOCLOCK, IID_IAUDIOCLOCK2, IID_IAUDIORENDERCLIENT, IID_IAUDIOSTREAMVOLUME,
    IID_IUNKNOWN,
};
use wasapi::hr;

use crate::base;
use crate::client::AudioClient;
use crate::imports::HeapBlock;
use crate::ptr::{self, GuestPtr};
use crate::{client, f};

/// A service: a zeroed 32-byte process-heap block whose address the
/// program holds as its interface pointer, and plus 8 as the clock's
/// IAudioClock2 (the head, in this order: [`object`] finds the service
/// at `this - 8`). The program may hold it, so it is reached only
/// through `GuestPtr` projections; `refs` changes only atomically,
/// through its field's address, and the rest is set before the program has it.
#[repr(C)]
pub struct ClientService {
    /// The service's vtable (its interface pointer).
    pub vtbl: u64,
    /// IAudioClock2's vtable (the clock's second pointer; written for
    /// every kind, as before).
    pub vt_clock2: u64,
    pub refs: u32,
    /// What it is: [`RENDER`], [`CLOCK`], [`VOLUME`] or [`CAPTURE`].
    pub kind: u32,
    /// The client, one reference held.
    pub client: GuestPtr<AudioClient>,
    /// Keeps the block's size, from when the pointer took 8 bytes.
    #[cfg(target_arch = "x86")]
    pub _pad: u32,
}

/// The program can see the block's size (D688 rule 3).
const _: () = assert!(size_of::<ClientService>() == 32);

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

/// The reference count's address, for its atomic updates.
fn refs(o: GuestPtr<ClientService>) -> u64 {
    field!(o, ClientService.refs).addr()
}

/// A new service object of client `c` into `out`, holding a reference on
/// it.
pub fn create(what: Service, c: GuestPtr<AudioClient>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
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
    let o = GuestPtr::<ClientService>::new(object.addr());
    field!(o, ClientService.vtbl).write(vt.load(Ordering::Acquire));
    field!(o, ClientService.vt_clock2).write(VT_CLOCK2.load(Ordering::Acquire));
    field!(o, ClientService.refs).write(1);
    field!(o, ClientService.kind).write(kind);
    client::add_ref(c);
    field!(o, ClientService.client).write(c);
    out.write(base::counted(object));
    hr::S_OK
}

/// One more reference on `o`, unless its last one went (count 0): never
/// revives a service on its way out.
pub fn try_add_ref(o: GuestPtr<ClientService>) -> bool {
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

/// The service that `this`, any of its interface pointers, belongs to (the
/// clock's second interface is 8 bytes in).
fn object<I>(this: GuestPtr<I>) -> GuestPtr<ClientService> {
    if this.cast::<u64>().read() == VT_CLOCK2.load(Ordering::Acquire) {
        GuestPtr::new(this.addr() - SECOND)
    } else {
        this.cast()
    }
}

fn client_of<I>(this: GuestPtr<I>) -> GuestPtr<AudioClient> {
    field!(object(this), ClientService.client).read()
}

extern "system" fn query_interface(
    this: GuestPtr<IUnknown>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    if iid.is_null() {
        out.write(GuestPtr::null());
        return hr::E_POINTER;
    }
    let o = object(this);
    let g = iid.read();
    let p = match (field!(o, ClientService.kind).read(), g) {
        (_, x) if x == IID_IUNKNOWN => o.cast(),
        (RENDER, x) if x == IID_IAUDIORENDERCLIENT => o.cast(),
        (CLOCK, x) if x == IID_IAUDIOCLOCK => o.cast(),
        (CLOCK, x) if x == IID_IAUDIOCLOCK2 => field!(o, ClientService.vt_clock2).cast(),
        (VOLUME, x) if x == IID_IAUDIOSTREAMVOLUME => o.cast(),
        (CAPTURE, x) if x == IID_IAUDIOCAPTURECLIENT => o.cast(),
        _ => {
            out.write(GuestPtr::null());
            return hr::E_NOINTERFACE;
        }
    };
    ptr::fetch_add_u32(refs(o), 1);
    out.write(p);
    hr::S_OK
}

extern "system" fn add_ref(this: GuestPtr<IUnknown>) -> u32 {
    ptr::fetch_add_u32(refs(object(this)), 1).wrapping_add(1)
}

extern "system" fn release(this: GuestPtr<IUnknown>) -> u32 {
    let o = object(this);
    let n = ptr::fetch_add_u32(refs(o), u32::MAX).wrapping_sub(1);
    if n == 0 {
        let c = field!(o, ClientService.client).read();
        if matches!(field!(o, ClientService.kind).read(), RENDER | CAPTURE | CLOCK) {
            client::kept_service_gone(c, o);
        }
        base::free_object(o);
        client::release(c);
    }
    n
}

// ------------------------------------------------------------ IAudioRenderClient (D485)

/// `HRESULT GetBuffer(UINT32, BYTE **)`.
extern "system" fn get_buffer(this: GuestPtr<IAudioRenderClient>, frames: u32, out: GuestPtr<GuestPtr<u8>>) -> u32 {
    client::get_buffer(client_of(this), frames, out)
}

/// `HRESULT ReleaseBuffer(UINT32, DWORD)`.
extern "system" fn release_buffer(this: GuestPtr<IAudioRenderClient>, frames: u32, flags: u32) -> u32 {
    client::release_buffer(client_of(this), frames, flags)
}

// ------------------------------------------------------------ IAudioCaptureClient (D488)

/// `HRESULT GetBuffer(BYTE **, UINT32 *, DWORD *, UINT64 *, UINT64 *)`.
extern "system" fn capture_get_buffer(
    this: GuestPtr<IAudioCaptureClient>,
    data: GuestPtr<GuestPtr<u8>>,
    frames: GuestPtr<u32>,
    flags: GuestPtr<u32>,
    position: GuestPtr<u64>,
    qpc: GuestPtr<u64>,
) -> u32 {
    client::capture_get_buffer(client_of(this), data, frames, flags, position, qpc)
}

/// `HRESULT ReleaseBuffer(UINT32)`.
extern "system" fn capture_release_buffer(this: GuestPtr<IAudioCaptureClient>, frames: u32) -> u32 {
    client::capture_release_buffer(client_of(this), frames)
}

/// `HRESULT GetNextPacketSize(UINT32 *)`.
extern "system" fn get_next_packet_size(this: GuestPtr<IAudioCaptureClient>, out: GuestPtr<u32>) -> u32 {
    client::next_packet_size(client_of(this), out)
}

// ------------------------------------------------------------ IAudioClock, IAudioClock2 (D486 item 3)

extern "system" fn get_frequency(this: GuestPtr<IAudioClock>, out: GuestPtr<u64>) -> u32 {
    client::clock_frequency(client_of(this), out)
}

extern "system" fn get_position(this: GuestPtr<IAudioClock>, out: GuestPtr<u64>, qpc: GuestPtr<u64>) -> u32 {
    client::clock_position(client_of(this), out, qpc)
}

/// "reserved for future use"; Windows writes 1,
/// `AUDIOCLOCK_CHARACTERISTIC_FIXED_FREQ` (D517: native run r4
/// `clock-characteristics 1`), and the frequency is fixed here too.
extern "system" fn get_characteristics(_this: GuestPtr<IAudioClock>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(1);
    hr::S_OK
}

extern "system" fn get_device_position(this: GuestPtr<IAudioClock2>, out: GuestPtr<u64>, qpc: GuestPtr<u64>) -> u32 {
    client::device_position(client_of(this), out, qpc)
}

// ------------------------------------------------------------ IAudioStreamVolume (D486 item 4)

extern "system" fn get_channel_count(this: GuestPtr<IAudioStreamVolume>, out: GuestPtr<u32>) -> u32 {
    client::channel_count(client_of(this), out)
}

extern "system" fn set_channel_volume(this: GuestPtr<IAudioStreamVolume>, i: u32, level: f32) -> u32 {
    client::set_channel_volume(client_of(this), i, level)
}

extern "system" fn get_channel_volume(this: GuestPtr<IAudioStreamVolume>, i: u32, out: GuestPtr<f32>) -> u32 {
    client::channel_volume(client_of(this), i, out)
}

extern "system" fn set_all_volumes(this: GuestPtr<IAudioStreamVolume>, count: u32, levels: GuestPtr<f32>) -> u32 {
    client::set_all_volumes(client_of(this), count, levels)
}

extern "system" fn get_all_volumes(this: GuestPtr<IAudioStreamVolume>, count: u32, out: GuestPtr<f32>) -> u32 {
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
