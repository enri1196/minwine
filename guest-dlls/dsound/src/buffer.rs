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

use core::ffi::c_void;
use core::sync::atomic::{AtomicU64, Ordering};

use ds::cursor;
use ds::desc::{self, Kind};
use ds::flags::*;
use ds::format::{self, EXTENSIBLE_CB, Format, WAVE_FORMAT_EXTENSIBLE};
use ds::gain;
use ds::guid::{self as dg, Guid};
use ds::hr::*;
use ds::mix::{self, Voice};
use guest_common::com::IUnknown;
use guest_common::field;
use nt_types::abi::{
    DsBufferDesc, DsbCaps, IDirectSoundBuffer8Vtbl, IUnknownVtbl, Plain, WaveFormatEx, WaveFormatExtensible,
};

use crate::Handle;
use crate::base::answer;
use crate::imports::{self as k, HeapBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr, Pod};
use crate::state::{self, Buffer, BufferObject, Data, Device, DeviceObject, STATE, State, slot_of};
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

/// The format at the program's `wfx`: its `WAVEFORMATEX`, and the
/// `WAVEFORMATEXTENSIBLE` it starts when it says it is one.
fn read_format(wfx: GuestPtr<WaveFormatEx>) -> Result<Format, u32> {
    let mut b = [0u8; WaveFormatExtensible::SIZE];
    ptr::read_bytes_into(wfx.cast(), &mut b[..WaveFormatEx::SIZE]);
    let head = WaveFormatEx::read_from(&b).ok_or(DSERR_INVALIDPARAM)?;
    let (tag, cb) = (head.format_tag, head.cb_size);
    let ext = if tag == WAVE_FORMAT_EXTENSIBLE && cb >= EXTENSIBLE_CB {
        ptr::read_bytes_into(wfx.cast(), &mut b);
        WaveFormatExtensible::read_from(&b)
    } else {
        None
    };
    format::parse(&head, ext.as_ref())
}

