//! The DirectInput objects' shared shape (D460): one heap block with a W
//! and an A interface pointer, one reference count for both, IUnknown the
//! W pointer, and QueryInterface answering only the object's own
//! generation.
//!
//! Layout: the W vtable at 0 (the W pointer), the A vtable at 8 (the A
//! pointer), the reference count at 16, the kind at 20, the state at 24
//! (an IDirectInput object: 1 once initialized; a device: its host id, 0
//! while uninitialized), the version at 28.

use core::sync::atomic::{AtomicU64, Ordering};

use nt_types::window::dinput as sel;

use crate::base::Guid;
use crate::base::{self, E_NOINTERFACE, E_POINTER, S_OK, read_guid};
use crate::guid;
use crate::imports::HeapBlock;
use crate::ptr::{self, read_u32, read_u64, write_u32, write_u64};

pub const VT_A: u64 = 8;
const REFS: u64 = 16;
const KIND: u64 = 20;
pub const STATE: u64 = 24;
pub const VERSION: u64 = 28;
const SIZE: u64 = 32;

/// What an object is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Kind {
    /// IDirectInput8 (dinput8.dll).
    Di8 = 1,
    /// IDirectInput, 2 and 7 (dinput.dll).
    Di = 2,
    /// IDirectInputDevice8.
    Dev8 = 3,
    /// IDirectInputDevice, 2 and 7.
    Dev = 4,
}

const KINDS: [Kind; 4] = [Kind::Di8, Kind::Di, Kind::Dev8, Kind::Dev];

impl Kind {
    fn of(v: u32) -> Kind {
        KINDS.into_iter().find(|k| *k as u32 == v).unwrap_or(Kind::Di8)
    }

    /// The interfaces of its W and A pointers.
    fn interfaces(self) -> (&'static [Guid], &'static [Guid]) {
        match self {
            Kind::Di8 => (&guid::DI8_W, &guid::DI8_A),
            Kind::Di => (&guid::DI_W, &guid::DI_A),
            Kind::Dev8 => (&guid::DEV8_W, &guid::DEV8_A),
            Kind::Dev => (&guid::DEV_W, &guid::DEV_A),
        }
    }

    pub fn is_device(self) -> bool {
        matches!(self, Kind::Dev8 | Kind::Dev)
    }

    /// dinput.dll's (DirectInput 7 and before).
    pub fn legacy(self) -> bool {
        matches!(self, Kind::Di | Kind::Dev)
    }

    /// Which pointer `iid` asks for (`Some(true)` W), `None` if the
    /// object does not have it.
    pub fn pointer_for(self, iid: &Guid) -> Option<bool> {
        let (w, a) = self.interfaces();
        guid::pointer_for(iid, w, a)
    }
}

/// The W and A vtables of each kind, built at attach.
static VTABLES: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

pub fn set_vtables(kind: Kind, w: u64, a: u64) {
    let i = 2 * (kind as usize - 1);
    VTABLES[i].store(w, Ordering::Release);
    VTABLES[i + 1].store(a, Ordering::Release);
}

fn vtables(kind: Kind) -> (u64, u64) {
    let i = 2 * (kind as usize - 1);
    (VTABLES[i].load(Ordering::Acquire), VTABLES[i + 1].load(Ordering::Acquire))
}

pub fn ready() -> bool {
    VTABLES.iter().all(|v| v.load(Ordering::Acquire) != 0)
}

/// The object an interface pointer belongs to, and whether it is the W
/// pointer.
pub fn split(this: u64) -> (u64, bool) {
    let vt = read_u64(this);
    for k in KINDS {
        if vtables(k).1 == vt {
            return (this - VT_A, false);
        }
    }
    (this, true)
}

pub fn kind(o: u64) -> Kind {
    Kind::of(read_u32(o + KIND))
}

pub fn state(o: u64) -> u32 {
    read_u32(o + STATE)
}

pub fn set_state(o: u64, v: u32) {
    write_u32(o + STATE, v);
}

pub fn version(o: u64) -> u32 {
    read_u32(o + VERSION)
}

pub fn set_version(o: u64, v: u32) {
    write_u32(o + VERSION, v);
}

/// A new object with one reference; its W pointer, or 0 without memory.
pub fn new(kind: Kind, state: u32, version: u32) -> u64 {
    let Some(object) = HeapBlock::new_zeroed(SIZE) else {
        return 0;
    };
    let o = object.addr();
    let (w, a) = vtables(kind);
    write_u64(o, w);
    write_u64(o + VT_A, a);
    write_u32(o + REFS, 1);
    write_u32(o + KIND, kind as u32);
    write_u32(o + STATE, state);
    write_u32(o + VERSION, version);
    base::counted(object)
}

/// The interface pointer of object `o`: W or A.
pub fn pointer(o: u64, wide: bool) -> u64 {
    if wide { o } else { o + VT_A }
}

pub fn add_ref(o: u64) -> u32 {
    ptr::fetch_add_u32(o + REFS, 1).wrapping_add(1)
}

/// Drop a reference; the last one frees the object, and a device's
/// closes its host device (D460, D463: unacquired and freed).
pub fn release(o: u64) -> u32 {
    let n = ptr::fetch_add_u32(o + REFS, u32::MAX).wrapping_sub(1);
    if n == 0 {
        let id = state(o);
        if kind(o).is_device() && id != 0 {
            let _ = base::call(&[sel::CLOSE, u64::from(id)]);
        }
        base::free_object(o);
    }
    n
}

// ------------------------------------------------------------ IUnknown

/// QueryInterface for every kind: the object's own interfaces only (D460).
pub extern "system" fn query_interface(this: u64, iid: u64, out: u64) -> u32 {
    if out == 0 {
        return E_POINTER;
    }
    if iid == 0 {
        write_u64(out, 0);
        return E_POINTER;
    }
    let (o, _) = split(this);
    match kind(o).pointer_for(&read_guid(iid)) {
        Some(wide) => {
            add_ref(o);
            write_u64(out, pointer(o, wide));
            S_OK
        }
        None => {
            write_u64(out, 0);
            E_NOINTERFACE
        }
    }
}

pub extern "system" fn add_ref_this(this: u64) -> u32 {
    add_ref(split(this).0)
}

pub extern "system" fn release_this(this: u64) -> u32 {
    release(split(this).0)
}
