//! The DLL's state: one table for the process of the device objects and
//! the buffers, under one SRW lock ([`crate::ptr::Locked`]), which program
//! threads hold for one method and each mixing thread for one pass.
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

use alloc::boxed::Box;
use alloc::vec::Vec;
use ds::format::Format;
use ds::mix::Voice;
use guest_common::field;
use nt_types::Ptr;

use crate::imports::{HeapBlock, ProcessHeap};
use crate::ptr::{GuestPtr, Locked};

/// The most device objects and buffers alive at once (Windows has no such
/// bound; a creation past it answers `DSERR_OUTOFMEMORY` with a log line).
pub const MAX_DEVICES: usize = 16;
pub const MAX_BUFFERS: usize = 1024;

nt_types::abi_struct! {
    #[layout(size = 16, x86 = 8, no_padding)]
    /// A COM object the program holds: a zeroed process-heap block whose address is its interface pointer (`IDirectSound8` or
    /// `IDirectSoundBuffer8`, each object one interface pointer for all the
    /// interfaces it answers), its vtable first. Reached only through
    /// `GuestPtr` projections (D688 rule 1).
    #[repr(C)]
    pub struct Object {
        pub vtbl: Ptr = 0 | 0,
        /// The table slot it stands for.
        pub slot: Ptr = 8 | 4,
    }
}

/// A new object with `vtbl` for slot `slot`; 0 without memory.
pub fn new_object(vtbl: u64, slot: usize) -> u64 {
    HeapBlock::new_zeroed(size_of::<Object>() as u64).map_or(0, |b| {
        let o = GuestPtr::<Object>::new(b.addr());
        field!(o, Object.vtbl).write(nt_types::narrow(vtbl));
        field!(o, Object.slot).write(slot as Ptr);
        b.into_raw()
    })
}

/// Free an object's block (its last reference went).
pub fn free_object(obj: u64) {
    drop(HeapBlock::from_raw(obj));
}

/// The slot the object `this` names.
pub fn slot_of(this: u64) -> usize {
    field!(GuestPtr::<Object>::new(this), Object.slot).read() as usize
}

/// A device object.
pub struct Device {
    /// Its COM block.
    pub obj: u64,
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
    pub client: u64,
    pub render: u64,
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
    pub thread: u64,
    pub wake: u64,
    pub buf_event: u64,
    pub ready_event: u64,
    pub ready: u32,
    pub ready_hr: u32,
}

/// A buffer.
pub struct Buffer {
    pub obj: u64,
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
    pub addr: u64,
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

static STATE: Locked<State> = Locked::new();

/// Make the table (at attach); false without memory.
pub fn init() -> bool {
    STATE.init(State {
        devices: [const { None }; MAX_DEVICES],
        buffers: [const { None }; MAX_BUFFERS],
        data: [const { None }; MAX_BUFFERS],
    })
}

/// Run `f` on the table under its lock. Never call out of the DLL to the
/// program inside `f`.
pub fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(f)
}

impl State {
    /// The live device object `this` is (one the program still holds).
    pub fn device(&mut self, this: u64) -> Option<&mut Device> {
        let s = slot_of(this);
        self.devices.get_mut(s)?.as_deref_mut().filter(|d| d.obj == this && d.refs != 0)
    }

    /// The live buffer `this` is.
    pub fn buffer(&mut self, this: u64) -> Option<&mut Buffer> {
        let s = slot_of(this);
        self.buffers.get_mut(s)?.as_deref_mut().filter(|b| b.obj == this && b.refs != 0)
    }

    /// Free device `d`'s entry if nothing holds it any more; the object's
    /// block and the events go with it.
    pub fn reap_device(&mut self, d: usize) {
        let Some(dev) = self.devices[d].as_deref() else { return };
        if dev.refs != 0 || dev.buffers != 0 || dev.thread != 0 {
            return;
        }
        if let Some(dev) = self.devices[d].take() {
            free_object(dev.obj);
        }
    }
}
