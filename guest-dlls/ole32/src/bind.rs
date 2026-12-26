//! Bind contexts, and the table of running objects (D1319).
//!
//! The table is the process's own: programs of a prefix do not reach each
//! other's objects, as COM between processes does not exist here. It gives
//! an object as it was registered, on any thread: Windows gives another
//! apartment a proxy, and combase has none for the interfaces a bound object
//! is asked for (D320), so a proxy would refuse what the pointer can do. The
//! object must bear calls from the threads that look it up.

use com::guid::{IID_IBINDCTX, IID_IENUMMONIKER, IID_IRUNNINGOBJECTTABLE};
use com::hr;
use guest_common::object::{self, Class, Com, FALSE, Item, OK, received};
use guest_common::{interface, invoke};
use nt_types::Ptr;
use nt_types::abi::{BindOpts, FileTime, IBindCtxVtbl, IEnumVtbl, IMonikerVtbl, IRunningObjectTableVtbl};
use ole_core::doc;
use ole_core::path::same_text;

use crate::base::{self, HEAP, Vector, give, push, text};
use crate::imports::{self as k, ProcessHeap};
use crate::ptr::{self, GuestPtr, Monitor, addr_of};

/// `CLSCTX_SERVER`.
const CLSCTX_SERVER: u32 = 0x15;
/// `sizeof(BIND_OPTS)`, the first form of the structure.
const FIRST_OPTS: u32 = 16;
const OPTS: u32 = size_of::<BindOpts>() as u32;

#[derive(Debug)]
struct Context {
    opts: BindOpts,
    bound: Vector<Com>,
    params: Vector<(Vector<u16>, Com)>,
}

#[derive(Debug)]
struct BindCtx(Monitor<Context>);

impl Class for BindCtx {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [BindCtxVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        (*iid == IID_IBINDCTX).then_some(0)
    }
}

impl BindCtx {
    fn with<R>(&self, f: impl FnOnce(&mut Context) -> Result<R, u32>) -> Result<R, u32> {
        self.0.with(f).unwrap_or(Err(hr::E_UNEXPECTED))
    }
}

pub fn new_context() -> Result<Com, u32> {
    let opts = BindOpts {
        size: OPTS,
        mode: doc::STGM_READWRITE,
        class_context: CLSCTX_SERVER,
        locale: k::GetThreadLocale(),
        ..Default::default()
    };
    let c = Context { opts, bound: Vector::new_in(HEAP), params: Vector::new_in(HEAP) };
    Ok(object::create(BindCtx(Monitor::new(c)))?.into_interface(0))
}

interface! {
    BindCtxVt: IBindCtxVtbl for BindCtx[0] {
        fn register_object_bound(s, unk: P) {
            if let Some(c) = Com::of(unk) {
                s.with(|t| push(&mut t.bound, c))?;
            }
            OK
        }
        fn revoke_object_bound(s, unk: P) {
            // Its release happens outside the lock.
            let found = s.with(|t| {
                Ok(t.bound.iter().position(|c| c.addr() == unk).map(|i| t.bound.swap_remove(i)))
            })?;
            if found.is_some() { OK } else { Err(hr::MK_E_NOTBOUND) }
        }
        fn release_bound_objects(s) {
            let all = s.with(|t| Ok(core::mem::replace(&mut t.bound, Vector::new_in(HEAP))))?;
            drop(all);
            OK
        }
        fn set_bind_options(s, opts: P) {
            if opts == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let n = ptr::read_u32(opts);
            if !(FIRST_OPTS..=OPTS).contains(&n) {
                return Err(hr::E_INVALIDARG);
            }
            let mut new = s.with(|t| Ok(t.opts))?;
            ptr::copy(addr_of(&mut new), opts, u64::from(n));
            new.size = OPTS;
            s.with(|t| {
                t.opts = new;
                Ok(())
            })?;
            OK
        }
        fn get_bind_options(s, opts: P) {
            if opts == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let n = ptr::read_u32(opts);
            if n < FIRST_OPTS {
                return Err(hr::E_INVALIDARG);
            }
            let mut now = s.with(|t| Ok(t.opts))?;
            now.size = n;
            ptr::copy(opts, addr_of(&mut now), u64::from(n.min(OPTS)));
            OK
        }
        fn get_running_object_table(s, out: P) {
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            give(table(), out)
        }
        fn register_object_param(s, key: P, unk: P) {
            if key == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let (key, c) = (text(key)?, Com::of(unk).ok_or(hr::E_INVALIDARG)?);
            let old = s.with(|t| match t.params.iter_mut().find(|(n, _)| same_text(n, &key)) {
                Some((_, o)) => Ok(Some(core::mem::replace(o, c))),
                None => push(&mut t.params, (key, c)).map(|()| None),
            })?;
            drop(old);
            OK
        }
        fn get_object_param(s, key: P, out: P) {
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            ptr::write_ptr(out, 0);
            if key == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let key = text(key)?;
            let c = s.with(|t| Ok(t.params.iter().find(|(n, _)| same_text(n, &key)).map(|(_, c)| c.clone())))?;
            give(c.ok_or(hr::E_FAIL), out)
        }
        fn enum_object_param(s, out: P) {
            // Learn: the system's bind context does not have this.
            if out != 0 {
                ptr::write_ptr(out, 0);
            }
            Err(hr::E_NOTIMPL)
        }
        fn revoke_object_param(s, key: P) {
            if key == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let key = text(key)?;
            let old = s.with(|t| {
                Ok(t.params.iter().position(|(n, _)| same_text(n, &key)).map(|i| t.params.swap_remove(i)))
            })?;
            if old.is_some() { OK } else { Err(hr::E_FAIL) }
        }
    }
}

