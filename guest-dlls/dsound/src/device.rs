//! `DirectSoundCreate`, `DirectSoundCreate8` and the device object's
//! `IDirectSound8` methods (D818).
//!
//! **Creation.** A device object is a table entry, its COM block, and its
//! mixing thread ([`crate::mixer`]), started here and awaited until its
//! client on the default render endpoint is up: with no endpoint, or no
//! COM, creation answers `DSERR_NODRIVER`, as Windows does with no audio
//! device (inferred for the cases minwine meets: COM missing, the endpoint
//! refusing the stream).
//!
//! **Answers** from Microsoft's `IDirectSound8` pages unless marked
//! inferred: `SetCooperativeLevel` takes `DSSCL_NORMAL` to
//! `DSSCL_WRITEPRIMARY` (the window is not checked, inferred); `Compact`
//! needs `DSSCL_PRIORITY`; `Initialize` on an object `DirectSoundCreate`
//! made is `DSERR_ALREADYINITIALIZED`, and on one from `CoCreateInstance`
//! ([`crate::factory`], D1188) it picks the device and starts the thread,
//! every other method answering `DSERR_UNINITIALIZED` before it;
//! `SetSpeakerConfig` changes nothing
//! and answers `DS_OK` (inferred: since Vista the speaker setup is the
//! endpoint's); `VerifyCertification` answers `DS_UNCERTIFIED` (inferred).
//! A call on an object whose last reference went answers
//! `DSERR_UNINITIALIZED` (inferred; Windows' object would be freed).

use core::sync::atomic::{AtomicU64, Ordering};
use nt_types::{Ptr, SPtr};

use ds::flags::*;
use ds::format;
use ds::guid::{self as dg, Guid};
use ds::hr::*;
use guest_common::com::IUnknown;
use guest_common::field;
use nt_types::abi::{DsBufferDesc, DsCaps, IDirectSound8Vtbl, IUnknownVtbl, Plain};

use crate::Handle;
use crate::base::answer;
use crate::imports::{self as k, ProcessHeap};
use crate::ptr::{GuestFn, GuestPtr};
use crate::state::{self, BufferObject, Device, DeviceObject, STATE};
use crate::{base, buffer, f, mixer};

static VTBL: AtomicU64 = AtomicU64::new(0);

const CREATE_SUSPENDED: u32 = 0x4;
const THREAD_PRIORITY_HIGHEST: i32 = 2;
const PIN_FROM_ADDRESS: u32 = 0x1 | 0x4;
const INFINITE: u32 = u32::MAX;
/// How long the last `Release` waits for the mixing thread to end (ms).
const QUIT_WAIT_MS: u32 = 10_000;
const E_POINTER: u32 = 0x8000_4003;

/// The vtable (at attach); false without memory.
pub fn init() -> bool {
    let v = base::vtable_of(IDirectSound8Vtbl {
        unknown: IUnknownVtbl {
            query_interface: nt_types::narrow(f!(qi)),
            add_ref: nt_types::narrow(f!(add_ref)),
            release: nt_types::narrow(f!(release)),
        },
        create_sound_buffer: nt_types::narrow(f!(create_sound_buffer)),
        get_caps: nt_types::narrow(f!(get_caps)),
        duplicate_sound_buffer: nt_types::narrow(f!(duplicate_sound_buffer)),
        set_cooperative_level: nt_types::narrow(f!(set_cooperative_level)),
        compact: nt_types::narrow(f!(compact)),
        get_speaker_config: nt_types::narrow(f!(get_speaker_config)),
        set_speaker_config: nt_types::narrow(f!(set_speaker_config)),
        initialize: nt_types::narrow(f!(initialize)),
        verify_certification: nt_types::narrow(f!(verify_certification)),
    });
    VTBL.store(v, Ordering::Release);
    v != 0
}

fn close(h: Handle) {
    if !h.is_null() {
        k::CloseHandle(h);
    }
}

// ------------------------------------------------------------ creation

/// `DirectSoundCreate` (`ds8` false) and `DirectSoundCreate8`.
pub fn create(
    guid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<DeviceObject>>,
    outer: GuestPtr<IUnknown>,
    ds8: bool,
) -> u32 {
    if out.is_null() {
        return DSERR_INVALIDPARAM;
    }
    // NULL until an object is made (inferred).
    out.write(GuestPtr::null());
    if !outer.is_null() {
        return DSERR_NOAGGREGATION;
    }
    if !known_device(guid) {
        return DSERR_NODRIVER;
    }
    let (slot, obj) = match make(ds8, true) {
        Ok(m) => m,
        Err(h) => return h,
    };
    let h = start(slot);
    if h != DS_OK {
        drop_device(slot);
        return h;
    }
    out.write(obj);
    DS_OK
}

