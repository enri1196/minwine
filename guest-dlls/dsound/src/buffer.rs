//! `CreateSoundBuffer`, `DuplicateSoundBuffer` and the buffers'
//! `IDirectSoundBuffer8` methods (D818).
//!
//! A secondary buffer's sound data is a process-heap block of
//! `dwBufferBytes`, filled with silence at creation (inferred), which
//! `Lock` hands out in place and the mixing thread reads. The primary
//! buffer is the device's output: its format, volume, pan and play state
//! live on the device, it has no data, and its position is the frames the
//! mixing thread has written, at the primary format's rate, over a size of
//! the endpoint buffer's length (inferred). Writing the primary buffer
//! (`DSSCL_WRITEPRIMARY`) is not served (`DSERR_UNSUPPORTED`, logged).
//!
//! Answers from Microsoft's `IDirectSoundBuffer8` pages unless marked
//! inferred: controls a buffer was not created with are
//! `DSERR_CONTROLUNAVAIL`; the primary buffer takes no frequency and no
//! position, `SetFormat` only on it at `DSSCL_PRIORITY` or above
//! (`DSERR_INVALIDCALL` on a secondary buffer, `DSERR_PRIOLEVELNEEDED`
//! below); its `Play` needs `DSBPLAY_LOOPING`; a priority or a `LOCDEFER`
//! play flag needs `DSBCAPS_LOCDEFER`; `Stop` leaves the position where
//! playing reached; `Restore` succeeds (a buffer is never lost);
//! `IDirectSoundBuffer8` is served by buffers of a `DirectSoundCreate8`
//! device; `SetFX` needs `DSBCAPS_CTRLFX` and a stopped buffer, and with no
//! effect removes them (effects themselves are not served,
//! `DSERR_UNSUPPORTED`, logged); `AcquireResources` is for
//! `DSBCAPS_LOCDEFER` buffers; with no effect, `GetObjectInPath` is
//! `DSERR_OBJECTNOTFOUND`. `IDirectSoundNotify`, `IDirectSound3DBuffer`
//! and `IDirectSound3DListener` are not served (`E_NOINTERFACE`, logged;
//! a `DSBCAPS_CTRL3D` buffer plays without 3D).

use core::sync::atomic::{AtomicU64, Ordering};
use nt_types::Ptr;

use ds::cursor;
use ds::desc::{self, Kind};
use ds::flags::*;
use ds::format::{self, EXTENSIBLE_CB, Format, WAVE_FORMAT_EXTENSIBLE};
use ds::gain;
use ds::guid as dg;
use ds::hr::*;
use ds::mix::{self, Voice};
use guest_common::field;
use nt_types::abi::{
    DsBufferDesc, DsbCaps, IDirectSoundBuffer8Vtbl, IUnknownVtbl, Plain, WaveFormatEx, WaveFormatExtensible,
};

use crate::device::{self, read_guid};
use crate::imports::{self as k, HeapBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr, write_ptr, write_u32};
use crate::state::{self, Buffer, Data, Device, State, slot_of, with};
use crate::{base, f};

static VTBL: AtomicU64 = AtomicU64::new(0);
const E_POINTER: u32 = 0x8000_4003;

/// The vtable (at attach); false without memory.
pub fn init() -> bool {
    let v = base::vtable_of(IDirectSoundBuffer8Vtbl {
        unknown: IUnknownVtbl {
            query_interface: nt_types::narrow(f!(qi)),
            add_ref: nt_types::narrow(f!(add_ref)),
            release: nt_types::narrow(f!(release)),
        },
        get_caps: nt_types::narrow(f!(get_caps)),
        get_current_position: nt_types::narrow(f!(get_current_position)),
        get_format: nt_types::narrow(f!(get_format)),
        get_volume: nt_types::narrow(f!(get_volume)),
        get_pan: nt_types::narrow(f!(get_pan)),
        get_frequency: nt_types::narrow(f!(get_frequency)),
        get_status: nt_types::narrow(f!(get_status)),
        initialize: nt_types::narrow(f!(initialize)),
        lock: nt_types::narrow(f!(lock)),
        play: nt_types::narrow(f!(play)),
        set_current_position: nt_types::narrow(f!(set_current_position)),
        set_format: nt_types::narrow(f!(set_format)),
        set_volume: nt_types::narrow(f!(set_volume)),
        set_pan: nt_types::narrow(f!(set_pan)),
        set_frequency: nt_types::narrow(f!(set_frequency)),
        stop: nt_types::narrow(f!(stop)),
        unlock: nt_types::narrow(f!(unlock)),
        restore: nt_types::narrow(f!(restore)),
        set_fx: nt_types::narrow(f!(set_fx)),
        acquire_resources: nt_types::narrow(f!(acquire_resources)),
        get_object_in_path: nt_types::narrow(f!(get_object_in_path)),
    });
    VTBL.store(v, Ordering::Release);
    v != 0
}

