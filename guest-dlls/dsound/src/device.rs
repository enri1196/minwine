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
//! made is `DSERR_ALREADYINITIALIZED`; `SetSpeakerConfig` changes nothing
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
use guest_common::field;
use nt_types::abi::{DsCaps, IDirectSound8Vtbl, IUnknownVtbl, Plain};

use crate::imports::{self as k, ProcessHeap};
use crate::ptr::{self, GuestPtr, GuestSlice, call4, write_ptr, write_u32};
use crate::state::{self, Device, Object, with};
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

/// The GUID at `addr`, copied in (a bad pointer faults in the caller).
pub fn read_guid(addr: u64) -> Guid {
    GuestPtr::<Guid>::new(addr).read()
}

fn close(h: u64) {
    if h != 0 {
        k::CloseHandle(h);
    }
}

// ------------------------------------------------------------ creation

/// `DirectSoundCreate` (`ds8` false) and `DirectSoundCreate8`.
pub fn create(guid: u64, out: u64, outer: u64, ds8: bool) -> u32 {
    if out == 0 {
        return DSERR_INVALIDPARAM;
    }
    // NULL until an object is made (inferred).
    write_ptr(out, 0);
    if outer != 0 {
        return DSERR_NOAGGREGATION;
    }
    let g = (guid != 0).then(|| read_guid(guid));
    if dg::device(g.as_ref()) != dg::Device::Default {
        return DSERR_NODRIVER;
    }
    let wake = k::CreateEventW(0, 0, 0, 0);
    let buf_event = k::CreateEventW(0, 0, 0, 0);
    let ready_event = k::CreateEventW(0, 1, 0, 0);
    if wake == 0 || buf_event == 0 || ready_event == 0 {
        for h in [wake, buf_event, ready_event] {
            close(h);
        }
        return DSERR_OUTOFMEMORY;
    }
    let vt = VTBL.load(Ordering::Acquire);
    let made = with(|st| {
        let slot = st.devices.iter().position(Option::is_none)?;
        let obj = state::new_object(vt, slot);
        if obj == 0 {
            return None;
        }
        let dev = Device {
            obj,
            refs: 1,
            ds8,
            buffers: 0,
            level: 0,
            primary: None,
            primary_format: format::primary_default(),
            primary_playing: false,
            primary_volume: 0,
            primary_pan: 0,
            client: 0,
            render: 0,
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
            thread: 0,
            wake,
            buf_event,
            ready_event,
            ready: 0,
            ready_hr: 0,
        };
        match guest_common::try_box!(dev, ProcessHeap::new()) {
            Ok(b) => {
                st.devices[slot] = Some(b);
                Some((slot, obj))
            }
            Err(_) => {
                state::free_object(obj);
                None
            }
        }
    });
    let Some((slot, obj)) = made else {
        base::once(4, &[b"dsound: 16 device objects exist, or no memory; DirectSoundCreate refused (D818)"]);
        for h in [wake, buf_event, ready_event] {
            close(h);
        }
        return DSERR_OUTOFMEMORY;
    };
    let thread = k::CreateThread(0, 0, f!(mixer::thread), slot as u64, CREATE_SUSPENDED, 0);
    if thread == 0 {
        base::once(1, &[b"dsound: the mixing thread could not start; DirectSoundCreate failed (D818)"]);
        drop_device(slot, 0);
        return DSERR_OUTOFMEMORY;
    }
    let mut module = 0u64;
    k::GetModuleHandleExW(PIN_FROM_ADDRESS, f!(mixer::thread), ptr::addr_of(&mut module));
    k::SetThreadPriority(thread, THREAD_PRIORITY_HIGHEST);
    with(|st| {
        if let Some(d) = st.devices[slot].as_deref_mut() {
            d.thread = thread;
        }
    });
    k::ResumeThread(thread);
    k::WaitForSingleObject(ready_event, INFINITE);
    let ready = with(|st| st.devices[slot].as_deref().map_or(2, |d| d.ready));
    if ready != 1 {
        // The thread ended on its own.
        k::WaitForSingleObject(thread, QUIT_WAIT_MS);
        drop_device(slot, thread);
        return DSERR_NODRIVER;
    }
    write_ptr(out, obj);
    DS_OK
}

