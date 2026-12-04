//! Error objects (D321, run r5's errorinfo family): `CreateErrorInfo`,
//! and each thread's error object for `SetErrorInfo`/`GetErrorInfo`.

use core::sync::atomic::{AtomicU64, Ordering};

use com::bstr::Header;
use com::guid::{IID_ICREATEERRORINFO, IID_IERRORINFO, IID_IUNKNOWN};
use com::hr;
use guest_common::field;

use crate::base::{self, read_guid, ts, write_guid};
use crate::f;
use crate::imports::HeapBlock;
use crate::ptr::{self, GuestPtr, read_u32, read_u64, write_u32, write_u64};

/// An error object (heap).
mod eo {
    pub const VT_CREATE: u64 = 0;
    pub const VT_INFO: u64 = 8;
    pub const REFS: u64 = 16;
    pub const GUID: u64 = 24;
    pub const SOURCE: u64 = 40;
    pub const DESCRIPTION: u64 = 48;
    pub const HELPFILE: u64 = 56;
    pub const CONTEXT: u64 = 64;
    pub const SIZE: u64 = 72;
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

fn obj_of(this: u64, off: u64) -> u64 {
    this - off
}

fn qi_obj(o: u64, iid: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    let g = read_guid(iid);
    let p = if g == IID_IUNKNOWN || g == IID_ICREATEERRORINFO {
        o + eo::VT_CREATE
    } else if g == IID_IERRORINFO {
        o + eo::VT_INFO
    } else {
        write_u64(out, 0);
        return hr::E_NOINTERFACE;
    };
    ptr::fetch_add_u32(o + eo::REFS, 1);
    write_u64(out, p);
    hr::S_OK
}

fn addref_obj(o: u64) -> u32 {
    ptr::fetch_add_u32(o + eo::REFS, 1) + 1
}

fn release_obj(o: u64) -> u32 {
    let n = ptr::fetch_add_u32(o + eo::REFS, u32::MAX).wrapping_sub(1);
    if n == 0 {
        for f in [eo::SOURCE, eo::DESCRIPTION, eo::HELPFILE] {
            bstr_free(read_u64(o + f));
        }
        drop(HeapBlock::from_raw(o));
    }
    n
}

macro_rules! thunks {
    ($qi:ident, $ar:ident, $rl:ident, $off:expr) => {
        extern "system" fn $qi(this: u64, iid: u64, out: u64) -> u32 {
            qi_obj(obj_of(this, $off), iid, out)
        }
        extern "system" fn $ar(this: u64) -> u32 {
            addref_obj(obj_of(this, $off))
        }
        extern "system" fn $rl(this: u64) -> u32 {
            release_obj(obj_of(this, $off))
        }
    };
}
thunks!(c_qi, c_ar, c_rl, eo::VT_CREATE);
thunks!(i_qi, i_ar, i_rl, eo::VT_INFO);

fn set_string(o: u64, field: u64, s: u64) -> u32 {
    let new = bstr_of(s);
    if s != 0 && new == 0 {
        return hr::E_OUTOFMEMORY;
    }
    bstr_free(read_u64(o + field));
    write_u64(o + field, new);
    hr::S_OK
}

extern "system" fn c_set_guid(this: u64, g: u64) -> u32 {
    write_guid(this + eo::GUID, &read_guid(g));
    hr::S_OK
}
extern "system" fn c_set_source(this: u64, s: u64) -> u32 {
    set_string(this, eo::SOURCE, s)
}
extern "system" fn c_set_description(this: u64, s: u64) -> u32 {
    set_string(this, eo::DESCRIPTION, s)
}
extern "system" fn c_set_helpfile(this: u64, s: u64) -> u32 {
    set_string(this, eo::HELPFILE, s)
}
extern "system" fn c_set_context(this: u64, c: u32) -> u32 {
    write_u32(this + eo::CONTEXT, c);
    hr::S_OK
}

fn get_string(this: u64, field: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    let o = obj_of(this, eo::VT_INFO);
    write_u64(out, bstr_of(read_u64(o + field)));
    hr::S_OK
}
extern "system" fn i_get_guid(this: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    write_guid(out, &read_guid(obj_of(this, eo::VT_INFO) + eo::GUID));
    hr::S_OK
}
extern "system" fn i_get_source(this: u64, out: u64) -> u32 {
    get_string(this, eo::SOURCE, out)
}
extern "system" fn i_get_description(this: u64, out: u64) -> u32 {
    get_string(this, eo::DESCRIPTION, out)
}
extern "system" fn i_get_helpfile(this: u64, out: u64) -> u32 {
    get_string(this, eo::HELPFILE, out)
}
extern "system" fn i_get_context(this: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    write_u32(out, read_u32(obj_of(this, eo::VT_INFO) + eo::CONTEXT));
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
pub extern "system" fn CreateErrorInfo(out: u64) -> u32 {
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    let Some(object) = HeapBlock::new_zeroed(eo::SIZE) else {
        write_u64(out, 0);
        return hr::E_OUTOFMEMORY;
    };
    let o = object.addr();
    write_u64(o + eo::VT_CREATE, VT_CREATE.load(Ordering::Acquire));
    write_u64(o + eo::VT_INFO, VT_INFO.load(Ordering::Acquire));
    write_u32(o + eo::REFS, 1);
    // The program's until its last `Release`.
    write_u64(out, object.into_raw() + eo::VT_CREATE);
    hr::S_OK
}

/// `HRESULT SetErrorInfo(ULONG dwReserved, IErrorInfo *perrinfo)`
#[unsafe(no_mangle)]
pub extern "system" fn SetErrorInfo(reserved: u32, info: u64) -> u32 {
    if reserved != 0 {
        return hr::E_INVALIDARG;
    }
    if info != 0 {
        base::add_ref(info);
    }
    let old = base::ts_u64(ts::ERRINFO);
    base::set_ts_u64(ts::ERRINFO, info);
    if old != 0 {
        base::release(old);
    }
    hr::S_OK
}

/// `HRESULT GetErrorInfo(ULONG dwReserved, IErrorInfo **pperrinfo)`: hands
/// the thread's object over, `S_FALSE` with NULL when there is none.
#[unsafe(no_mangle)]
pub extern "system" fn GetErrorInfo(reserved: u32, out: u64) -> u32 {
    if reserved != 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    let cur = base::ts_u64(ts::ERRINFO);
    base::set_ts_u64(ts::ERRINFO, 0);
    write_u64(out, cur);
    if cur == 0 { hr::S_FALSE } else { hr::S_OK }
}