// ------------------------------------------------------------ creation

/// The format at the program's `addr`: its `WAVEFORMATEX`, and the
/// `WAVEFORMATEXTENSIBLE` it starts when it says it is one.
fn read_format(addr: u64) -> Result<Format, u32> {
    let mut b = [0u8; WaveFormatExtensible::SIZE];
    ptr::read_bytes_into(GuestPtr::new(addr), &mut b[..WaveFormatEx::SIZE]);
    let head = WaveFormatEx::read_from(&b).ok_or(DSERR_INVALIDPARAM)?;
    let (tag, cb) = (head.format_tag, head.cb_size);
    let ext = if tag == WAVE_FORMAT_EXTENSIBLE && cb >= EXTENSIBLE_CB {
        ptr::read_bytes_into(GuestPtr::new(addr), &mut b);
        WaveFormatExtensible::read_from(&b)
    } else {
        None
    };
    format::parse(&head, ext.as_ref())
}

/// `CreateSoundBuffer` of the device `this` with the description at
/// `desc`: the new buffer's object.
pub fn create(this: u64, desc: u64) -> Result<u64, u32> {
    let p = GuestPtr::<DsBufferDesc>::new(desc);
    let size = field!(p, DsBufferDesc.size).read();
    if !desc::size_ok(size) {
        return Err(DSERR_INVALIDPARAM);
    }
    let d = DsBufferDesc {
        size,
        flags: field!(p, DsBufferDesc.flags).read(),
        buffer_bytes: field!(p, DsBufferDesc.buffer_bytes).read(),
        reserved: field!(p, DsBufferDesc.reserved).read(),
        wfx_format: field!(p, DsBufferDesc.wfx_format).read(),
        ..DsBufferDesc::default()
    };
    match desc::check(&d)? {
        Kind::Primary => primary(this, d.flags),
        Kind::Secondary => {
            let fmt = read_format(nt_types::wide(d.wfx_format))?;
            desc::check_format(d.flags, d.buffer_bytes, &fmt)?;
            if d.flags & DSBCAPS_CTRL3D != 0 {
                base::once(64, &[b"dsound: a DSBCAPS_CTRL3D buffer plays without 3D processing (D818)"]);
            }
            secondary(this, d.flags, d.buffer_bytes, fmt)
        }
    }
}

/// A free buffer slot and a free data slot.
fn free_slots(st: &State) -> Option<(usize, usize)> {
    Some((st.buffers.iter().position(Option::is_none)?, st.data.iter().position(Option::is_none)?))
}

fn full() -> u32 {
    base::once(8, &[b"dsound: 1024 buffers exist, or no memory; CreateSoundBuffer refused (D818)"]);
    DSERR_OUTOFMEMORY
}

/// Register `b` (its `obj` filled here) at slot `slot`; its device counts
/// it.
fn insert(st: &mut State, slot: usize, mut b: Buffer) -> Result<u64, u32> {
    let obj = state::new_object(VTBL.load(Ordering::Acquire), slot);
    if obj == 0 {
        return Err(full());
    }
    b.obj = obj;
    let d = b.device;
    match guest_common::try_box!(b, ProcessHeap::new()) {
        Ok(boxed) => {
            st.buffers[slot] = Some(boxed);
            if let Some(dev) = st.devices[d].as_deref_mut() {
                dev.buffers += 1;
            }
            Ok(obj)
        }
        Err(_) => {
            state::free_object(obj);
            Err(full())
        }
    }
}

