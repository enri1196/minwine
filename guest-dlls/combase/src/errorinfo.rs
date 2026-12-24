//! Error objects (D321, run r5's errorinfo family): `CreateErrorInfo`,
//! and each thread's error object for `SetErrorInfo`/`GetErrorInfo`.

use core::mem::size_of;
use core::sync::atomic::{AtomicU64, Ordering};

use com::bstr::Header;
use com::guid::{IID_ICREATEERRORINFO, IID_IERRORINFO, IID_IUNKNOWN};
use com::hr;
use guest_common::field;

use crate::base::{self, read_guid, ts, write_guid};
use crate::f;
use crate::imports::HeapBlock;
use crate::ptr::{self, GuestPtr, write_ptr, write_u32};
use nt_types::Ptr;

nt_types::abi_struct! {
    // Before: `eo::VT_CREATE` 0, `VT_INFO` 8, `REFS` 16, `GUID` 24, `SOURCE` 40,
    // `DESCRIPTION` 48, `HELPFILE` 56, `CONTEXT` 64 and `SIZE` 72.
    #[layout(size = 72, no_padding)]
    /// An error object: a zeroed 72-byte process-heap block whose address
    /// plus 0 and plus 8 the program holds as its `ICreateErrorInfo` and
    /// `IErrorInfo` (the head, in this order: the thunks find the object at
    /// `this - off`). Other threads may hold it, so it is reached only through
    /// `GuestPtr` projections; `refs` changes only atomically, through its
    /// field's address.
    #[repr(C)]
    struct ErrorObject {
        /// The `ICreateErrorInfo` vtable.
        vt_create: u64 = 0,
        /// The `IErrorInfo` vtable.
        vt_info: u64 = 8,
        refs: u32 = 16,
        _pad0: u32 = 20,
        guid: [u8; 16] = 24,
        /// BSTRs (`bstr_of`), or 0.
        source: u64 = 40,
        description: u64 = 48,
        helpfile: u64 = 56,
        context: u32 = 64,
        _pad1: u32 = 68,
    }
}

/// The head's interface offsets, which the thunks subtract.
mod eo {
    use core::mem::offset_of;

    use super::ErrorObject;

    pub const VT_CREATE: u64 = offset_of!(ErrorObject, vt_create) as u64;
    pub const VT_INFO: u64 = offset_of!(ErrorObject, vt_info) as u64;
}

/// A string field of an error object.
type Text = fn(GuestPtr<ErrorObject>) -> GuestPtr<u64>;

fn source(o: GuestPtr<ErrorObject>) -> GuestPtr<u64> {
    field!(o, ErrorObject.source)
}
fn description(o: GuestPtr<ErrorObject>) -> GuestPtr<u64> {
    field!(o, ErrorObject.description)
}
fn helpfile(o: GuestPtr<ErrorObject>) -> GuestPtr<u64> {
    field!(o, ErrorObject.helpfile)
}

static VT_CREATE: AtomicU64 = AtomicU64::new(0);
static VT_INFO: AtomicU64 = AtomicU64::new(0);

/// A BSTR copy of the string at `s` (oleaut32's layout, `com::bstr`):
/// the [`Header`]'s length (its padding not written, D693), the string,
/// the NUL unit.
pub fn bstr_of(s: u64) -> u64 {
    if s == 0 {
        return 0;
    }
    let n = ptr::wcslen(s) as u64;
    let Some(size) = com::bstr::block_size(2 * n) else { return 0 };
    let Some(b) = HeapBlock::new(size) else { return 0 };
    field!(GuestPtr::<Header>::new(b.addr()), Header.byte_len).write((2 * n) as u32);
    let p = b.addr() + com::bstr::HEADER;
    ptr::copy(p, s, 2 * n);
    GuestPtr::<u16>::new(p).add(n as usize).write(0);
    // The caller's (or its error object's) until `bstr_free`.
    let _ = b.into_raw();
    p
}

/// Free a BSTR `bstr_of` made, or one of oleaut32's (0: nothing).
pub fn bstr_free(p: u64) {
    if p != 0 {
        drop(HeapBlock::from_raw(p - com::bstr::HEADER));
    }
}

/// The error object whose interface `this` is, `off` into its head.
fn obj_of(this: u64, off: u64) -> GuestPtr<ErrorObject> {
    GuestPtr::new(this - off)
}

fn refs(o: GuestPtr<ErrorObject>) -> u64 {
    field!(o, ErrorObject.refs).addr()
}

fn qi_obj(o: GuestPtr<ErrorObject>, iid: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    let g = read_guid(iid);
    let p = if g == IID_IUNKNOWN || g == IID_ICREATEERRORINFO {
        field!(o, ErrorObject.vt_create).addr()
    } else if g == IID_IERRORINFO {
        field!(o, ErrorObject.vt_info).addr()
    } else {
        write_ptr(out, 0);
        return hr::E_NOINTERFACE;
    };
    ptr::fetch_add_u32(refs(o), 1);
    write_ptr(out, p);
    hr::S_OK
}

fn addref_obj(o: GuestPtr<ErrorObject>) -> u32 {
    ptr::fetch_add_u32(refs(o), 1) + 1
}

fn release_obj(o: GuestPtr<ErrorObject>) -> u32 {
    let n = ptr::fetch_add_u32(refs(o), u32::MAX).wrapping_sub(1);
    if n == 0 {
        for f in [source as Text, description, helpfile] {
            bstr_free(f(o).read());
        }
        drop(HeapBlock::from_raw(o.addr()));
    }
    n
}

