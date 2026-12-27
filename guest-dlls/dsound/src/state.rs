//! The DLL's state: one table for the process of the device objects and
//! the buffers, [`STATE`], under one SRW lock (D1336), which program
//! threads hold for one method and each mixing thread for one pass. A
//! method that only looks takes `STATE.read()`, one that changes something
//! `STATE.write()`; the entries are reached through the guard alone.
//!
//! **While a guard lives, touch no pointer of the program's and call no
//! code of its.** A bad pointer faults in the caller, whose handler would
//! run with the lock still held. The one exception is the object that a
//! method is called on, whose slot the lookup reads.
//!
//! **COM objects** (D688 rules 1 and 2): what the program holds is a
//! small process-heap block, an [`Object`]: its vtable and the slot of
//! the table it stands for. The block is reached only through `GuestPtr`
//! projections and freed when the object's last reference goes. Reference
//! counts, flags, formats and positions live in the table.
//!
//! **Lifetimes** (inferred: what Windows does with a buffer that outlives
//! its device object is not on file). Each buffer keeps its device's table
//! entry: the device object's last `Release` ends its mixing thread and
//! client, and its entry goes with its last buffer. A duplicate shares its
//! original's sound data, which goes with the last buffer that has it.

use core::marker::PhantomData;
use core::mem::offset_of;

use alloc::boxed::Box;
use alloc::vec::Vec;
use ds::format::Format;
use ds::hr::DSERR_UNINITIALIZED;
use ds::mix::Voice;
use guest_common::com::{IAudioClient, IAudioRenderClient};
use nt_types::Ptr;

use crate::Handle;
use crate::imports::{HeapBlock, ProcessHeap, RwLock};
use crate::ptr::GuestPtr;

/// The most device objects and buffers alive at once (Windows has no such
/// bound; a creation past it answers `DSERR_OUTOFMEMORY` with a log line).
pub const MAX_DEVICES: usize = 16;
pub const MAX_BUFFERS: usize = 1024;

/// A COM object the program holds: a zeroed process-heap block whose address
/// is its interface pointer (`IDirectSound8` or `IDirectSoundBuffer8`, each
/// object one interface pointer for all the interfaces it answers), its
/// vtable first. Reached only through `GuestPtr` projections (D688 rule 1).
/// `T` is the table entry it stands for: a [`Device`] or a [`Buffer`].
#[repr(C)]
pub struct Object<T> {
    vtbl: Ptr,
    /// The table slot it stands for.
    slot: Ptr,
    entry: PhantomData<fn() -> T>,
}

/// The program can see the block's size (D688 rule 3).
const _: () = assert!(size_of::<DeviceObject>() == 2 * size_of::<Ptr>());

pub type DeviceObject = Object<Device>;
pub type BufferObject = Object<Buffer>;

/// A new object with `vtbl` for slot `slot`; `None` without memory.
pub fn new_object<T>(vtbl: u64, slot: usize) -> Option<GuestPtr<Object<T>>> {
    let block = HeapBlock::new_zeroed(size_of::<Object<T>>() as u64)?;
    let o = GuestPtr::<Object<T>>::new(block.into_raw());
    o.project(offset_of!(Object<T>, vtbl), |o| o.vtbl).write(nt_types::narrow(vtbl));
    o.project(offset_of!(Object<T>, slot), |o| o.slot).write(slot as Ptr);
    Some(o)
}

/// Free an object's block (its last reference went).
pub fn free_object<T>(obj: GuestPtr<Object<T>>) {
    drop(HeapBlock::from_raw(obj.addr()));
}

/// The slot the object `this` names.
pub fn slot_of<T>(this: GuestPtr<Object<T>>) -> usize {
    this.project(offset_of!(Object<T>, slot), |o| o.slot).read() as usize
}

/// The address of the object's vtable, which tells one kind from another.
pub fn vtbl_of<T>(obj: GuestPtr<Object<T>>) -> u64 {
    nt_types::wide(obj.project(offset_of!(Object<T>, vtbl), |o| o.vtbl).read())
}

/// A device object.
pub struct Device {
    /// Its COM block.
    pub obj: GuestPtr<DeviceObject>,
    /// The program's references; at 0 the object is gone for the program.
    pub refs: u32,
    /// Made by `DirectSoundCreate8`: it answers `IDirectSound8`, and its
    /// buffers `IDirectSoundBuffer8`.
    pub ds8: bool,
    /// `DirectSoundCreate` made it, or `Initialize` was called on it: until
    /// then its methods answer `DSERR_UNINITIALIZED` (D1188).
    pub initialized: bool,
    /// The buffers that name it.
    pub buffers: u32,
    /// The cooperative level (0 before any `SetCooperativeLevel`).
    pub level: u32,
    /// The primary buffer's slot, while one exists.
    pub primary: Option<usize>,
    /// The primary buffer's format, and whether it plays (kept on the
    /// device: the primary buffer is the device's output).
    pub primary_format: Format,
    pub primary_playing: bool,
    /// The primary buffer's volume and pan, applied to the whole mix.
    pub primary_volume: i32,
    pub primary_pan: i32,
    /// The endpoint stream: client, render client, its buffer in frames,
    /// its rate and channels.
    pub client: GuestPtr<IAudioClient>,
    pub render: GuestPtr<IAudioRenderClient>,
    pub capacity: u32,
    pub rate: u32,
    pub channels: u16,
    /// The endpoint's own channel count (for `GetSpeakerConfig`).
    pub endpoint_channels: u16,
    pub started: bool,
    /// The endpoint went (`AUDCLNT_E_DEVICE_INVALIDATED`): no more passes.
    pub lost: bool,
    /// The last `Release` asked the thread to end.
    pub quit: bool,
    /// Frames written to the endpoint (the primary buffer's position).
    pub mixed: u64,
    /// The pass's mix and source frames, kept between passes.
    pub mix: Vec<f32, ProcessHeap>,
    pub scratch: Vec<u8, ProcessHeap>,
    /// The thread, its wake event, the client's buffer event, and the
    /// event and result of its start (1 ready, 2 failed).
    pub thread: Handle,
    pub wake: Handle,
    pub buf_event: Handle,
    pub ready_event: Handle,
    pub ready: u32,
    pub ready_hr: u32,
}