fn secondary(this: u64, flags: u32, bytes: u32, fmt: Format) -> Result<u64, u32> {
    let block = HeapBlock::new(u64::from(bytes)).ok_or_else(full)?;
    ptr::fill(block.addr(), u64::from(bytes), fmt.sample.silence());
    with(|st| {
        let ds8 = st.device(this).ok_or(DSERR_UNINITIALIZED)?.ds8;
        let (slot, data) = free_slots(st).ok_or_else(full)?;
        let b = Buffer {
            obj: 0,
            refs: 1,
            device: slot_of(this),
            primary: false,
            ds8,
            flags,
            format: fmt,
            data,
            addr: block.addr(),
            size: bytes,
            voice: Voice::new(bytes / u32::from(fmt.block_align)),
            playing: false,
            lag: 0,
            volume: 0,
            pan: 0,
            freq: fmt.rate,
        };
        let obj = insert(st, slot, b)?;
        st.data[data] = Some(Data { block, refs: 1 });
        Ok(obj)
    })
}

/// The primary buffer: the device's one object, made at the first call and
/// given again, with a reference more, while it exists (inferred).
fn primary(this: u64, flags: u32) -> Result<u64, u32> {
    with(|st| {
        let d = st.device(this).ok_or(DSERR_UNINITIALIZED)?;
        let (ds8, existing, fmt, volume, pan) = (d.ds8, d.primary, d.primary_format, d.primary_volume, d.primary_pan);
        if let Some(p) = existing
            && let Some(b) = st.buffers[p].as_deref_mut()
        {
            b.refs += 1;
            return Ok(b.obj);
        }
        let (slot, _) = free_slots(st).ok_or_else(full)?;
        let b = Buffer {
            obj: 0,
            refs: 1,
            device: slot_of(this),
            primary: true,
            ds8,
            flags,
            format: fmt,
            data: usize::MAX,
            addr: 0,
            size: 0,
            voice: Voice::new(0),
            playing: false,
            lag: 0,
            volume,
            pan,
            freq: 0,
        };
        let obj = insert(st, slot, b)?;
        if let Some(d) = st.device(this) {
            d.primary = Some(slot);
        }
        Ok(obj)
    })
}

/// `DuplicateSoundBuffer` of `original` on the device `this`: a buffer on
/// the same data, stopped at its start, with the original's flags, format,
/// volume, pan and frequency (Microsoft: "initially stopped", sharing the
/// memory; the copied settings are inferred). Not the primary buffer, nor
/// one with `DSBCAPS_CTRLFX` (`DSERR_INVALIDCALL`).
pub fn duplicate(this: u64, original: u64) -> Result<u64, u32> {
    if device::vtbl_of(original) != VTBL.load(Ordering::Acquire) {
        return Err(DSERR_INVALIDPARAM);
    }
    let os = slot_of(original);
    with(|st| {
        st.device(this).ok_or(DSERR_UNINITIALIZED)?;
        let o = st.buffers.get(os).and_then(|b| b.as_deref()).filter(|b| b.obj == original && b.refs != 0);
        let o = o.ok_or(DSERR_INVALIDPARAM)?;
        if o.primary || o.flags & DSBCAPS_CTRLFX != 0 {
            return Err(DSERR_INVALIDCALL);
        }
        let mut voice = Voice::new(o.voice.frames);
        voice.looping = false;
        let b = Buffer {
            obj: 0,
            refs: 1,
            device: o.device,
            primary: false,
            ds8: o.ds8,
            flags: o.flags,
            format: o.format,
            data: o.data,
            addr: o.addr,
            size: o.size,
            voice,
            playing: false,
            lag: 0,
            volume: o.volume,
            pan: o.pan,
            freq: o.freq,
        };
        let data = b.data;
        let slot = st.buffers.iter().position(Option::is_none).ok_or_else(full)?;
        let obj = insert(st, slot, b)?;
        if let Some(d) = st.data[data].as_mut() {
            d.refs += 1;
        }
        Ok(obj)
    })
}

// ------------------------------------------------------------ helpers

/// Run `f` on the buffer `this` is and its device under the lock;
/// `DSERR_UNINITIALIZED` when it is not a live buffer (inferred).
fn on<R>(this: u64, f: impl FnOnce(&mut Buffer, &mut Device) -> Result<R, u32>) -> Result<R, u32> {
    with(|st| {
        let s = slot_of(this);
        let State { devices, buffers, .. } = st;
        let b = buffers.get_mut(s).and_then(|b| b.as_deref_mut()).filter(|b| b.obj == this && b.refs != 0);
        let b = b.ok_or(DSERR_UNINITIALIZED)?;
        let d = devices.get_mut(b.device).and_then(|d| d.as_deref_mut()).ok_or(DSERR_UNINITIALIZED)?;
        f(b, d)
    })
}

