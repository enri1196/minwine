//! The class factories and the exported creation functions (D460; r2
//! `create8-*`, `dicreate-*`, `dicreateex-*`, `gco8-*`, `cf8-*`,
//! `legacy-*`).

use core::mem::size_of;
use core::sync::atomic::{AtomicU64, Ordering};
use nt_types::Ptr;

use guest_common::field;

use crate::base::{
    self, CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_INVALIDARG, E_NOINTERFACE, E_OUTOFMEMORY, E_POINTER,
    Guid, S_OK, read_guid,
};
use crate::guid::{IID_ICLASSFACTORY, IID_IUNKNOWN};
use crate::imports::HeapBlock;
use crate::obj::{self, Kind};
use crate::ptr::{self, GuestPtr, write_ptr};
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

static VTABLE: AtomicU64 = AtomicU64::new(0);

/// Factory `f`'s fields (`this`, or a new block).
fn at(f: u64) -> GuestPtr<ClassFactory> {
    GuestPtr::new(f)
}

fn made_kind(f: u64) -> Kind {
    match field!(at(f), ClassFactory.kind).read() {
        2 => Kind::Di,
        3 => Kind::Dev8,
        4 => Kind::Dev,
        _ => Kind::Di8,
    }
}

extern "system" fn cf_query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    if iid == 0 {
        write_ptr(out, 0);
        return E_POINTER;
    }
    let g = read_guid(iid);
    if g != IID_IUNKNOWN && g != IID_ICLASSFACTORY {
        write_ptr(out, 0);
        return E_NOINTERFACE;
    }
    cf_add_ref(nt_types::narrow(this));
    write_ptr(out, this);
    S_OK
}

extern "system" fn cf_add_ref(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    ptr::fetch_add_u32(field!(at(this), ClassFactory.refs).addr(), 1).wrapping_add(1)
}

extern "system" fn cf_release(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let n = ptr::fetch_add_u32(field!(at(this), ClassFactory.refs).addr(), u32::MAX).wrapping_sub(1);
    if n == 0 {
        base::free_object(this);
    }
    n
}

/// `HRESULT CreateInstance(IUnknown *pUnkOuter, REFIID, void **)`: no
/// aggregation; the interfaces of the kind the factory makes; an
/// uninitialized object.
extern "system" fn cf_create_instance(this: Ptr, outer: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let outer = nt_types::wide(outer);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    write_ptr(out, 0);
    if outer != 0 {
        return CLASS_E_NOAGGREGATION;
    }
    if iid == 0 {
        return E_POINTER;
    }
    let kind = made_kind(this);
    let Some(wide) = kind.pointer_for(&read_guid(iid)) else { return E_NOINTERFACE };
    let o = match kind {
        Kind::Di8 | Kind::Di => di::new(kind, 0),
        Kind::Dev8 => device::new_uninitialized(false),
        Kind::Dev => device::new_uninitialized(true),
    };
    if o == 0 {
        return E_OUTOFMEMORY;
    }
    write_ptr(out, obj::pointer(o, wide));
    S_OK
}

/// `HRESULT LockServer(BOOL fLock)`.
extern "system" fn cf_lock_server(_this: Ptr, lock: u32) -> u32 {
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
    VTABLE.store(v, Ordering::Release);
    v != 0
}

/// `HRESULT DllGetClassObject(REFCLSID, REFIID, LPVOID *)`: `classes` are
/// the DLL's two CLSIDs and the kinds they make. The CLSID is checked
/// before the IID (r2 `gco8-random-random`).
pub fn get_class_object(clsid: u64, iid: u64, out: u64, classes: &[(Guid, Kind); 2]) -> u32 {
    if out == 0 {
        return E_POINTER;
    }
    if clsid == 0 || iid == 0 {
        write_ptr(out, 0);
        return E_POINTER;
    }
    let c = read_guid(clsid);
    let Some(&(_, kind)) = classes.iter().find(|(g, _)| *g == c) else {
        write_ptr(out, 0);
        return CLASS_E_CLASSNOTAVAILABLE;
    };
    let i = read_guid(iid);
    if i != IID_ICLASSFACTORY && i != IID_IUNKNOWN {
        write_ptr(out, 0);
        return E_NOINTERFACE;
    }
    let Some(factory) = HeapBlock::new_zeroed(size_of::<ClassFactory>() as u64) else {
        write_ptr(out, 0);
        return E_OUTOFMEMORY;
    };
    let f = at(factory.addr());
    field!(f, ClassFactory.vtable).write(nt_types::narrow(VTABLE.load(Ordering::Acquire)));
    field!(f, ClassFactory.refs).write(1);
    field!(f, ClassFactory.kind).write(kind as u32);
    write_ptr(out, base::counted(factory));
    S_OK
}

/// `HRESULT DirectInput8Create(HINSTANCE, DWORD dwVersion, REFIID, LPVOID
/// *ppvOut, LPUNKNOWN punkOuter)`: the pointer, the IID, the module
/// handle, the version, in that order; every failure writes NULL. An
/// outer object answers S_OK with NULL, as r2 shows, and makes nothing
/// (D460).
pub fn direct_input8_create(hinst: u64, version: u32, iid: u64, out: u64, outer: u64) -> u32 {
    if out == 0 {
        return E_POINTER;
    }
    if iid == 0 {
        write_ptr(out, 0);
        return E_POINTER;
    }
    let Some(wide) = Kind::Di8.pointer_for(&read_guid(iid)) else {
        write_ptr(out, 0);
        return base::E_NOINTERFACE;
    };
    create(Kind::Di8, hinst, version, wide, out, outer)
}

/// `HRESULT DirectInputCreateA/W(HINSTANCE, DWORD dwVersion,
/// LPDIRECTINPUT *, LPUNKNOWN)`: the IDirectInput pointer of `wide`'s
/// character set.
pub fn direct_input_create(hinst: u64, version: u32, out: u64, outer: u64, wide: bool) -> u32 {
    if out == 0 {
        return E_POINTER;
    }
    create(Kind::Di, hinst, version, wide, out, outer)
}

/// `HRESULT DirectInputCreateEx(HINSTANCE, DWORD dwVersion, REFIID, LPVOID
/// *, LPUNKNOWN)`: IDirectInput, 2 and 7, A or W, for any accepted
/// version; another IID is E_NOINTERFACE with the output untouched,
/// before the version check (r2 `dicreateex-*`).
pub fn direct_input_create_ex(hinst: u64, version: u32, iid: u64, out: u64, outer: u64) -> u32 {
    if out == 0 || iid == 0 {
        return E_POINTER;
    }
    let g = read_guid(iid);
    if g == IID_IUNKNOWN {
        return E_NOINTERFACE;
    }
    let Some(wide) = Kind::Di.pointer_for(&g) else { return E_NOINTERFACE };
    create(Kind::Di, hinst, version, wide, out, outer)
}

/// The module handle and version checks, then the object.
fn create(kind: Kind, hinst: u64, version: u32, wide: bool, out: u64, outer: u64) -> u32 {
    write_ptr(out, 0);
    if !base::is_module(hinst) {
        return E_INVALIDARG;
    }
    let v = if kind.legacy() { base::version_legacy(version) } else { base::version8(version) };
    if v != S_OK {
        return v;
    }
    if outer != 0 {
        return S_OK;
    }
    let o = di::new(kind, version);
    if o == 0 {
        return E_OUTOFMEMORY;
    }
    write_ptr(out, obj::pointer(o, wide));
    S_OK
}
