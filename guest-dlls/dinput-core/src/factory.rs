//! The class factories and the exported creation functions (D460; r2
//! `create8-*`, `dicreate-*`, `dicreateex-*`, `gco8-*`, `cf8-*`,
//! `legacy-*`).

use core::mem::size_of;
use nt_types::Ptr;

use guest_common::atomic::Atomic;
use guest_common::com::IUnknown;
use guest_common::field;
use guest_common::handle::HModule;
use nt_types::abi::IUnknownVtbl;

use crate::base::{
    self, CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_NOINTERFACE, E_OUTOFMEMORY, E_POINTER, Guid, S_OK,
};
use crate::guid::{IID_ICLASSFACTORY, IID_IUNKNOWN};
use crate::imports::HeapBlock;
use crate::obj::{IDirectInput, Kind, Object};
use crate::ptr::GuestPtr;
use crate::{device, di, f};

nt_types::abi_struct! {
    // Before: `REFS` 8, `KIND` 12 and `SIZE` 16.
    #[layout(size = 16, x86 = 12, no_padding)]
    /// A class factory: a zeroed process-heap block whose address
    /// the program holds as its `IClassFactory`. Reached only through
    /// `GuestPtr` projections; `refs` changes only atomically, through its
    /// field's address.
    #[repr(C)]
    struct ClassFactory {
        vtable: Ptr = 0 | 0,
        refs: u32 = 8 | 4,
        /// The [`Kind`] it makes.
        kind: u32 = 12 | 8,
    }
}

static VTABLE: Atomic<GuestPtr<IUnknownVtbl>> = Atomic::zero();

extern "system" fn cf_query_interface(
    this: GuestPtr<ClassFactory>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<ClassFactory>>,
) -> u32 {
    if out.is_null() {
        return E_POINTER;
    }
    if iid.is_null() {
        out.write(GuestPtr::null());
        return E_POINTER;
    }
    if ![IID_IUNKNOWN, IID_ICLASSFACTORY].contains(&iid.read()) {
        out.write(GuestPtr::null());
        return E_NOINTERFACE;
    }
    cf_add_ref(this);
    out.write(this);
    S_OK
}

extern "system" fn cf_add_ref(this: GuestPtr<ClassFactory>) -> u32 {
    field!(this, ClassFactory.refs).fetch_add(1).wrapping_add(1)
}

extern "system" fn cf_release(this: GuestPtr<ClassFactory>) -> u32 {
    let n = field!(this, ClassFactory.refs).fetch_sub(1).wrapping_sub(1);
    if n == 0 {
        base::free_object(this);
    }
    n
}

/// `HRESULT CreateInstance(IUnknown *pUnkOuter, REFIID, void **)`: no
/// aggregation; the interfaces of the kind the factory makes; an
/// uninitialized object.
extern "system" fn cf_create_instance(
    this: GuestPtr<ClassFactory>,
    outer: GuestPtr<IUnknown>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() {
        return E_POINTER;
    }
    out.write(GuestPtr::null());
    if !outer.is_null() {
        return CLASS_E_NOAGGREGATION;
    }
    if iid.is_null() {
        return E_POINTER;
    }
    let kind = Kind::of(field!(this, ClassFactory.kind).read());
    let Some(wide) = kind.pointer_for(&iid.read()) else { return E_NOINTERFACE };
    let made = match kind {
        Kind::Di8 | Kind::Di => di::new(kind, 0),
        Kind::Dev8 => device::new_uninitialized(false),
        Kind::Dev => device::new_uninitialized(true),
    };
    give(made, wide, out)
}

/// Write the W or the A pointer of the object `made` to `out`.
fn give(made: Option<Object>, wide: bool, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    let Some(object) = made else { return E_OUTOFMEMORY };
    out.write(object.pointer(wide));
    S_OK
}

/// `HRESULT LockServer(BOOL fLock)`.
extern "system" fn cf_lock_server(_this: GuestPtr<ClassFactory>, lock: u32) -> u32 {
    base::lock_server(lock != 0);
    S_OK
}

pub fn init() -> bool {
    let v = base::vtable(&[
        f!(cf_query_interface),
        f!(cf_add_ref),
        f!(cf_release),
        f!(cf_create_instance),
        f!(cf_lock_server),
    ]);
    VTABLE.store(v);
    !v.is_null()
}