/// Whether the device `guid` (or NULL) names is one of minwine's.
fn known_device(guid: GuestPtr<Guid>) -> bool {
    let g = (!guid.is_null()).then(|| guid.read());
    dg::device(g.as_ref()) == dg::Device::Default
}

/// `CoCreateInstance`'s object: no device yet, its mixing thread not started
/// ([`initialize`]). Its pointer for `iid` at `out`.
pub fn create_uninitialized(ds8: bool, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    match make(ds8, false) {
        Ok((_, obj)) => {
            let h = qi(obj, iid, out);
            release(obj);
            h
        }
        Err(h) => h,
    }
}

/// A new event, not set; NULL without memory.
fn event(manual: bool) -> Handle {
    Handle::from_wide(k::CreateEventW(0, manual.into(), 0, 0))
}

/// A device object with one reference and no thread: its slot and its COM
/// block.
fn make(ds8: bool, initialized: bool) -> Result<(usize, GuestPtr<DeviceObject>), u32> {
    let events = [event(false), event(false), event(true)];
    if events.iter().any(|h| h.is_null()) {
        events.into_iter().for_each(close);
        return Err(DSERR_OUTOFMEMORY);
    }
    let [wake, buf_event, ready_event] = events;
    let made = insert(Device {
        obj: GuestPtr::null(),
        refs: 1,
        ds8,
        initialized,
        buffers: 0,
        level: 0,
        primary: None,
        primary_format: format::primary_default(),
        primary_playing: false,
        primary_volume: 0,
        primary_pan: 0,
        client: GuestPtr::null(),
        render: GuestPtr::null(),
        capacity: 0,
        rate: 0,
        channels: 0,
        endpoint_channels: 0,
        started: false,
        lost: false,
        quit: false,
        mixed: 0,
        mix: alloc::vec::Vec::new_in(ProcessHeap::new()),
        scratch: alloc::vec::Vec::new_in(ProcessHeap::new()),
        thread: Handle::NULL,
        wake,
        buf_event,
        ready_event,
        ready: 0,
        ready_hr: 0,
    });
    made.ok_or_else(|| {
        base::once(4, &[b"dsound: 16 device objects exist, or no memory; DirectSoundCreate refused (D818)"]);
        events.into_iter().for_each(close);
        DSERR_OUTOFMEMORY
    })
}

/// Register `d`, its `obj` filled here: its slot and its COM block. `None`
/// with every slot taken, or without memory.
fn insert(mut d: Device) -> Option<(usize, GuestPtr<DeviceObject>)> {
    let mut state = STATE.write();
    let slot = state.devices.iter().position(Option::is_none)?;
    let obj = state::new_object(VTBL.load(Ordering::Acquire), slot)?;
    d.obj = obj;
    match guest_common::try_box!(d, ProcessHeap::new()) {
        Ok(b) => {
            state.devices[slot] = Some(b);
            Some((slot, obj))
        }
        Err(_) => {
            state::free_object(obj);
            None
        }
    }
}

/// Start the mixing thread of slot `slot` and wait until its client is up.
/// On a failure the thread is gone and the entry is as before.
fn start(slot: usize) -> u32 {
    let Some(ready_event) = STATE.write().device_at(slot).map(|d| d.ready_event) else {
        return DSERR_UNINITIALIZED;
    };
    let thread = Handle::from_wide(k::CreateThread(0, 0, f!(mixer::thread), slot as u64, CREATE_SUSPENDED, 0));
    if thread.is_null() {
        base::once(1, &[b"dsound: the mixing thread could not start; DirectSoundCreate failed (D818)"]);
        return DSERR_OUTOFMEMORY;
    }
    let mut module: Ptr = 0;
    k::GetModuleHandleExW(PIN_FROM_ADDRESS, f!(mixer::thread), GuestPtr::of(&mut module));
    k::SetThreadPriority(thread, THREAD_PRIORITY_HIGHEST);
    if let Some(d) = STATE.write().device_at(slot) {
        d.thread = thread;
    }
    k::ResumeThread(thread);
    k::WaitForSingleObject(ready_event, INFINITE);
    let ready = STATE.write().device_at(slot).map_or(2, |d| d.ready);
    if ready != 1 {
        // The thread ended on its own.
        k::WaitForSingleObject(thread, QUIT_WAIT_MS);
        if let Some(d) = STATE.write().device_at(slot) {
            (d.thread, d.ready) = (Handle::NULL, 0);
        }
        close(thread);
        k::ResetEvent(ready_event);
        return DSERR_NODRIVER;
    }
    DS_OK
}