/// Undo a creation that failed: the thread (ended) and the entry.
fn drop_device(slot: usize, thread: u64) {
    let handles = with(|st| {
        let d = st.devices[slot].as_deref_mut()?;
        d.refs = 0;
        d.thread = 0;
        let h = [d.wake, d.buf_event, d.ready_event];
        st.reap_device(slot);
        Some(h)
    });
    close(thread);
    for h in handles.into_iter().flatten() {
        close(h);
    }
}

// ------------------------------------------------------------ IUnknown

/// Run `f` on the device `this` is under the lock; `DSERR_UNINITIALIZED`
/// when it is not a live one.
fn on<R>(this: u64, f: impl FnOnce(&mut Device) -> Result<R, u32>) -> Result<R, u32> {
    with(|st| match st.device(this) {
        Some(d) => f(d),
        None => Err(DSERR_UNINITIALIZED),
    })
}

fn answer(r: Result<(), u32>) -> u32 {
    r.err().unwrap_or(DS_OK)
}

extern "system" fn qi(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    let want = read_guid(iid);
    let r = on(this, |d| {
        let known =
            want == dg::IID_IUNKNOWN || want == dg::IID_IDIRECTSOUND || (d.ds8 && want == dg::IID_IDIRECTSOUND8);
        if known {
            d.refs += 1;
            Ok(())
        } else {
            Err(DSERR_NOINTERFACE)
        }
    });
    write_ptr(out, if r.is_ok() { this } else { 0 });
    answer(r)
}

extern "system" fn add_ref(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    on(this, |d| {
        d.refs += 1;
        Ok(d.refs)
    })
    .unwrap_or(0)
}

extern "system" fn release(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let r = on(this, |d| {
        d.refs -= 1;
        if d.refs == 0 {
            d.quit = true;
        }
        Ok((d.refs, d.wake, d.thread, d.buf_event, d.ready_event))
    });
    let Ok((refs, wake, thread, buf_event, ready_event)) = r else { return 0 };
    if refs != 0 {
        return refs;
    }
    // The last reference: the thread ends (its client with it), then the
    // entry goes once no buffer names it.
    let slot = state::slot_of(this);
    k::SetEvent(wake);
    if thread != 0 && k::WaitForSingleObject(thread, QUIT_WAIT_MS) != 0 {
        base::log(&[b"dsound: a mixing thread did not end; its device object is kept (D818)"]);
        return 0;
    }
    close(thread);
    for h in [wake, buf_event, ready_event] {
        close(h);
    }
    with(|st| {
        if let Some(d) = st.devices[slot].as_deref_mut() {
            d.thread = 0;
            d.wake = 0;
            d.buf_event = 0;
            d.ready_event = 0;
        }
        st.reap_device(slot);
    });
    0
}

// ------------------------------------------------------------ IDirectSound8

/// `CreateSoundBuffer(LPCDSBUFFERDESC, LPDIRECTSOUNDBUFFER *, LPUNKNOWN)`.
extern "system" fn create_sound_buffer(this: Ptr, desc: Ptr, out: Ptr, outer: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let desc = nt_types::wide(desc);
    let out = nt_types::wide(out);
    let outer = nt_types::wide(outer);
    if desc == 0 || out == 0 {
        return DSERR_INVALIDPARAM;
    }
    if outer != 0 {
        return DSERR_NOAGGREGATION;
    }
    match buffer::create(this, desc) {
        Ok(obj) => {
            write_ptr(out, obj);
            DS_OK
        }
        Err(h) => h,
    }
}

/// `GetCaps(LPDSCAPS)`: `dwSize` must be 96.
extern "system" fn get_caps(this: Ptr, caps: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let caps = nt_types::wide(caps);
    if caps == 0 {
        return DSERR_INVALIDPARAM;
    }
    if let Err(h) = on(this, |_| Ok(())) {
        return h;
    }
    if ptr::read_u32(caps) != DsCaps::SIZE as u32 {
        return DSERR_INVALIDPARAM;
    }
    let mut b = [0u8; DsCaps::SIZE];
    ds::caps::device().write_to(&mut b);
    ptr::write_bytes(GuestPtr::new(caps), &b);
    DS_OK
}

