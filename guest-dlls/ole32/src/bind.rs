//! Bind contexts, and the table of running objects (D1319, D1483).
//!
//! The table is the process's own: programs of a prefix do not reach each
//! other's objects, as COM between processes does not exist here. It gives
//! an object as it was registered, on any thread: Windows gives another
//! apartment a proxy, and combase has none for the interfaces a bound object
//! is asked for (D320), so a proxy would refuse what the pointer can do. The
//! object must bear calls from the threads that look it up.
//!
//! The objects and monikers are the program's: their `AddRef`, `Release` and
//! `IsEqual` run outside the locks, which are held for no more than a list.

use core::mem;

use com::hr;
use guest_common::com::{Com, IBindCtx, IEnumMoniker, IEnumString, IMoniker, IRunningObjectTable, IUnknown, received};
use guest_common::object::{self, FALSE, Item, OK, Shared, check, code};
use guest_common::{class, implement};
use nt_types::abi::{BindOpts, FileTime};
use ole_core::doc;
use ole_core::path::same_text;

use crate::base::{self, HEAP, Kept, Vector, cleared, file_time, give, make_room, push, text, touch_object};
use crate::imports::{self as k, ProcessHeap, RwLock};
use crate::ptr::{GuestPtr, read_bytes_into, write_bytes};

/// `CLSCTX_SERVER`.
const CLSCTX_SERVER: u32 = 0x15;
/// `sizeof(BIND_OPTS)`, the first form of the structure.
const FIRST_OPTS: u32 = 16;
const OPTS: u32 = size_of::<BindOpts>() as u32;

/// An object that the program has given the context, by a name.
#[derive(Debug)]
struct Param {
    name: Vector<u16>,
    object: Shared<Kept<IUnknown>>,
}

#[derive(Debug)]
struct Context {
    opts: BindOpts,
    bound: Vector<Com<IUnknown>>,
    params: Vector<Param>,
}

impl Context {
    fn place_of(&self, name: &[u16]) -> Option<usize> {
        self.params.iter().position(|p| same_text(&p.name, name))
    }
}

#[derive(Debug)]
struct BindCtx(RwLock<Context>);

class! { BindCtx in ProcessHeap { IBindCtx } }

pub fn new_context() -> Result<Com<IBindCtx>, u32> {
    let opts = BindOpts {
        size: OPTS,
        mode: doc::STGM_READWRITE,
        class_context: CLSCTX_SERVER,
        locale: k::GetThreadLocale(),
        ..Default::default()
    };
    let c = Context { opts, bound: Vector::new_in(HEAP), params: Vector::new_in(HEAP) };
    object::create(BindCtx(RwLock::new(c))).map(Shared::into_com)
}