/// `HRESULT DllGetClassObject(REFCLSID, REFIID, LPVOID *)`: `classes` are
/// the DLL's two CLSIDs and the kinds they make. The CLSID is checked
/// before the IID (r2 `gco8-random-random`).
pub fn get_class_object(
    clsid: GuestPtr<Guid>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
    classes: &[(Guid, Kind); 2],
) -> u32 {
    if out.is_null() {
        return E_POINTER;
    }
    out.write(GuestPtr::null());
    if clsid.is_null() || iid.is_null() {
        return E_POINTER;
    }
    let class = clsid.read();
    let Some(&(_, kind)) = classes.iter().find(|(g, _)| *g == class) else { return CLASS_E_CLASSNOTAVAILABLE };
    if ![IID_IUNKNOWN, IID_ICLASSFACTORY].contains(&iid.read()) {
        return E_NOINTERFACE;
    }
    let Some(block) = HeapBlock::new_zeroed(size_of::<ClassFactory>() as u64) else { return E_OUTOFMEMORY };
    let factory = base::counted::<ClassFactory>(block);
    field!(factory, ClassFactory.vtable).write(VTABLE.load().arg());
    field!(factory, ClassFactory.refs).write(1);
    field!(factory, ClassFactory.kind).write(kind as u32);
    out.write(factory.cast());
    S_OK
}

/// `HRESULT DirectInput8Create(HINSTANCE, DWORD dwVersion, REFIID, LPVOID
/// *ppvOut, LPUNKNOWN punkOuter)`: the pointer, the IID, the module
/// handle, the version, in that order; every failure writes NULL. An
/// outer object answers S_OK with NULL, as r2 shows, and makes nothing
/// (D460).
pub fn direct_input8_create(
    hinst: HModule,
    version: u32,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
    outer: GuestPtr<IUnknown>,
) -> u32 {
    if out.is_null() {
        return E_POINTER;
    }
    if iid.is_null() {
        out.write(GuestPtr::null());
        return E_POINTER;
    }
    let Some(wide) = Kind::Di8.pointer_for(&iid.read()) else {
        out.write(GuestPtr::null());
        return E_NOINTERFACE;
    };
    create(Kind::Di8, hinst, version, wide, out, outer)
}

/// `HRESULT DirectInputCreateA/W(HINSTANCE, DWORD dwVersion,
/// LPDIRECTINPUT *, LPUNKNOWN)`: the IDirectInput pointer of `wide`'s
/// character set.
pub fn direct_input_create(
    hinst: HModule,
    version: u32,
    out: GuestPtr<GuestPtr<IDirectInput>>,
    outer: GuestPtr<IUnknown>,
    wide: bool,
) -> u32 {
    if out.is_null() {
        return E_POINTER;
    }
    create(Kind::Di, hinst, version, wide, out.cast(), outer)
}

/// `HRESULT DirectInputCreateEx(HINSTANCE, DWORD dwVersion, REFIID, LPVOID
/// *, LPUNKNOWN)`: IDirectInput, 2 and 7, A or W, for any accepted
/// version; another IID is E_NOINTERFACE with the output untouched,
/// before the version check (r2 `dicreateex-*`).
pub fn direct_input_create_ex(
    hinst: HModule,
    version: u32,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
    outer: GuestPtr<IUnknown>,
) -> u32 {
    if out.is_null() || iid.is_null() {
        return E_POINTER;
    }
    let iid = iid.read();
    if iid == IID_IUNKNOWN {
        return E_NOINTERFACE;
    }
    let Some(wide) = Kind::Di.pointer_for(&iid) else { return E_NOINTERFACE };
    create(Kind::Di, hinst, version, wide, out, outer)
}

/// The module handle and version checks, then the object.
fn create(
    kind: Kind,
    hinst: HModule,
    version: u32,
    wide: bool,
    out: GuestPtr<GuestPtr<IUnknown>>,
    outer: GuestPtr<IUnknown>,
) -> u32 {
    out.write(GuestPtr::null());
    if let Err(hr) = base::check_creation(kind.legacy(), hinst, version) {
        return hr;
    }
    if !outer.is_null() {
        return S_OK;
    }
    give(di::new(kind, version), wide, out)
}