fn answer(r: Result<(), u32>) -> u32 {
    r.err().unwrap_or(DS_OK)
}

/// The primary buffer's size in bytes: the endpoint buffer's length at the
/// primary format's rate (inferred), 10 ms of it before the stream is up.
fn primary_size(d: &Device) -> u32 {
    let f = &d.primary_format;
    let frames = if d.rate == 0 || d.capacity == 0 {
        f.rate / 100
    } else {
        (u64::from(d.capacity) * u64::from(f.rate) / u64::from(d.rate)) as u32
    };
    frames.max(1) * u32::from(f.block_align)
}

/// The primary buffer's play and write cursors: where the mixed frames
/// reach, at its rate.
fn primary_cursors(d: &Device) -> (u32, u32) {
    let f = &d.primary_format;
    let frames = primary_size(d) / u32::from(f.block_align);
    let at = if d.rate == 0 { 0 } else { (u128::from(d.mixed) * u128::from(f.rate) / u128::from(d.rate)) as u64 };
    let pos = (at % u64::from(frames)) as u32 * u32::from(f.block_align);
    (pos, pos)
}

/// The buffer's frames still queued at the endpoint (its `lag` is in the
/// endpoint's frames).
fn lag_frames(b: &Buffer, d: &Device) -> u32 {
    mix::source_frames(b.lag, mix::step(b.freq, d.rate))
}

fn cursors(b: &Buffer, d: &Device) -> (u32, u32) {
    let block = u32::from(b.format.block_align);
    cursor::cursors(b.voice.frame(), lag_frames(b, d), b.voice.frames, block, b.playing, b.voice.looping)
}

/// The control `flag` the buffer was created with, else
/// `DSERR_CONTROLUNAVAIL`.
fn control(b: &Buffer, flag: u32) -> Result<(), u32> {
    if b.flags & flag != 0 { Ok(()) } else { Err(DSERR_CONTROLUNAVAIL) }
}

// ------------------------------------------------------------ IUnknown

extern "system" fn qi(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    let want = read_guid(iid);
    let r = on(this, |b, _| {
        let known = want == dg::IID_IUNKNOWN
            || want == dg::IID_IDIRECTSOUNDBUFFER
            || (b.ds8 && !b.primary && want == dg::IID_IDIRECTSOUNDBUFFER8);
        if known {
            b.refs += 1;
            Ok(())
        } else {
            Err(DSERR_NOINTERFACE)
        }
    });
    if r == Err(DSERR_NOINTERFACE) {
        if want == dg::IID_IDIRECTSOUNDNOTIFY {
            base::once(32, &[b"dsound: IDirectSoundNotify is not served (D818)"]);
        } else if want == dg::IID_IDIRECTSOUND3DBUFFER || want == dg::IID_IDIRECTSOUND3DLISTENER {
            base::once(64, &[b"dsound: IDirectSound3DBuffer and IDirectSound3DListener are not served (D818)"]);
        }
    }
    write_ptr(out, if r.is_ok() { this } else { 0 });
    answer(r)
}

extern "system" fn add_ref(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    on(this, |b, _| {
        b.refs += 1;
        Ok(b.refs)
    })
    .unwrap_or(0)
}

extern "system" fn release(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    with(|st| {
        let s = slot_of(this);
        let Some(b) = st.buffers.get_mut(s).and_then(|b| b.as_deref_mut()).filter(|b| b.obj == this && b.refs != 0)
        else {
            return 0;
        };
        b.refs -= 1;
        if b.refs != 0 {
            return b.refs;
        }
        let Some(b) = st.buffers[s].take() else { return 0 };
        let d = b.device;
        if b.primary {
            if let Some(dev) = st.devices[d].as_deref_mut()
                && dev.primary == Some(s)
            {
                dev.primary = None;
            }
        } else if let Some(data) = st.data.get_mut(b.data).and_then(Option::as_mut) {
            data.refs -= 1;
            if data.refs == 0 {
                // The block goes back to the heap.
                st.data[b.data] = None;
            }
        }
        if let Some(dev) = st.devices[d].as_deref_mut() {
            dev.buffers -= 1;
        }
        state::free_object(b.obj);
        st.reap_device(d);
        0
    })
}

// ------------------------------------------------------------ IDirectSoundBuffer