implement! {
    IBindCtx for BindCtx {
        fn register_object_bound(s: Uncounted, object: GuestPtr<IUnknown>) {
            touch_object(object);
            let s = s.shared();
            if let Some(object) = Com::of(object) {
                let mut context = s.0.write();
                make_room(&mut context.bound)?;
                context.bound.push(object);
            }
            OK
        }

        fn revoke_object_bound(s, object: GuestPtr<IUnknown>) {
            let found = {
                let mut context = s.0.write();
                let i = context.bound.iter().position(|c| c.ptr() == object);
                i.map(|i| context.bound.swap_remove(i))
            };
            if found.is_some() { OK } else { Err(hr::MK_E_NOTBOUND) }
        }

        fn release_bound_objects(s) {
            let _all = {
                let mut context = s.0.write();
                mem::replace(&mut context.bound, Vector::new_in(HEAP))
            };
            OK
        }

        fn set_bind_options(s: Uncounted, options: GuestPtr<BindOpts>) {
            if options.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let n = options.cast::<u32>().read();
            if !(FIRST_OPTS..=OPTS).contains(&n) {
                return Err(hr::E_INVALIDARG);
            }
            let mut given = [0u8; OPTS as usize];
            read_bytes_into(options.cast(), &mut given[..n as usize]);

            // What the program's form does not have stays as it is.
            let mut context = s.0.write();
            write_bytes(GuestPtr::of(&mut context.opts).cast(), &given[..n as usize]);
            context.opts.size = OPTS;
            OK
        }

        fn get_bind_options(s: Uncounted, options: GuestPtr<BindOpts>) {
            if options.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let n = options.cast::<u32>().read();
            if n < FIRST_OPTS {
                return Err(hr::E_INVALIDARG);
            }
            let mut now = {
                let context = s.0.read();
                context.opts
            };
            now.size = n;
            let mut bytes = [0u8; OPTS as usize];
            read_bytes_into(GuestPtr::of(&mut now).cast(), &mut bytes);
            write_bytes(options.cast(), &bytes[..n.min(OPTS) as usize]);
            OK
        }

        fn get_running_object_table(s: Uncounted, out: GuestPtr<GuestPtr<IRunningObjectTable>>) {
            cleared(out)?;
            give(table(), out)
        }

        fn register_object_param(s: Uncounted, name: GuestPtr<u16>, object: GuestPtr<IUnknown>) {
            if name.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let name = text(name)?;
            touch_object(object);
            let s = s.shared();
            let object = Kept::new(Com::of(object).ok_or(hr::E_INVALIDARG)?)?;
            let _old = {
                let mut context = s.0.write();
                match context.place_of(&name) {
                    Some(i) => Some(mem::replace(&mut context.params[i].object, object)),
                    None => {
                        make_room(&mut context.params)?;
                        context.params.push(Param { name, object });
                        None
                    }
                }
            };
            OK
        }

        fn get_object_param(s: Uncounted, name: GuestPtr<u16>, out: GuestPtr<GuestPtr<IUnknown>>) {
            cleared(out)?;
            if name.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let name = text(name)?;
            let s = s.shared();
            let found = {
                let context = s.0.read();
                context.place_of(&name).map(|i| context.params[i].object.clone())
            };
            found.ok_or(hr::E_FAIL)?.com().give(out);
            OK
        }

        fn enum_object_param(s: Uncounted, out: GuestPtr<GuestPtr<IEnumString>>) {
            // Learn: the system's bind context does not have this.
            if !out.is_null() {
                out.write(GuestPtr::null());
            }
            Err(hr::E_NOTIMPL)
        }

        fn revoke_object_param(s: Uncounted, name: GuestPtr<u16>) {
            if name.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let name = text(name)?;
            let s = s.shared();
            let old = {
                let mut context = s.0.write();
                context.place_of(&name).map(|i| context.params.swap_remove(i))
            };
            if old.is_some() { OK } else { Err(hr::E_FAIL) }
        }
    }
}

/// `HRESULT CreateBindCtx(DWORD reserved, LPBC *ppbc)`: the reserved
/// argument is not looked at (native run r1).
#[unsafe(no_mangle)]
pub extern "system" fn CreateBindCtx(_reserved: u32, out: GuestPtr<GuestPtr<IBindCtx>>) -> u32 {
    code(cleared(out).and_then(|()| give(new_context(), out)))
}

/// The options of the program's bind context; without one, those a new one
/// has.
pub fn options(context: GuestPtr<IBindCtx>) -> Result<BindOpts, u32> {
    let mut o = BindOpts { size: OPTS, class_context: CLSCTX_SERVER, mode: doc::STGM_READWRITE, ..Default::default() };
    if !context.is_null() && check(context.get_bind_options(GuestPtr::of(&mut o))).is_err() {
        // A context of the program's may know the first form only.
        o.size = FIRST_OPTS;
        check(context.get_bind_options(GuestPtr::of(&mut o)))?;
    }
    Ok(o)
}

// ------------------------------------------------------------ the running object table

const ROTFLAGS_KNOWN: u32 = 3;
const MKRREDUCE_ALL: u32 = 0;

#[derive(Debug)]
struct Entry {
    cookie: u32,
    object: Shared<Kept<IUnknown>>,
    moniker: Shared<Kept<IMoniker>>,
    time: FileTime,
}

