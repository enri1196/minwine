//! The DirectInput objects' shared shape (D460): one heap block with a W
//! and an A interface pointer, one reference count for both, IUnknown the
//! W pointer, and QueryInterface answering only the object's own
//! generation.
//!
//! The program holds an interface pointer: a `GuestPtr<IDirectInput>` or a
//! `GuestPtr<IDirectInputDevice>`, the W one or the A one. An [`Object`] is
//! the block that both are in, and [`Object::of`] finds it from either.

use core::mem::{offset_of, size_of};
use nt_types::Ptr;

use guest_common::atomic::Atomic;
use guest_common::com::IUnknown;
use guest_common::field;
use nt_types::abi::IUnknownVtbl;

use crate::base::{self, E_NOINTERFACE, E_POINTER, Guid, Host, S_OK};
use crate::guid;
use crate::imports::HeapBlock;
use crate::ptr::GuestPtr;

/// What a pointer to an IDirectInput object points to: IDirectInput8, or
/// the legacy IDirectInput, 2 or 7, W or A.
pub enum IDirectInput {}
/// What a pointer to a device object points to: IDirectInputDevice8, or the
/// legacy IDirectInputDevice, 2 or 7, W or A.
pub enum IDirectInputDevice {}

nt_types::abi_struct! {
    // Before: `VT_A` 8, `REFS` 16, `KIND` 20, `STATE` 24, `VERSION` 28 and
    // `SIZE` 32.
    #[layout(size = 32, x86 = 24, no_padding)]
    /// An object: a zeroed process-heap block whose first two vtable
    /// pointers' addresses the program holds as its W and A interface pointers (the
    /// head, in this order: [`Object::of`] finds the object from the second).
    /// Other threads and the program may hold it, so it is reached only
    /// through `GuestPtr` projections; `refs` changes only atomically,
    /// through its field's address.
    #[repr(C)]
    struct DiObject {
        /// The W vtable (the W pointer).
        vt_w: Ptr = 0 | 0,
        /// The A vtable (the A pointer).
        vt_a: Ptr = 8 | 4,
        refs: u32 = 16 | 8,
        /// The [`Kind`].
        kind: u32 = 20 | 12,
        /// An IDirectInput object: 1 once initialized; a device: its host
        /// id, 0 while uninitialized.
        state: u32 = 24 | 16,
        /// The version it was created or initialized with.
        version: u32 = 28 | 20,
    }
}

/// The A pointer's offset in the head.
const VT_A: u64 = offset_of!(DiObject, vt_a) as u64;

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

/// The W and A vtables of one kind, built at attach.
struct Vtables {
    w: Atomic<GuestPtr<IUnknownVtbl>>,
    a: Atomic<GuestPtr<IUnknownVtbl>>,
}

static VTABLES: [Vtables; 4] = [const { Vtables { w: Atomic::zero(), a: Atomic::zero() } }; 4];

impl Kind {
    /// The kind whose number a field of the DLL's own holds.
    pub fn of(v: u32) -> Kind {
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

    fn is_device(self) -> bool {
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

    fn vtables(self) -> &'static Vtables {
        &VTABLES[self as usize - 1]
    }

    /// Build its two vtables, of `fns` each; false without memory. An
    /// object's two are apart, so that a pointer's vtable tells which of the
    /// two it is.
    pub fn build_vtables(self, fns: &[u64]) -> bool {
        let (w, a) = (base::vtable(fns), base::vtable(fns));
        self.vtables().w.store(w);
        self.vtables().a.store(a);
        !w.is_null() && !a.is_null()
    }
}

/// A DirectInput object, by its block. It holds no reference of its own.
#[derive(Clone, Copy)]
pub struct Object(GuestPtr<DiObject>);

impl Object {
    /// The object that an interface pointer belongs to, and whether it is
    /// the W pointer.
    pub fn of<I>(this: GuestPtr<I>) -> (Object, bool) {
        let vtbl = this.cast::<GuestPtr<IUnknownVtbl>>().read();
        if KINDS.iter().any(|k| k.vtables().a.load() == vtbl) {
            return (Object(GuestPtr::new(this.addr() - VT_A)), false);
        }
        (Object(this.cast()), true)
    }

    /// A new object with one reference; `None` without memory.
    pub fn new(kind: Kind, state: u32, version: u32) -> Option<Object> {
        let o = base::counted::<DiObject>(HeapBlock::new_zeroed(size_of::<DiObject>() as u64)?);
        field!(o, DiObject.vt_w).write(kind.vtables().w.load().arg());
        field!(o, DiObject.vt_a).write(kind.vtables().a.load().arg());
        field!(o, DiObject.refs).write(1);
        field!(o, DiObject.kind).write(kind as u32);
        field!(o, DiObject.state).write(state);
        field!(o, DiObject.version).write(version);
        Some(Object(o))
    }

    /// Its interface pointer: the W or the A one.
    pub fn pointer<I>(self, wide: bool) -> GuestPtr<I> {
        if wide { field!(self.0, DiObject.vt_w).cast() } else { field!(self.0, DiObject.vt_a).cast() }
    }

    pub fn kind(self) -> Kind {
        Kind::of(field!(self.0, DiObject.kind).read())
    }

    /// An IDirectInput object: 1 once initialized; a device: its host id, 0
    /// while uninitialized.
    pub fn state(self) -> u32 {
        field!(self.0, DiObject.state).read()
    }

    pub fn set_state(self, v: u32) {
        field!(self.0, DiObject.state).write(v);
    }

    pub fn version(self) -> u32 {
        field!(self.0, DiObject.version).read()
    }

    pub fn set_version(self, v: u32) {
        field!(self.0, DiObject.version).write(v);
    }

    fn add_ref(self) -> u32 {
        field!(self.0, DiObject.refs).fetch_add(1).wrapping_add(1)
    }

    /// Drop a reference; the last one frees the object, and a device's
    /// closes its host device (D460, D463: unacquired and freed).
    fn release(self) -> u32 {
        let n = field!(self.0, DiObject.refs).fetch_sub(1).wrapping_sub(1);
        if n == 0 {
            if self.kind().is_device()
                && let Some(host) = Host::new(self.state())
            {
                host.close();
            }
            base::free_object(self.0);
        }
        n
    }
}

// ------------------------------------------------------------ IUnknown

/// QueryInterface for every kind: the object's own interfaces only (D460).
pub extern "system" fn query_interface(
    this: GuestPtr<IUnknown>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() {
        return E_POINTER;
    }
    if iid.is_null() {
        out.write(GuestPtr::null());
        return E_POINTER;
    }
    let (o, _) = Object::of(this);
    match o.kind().pointer_for(&iid.read()) {
        Some(wide) => {
            o.add_ref();
            out.write(o.pointer(wide));
            S_OK
        }
        None => {
            out.write(GuestPtr::null());
            E_NOINTERFACE
        }
    }
}

pub extern "system" fn add_ref(this: GuestPtr<IUnknown>) -> u32 {
    Object::of(this).0.add_ref()
}

pub extern "system" fn release(this: GuestPtr<IUnknown>) -> u32 {
    Object::of(this).0.release()
}