/// `GetCaps(LPDSBCAPS)`: `dwSize` must be 20.
extern "system" fn get_caps(this: Ptr, caps: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let caps = nt_types::wide(caps);
    if caps == 0 {
        return DSERR_INVALIDPARAM;
    }
    let r = on(this, |b, d| {
        let bytes = if b.primary { primary_size(d) } else { b.size };
        Ok(DsbCaps {
            size: DsbCaps::SIZE as u32,
            flags: desc::reported(b.flags),
            buffer_bytes: bytes,
            ..Default::default()
        })
    });
    let c = match r {
        Ok(c) => c,
        Err(h) => return h,
    };
    if ptr::read_u32(caps) != DsbCaps::SIZE as u32 {
        return DSERR_INVALIDPARAM;
    }
    let mut out = [0u8; DsbCaps::SIZE];
    c.write_to(&mut out);
    device::put(caps, &out);
    DS_OK
}

/// `GetCurrentPosition(LPDWORD play, LPDWORD write)`; either may be NULL,
/// not both (inferred).
extern "system" fn get_current_position(this: Ptr, play: Ptr, write: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let play = nt_types::wide(play);
    let write = nt_types::wide(write);
    if play == 0 && write == 0 {
        return DSERR_INVALIDPARAM;
    }
    match on(this, |b, d| Ok(if b.primary { primary_cursors(d) } else { cursors(b, d) })) {
        Ok((p, w)) => {
            if play != 0 {
                write_u32(play, p);
            }
            if write != 0 {
                write_u32(write, w);
            }
            DS_OK
        }
        Err(h) => h,
    }
}

/// `GetFormat(LPWAVEFORMATEX, DWORD size, LPDWORD written)`: with no
/// format pointer, only the size it takes (Microsoft).
extern "system" fn get_format(this: Ptr, wfx: Ptr, size: u32, written: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let wfx = nt_types::wide(wfx);
    let written = nt_types::wide(written);
    if wfx == 0 && written == 0 {
        return DSERR_INVALIDPARAM;
    }
    let fmt = match on(this, |b, d| Ok(if b.primary { d.primary_format } else { b.format })) {
        Ok(f) => f,
        Err(h) => return h,
    };
    let bytes = fmt.bytes();
    if wfx != 0 {
        if (size as usize) < bytes.len() {
            return DSERR_INVALIDPARAM;
        }
        device::put(wfx, bytes);
    }
    if written != 0 {
        write_u32(written, bytes.len() as u32);
    }
    DS_OK
}

fn get_i32(this: u64, out: u64, f: impl FnOnce(&Buffer, &Device) -> Result<i32, u32>) -> u32 {
    if out == 0 {
        return DSERR_INVALIDPARAM;
    }
    match on(this, |b, d| f(b, d)) {
        Ok(v) => {
            write_u32(out, v as u32);
            DS_OK
        }
        Err(h) => h,
    }
}

extern "system" fn get_volume(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    get_i32(this, out, |b, d| {
        control(b, DSBCAPS_CTRLVOLUME)?;
        Ok(if b.primary { d.primary_volume } else { b.volume })
    })
}

extern "system" fn get_pan(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    get_i32(this, out, |b, d| {
        control(b, DSBCAPS_CTRLPAN)?;
        Ok(if b.primary { d.primary_pan } else { b.pan })
    })
}

extern "system" fn get_frequency(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    get_i32(this, out, |b, _| {
        if b.primary {
            return Err(DSERR_CONTROLUNAVAIL);
        }
        control(b, DSBCAPS_CTRLFREQUENCY)?;
        Ok(b.freq as i32)
    })
}

/// `GetStatus(LPDWORD)`: playing and looping; `DSBSTATUS_LOCSOFTWARE` for a
/// playing `DSBCAPS_LOCDEFER` buffer (Microsoft: set only for those). The
/// primary buffer plays looping once `Play` started it (inferred).
extern "system" fn get_status(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    get_i32(this, out, |b, d| {
        let s = if b.primary {
            if d.primary_playing { DSBSTATUS_PLAYING | DSBSTATUS_LOOPING } else { 0 }
        } else if b.playing {
            let looping = if b.voice.looping { DSBSTATUS_LOOPING } else { 0 };
            let soft = if b.flags & DSBCAPS_LOCDEFER != 0 { DSBSTATUS_LOCSOFTWARE } else { 0 };
            DSBSTATUS_PLAYING | looping | soft
        } else {
            0
        };
        Ok(s as i32)
    })
}