/// What runs.
struct Running {
    entries: Vector<Entry>,
    /// The last number that was given.
    last: u32,
}

impl Running {
    fn new() -> Running {
        Running { entries: Vector::new_in(HEAP), last: 0 }
    }

    /// A number that no entry has.
    fn new_cookie(&mut self) -> u32 {
        loop {
            self.last = self.last.wrapping_add(1).max(1);
            if !self.entries.iter().any(|e| e.cookie == self.last) {
                return self.last;
            }
        }
    }

    fn take(&mut self, cookie: u32) -> Option<Entry> {
        let i = self.entries.iter().position(|e| e.cookie == cookie)?;
        Some(self.entries.remove(i))
    }
}

/// `None` until something is registered.
static RUNNING: RwLock<Option<Running>> = RwLock::new(None);
/// The table's one object, once somebody asked for it. It is never let go of,
/// so its methods need no reference of their own.
static TABLE: RwLock<Option<Shared<Rot>>> = RwLock::new(None);

#[derive(Debug)]
struct Rot;

class! { Rot in ProcessHeap { IRunningObjectTable } }

/// `IRunningObjectTable`.
pub fn table() -> Result<Com<IRunningObjectTable>, u32> {
    {
        let table = TABLE.read();
        if let Some(table) = &*table {
            return Ok(table.as_com());
        }
    }
    let new = object::create(Rot)?;
    let mut table = TABLE.write();
    Ok(table.get_or_insert(new).as_com())
}

/// `a->IsEqual(b)`.
pub fn is_equal(a: GuestPtr<IMoniker>, b: GuestPtr<IMoniker>) -> bool {
    a == b || a.is_equal(b) == hr::S_OK
}

/// What the table has for a moniker.
struct Found {
    object: Shared<Kept<IUnknown>>,
    time: FileTime,
}

/// What runs under `moniker`. The monikers are the program's own objects, so
/// they are compared outside the lock.
fn find(moniker: GuestPtr<IMoniker>) -> Result<Option<Found>, u32> {
    let mut list = Vector::new_in(HEAP);
    {
        let running = RUNNING.read();
        for e in running.iter().flat_map(|r| &r.entries) {
            push(&mut list, (e.moniker.clone(), Found { object: e.object.clone(), time: e.time }))?;
        }
    }
    Ok(list.into_iter().find(|(m, _)| is_equal(m.ptr(), moniker)).map(|(_, found)| found))
}