/// Undo a creation that failed: the entry, its thread already gone.
fn drop_device(slot: usize) {
    let events = {
        let mut state = STATE.write();
        let Some(d) = state.device_at(slot) else { return };
        d.refs = 0;
        let events = [d.wake, d.buf_event, d.ready_event];
        state.reap_device(slot);
        events
    };
    events.into_iter().for_each(close);
}

// ------------------------------------------------------------ IUnknown

extern "system" fn qi(this: GuestPtr<DeviceObject>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    if out.is_null() {
        return E_POINTER;
    }
    let want = iid.read();
    let h = answer(|| {
        let mut state = STATE.write();
        let d = state.any_device(this)?;
        let known =
            want == dg::IID_IUNKNOWN || want == dg::IID_IDIRECTSOUND || (d.ds8 && want == dg::IID_IDIRECTSOUND8);
        if !known {
            return Err(DSERR_NOINTERFACE);
        }
        d.refs += 1;
        Ok(())
    });
    out.write(if h == DS_OK { this.cast() } else { GuestPtr::null() });
    h
}

extern "system" fn add_ref(this: GuestPtr<DeviceObject>) -> u32 {
    let mut state = STATE.write();
    let Ok(d) = state.any_device(this) else { return 0 };
    d.refs += 1;
    d.refs
}

extern "system" fn release(this: GuestPtr<DeviceObject>) -> u32 {
    let (slot, thread, events) = {
        let mut state = STATE.write();
        let Ok(d) = state.any_device(this) else { return 0 };
        d.refs -= 1;
        if d.refs != 0 {
            return d.refs;
        }
        d.quit = true;
        (state::slot_of(this), d.thread, [d.wake, d.buf_event, d.ready_event])
    };
    // The last reference: the thread ends (its client with it), then the
    // entry goes once no buffer names it.
    let [wake, ..] = events;
    k::SetEvent(wake);
    if !thread.is_null() && k::WaitForSingleObject(thread, QUIT_WAIT_MS) != 0 {
        base::log(&[b"dsound: a mixing thread did not end; its device object is kept (D818)"]);
        return 0;
    }
    close(thread);
    events.into_iter().for_each(close);
    let mut state = STATE.write();
    if let Some(d) = state.device_at(slot) {
        d.thread = Handle::NULL;
        d.wake = Handle::NULL;
        d.buf_event = Handle::NULL;
        d.ready_event = Handle::NULL;
    }
    state.reap_device(slot);
    0
}

// ------------------------------------------------------------ IDirectSound8

/// `CreateSoundBuffer(LPCDSBUFFERDESC, LPDIRECTSOUNDBUFFER *, LPUNKNOWN)`.
extern "system" fn create_sound_buffer(
    this: GuestPtr<DeviceObject>,
    desc: GuestPtr<DsBufferDesc>,
    out: GuestPtr<GuestPtr<BufferObject>>,
    outer: GuestPtr<IUnknown>,
) -> u32 {
    answer(|| {
        if desc.is_null() || out.is_null() {
            return Err(DSERR_INVALIDPARAM);
        }
        if !outer.is_null() {
            return Err(DSERR_NOAGGREGATION);
        }
        STATE.read().device(this)?;
        out.write(buffer::create(this, desc)?);
        Ok(())
    })
}

/// `GetCaps(LPDSCAPS)`: `dwSize` must be 96.
extern "system" fn get_caps(this: GuestPtr<DeviceObject>, caps: GuestPtr<DsCaps>) -> u32 {
    answer(|| {
        if caps.is_null() {
            return Err(DSERR_INVALIDPARAM);
        }
        STATE.read().device(this)?;
        if field!(caps, DsCaps.size).read() != DsCaps::SIZE as u32 {
            return Err(DSERR_INVALIDPARAM);
        }
        base::put(caps, &ds::caps::device());
        Ok(())
    })
}

/// `DuplicateSoundBuffer(LPDIRECTSOUNDBUFFER, LPDIRECTSOUNDBUFFER *)`.
extern "system" fn duplicate_sound_buffer(
    this: GuestPtr<DeviceObject>,
    original: GuestPtr<BufferObject>,
    out: GuestPtr<GuestPtr<BufferObject>>,
) -> u32 {
    answer(|| {
        if original.is_null() || out.is_null() {
            return Err(DSERR_INVALIDPARAM);
        }
        STATE.read().device(this)?;
        out.write(buffer::duplicate(this, original)?);
        Ok(())
    })
}