/// A buffer.
pub struct Buffer {
    /// Its COM block.
    pub obj: GuestPtr<BufferObject>,
    pub refs: u32,
    pub device: usize,
    pub primary: bool,
    /// Its device was made by `DirectSoundCreate8`.
    pub ds8: bool,
    /// `DSBUFFERDESC.dwFlags`.
    pub flags: u32,
    pub format: Format,
    /// Its sound data's slot in [`State::data`] (secondary buffers).
    pub data: usize,
    /// The first of its `size` bytes of sound data (NULL for the primary
    /// buffer).
    pub sound: GuestPtr<u8>,
    pub size: u32,
    pub voice: Voice,
    pub playing: bool,
    /// The endpoint frames of it still queued at the endpoint after the
    /// last pass, at most the endpoint buffer's (its play cursor trails
    /// its position by them, `ds::cursor`).
    pub lag: u32,
    pub volume: i32,
    pub pan: i32,
    pub freq: u32,
}

/// Sound data, shared by a buffer and its duplicates.
pub struct Data {
    pub block: HeapBlock,
    pub refs: u32,
}

pub struct State {
    pub devices: [Option<Box<Device, ProcessHeap>>; MAX_DEVICES],
    pub buffers: [Option<Box<Buffer, ProcessHeap>>; MAX_BUFFERS],
    pub data: [Option<Data>; MAX_BUFFERS],
}

pub static STATE: RwLock<State> = RwLock::new(State {
    devices: [const { None }; MAX_DEVICES],
    buffers: [const { None }; MAX_BUFFERS],
    data: [const { None }; MAX_BUFFERS],
});

impl Device {
    /// Whether the program still holds this device object as `this`.
    fn is(&self, this: GuestPtr<DeviceObject>) -> bool {
        self.obj == this && self.refs != 0
    }

    fn initialized(&self) -> Result<(), u32> {
        if self.initialized { Ok(()) } else { Err(DSERR_UNINITIALIZED) }
    }
}

impl Buffer {
    /// Whether the program still holds this buffer as `this`.
    fn is(&self, this: GuestPtr<BufferObject>) -> bool {
        self.obj == this && self.refs != 0
    }
}

/// Each lookup by an object answers `DSERR_UNINITIALIZED` when the program
/// holds no such object (inferred).
impl State {
    /// The entry in slot `slot`, whether or not the program still holds it.
    pub fn device_at(&mut self, slot: usize) -> Option<&mut Device> {
        self.devices.get_mut(slot)?.as_deref_mut()
    }

    /// The live device object `this` is, initialized or not.
    pub fn any_device(&mut self, this: GuestPtr<DeviceObject>) -> Result<&mut Device, u32> {
        self.device_at(slot_of(this)).filter(|d| d.is(this)).ok_or(DSERR_UNINITIALIZED)
    }

    /// The initialized device object `this` is.
    pub fn device(&self, this: GuestPtr<DeviceObject>) -> Result<&Device, u32> {
        let d = self.devices.get(slot_of(this)).and_then(|d| d.as_deref()).filter(|d| d.is(this));
        let d = d.ok_or(DSERR_UNINITIALIZED)?;
        d.initialized()?;
        Ok(d)
    }

    /// [`device`](Self::device), to change it.
    pub fn device_mut(&mut self, this: GuestPtr<DeviceObject>) -> Result<&mut Device, u32> {
        let d = self.any_device(this)?;
        d.initialized()?;
        Ok(d)
    }

    /// The live buffer `this` is, and its device.
    pub fn buffer(&self, this: GuestPtr<BufferObject>) -> Result<(&Buffer, &Device), u32> {
        let b = self.buffers.get(slot_of(this)).and_then(|b| b.as_deref()).filter(|b| b.is(this));
        let b = b.ok_or(DSERR_UNINITIALIZED)?;
        let d = self.devices.get(b.device).and_then(|d| d.as_deref()).ok_or(DSERR_UNINITIALIZED)?;
        Ok((b, d))
    }

    /// [`buffer`](Self::buffer), to change them.
    pub fn buffer_mut(&mut self, this: GuestPtr<BufferObject>) -> Result<(&mut Buffer, &mut Device), u32> {
        let State { devices, buffers, .. } = self;
        let b = buffers.get_mut(slot_of(this)).and_then(|b| b.as_deref_mut()).filter(|b| b.is(this));
        let b = b.ok_or(DSERR_UNINITIALIZED)?;
        let d = devices.get_mut(b.device).and_then(|d| d.as_deref_mut()).ok_or(DSERR_UNINITIALIZED)?;
        Ok((b, d))
    }

    /// Free device `d`'s entry if nothing holds it any more; the object's
    /// block and the events go with it.
    pub fn reap_device(&mut self, d: usize) {
        let Some(dev) = self.devices[d].as_deref() else { return };
        if dev.refs != 0 || dev.buffers != 0 || !dev.thread.is_null() {
            return;
        }
        if let Some(dev) = self.devices[d].take() {
            free_object(dev.obj);
        }
    }
}