implement! {
    IRunningObjectTable for Rot {
        fn register(
            s: Uncounted, flags: u32, object: GuestPtr<IUnknown>, name: GuestPtr<IMoniker>, cookie: GuestPtr<u32>,
        ) {
            if cookie.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            cookie.write(0);
            if flags & !ROTFLAGS_KNOWN != 0 || name.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let object = Kept::new(Com::of(object).ok_or(hr::E_INVALIDARG)?)?;
            let context = new_context()?;
            let (context, null) = (context.ptr(), GuestPtr::null());
            let moniker = Kept::new(received(|out| name.reduce(context, MKRREDUCE_ALL, null, out))?)?;
            let mut time = FileTime::default();
            if check(moniker.ptr().get_time_of_last_change(context, GuestPtr::null(), GuestPtr::of(&mut time))).is_err()
            {
                // It has none: that of the registration (inferred).
                time = file_time(base::now());
            }
            // Of two calls at once one is the first in the table, and the
            // other finds it there.
            let mut before = Vector::new_in(HEAP);
            let id = {
                let mut running = RUNNING.write();
                let running = running.get_or_insert_with(Running::new);
                running.entries.iter().try_for_each(|e| push(&mut before, e.moniker.clone()))?;
                make_room(&mut running.entries)?;
                let cookie = running.new_cookie();
                running.entries.push(Entry { cookie, object, moniker: moniker.clone(), time });
                cookie
            };
            cookie.write(id);
            let twice = before.iter().any(|m| is_equal(m.ptr(), moniker.ptr()));
            Ok(if twice { hr::MK_S_MONIKERALREADYREGISTERED } else { hr::S_OK })
        }

        fn revoke(s: Uncounted, cookie: u32) {
            let old = {
                let mut running = RUNNING.write();
                running.as_mut().and_then(|r| r.take(cookie))
            };
            if old.is_some() { OK } else { Err(hr::E_INVALIDARG) }
        }

        fn is_running(s: Uncounted, name: GuestPtr<IMoniker>) {
            if name.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            if find(name)?.is_some() { OK } else { FALSE }
        }

        fn get_object(s: Uncounted, name: GuestPtr<IMoniker>, out: GuestPtr<GuestPtr<IUnknown>>) {
            cleared(out)?;
            if name.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            find(name)?.ok_or(hr::MK_E_UNAVAILABLE)?.object.com().give(out);
            OK
        }

        fn note_change_time(s: Uncounted, cookie: u32, time: GuestPtr<FileTime>) {
            if time.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let time = time.read();
            let mut running = RUNNING.write();
            let entry = running.iter_mut().flat_map(|r| &mut r.entries).find(|e| e.cookie == cookie);
            entry.ok_or(hr::E_INVALIDARG)?.time = time;
            OK
        }

        fn get_time_of_last_change(s: Uncounted, name: GuestPtr<IMoniker>, out: GuestPtr<FileTime>) {
            if name.is_null() || out.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let Some(found) = find(name)? else { return FALSE };
            out.write(found.time);
            OK
        }

        fn enum_running(s: Uncounted, out: GuestPtr<GuestPtr<IEnumMoniker>>) {
            cleared(out)?;
            let mut list = Vector::new_in(HEAP);
            {
                let running = RUNNING.read();
                running.iter().flat_map(|r| &r.entries).try_for_each(|e| push(&mut list, e.moniker.clone()))?;
            }
            let mut v = Vector::new_in(HEAP);
            list.iter().try_for_each(|m| push(&mut v, OneMoniker(m.com())))?;
            give(base::enumerate(v), out)
        }
    }
}

/// What `IEnumMoniker` gives.
#[derive(Debug)]
pub struct OneMoniker(pub Com<IMoniker>);

impl Item for OneMoniker {
    type Enumerates = IEnumMoniker;
    type Heap = ProcessHeap;
    fn give(&self) -> Result<GuestPtr<IMoniker>, u32> {
        Ok(self.0.clone().into_raw())
    }
    fn undo(m: GuestPtr<IMoniker>) {
        drop(Com::from_raw(m));
    }
}

/// The next moniker of an `IEnumMoniker`, the program's or ole32's.
pub fn next_moniker(list: &Com<IEnumMoniker>) -> Result<Option<Com<IMoniker>>, u32> {
    Ok(list.ptr().next_one()?.and_then(Com::from_raw))
}

/// `HRESULT GetRunningObjectTable(DWORD reserved, LPRUNNINGOBJECTTABLE
/// *pprot)`: the reserved argument is not looked at (native run r1).
#[unsafe(no_mangle)]
pub extern "system" fn GetRunningObjectTable(_reserved: u32, out: GuestPtr<GuestPtr<IRunningObjectTable>>) -> u32 {
    code(cleared(out).and_then(|()| give(table(), out)))
}

/// The table a bind context names, or the system's without a context.
pub fn table_of(context: GuestPtr<IBindCtx>) -> Result<Com<IRunningObjectTable>, u32> {
    if context.is_null() { table() } else { received(|out| context.get_running_object_table(out)) }
}

/// The object running under `moniker`.
pub fn running_object(context: GuestPtr<IBindCtx>, moniker: GuestPtr<IMoniker>) -> Result<Option<Com<IUnknown>>, u32> {
    let table = table_of(context)?;
    let mut out = GuestPtr::null();
    // `MK_E_UNAVAILABLE`, or for a table of the program's Learn's `S_FALSE`.
    match check(table.ptr().get_object(moniker, GuestPtr::of(&mut out))) {
        Err(hr::MK_E_UNAVAILABLE) => Ok(None),
        r => r.map(|_| Com::from_raw(out)),
    }
}