/// `SetCooperativeLevel(HWND, DWORD)`.
extern "system" fn set_cooperative_level(this: GuestPtr<DeviceObject>, _hwnd: SPtr, level: u32) -> u32 {
    answer(|| {
        let mut state = STATE.write();
        let d = state.device_mut(this)?;
        if !(DSSCL_NORMAL..=DSSCL_WRITEPRIMARY).contains(&level) {
            return Err(DSERR_INVALIDPARAM);
        }
        d.level = level;
        Ok(())
    })
}

extern "system" fn compact(this: GuestPtr<DeviceObject>) -> u32 {
    answer(|| {
        let state = STATE.read();
        if state.device(this)?.level >= DSSCL_PRIORITY { Ok(()) } else { Err(DSERR_PRIOLEVELNEEDED) }
    })
}

extern "system" fn get_speaker_config(this: GuestPtr<DeviceObject>, out: GuestPtr<u32>) -> u32 {
    answer(|| {
        if out.is_null() {
            return Err(DSERR_INVALIDPARAM);
        }
        let channels = STATE.read().device(this)?.endpoint_channels;
        out.write(ds::caps::speaker_config(channels));
        Ok(())
    })
}

extern "system" fn set_speaker_config(this: GuestPtr<DeviceObject>, _config: u32) -> u32 {
    base::once(512, &[b"dsound: SetSpeakerConfig changes nothing; the endpoint's speaker setup stands (D818)"]);
    answer(|| STATE.read().device(this).map(|_| ()))
}

/// `Initialize(LPCGUID)`: once, on an object from `CoCreateInstance`. A
/// failed one leaves the object uninitialized, to be tried again.
extern "system" fn initialize(this: GuestPtr<DeviceObject>, guid: GuestPtr<Guid>) -> u32 {
    let known = known_device(guid);
    let h = answer(|| {
        let mut state = STATE.write();
        let d = state.any_device(this)?;
        if d.initialized {
            return Err(DSERR_ALREADYINITIALIZED);
        }
        // A second thread's call meanwhile finds it initialized.
        d.initialized = known;
        if known { Ok(()) } else { Err(DSERR_NODRIVER) }
    });
    if h != DS_OK {
        return h;
    }
    let h = start(state::slot_of(this));
    if h != DS_OK
        && let Ok(d) = STATE.write().any_device(this)
    {
        d.initialized = false;
    }
    h
}

extern "system" fn verify_certification(this: GuestPtr<DeviceObject>, out: GuestPtr<u32>) -> u32 {
    answer(|| {
        if out.is_null() {
            return Err(DSERR_INVALIDPARAM);
        }
        STATE.read().device(this)?;
        out.write(DS_UNCERTIFIED);
        Ok(())
    })
}

// ------------------------------------------------------------ DirectSoundEnumerate

/// "Primary Sound Driver" and its NUL, the name Windows gives the primary
/// driver's entry; its module name is empty.
pub static PRIMARY_A: [u8; 21] = *PRIMARY;
pub static PRIMARY_W: [u16; 21] = primary_w();

const PRIMARY: &[u8; 21] = b"Primary Sound Driver\0";

const fn primary_w() -> [u16; 21] {
    let mut w = [0u16; 21];
    let mut i = 0;
    while i < w.len() {
        w[i] = PRIMARY[i] as u16;
        i += 1;
    }
    w
}

/// `LPDSENUMCALLBACKA` (`C` is `u8`) and `LPDSENUMCALLBACKW` (`u16`).
type EnumCallback<C> =
    extern "system" fn(guid: GuestPtr<Guid>, description: GuestPtr<C>, module: GuestPtr<C>, context: Ptr) -> u32;

/// `DirectSoundEnumerateA/W(LPDSENUMCALLBACK, LPVOID)`: the primary
/// driver's entry (NULL GUID), and no device entry (partial: Windows then
/// gives one entry per render endpoint, with its GUID). The callback's
/// FALSE ends the enumeration, which has nothing after anyway.
pub fn enumerate<C>(callback: Ptr, description: &'static [C], module: &'static [C], context: Ptr) -> u32 {
    if callback == 0 {
        return DSERR_INVALIDPARAM;
    }
    let text = |s: &'static [C]| GuestPtr::<C>::new(s.as_ptr() as u64);
    let callback = GuestFn::<EnumCallback<C>>::new(nt_types::wide(callback));
    callback.call((GuestPtr::null(), text(description), text(module), context));
    DS_OK
}