/// `HRESULT CreateBindCtx(DWORD reserved, LPBC *ppbc)`: the reserved
/// argument is not looked at (native run r1).
#[unsafe(no_mangle)]
pub extern "system" fn CreateBindCtx(_reserved: u32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    ptr::write_ptr(out, 0);
    object::code(give(new_context(), out))
}

/// The options of the program's bind context; without one, those a new one
/// has.
pub fn options(pbc: u64) -> Result<BindOpts, u32> {
    let mut o = BindOpts { size: OPTS, class_context: CLSCTX_SERVER, mode: doc::STGM_READWRITE, ..Default::default() };
    if pbc != 0 && invoke!(pbc, IBindCtxVtbl.get_bind_options(addr_of(&mut o))).is_err() {
        // A context of the program's may know the first form only.
        o.size = FIRST_OPTS;
        invoke!(pbc, IBindCtxVtbl.get_bind_options(addr_of(&mut o)))?;
    }
    Ok(o)
}

// ------------------------------------------------------------ the running object table

const ROTFLAGS_KNOWN: u32 = 3;

#[derive(Debug)]
struct Entry {
    cookie: u32,
    object: Com,
    moniker: Com,
    time: u64,
}

struct Running {
    entries: Vector<Entry>,
    last: u32,
}

static RUNNING: Monitor<Option<Running>> = Monitor::new(None);
/// The table's one object, once somebody asked for it.
static TABLE: Monitor<Option<Com>> = Monitor::new(None);

fn running<R>(f: impl FnOnce(&mut Running) -> Result<R, u32>) -> Result<R, u32> {
    let blank = || Running { entries: Vector::new_in(HEAP), last: 0 };
    RUNNING.with(|r| f(r.get_or_insert_with(blank))).unwrap_or(Err(hr::E_UNEXPECTED))
}

#[derive(Debug)]
struct Rot;

impl Class for Rot {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [RotVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        (*iid == IID_IRUNNINGOBJECTTABLE).then_some(0)
    }
}

/// `IRunningObjectTable`.
pub fn table() -> Result<Com, u32> {
    TABLE
        .with(|t| {
            if t.is_none() {
                *t = Some(object::create(Rot)?.into_interface(0));
            }
            t.clone().ok_or(hr::E_UNEXPECTED)
        })
        .unwrap_or(Err(hr::E_UNEXPECTED))
}

/// `a->IsEqual(b)`.
pub fn is_equal(a: u64, b: u64) -> bool {
    a == b || invoke!(a, IMonikerVtbl.is_equal(b)) == Ok(hr::S_OK)
}

/// The entry of `moniker`: its number, object and time. The monikers are the
/// program's own objects, so they are compared outside the lock.
fn find(moniker: u64) -> Result<Option<(u32, Com, u64)>, u32> {
    let mut list = Vector::new_in(HEAP);
    running(|r| {
        r.entries.iter().try_for_each(|e| push(&mut list, (e.cookie, e.moniker.clone(), e.object.clone(), e.time)))
    })?;
    Ok(list.into_iter().find(|(_, m, ..)| is_equal(m.addr(), moniker)).map(|(c, _, o, t)| (c, o, t)))
}