/// `DuplicateSoundBuffer(LPDIRECTSOUNDBUFFER, LPDIRECTSOUNDBUFFER *)`.
extern "system" fn duplicate_sound_buffer(this: Ptr, original: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let original = nt_types::wide(original);
    let out = nt_types::wide(out);
    if original == 0 || out == 0 {
        return DSERR_INVALIDPARAM;
    }
    match buffer::duplicate(this, original) {
        Ok(obj) => {
            write_ptr(out, obj);
            DS_OK
        }
        Err(h) => h,
    }
}

/// `SetCooperativeLevel(HWND, DWORD)`.
extern "system" fn set_cooperative_level(this: Ptr, _hwnd: SPtr, level: u32) -> u32 {
    let this = nt_types::wide(this);
    answer(on(this, |d| {
        if !(DSSCL_NORMAL..=DSSCL_WRITEPRIMARY).contains(&level) {
            return Err(DSERR_INVALIDPARAM);
        }
        d.level = level;
        Ok(())
    }))
}

extern "system" fn compact(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    answer(on(this, |d| if d.level >= DSSCL_PRIORITY { Ok(()) } else { Err(DSERR_PRIOLEVELNEEDED) }))
}

extern "system" fn get_speaker_config(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return DSERR_INVALIDPARAM;
    }
    match on(this, |d| Ok(ds::caps::speaker_config(d.endpoint_channels))) {
        Ok(c) => {
            write_u32(out, c);
            DS_OK
        }
        Err(h) => h,
    }
}

extern "system" fn set_speaker_config(this: Ptr, _config: u32) -> u32 {
    let this = nt_types::wide(this);
    base::once(512, &[b"dsound: SetSpeakerConfig changes nothing; the endpoint's speaker setup stands (D818)"]);
    answer(on(this, |_| Ok(())))
}

extern "system" fn initialize(this: Ptr, _guid: Ptr) -> u32 {
    let this = nt_types::wide(this);
    answer(on(this, |_| Err(DSERR_ALREADYINITIALIZED)))
}

extern "system" fn verify_certification(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return DSERR_INVALIDPARAM;
    }
    match on(this, |_| Ok(())) {
        Ok(()) => {
            write_u32(out, DS_UNCERTIFIED);
            DS_OK
        }
        Err(h) => h,
    }
}

// ------------------------------------------------------------ DirectSoundEnumerate

/// "Primary Sound Driver", the name Windows gives the primary driver's
/// entry, and its empty module name.
const PRIMARY_A: &core::ffi::CStr = c"Primary Sound Driver";
const PRIMARY_LEN: usize = 21;

const fn primary_w() -> [u16; PRIMARY_LEN] {
    let a = PRIMARY_A.to_bytes_with_nul();
    let mut w = [0u16; PRIMARY_LEN];
    let mut i = 0;
    while i < PRIMARY_LEN {
        w[i] = a[i] as u16;
        i += 1;
    }
    w
}

static PRIMARY_W: [u16; PRIMARY_LEN] = primary_w();
static EMPTY_W: [u16; 1] = [0];

/// `DirectSoundEnumerateA/W(LPDSENUMCALLBACK, LPVOID)`: the primary
/// driver's entry (NULL GUID), and no device entry (partial: Windows then
/// gives one entry per render endpoint, with its GUID). The callback's
/// FALSE ends the enumeration, which has nothing after anyway.
pub fn enumerate(callback: u64, context: u64, wide: bool) -> u32 {
    if callback == 0 {
        return DSERR_INVALIDPARAM;
    }
    let (desc, module) = if wide {
        (PRIMARY_W.as_ptr() as u64, EMPTY_W.as_ptr() as u64)
    } else {
        (PRIMARY_A.as_ptr() as u64, c"".as_ptr() as u64)
    };
    call4(callback, 0, desc, module, context);
    DS_OK
}

/// Copy `bytes` to the program's `addr` (a bad pointer faults in the
/// caller; never under the lock).
pub fn put(addr: u64, bytes: &[u8]) {
    GuestSlice::new(GuestPtr::<u8>::new(addr), bytes.len()).copy_from(bytes);
}

/// The vtable of the COM block `obj`.
pub fn vtbl_of(obj: u64) -> u64 {
    nt_types::wide(field!(GuestPtr::<Object>::new(obj), Object.vtbl).read())
}