extern "system" fn initialize(this: Ptr, _ds: Ptr, _desc: Ptr) -> u32 {
    let this = nt_types::wide(this);
    answer(on(this, |_, _| Err(DSERR_ALREADYINITIALIZED)))
}

/// `Lock(DWORD offset, DWORD bytes, LPVOID *p1, LPDWORD n1, LPVOID *p2,
/// LPDWORD n2, DWORD flags)`: pointers into the buffer's data. With no
/// second pointer, only the first part (inferred).
#[allow(clippy::too_many_arguments)]
extern "system" fn lock(this: Ptr, offset: u32, bytes: u32, p1: Ptr, n1: Ptr, p2: Ptr, n2: Ptr, flags: u32) -> u32 {
    let this = nt_types::wide(this);
    let p1 = nt_types::wide(p1);
    let n1 = nt_types::wide(n1);
    let p2 = nt_types::wide(p2);
    let n2 = nt_types::wide(n2);
    if p1 == 0 || n1 == 0 {
        return DSERR_INVALIDPARAM;
    }
    let r = on(this, |b, d| {
        if b.primary {
            if d.level < DSSCL_WRITEPRIMARY {
                return Err(DSERR_PRIOLEVELNEEDED);
            }
            base::once(256, &[b"dsound: writing the primary buffer is not served (D818)"]);
            return Err(DSERR_UNSUPPORTED);
        }
        let (_, w) = cursors(b, d);
        Ok((b.addr, cursor::lock(b.size, offset, bytes, flags, w)?))
    });
    let (addr, reg) = match r {
        Ok(x) => x,
        Err(h) => return h,
    };
    write_ptr(p1, addr + u64::from(reg.first_offset));
    write_u32(n1, reg.first_len);
    if p2 != 0 {
        write_ptr(p2, if reg.second_len != 0 { addr } else { 0 });
    }
    if n2 != 0 {
        write_u32(n2, reg.second_len);
    }
    DS_OK
}

/// `Play(DWORD reserved, DWORD priority, DWORD flags)`. A nonzero reserved
/// word is `DSERR_INVALIDPARAM` (inferred: the page says it must be 0).
extern "system" fn play(this: Ptr, reserved: u32, priority: u32, flags: u32) -> u32 {
    let this = nt_types::wide(this);
    let r = on(this, |b, d| {
        let defer = b.flags & DSBCAPS_LOCDEFER != 0;
        if reserved != 0
            || flags & !(DSBPLAY_LOOPING | DSBPLAY_DEFER_ONLY) != 0
            || (!defer && (priority != 0 || flags & DSBPLAY_DEFER_ONLY != 0))
        {
            return Err(DSERR_INVALIDPARAM);
        }
        if b.primary {
            if flags & DSBPLAY_LOOPING == 0 {
                return Err(DSERR_INVALIDPARAM);
            }
            d.primary_playing = true;
        } else {
            if !b.playing {
                b.lag = 0;
            }
            b.playing = true;
            b.voice.looping = flags & DSBPLAY_LOOPING != 0;
        }
        Ok(if d.quit { 0 } else { d.wake })
    });
    match r {
        Ok(wake) => {
            if wake != 0 {
                k::SetEvent(wake);
            }
            DS_OK
        }
        Err(h) => h,
    }
}

extern "system" fn set_current_position(this: Ptr, pos: u32) -> u32 {
    let this = nt_types::wide(this);
    answer(on(this, |b, _| {
        if b.primary {
            return Err(DSERR_INVALIDCALL);
        }
        let frame = cursor::set_position(b.size, u32::from(b.format.block_align), pos)?;
        b.voice.set_frame(frame);
        b.lag = 0;
        Ok(())
    }))
}

/// `SetFormat(LPCWAVEFORMATEX)`: the primary buffer's format, kept for
/// `GetFormat`; the mix stays in the endpoint's format (inferred: since
/// Vista the primary format does not change the shared-mode stream).
extern "system" fn set_format(this: Ptr, wfx: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let wfx = nt_types::wide(wfx);
    let level = match on(this, |b, d| if b.primary { Ok(d.level) } else { Err(DSERR_INVALIDCALL) }) {
        Ok(l) => l,
        Err(h) => return h,
    };
    if wfx == 0 {
        return DSERR_INVALIDPARAM;
    }
    if level < DSSCL_PRIORITY {
        return DSERR_PRIOLEVELNEEDED;
    }
    let fmt = match read_format(wfx) {
        Ok(f) => f,
        Err(h) => return h,
    };
    answer(on(this, |_, d| {
        d.primary_format = fmt;
        Ok(())
    }))
}