/// `CreateSoundBuffer` of the device `this` with the description at
/// `desc`: the new buffer's object.
pub fn create(this: GuestPtr<DeviceObject>, desc: GuestPtr<DsBufferDesc>) -> Result<GuestPtr<BufferObject>, u32> {
    let size = field!(desc, DsBufferDesc.size).read();
    if !desc::size_ok(size) {
        return Err(DSERR_INVALIDPARAM);
    }
    let d = DsBufferDesc {
        size,
        flags: field!(desc, DsBufferDesc.flags).read(),
        buffer_bytes: field!(desc, DsBufferDesc.buffer_bytes).read(),
        reserved: field!(desc, DsBufferDesc.reserved).read(),
        wfx_format: field!(desc, DsBufferDesc.wfx_format).read(),
        ..DsBufferDesc::default()
    };
    match desc::check(&d)? {
        Kind::Primary => primary(this, d.flags),
        Kind::Secondary => {
            let fmt = read_format(GuestPtr::new(nt_types::wide(d.wfx_format)))?;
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
fn insert(st: &mut State, slot: usize, mut b: Buffer) -> Result<GuestPtr<BufferObject>, u32> {
    let obj = state::new_object(VTBL.load(Ordering::Acquire), slot).ok_or_else(full)?;
    b.obj = obj;
    let d = b.device;
    match guest_common::try_box!(b, ProcessHeap::new()) {
        Ok(boxed) => {
            st.buffers[slot] = Some(boxed);
            if let Some(dev) = st.device_at(d) {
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

fn secondary(this: GuestPtr<DeviceObject>, flags: u32, bytes: u32, fmt: Format) -> Result<GuestPtr<BufferObject>, u32> {
    let block = HeapBlock::new(u64::from(bytes)).ok_or_else(full)?;
    ptr::fill(block.addr(), u64::from(bytes), fmt.sample.silence());
    let mut st = STATE.write();
    let ds8 = st.any_device(this)?.ds8;
    let (slot, data) = free_slots(&st).ok_or_else(full)?;
    let b = Buffer {
        obj: GuestPtr::null(),
        refs: 1,
        device: slot_of(this),
        primary: false,
        ds8,
        flags,
        format: fmt,
        data,
        sound: GuestPtr::new(block.addr()),
        size: bytes,
        voice: Voice::new(bytes / u32::from(fmt.block_align)),
        playing: false,
        lag: 0,
        volume: 0,
        pan: 0,
        freq: fmt.rate,
    };
    let obj = insert(&mut st, slot, b)?;
    st.data[data] = Some(Data { block, refs: 1 });
    Ok(obj)
}

/// The primary buffer: the device's one object, made at the first call and
/// given again, with a reference more, while it exists (inferred).
fn primary(this: GuestPtr<DeviceObject>, flags: u32) -> Result<GuestPtr<BufferObject>, u32> {
    let mut st = STATE.write();
    let d = st.any_device(this)?;
    let (ds8, existing, fmt, volume, pan) = (d.ds8, d.primary, d.primary_format, d.primary_volume, d.primary_pan);
    if let Some(p) = existing
        && let Some(b) = st.buffers[p].as_deref_mut()
    {
        b.refs += 1;
        return Ok(b.obj);
    }
    let (slot, _) = free_slots(&st).ok_or_else(full)?;
    let b = Buffer {
        obj: GuestPtr::null(),
        refs: 1,
        device: slot_of(this),
        primary: true,
        ds8,
        flags,
        format: fmt,
        data: usize::MAX,
        sound: GuestPtr::null(),
        size: 0,
        voice: Voice::new(0),
        playing: false,
        lag: 0,
        volume,
        pan,
        freq: 0,
    };
    let obj = insert(&mut st, slot, b)?;
    st.any_device(this)?.primary = Some(slot);
    Ok(obj)
}

/// `DuplicateSoundBuffer` of `original` on the device `this`: a buffer on
/// the same data, stopped at its start, with the original's flags, format,
/// volume, pan and frequency (Microsoft: "initially stopped", sharing the
/// memory; the copied settings are inferred). Not the primary buffer, nor
/// one with `DSBCAPS_CTRLFX` (`DSERR_INVALIDCALL`).
pub fn duplicate(
    this: GuestPtr<DeviceObject>,
    original: GuestPtr<BufferObject>,
) -> Result<GuestPtr<BufferObject>, u32> {
    if state::vtbl_of(original) != VTBL.load(Ordering::Acquire) {
        return Err(DSERR_INVALIDPARAM);
    }
    let mut st = STATE.write();
    st.any_device(this)?;
    let (o, _) = st.buffer(original).map_err(|_| DSERR_INVALIDPARAM)?;
    if o.primary || o.flags & DSBCAPS_CTRLFX != 0 {
        return Err(DSERR_INVALIDCALL);
    }
    let mut voice = Voice::new(o.voice.frames);
    voice.looping = false;
    let b = Buffer {
        obj: GuestPtr::null(),
        refs: 1,
        device: o.device,
        primary: false,
        ds8: o.ds8,
        flags: o.flags,
        format: o.format,
        data: o.data,
        sound: o.sound,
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
    let obj = insert(&mut st, slot, b)?;
    if let Some(d) = st.data[data].as_mut() {
        d.refs += 1;
    }
    Ok(obj)
}

// ------------------------------------------------------------ helpers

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

extern "system" fn qi(this: GuestPtr<BufferObject>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    if out.is_null() {
        return E_POINTER;
    }
    let want = iid.read();
    let h = answer(|| {
        let mut state = STATE.write();
        let (b, _) = state.buffer_mut(this)?;
        let known = want == dg::IID_IUNKNOWN
            || want == dg::IID_IDIRECTSOUNDBUFFER
            || (b.ds8 && !b.primary && want == dg::IID_IDIRECTSOUNDBUFFER8);
        if !known {
            return Err(DSERR_NOINTERFACE);
        }
        b.refs += 1;
        Ok(())
    });
    if h == DSERR_NOINTERFACE {
        if want == dg::IID_IDIRECTSOUNDNOTIFY {
            base::once(32, &[b"dsound: IDirectSoundNotify is not served (D818)"]);
        } else if want == dg::IID_IDIRECTSOUND3DBUFFER || want == dg::IID_IDIRECTSOUND3DLISTENER {
            base::once(64, &[b"dsound: IDirectSound3DBuffer and IDirectSound3DListener are not served (D818)"]);
        }
    }
    out.write(if h == DS_OK { this.cast() } else { GuestPtr::null() });
    h
}

extern "system" fn add_ref(this: GuestPtr<BufferObject>) -> u32 {
    let mut state = STATE.write();
    let Ok((b, _)) = state.buffer_mut(this) else { return 0 };
    b.refs += 1;
    b.refs
}

extern "system" fn release(this: GuestPtr<BufferObject>) -> u32 {
    let mut st = STATE.write();
    let Ok((b, _)) = st.buffer_mut(this) else { return 0 };
    b.refs -= 1;
    if b.refs != 0 {
        return b.refs;
    }
    let s = slot_of(this);
    let Some(b) = st.buffers[s].take() else { return 0 };
    let d = b.device;
    if b.primary {
        if let Some(dev) = st.device_at(d)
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
    if let Some(dev) = st.device_at(d) {
        dev.buffers -= 1;
    }
    state::free_object(b.obj);
    st.reap_device(d);
    0
}

// ------------------------------------------------------------ IDirectSoundBuffer

/// `GetCaps(LPDSBCAPS)`: `dwSize` must be 20.
extern "system" fn get_caps(this: GuestPtr<BufferObject>, caps: GuestPtr<DsbCaps>) -> u32 {
    answer(|| {
        if caps.is_null() {
            return Err(DSERR_INVALIDPARAM);
        }
        let c = {
            let state = STATE.read();
            let (b, d) = state.buffer(this)?;
            DsbCaps {
                size: DsbCaps::SIZE as u32,
                flags: desc::reported(b.flags),
                buffer_bytes: if b.primary { primary_size(d) } else { b.size },
                ..Default::default()
            }
        };
        if field!(caps, DsbCaps.size).read() != DsbCaps::SIZE as u32 {
            return Err(DSERR_INVALIDPARAM);
        }
        base::put(caps, &c);
        Ok(())
    })
}

/// `GetCurrentPosition(LPDWORD play, LPDWORD write)`; either may be NULL,
/// not both (inferred).
extern "system" fn get_current_position(
    this: GuestPtr<BufferObject>,
    play: GuestPtr<u32>,
    write: GuestPtr<u32>,
) -> u32 {
    answer(|| {
        if play.is_null() && write.is_null() {
            return Err(DSERR_INVALIDPARAM);
        }
        let (p, w) = {
            let state = STATE.read();
            let (b, d) = state.buffer(this)?;
            if b.primary { primary_cursors(d) } else { cursors(b, d) }
        };
        if !play.is_null() {
            play.write(p);
        }
        if !write.is_null() {
            write.write(w);
        }
        Ok(())
    })
}

/// `GetFormat(LPWAVEFORMATEX, DWORD size, LPDWORD written)`: with no
/// format pointer, only the size it takes (Microsoft).
extern "system" fn get_format(
    this: GuestPtr<BufferObject>,
    wfx: GuestPtr<WaveFormatEx>,
    size: u32,
    written: GuestPtr<u32>,
) -> u32 {
    answer(|| {
        if wfx.is_null() && written.is_null() {
            return Err(DSERR_INVALIDPARAM);
        }
        let fmt = {
            let state = STATE.read();
            let (b, d) = state.buffer(this)?;
            if b.primary { d.primary_format } else { b.format }
        };
        let bytes = fmt.bytes();
        if !wfx.is_null() {
            if (size as usize) < bytes.len() {
                return Err(DSERR_INVALIDPARAM);
            }
            ptr::write_bytes(wfx.cast(), bytes);
        }
        if !written.is_null() {
            written.write(bytes.len() as u32);
        }
        Ok(())
    })
}

/// A method that stores one value at `out`: the one `f` takes from the
/// buffer and its device.
fn get<T: Pod>(
    this: GuestPtr<BufferObject>,
    out: GuestPtr<T>,
    f: impl FnOnce(&Buffer, &Device) -> Result<T, u32>,
) -> u32 {
    answer(|| {
        if out.is_null() {
            return Err(DSERR_INVALIDPARAM);
        }
        let v = {
            let state = STATE.read();
            let (b, d) = state.buffer(this)?;
            f(b, d)?
        };
        out.write(v);
        Ok(())
    })
}

extern "system" fn get_volume(this: GuestPtr<BufferObject>, out: GuestPtr<i32>) -> u32 {
    get(this, out, |b, d| {
        control(b, DSBCAPS_CTRLVOLUME)?;
        Ok(if b.primary { d.primary_volume } else { b.volume })
    })
}

extern "system" fn get_pan(this: GuestPtr<BufferObject>, out: GuestPtr<i32>) -> u32 {
    get(this, out, |b, d| {
        control(b, DSBCAPS_CTRLPAN)?;
        Ok(if b.primary { d.primary_pan } else { b.pan })
    })
}

extern "system" fn get_frequency(this: GuestPtr<BufferObject>, out: GuestPtr<u32>) -> u32 {
    get(this, out, |b, _| {
        if b.primary {
            return Err(DSERR_CONTROLUNAVAIL);
        }
        control(b, DSBCAPS_CTRLFREQUENCY)?;
        Ok(b.freq)
    })
}

/// `GetStatus(LPDWORD)`: playing and looping; `DSBSTATUS_LOCSOFTWARE` for a
/// playing `DSBCAPS_LOCDEFER` buffer (Microsoft: set only for those). The
/// primary buffer plays looping once `Play` started it (inferred).
extern "system" fn get_status(this: GuestPtr<BufferObject>, out: GuestPtr<u32>) -> u32 {
    get(this, out, |b, d| {
        Ok(if b.primary {
            if d.primary_playing { DSBSTATUS_PLAYING | DSBSTATUS_LOOPING } else { 0 }
        } else if b.playing {
            let looping = if b.voice.looping { DSBSTATUS_LOOPING } else { 0 };
            let soft = if b.flags & DSBCAPS_LOCDEFER != 0 { DSBSTATUS_LOCSOFTWARE } else { 0 };
            DSBSTATUS_PLAYING | looping | soft
        } else {
            0
        })
    })
}

extern "system" fn initialize(
    this: GuestPtr<BufferObject>,
    _device: GuestPtr<DeviceObject>,
    _desc: GuestPtr<DsBufferDesc>,
) -> u32 {
    answer(|| {
        STATE.read().buffer(this)?;
        Err(DSERR_ALREADYINITIALIZED)
    })
}

/// `Lock(DWORD offset, DWORD bytes, LPVOID *p1, LPDWORD n1, LPVOID *p2,
/// LPDWORD n2, DWORD flags)`: pointers into the buffer's data. With no
/// second pointer, only the first part (inferred).
#[allow(clippy::too_many_arguments)]
extern "system" fn lock(
    this: GuestPtr<BufferObject>,
    offset: u32,
    bytes: u32,
    p1: GuestPtr<GuestPtr<u8>>,
    n1: GuestPtr<u32>,
    p2: GuestPtr<GuestPtr<u8>>,
    n2: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    answer(|| {
        if p1.is_null() || n1.is_null() {
            return Err(DSERR_INVALIDPARAM);
        }
        let (sound, reg) = {
            let state = STATE.read();
            let (b, d) = state.buffer(this)?;
            if b.primary {
                if d.level < DSSCL_WRITEPRIMARY {
                    return Err(DSERR_PRIOLEVELNEEDED);
                }
                base::once(256, &[b"dsound: writing the primary buffer is not served (D818)"]);
                return Err(DSERR_UNSUPPORTED);
            }
            let (_, w) = cursors(b, d);
            (b.sound, cursor::lock(b.size, offset, bytes, flags, w)?)
        };
        p1.write(sound.add(reg.first_offset as usize));
        n1.write(reg.first_len);
        if !p2.is_null() {
            p2.write(if reg.second_len != 0 { sound } else { GuestPtr::null() });
        }
        if !n2.is_null() {
            n2.write(reg.second_len);
        }
        Ok(())
    })
}

/// `Play(DWORD reserved, DWORD priority, DWORD flags)`. A nonzero reserved
/// word is `DSERR_INVALIDPARAM` (inferred: the page says it must be 0).
extern "system" fn play(this: GuestPtr<BufferObject>, reserved: u32, priority: u32, flags: u32) -> u32 {
    answer(|| {
        let wake = {
            let mut state = STATE.write();
            let (b, d) = state.buffer_mut(this)?;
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
            if d.quit { Handle::NULL } else { d.wake }
        };
        if !wake.is_null() {
            k::SetEvent(wake);
        }
        Ok(())
    })
}

extern "system" fn set_current_position(this: GuestPtr<BufferObject>, pos: u32) -> u32 {
    answer(|| {
        let mut state = STATE.write();
        let (b, _) = state.buffer_mut(this)?;
        if b.primary {
            return Err(DSERR_INVALIDCALL);
        }
        let frame = cursor::set_position(b.size, u32::from(b.format.block_align), pos)?;
        b.voice.set_frame(frame);
        b.lag = 0;
        Ok(())
    })
}

/// `SetFormat(LPCWAVEFORMATEX)`: the primary buffer's format, kept for
/// `GetFormat`; the mix stays in the endpoint's format (inferred: since
/// Vista the primary format does not change the shared-mode stream).
extern "system" fn set_format(this: GuestPtr<BufferObject>, wfx: GuestPtr<WaveFormatEx>) -> u32 {
    answer(|| {
        let level = {
            let state = STATE.read();
            let (b, d) = state.buffer(this)?;
            if !b.primary {
                return Err(DSERR_INVALIDCALL);
            }
            d.level
        };
        if wfx.is_null() {
            return Err(DSERR_INVALIDPARAM);
        }
        if level < DSSCL_PRIORITY {
            return Err(DSERR_PRIOLEVELNEEDED);
        }
        let fmt = read_format(wfx)?;
        let mut state = STATE.write();
        let (_, d) = state.buffer_mut(this)?;
        d.primary_format = fmt;
        Ok(())
    })
}

extern "system" fn set_volume(this: GuestPtr<BufferObject>, volume: i32) -> u32 {
    answer(|| {
        let mut state = STATE.write();
        let (b, d) = state.buffer_mut(this)?;
        control(b, DSBCAPS_CTRLVOLUME)?;
        let v = gain::check_volume(volume)?;
        if b.primary {
            d.primary_volume = v;
        }
        b.volume = v;
        Ok(())
    })
}

extern "system" fn set_pan(this: GuestPtr<BufferObject>, pan: i32) -> u32 {
    answer(|| {
        let mut state = STATE.write();
        let (b, d) = state.buffer_mut(this)?;
        control(b, DSBCAPS_CTRLPAN)?;
        let p = gain::check_pan(pan)?;
        if b.primary {
            d.primary_pan = p;
        }
        b.pan = p;
        Ok(())
    })
}

extern "system" fn set_frequency(this: GuestPtr<BufferObject>, freq: u32) -> u32 {
    answer(|| {
        let mut state = STATE.write();
        let (b, _) = state.buffer_mut(this)?;
        if b.primary {
            return Err(DSERR_CONTROLUNAVAIL);
        }
        control(b, DSBCAPS_CTRLFREQUENCY)?;
        b.freq = gain::check_frequency(freq, b.format.rate)?;
        Ok(())
    })
}

/// `Stop()`: the position goes back to the play cursor, what the endpoint
/// played, so the frames mixed but not yet heard play again at the next
/// `Play`.
extern "system" fn stop(this: GuestPtr<BufferObject>) -> u32 {
    answer(|| {
        let mut state = STATE.write();
        let (b, d) = state.buffer_mut(this)?;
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
    })
}

/// `Unlock(LPVOID p1, DWORD n1, LPVOID p2, DWORD n2)`: each part must lie
/// in the buffer's data (inferred).
extern "system" fn unlock(this: GuestPtr<BufferObject>, p1: GuestPtr<u8>, n1: u32, p2: GuestPtr<u8>, n2: u32) -> u32 {
    answer(|| {
        let state = STATE.read();
        let (b, _) = state.buffer(this)?;
        if b.primary {
            return Err(DSERR_INVALIDCALL);
        }
        let start = b.sound.addr();
        let end = start + u64::from(b.size);
        let inside = |p: GuestPtr<u8>, n: u32| p.addr() >= start && p.addr() + u64::from(n) <= end;
        if p1.is_null() || !inside(p1, n1) || (!p2.is_null() && !inside(p2, n2)) {
            return Err(DSERR_INVALIDPARAM);
        }
        Ok(())
    })
}

extern "system" fn restore(this: GuestPtr<BufferObject>) -> u32 {
    answer(|| STATE.read().buffer(this).map(|_| ()))
}

// ------------------------------------------------------------ IDirectSoundBuffer8

/// `SetFX(DWORD count, LPDSEFFECTDESC, LPDWORD results)`.
extern "system" fn set_fx(
    this: GuestPtr<BufferObject>,
    count: u32,
    descs: GuestPtr<c_void>,
    _results: GuestPtr<u32>,
) -> u32 {
    answer(|| {
        let state = STATE.read();
        let (b, _) = state.buffer(this)?;
        control(b, DSBCAPS_CTRLFX)?;
        if b.playing {
            return Err(DSERR_INVALIDCALL);
        }
        if count == 0 {
            return Ok(());
        }
        if descs.is_null() {
            return Err(DSERR_INVALIDPARAM);
        }
        base::once(128, &[b"dsound: buffer effects (SetFX) are not served (D818)"]);
        Err(DSERR_UNSUPPORTED)
    })
}

extern "system" fn acquire_resources(
    this: GuestPtr<BufferObject>,
    _flags: u32,
    _count: u32,
    _results: GuestPtr<u32>,
) -> u32 {
    answer(|| {
        let state = STATE.read();
        let (b, _) = state.buffer(this)?;
        if b.flags & DSBCAPS_LOCDEFER != 0 { Ok(()) } else { Err(DSERR_INVALIDCALL) }
    })
}

extern "system" fn get_object_in_path(
    this: GuestPtr<BufferObject>,
    _class: GuestPtr<Guid>,
    _index: u32,
    _iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    answer(|| {
        if out.is_null() {
            return Err(DSERR_INVALIDPARAM);
        }
        out.write(GuestPtr::null());
        STATE.read().buffer(this)?;
        Err(DSERR_OBJECTNOTFOUND)
    })
}