interface! {
    RotVt: IRunningObjectTableVtbl for Rot[0] {
        fn register(s, flags: u32, unk: P, moniker: P, cookie: P) {
            if cookie == 0 {
                return Err(hr::E_INVALIDARG);
            }
            ptr::write_u32(cookie, 0);
            if flags & !ROTFLAGS_KNOWN != 0 || moniker == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let object = Com::of(unk).ok_or(hr::E_INVALIDARG)?;
            let context = new_context()?;
            const MKRREDUCE_ALL: u32 = 0;
            let moniker = received(|p| {
                invoke!(moniker, IMonikerVtbl.reduce(&context, MKRREDUCE_ALL, 0u64, p))
            })?;
            let mut time = 0u64;
            if invoke!(moniker.addr(), IMonikerVtbl.get_time_of_last_change(&context, 0u64, addr_of(&mut time))).is_err() {
                // It has none: that of the registration (inferred).
                time = base::now();
            }
            let twice = find(moniker.addr())?.is_some();
            let id = running(|r| {
                r.last = r.last.wrapping_add(1).max(1);
                let cookie = r.last;
                push(&mut r.entries, Entry { cookie, object, moniker, time })?;
                Ok(cookie)
            })?;
            ptr::write_u32(cookie, id);
            Ok(if twice { hr::MK_S_MONIKERALREADYREGISTERED } else { 0 })
        }
        fn revoke(s, cookie: u32) {
            let old = running(|r| {
                Ok(r.entries.iter().position(|e| e.cookie == cookie).map(|i| r.entries.remove(i)))
            })?;
            if old.is_some() { OK } else { Err(hr::E_INVALIDARG) }
        }
        fn is_running(s, moniker: P) {
            if moniker == 0 {
                return Err(hr::E_INVALIDARG);
            }
            if find(moniker)?.is_some() { OK } else { FALSE }
        }
        fn get_object(s, moniker: P, out: P) {
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            ptr::write_ptr(out, 0);
            if moniker == 0 {
                return Err(hr::E_INVALIDARG);
            }
            match find(moniker)? {
                Some((_, o, _)) => give(Ok(o), out),
                None => Err(hr::MK_E_UNAVAILABLE),
            }
        }
        fn note_change_time(s, cookie: u32, time: P) {
            if time == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let time = GuestPtr::<u64>::new(time).read();
            running(|r| {
                r.entries.iter_mut().find(|e| e.cookie == cookie).map(|e| e.time = time).ok_or(hr::E_INVALIDARG)
            })?;
            OK
        }
        fn get_time_of_last_change(s, moniker: P, time: P) {
            if moniker == 0 || time == 0 {
                return Err(hr::E_INVALIDARG);
            }
            match find(moniker)? {
                Some((.., t)) => {
                    write_time(time, t);
                    OK
                }
                None => FALSE,
            }
        }
        fn enum_running(s, out: P) {
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            ptr::write_ptr(out, 0);
            let mut v = Vector::new_in(HEAP);
            running(|r| r.entries.iter().try_for_each(|e| push(&mut v, OneMoniker(e.moniker.clone()))))?;
            give(base::enumerate(v), out)
        }
    }
}

/// Write the `FILETIME` at `p`, which need not be aligned to 8.
pub fn write_time(p: u64, t: u64) {
    GuestPtr::<FileTime>::new(p).write(FileTime { low_date_time: t as u32, high_date_time: (t >> 32) as u32 });
}

/// What `IEnumMoniker` gives.
#[derive(Clone, Debug)]
pub struct OneMoniker(pub Com);

impl Item for OneMoniker {
    const IID: [u8; 16] = IID_IENUMMONIKER;
    const SIZE: usize = size_of::<Ptr>();
    type Heap = ProcessHeap;
    fn give(&self, at: u64) -> Result<(), u32> {
        self.0.clone().give(at);
        Ok(())
    }
    fn undo(at: u64) {
        drop(Com::from_raw(ptr::read_ptr(at)));
    }
}

/// The next moniker of an `IEnumMoniker`, the program's or ole32's.
pub fn next_moniker(list: &Com) -> Result<Option<Com>, u32> {
    let (mut m, mut got): (Ptr, u32) = (0, 0);
    invoke!(list.addr(), IEnumVtbl.next(1u32, addr_of(&mut m), addr_of(&mut got)))?;
    Ok(Com::from_raw(nt_types::wide(m)))
}

/// `HRESULT GetRunningObjectTable(DWORD reserved, LPRUNNINGOBJECTTABLE
/// *pprot)`: the reserved argument is not looked at (native run r1).
#[unsafe(no_mangle)]
pub extern "system" fn GetRunningObjectTable(_reserved: u32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    ptr::write_ptr(out, 0);
    object::code(give(table(), out))
}

/// The table a bind context names, or the system's without a context.
pub fn table_of(pbc: u64) -> Result<Com, u32> {
    if pbc == 0 { table() } else { received(|p| invoke!(pbc, IBindCtxVtbl.get_running_object_table(p))) }
}

/// The object running under `moniker`.
pub fn running_object(pbc: u64, moniker: u64) -> Result<Option<Com>, u32> {
    let rot = table_of(pbc)?;
    let mut out: Ptr = 0;
    // `MK_E_UNAVAILABLE`, or for a table of the program's Learn's `S_FALSE`.
    match invoke!(rot.addr(), IRunningObjectTableVtbl.get_object(moniker, addr_of(&mut out))) {
        Err(hr::MK_E_UNAVAILABLE) => Ok(None),
        r => r.map(|_| Com::from_raw(nt_types::wide(out))),
    }
}