extern "system" fn set_volume(this: Ptr, volume: i32) -> u32 {
    let this = nt_types::wide(this);
    answer(on(this, |b, d| {
        control(b, DSBCAPS_CTRLVOLUME)?;
        let v = gain::check_volume(volume)?;
        if b.primary {
            d.primary_volume = v;
        }
        b.volume = v;
        Ok(())
    }))
}

extern "system" fn set_pan(this: Ptr, pan: i32) -> u32 {
    let this = nt_types::wide(this);
    answer(on(this, |b, d| {
        control(b, DSBCAPS_CTRLPAN)?;
        let p = gain::check_pan(pan)?;
        if b.primary {
            d.primary_pan = p;
        }
        b.pan = p;
        Ok(())
    }))
}

extern "system" fn set_frequency(this: Ptr, freq: u32) -> u32 {
    let this = nt_types::wide(this);
    answer(on(this, |b, _| {
        if b.primary {
            return Err(DSERR_CONTROLUNAVAIL);
        }
        control(b, DSBCAPS_CTRLFREQUENCY)?;
        b.freq = gain::check_frequency(freq, b.format.rate)?;
        Ok(())
    }))
}

/// `Stop()`: the position goes back to the play cursor, what the endpoint
/// played, so the frames mixed but not yet heard play again at the next
/// `Play`.
extern "system" fn stop(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    answer(on(this, |b, d| {
        if b.primary {
            d.primary_playing = false;
            return Ok(());
        }
        if b.playing {
            let lag = lag_frames(b, d);
            let (played, _) = cursor::cursors(b.voice.frame(), lag, b.voice.frames, 1, true, b.voice.looping);
            b.voice.set_frame(played);
        }
        b.playing = false;
        b.lag = 0;
        Ok(())
    }))
}

/// `Unlock(LPVOID p1, DWORD n1, LPVOID p2, DWORD n2)`: each part must lie
/// in the buffer's data (inferred).
extern "system" fn unlock(this: Ptr, p1: Ptr, n1: u32, p2: Ptr, n2: u32) -> u32 {
    let this = nt_types::wide(this);
    let p1 = nt_types::wide(p1);
    let p2 = nt_types::wide(p2);
    answer(on(this, |b, _| {
        if b.primary {
            return Err(DSERR_INVALIDCALL);
        }
        let end = b.addr + u64::from(b.size);
        let inside = |p: u64, n: u32| p >= b.addr && p + u64::from(n) <= end;
        if p1 == 0 || !inside(p1, n1) || (p2 != 0 && !inside(p2, n2)) {
            return Err(DSERR_INVALIDPARAM);
        }
        Ok(())
    }))
}

extern "system" fn restore(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    answer(on(this, |_, _| Ok(())))
}

// ------------------------------------------------------------ IDirectSoundBuffer8

extern "system" fn set_fx(this: Ptr, count: u32, descs: Ptr, _results: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let descs = nt_types::wide(descs);
    answer(on(this, |b, _| {
        control(b, DSBCAPS_CTRLFX)?;
        if b.playing {
            return Err(DSERR_INVALIDCALL);
        }
        if count == 0 {
            return Ok(());
        }
        if descs == 0 {
            return Err(DSERR_INVALIDPARAM);
        }
        base::once(128, &[b"dsound: buffer effects (SetFX) are not served (D818)"]);
        Err(DSERR_UNSUPPORTED)
    }))
}

extern "system" fn acquire_resources(this: Ptr, _flags: u32, _count: u32, _results: Ptr) -> u32 {
    let this = nt_types::wide(this);
    answer(on(this, |b, _| if b.flags & DSBCAPS_LOCDEFER != 0 { Ok(()) } else { Err(DSERR_INVALIDCALL) }))
}

extern "system" fn get_object_in_path(this: Ptr, _guid: Ptr, _index: u32, _iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return DSERR_INVALIDPARAM;
    }
    write_ptr(out, 0);
    answer(on(this, |_, _| Err(DSERR_OBJECTNOTFOUND)))
}