macro_rules! thunks {
    ($qi:ident, $ar:ident, $rl:ident, $off:expr) => {
        extern "system" fn $qi(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
            qi_obj(obj_of(nt_types::wide(this), $off), nt_types::wide(iid), nt_types::wide(out))
        }
        extern "system" fn $ar(this: Ptr) -> u32 {
            addref_obj(obj_of(nt_types::wide(this), $off))
        }
        extern "system" fn $rl(this: Ptr) -> u32 {
            release_obj(obj_of(nt_types::wide(this), $off))
        }
    };
}
thunks!(c_qi, c_ar, c_rl, eo::VT_CREATE);
thunks!(i_qi, i_ar, i_rl, eo::VT_INFO);

fn set_string(this: u64, text: Text, s: u64) -> u32 {
    let new = bstr_of(s);
    if s != 0 && new == 0 {
        return hr::E_OUTOFMEMORY;
    }
    let f = text(obj_of(this, eo::VT_CREATE));
    bstr_free(f.read());
    f.write(new);
    hr::S_OK
}

extern "system" fn c_set_guid(this: Ptr, g: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let g = nt_types::wide(g);
    write_guid(field!(obj_of(this, eo::VT_CREATE), ErrorObject.guid).addr(), &read_guid(g));
    hr::S_OK
}
extern "system" fn c_set_source(this: Ptr, s: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let s = nt_types::wide(s);
    set_string(this, source, s)
}
extern "system" fn c_set_description(this: Ptr, s: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let s = nt_types::wide(s);
    set_string(this, description, s)
}
extern "system" fn c_set_helpfile(this: Ptr, s: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let s = nt_types::wide(s);
    set_string(this, helpfile, s)
}
extern "system" fn c_set_context(this: Ptr, c: u32) -> u32 {
    let this = nt_types::wide(this);
    field!(obj_of(this, eo::VT_CREATE), ErrorObject.context).write(c);
    hr::S_OK
}

fn get_string(this: u64, text: Text, out: u64) -> u32 {
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    let o = obj_of(this, eo::VT_INFO);
    write_ptr(out, bstr_of(text(o).read()));
    hr::S_OK
}
extern "system" fn i_get_guid(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    write_guid(out, &read_guid(field!(obj_of(this, eo::VT_INFO), ErrorObject.guid).addr()));
    hr::S_OK
}
extern "system" fn i_get_source(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    get_string(this, source, out)
}
extern "system" fn i_get_description(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    get_string(this, description, out)
}
extern "system" fn i_get_helpfile(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    get_string(this, helpfile, out)
}
extern "system" fn i_get_context(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    write_u32(out, field!(obj_of(this, eo::VT_INFO), ErrorObject.context).read());
    hr::S_OK
}

pub fn init() -> bool {
    VT_CREATE.store(
        base::vtable(&[
            f!(c_qi),
            f!(c_ar),
            f!(c_rl),
            f!(c_set_guid),
            f!(c_set_source),
            f!(c_set_description),
            f!(c_set_helpfile),
            f!(c_set_context),
        ]),
        Ordering::Release,
    );
    VT_INFO.store(
        base::vtable(&[
            f!(i_qi),
            f!(i_ar),
            f!(i_rl),
            f!(i_get_guid),
            f!(i_get_source),
            f!(i_get_description),
            f!(i_get_helpfile),
            f!(i_get_context),
        ]),
        Ordering::Release,
    );
    VT_INFO.load(Ordering::Acquire) != 0
}

/// `HRESULT CreateErrorInfo(ICreateErrorInfo **pperrinfo)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateErrorInfo(out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    let Some(object) = HeapBlock::new_zeroed(size_of::<ErrorObject>() as u64) else {
        write_ptr(out, 0);
        return hr::E_OUTOFMEMORY;
    };
    let o = GuestPtr::<ErrorObject>::new(object.addr());
    field!(o, ErrorObject.vt_create).write(VT_CREATE.load(Ordering::Acquire));
    field!(o, ErrorObject.vt_info).write(VT_INFO.load(Ordering::Acquire));
    field!(o, ErrorObject.refs).write(1);
    // The program's until its last `Release`.
    write_ptr(out, object.into_raw() + eo::VT_CREATE);
    hr::S_OK
}

/// `HRESULT SetErrorInfo(ULONG dwReserved, IErrorInfo *perrinfo)`
#[unsafe(no_mangle)]
pub extern "system" fn SetErrorInfo(reserved: u32, info: Ptr) -> u32 {
    let info = nt_types::wide(info);
    if reserved != 0 {
        return hr::E_INVALIDARG;
    }
    if info != 0 {
        base::add_ref(info);
    }
    let old = base::ts_get(ts::errinfo);
    base::ts_set(ts::errinfo, info);
    if old != 0 {
        base::release(old);
    }
    hr::S_OK
}

/// `HRESULT GetErrorInfo(ULONG dwReserved, IErrorInfo **pperrinfo)`: hands
/// the thread's object over, `S_FALSE` with NULL when there is none.
#[unsafe(no_mangle)]
pub extern "system" fn GetErrorInfo(reserved: u32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if reserved != 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    let cur = base::ts_get(ts::errinfo);
    base::ts_set(ts::errinfo, 0);
    write_ptr(out, cur);
    if cur == 0 { hr::S_FALSE } else { hr::S_OK }
}
