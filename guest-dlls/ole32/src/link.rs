//! Linked objects (P14, D1319): where their source is, and the connection
//! with it while it runs.

use com::guid::{IID_IADVISESINK, IID_IDATAOBJECT, IID_IOLECONTAINER, IID_IOLEOBJECT, IID_IPERSIST, IID_IUNKNOWN};
use com::hr;
use guest_common::object::{
    self, Answer, Class, Com, FALSE, OK, Shared, Weak, create, read_guid, received, same_object,
};
use guest_common::{interface, invoke};
use nt_types::abi::{
    IAdviseSinkVtbl, IBindCtxVtbl, IMonikerVtbl, IOleClientSiteVtbl, IOleContainerVtbl, IOleLinkVtbl, IOleObjectVtbl,
    IPersistStorageVtbl, IStreamVtbl,
};
use nt_types::{Ptr, narrow, wide};
use ole_core::oleds::{self, FLAG_LINK, Ole};

use crate::advise::clear;
use crate::cache::ALL_BUT_NODATA;
use crate::embed::{Embedded, container_moniker};
use crate::imports::{self as k, CoTaskBlock, ProcessHeap};
use crate::old::base::{HEAP, Vector, append, now, text, with_nul};
use crate::old::{stamps, storage};
use crate::ptr::{self, addr_of};
use crate::{bind, moniker, parse};

const NULL_CLASS: [u8; 16] = [0; 16];
const OLEUPDATE_ALWAYS: u32 = 1;
const OLEUPDATE_ONCALL: u32 = 3;
const EVENIFCLASSDIFF: u32 = 1;

/// The running source of a link.
#[derive(Clone)]
pub struct Bound {
    pub object: Com,
    pub ole: Option<Com>,
    pub data: Option<Com>,
    /// The connection of `IOleObject::Advise`, or 0.
    sink: u32,
    /// The container that is locked for as long.
    container: Option<Com>,
}

impl Bound {
    /// End what `attach` began with the source and its container.
    fn leave(&self) {
        if let Some(o) = self.ole.as_ref().filter(|_| self.sink != 0) {
            let _gone = invoke!(o.addr(), IOleObjectVtbl.unadvise(self.sink));
        }
        if let Some(c) = &self.container {
            let _gone = invoke!(c.addr(), IOleContainerVtbl.lock_container(0u32));
        }
    }
}

/// What a link knows of its source.
pub struct Link {
    /// From the document the link is in.
    relative: Option<Com>,
    absolute: Option<Com>,
    /// The class the source had when it was last bound.
    pub clsid: [u8; 16],
    update: u32,
    /// When the link was last updated and checked, and the source changed.
    times: [u64; 3],
    bound: Option<Bound>,
    /// How often it was given another source.
    turn: u32,
    /// It is being bound: its source's code runs.
    is_binding: bool,
}

impl Default for Link {
    fn default() -> Link {
        Link {
            relative: None,
            absolute: None,
            clsid: NULL_CLASS,
            update: OLEUPDATE_ALWAYS,
            times: [0; 3],
            bound: None,
            turn: 0,
            is_binding: false,
        }
    }
}

/// A saved moniker: its class and its data.
fn moniker_of(b: &[u8]) -> Result<Com, u32> {
    let s = received(|p| object::check(k::CreateStreamOnHGlobal(0, 1, p)))?;
    storage::write_all(s.addr(), b)?;
    invoke!(s.addr(), IStreamVtbl.seek(ptr::Arg64(0), 0u32, 0u64))?;
    moniker::component(s.addr(), 0)
}

fn bytes_of(m: &Com) -> Result<Vector<u8>, u32> {
    let s = received(|p| object::check(k::CreateStreamOnHGlobal(0, 1, p)))?;
    object::check(parse::OleSaveToStream(narrow(m.addr()), narrow(s.addr())))?;
    invoke!(s.addr(), IStreamVtbl.seek(ptr::Arg64(0), 0u32, 0u64))?;
    stamps::read_rest(s.addr())
}

/// The way from the document `container` to `absolute`, when there is one.
fn relative_to(container: Option<&Com>, absolute: &Com) -> Option<Com> {
    let mut m: Ptr = 0;
    let r = invoke!(container?.addr(), IMonikerVtbl.relative_path_to(absolute, addr_of(&mut m)));
    let m = Com::from_raw(wide(m));
    // `MK_S_HIM`: only the whole moniker leads there.
    if r == OK { m } else { None }
}

fn composed(container: &Com, relative: &Com) -> Option<Com> {
    received(|p| invoke!(container.addr(), IMonikerVtbl.compose_with(relative, 0u32, p))).ok()
}

/// The class an object says its data is of.
fn class_of(object: &Com) -> Option<[u8; 16]> {
    let mut c = NULL_CLASS;
    let at = addr_of(&mut c);
    let ole = object.query(&IID_IOLEOBJECT).and_then(|o| invoke!(o.addr(), IOleObjectVtbl.get_user_class_id(at)));
    let found = ole.or_else(|_| {
        // `IPersist` is the beginning of every IPersistXXX.
        object.query(&IID_IPERSIST).and_then(|p| invoke!(p.addr(), IPersistStorageVtbl.get_class_id(at)))
    });
    found.is_ok().then_some(c)
}

/// `pbc`, or a context of our own.
fn context(pbc: u64) -> Result<Com, u32> {
    Com::of(pbc).map_or_else(bind::new_context, Ok)
}

fn changed_at(m: &Com) -> Result<u64, u32> {
    let mut t = 0u64;
    invoke!(m.addr(), IMonikerVtbl.get_time_of_last_change(&context(0)?, 0u64, addr_of(&mut t)))?;
    Ok(t)
}

impl Link {
    pub fn is_automatic(&self) -> bool {
        self.update == OLEUPDATE_ALWAYS
    }

    /// The link `storage` holds.
    pub fn load(storage: u64) -> Result<Link, u32> {
        let s = stamps::open_stream(storage, oleds::OLE, stamps::READ)?;
        let b = stamps::read_rest(s.addr())?;
        let ole = Ole::parse(&b)?;
        let l = ole.link.ok_or(hr::STG_E_INVALIDHEADER)?;
        Ok(Link {
            relative: l.relative.map(moniker_of).transpose()?,
            absolute: l.absolute.map(moniker_of).transpose()?,
            clsid: l.clsid,
            update: ole.update,
            times: l.times,
            bound: None,
            turn: 0,
            is_binding: false,
        })
    }
}

impl Embedded {
    pub fn bound(&self) -> Result<Option<Bound>, u32> {
        self.state(|s| s.link.bound.clone())
    }

    fn container(&self) -> Result<Option<Com>, u32> {
        Ok(self.site()?.and_then(|s| container_moniker(&s)))
    }

    /// The source's moniker: by the way from the document it is in, else the
    /// whole one.
    fn source(&self) -> Result<Option<Com>, u32> {
        let (relative, absolute) = self.state(|s| (s.link.relative.clone(), s.link.absolute.clone()))?;
        let near = match (self.container()?, relative) {
            (Some(c), Some(r)) => composed(&c, &r),
            _ => None,
        };
        Ok(near.or(absolute))
    }

    pub fn set_source(&self, moniker: Option<Com>, clsid: [u8; 16]) -> Result<(), u32> {
        self.unbind()?;
        let relative = match &moniker {
            Some(m) => relative_to(self.container()?.as_ref(), m),
            None => None,
        };
        let _old = self.state(|s| {
            s.kept.touch();
            let l = &mut s.link;
            l.clsid = clsid;
            l.turn += 1;
            (core::mem::replace(&mut l.absolute, moniker), core::mem::replace(&mut l.relative, relative))
        })?;
        Ok(())
    }

    /// The document has another moniker, `now` or what the site says.
    pub fn container_moved(&self, now: Option<Com>) -> Result<(), u32> {
        let container = match now {
            Some(m) => Some(m),
            None => self.container()?,
        };
        if let Some(a) = self.state(|s| s.link.absolute.clone())? {
            let r = relative_to(container.as_ref(), &a);
            let _old = self.state(|s| {
                s.kept.touch();
                core::mem::replace(&mut s.link.relative, r)
            })?;
        }
        Ok(())
    }

    /// `IOleLink::BindToSource`. From the source's code, while it is bound,
    /// it is `E_FAIL` (native run r2, from the source's `Advise`).
    pub fn bind(&self, flags: u32, pbc: u64) -> Answer {
        if self.bound()?.is_some() {
            return OK;
        }
        if self.state(|s| core::mem::replace(&mut s.link.is_binding, true))? {
            return Err(hr::E_FAIL);
        }
        let r = self.bind_now(flags, pbc);
        self.state(|s| s.link.is_binding = false)?;
        r
    }

    fn bind_now(&self, flags: u32, pbc: u64) -> Answer {
        let (relative, absolute, clsid, turn) =
            self.state(|s| (s.link.relative.clone(), s.link.absolute.clone(), s.link.clsid, s.link.turn))?;
        // Learn's E_UNSPEC is an old name; that it is this one is inferred.
        let absolute = absolute.ok_or(hr::E_FAIL)?;
        let pbc = context(pbc)?;
        let to = |m: &Com| {
            let mut iid = IID_IUNKNOWN;
            received(|p| invoke!(m.addr(), IMonikerVtbl.bind_to_object(&pbc, 0u64, addr_of(&mut iid), p)))
        };
        let container = self.container()?;
        let near = container.as_ref().zip(relative.as_ref()).and_then(|(c, r)| composed(c, r));
        let first = near.and_then(|m| to(&m).ok().map(|o| (o, m, relative)));
        let (object, absolute, relative) = match first {
            Some(f) => f,
            None => {
                let o = to(&absolute)?;
                let r = relative_to(container.as_ref(), &absolute);
                (o, absolute, r)
            }
        };
        let class = class_of(&object).unwrap_or(clsid);
        if clsid != NULL_CLASS && class != clsid && flags & EVENIFCLASSDIFF == 0 {
            return Err(hr::OLE_E_CLASSDIFF);
        }
        if !self.attach(object, class, turn)? {
            return OK;
        }
        let _old = self.state(|s| {
            let l = &mut s.link;
            (l.absolute.replace(absolute), core::mem::replace(&mut l.relative, relative))
        })?;
        self.follow()?;
        OK
    }

    /// `IOleLink::BindIfRunning`.
    fn bind_if_running(&self) -> Answer {
        if self.bound()?.is_some() {
            return OK;
        }
        let m = self.source()?.ok_or(hr::E_FAIL)?;
        let pbc = context(0)?;
        match invoke!(m.addr(), IMonikerVtbl.is_running(&pbc, 0u64, 0u64)) {
            OK => self.bind(0, pbc.addr()),
            r => r.and(FALSE),
        }
    }

    /// Connect with the running source. The program's code ran since the
    /// link was seen unbound, and runs here: false when it was bound
    /// meanwhile, and `MK_E_NOOBJECT` when it has another source (native run
    /// r2); this connection is undone then.
    fn attach(&self, object: Com, clsid: [u8; 16], turn: u32) -> Result<bool, u32> {
        let ole = object.query(&IID_IOLEOBJECT).ok();
        let data = object.query(&IID_IDATAOBJECT).ok();
        let mut sink = 0u32;
        if let Some(o) = &ole {
            let ear = self.watch.interface(0);
            // One without connections has nothing to tell.
            let _none = invoke!(o.addr(), IOleObjectVtbl.advise(&ear, addr_of(&mut sink)));
        }
        let site = self.site()?;
        let container = site.and_then(|s| received(|p| invoke!(s.addr(), IOleClientSiteVtbl.get_container(p))).ok());
        let container = container.and_then(|c| c.query(&IID_IOLECONTAINER).ok());
        if let Some(c) = &container {
            let _none = invoke!(c.addr(), IOleContainerVtbl.lock_container(1u32));
        }
        let new = Bound { object, ole, data: data.clone(), sink, container };
        let late = self.state(|s| {
            if s.link.bound.is_some() || s.link.turn != turn {
                return Some((new, s.link.turn != turn));
            }
            if s.link.clsid != clsid {
                s.kept.touch();
            }
            s.link.clsid = clsid;
            s.link.bound = Some(new);
            None
        })?;
        if let Some((new, moved)) = late {
            new.leave();
            return if moved { Err(hr::MK_E_NOOBJECT) } else { Ok(false) };
        }
        if let Some(d) = data {
            self.data.attach(&d)?;
            // A sink's code may have let the source go.
            if self.bound()?.and_then(|b| b.data).is_none_or(|b| b.addr() != d.addr()) {
                self.data.detach(&d)?;
            }
        }
        Ok(true)
    }

    /// An automatic link's caches are updated now, and with every change.
    fn follow(&self) -> Result<(), u32> {
        self.refresh_automatic()?;
        if let Some(d) = self.bound()?.and_then(|b| b.data)
            && self.state(|s| s.link.is_automatic())?
        {
            self.cache.on_run(d.addr())?;
        }
        Ok(())
    }

    /// `IOleLink::UnbindSource`.
    pub fn unbind(&self) -> Result<(), u32> {
        let Some(b) = self.state(|s| s.link.bound.take())? else { return Ok(()) };
        self.cache.on_stop()?;
        if let Some(d) = &b.data {
            self.data.detach(d)?;
        }
        b.leave();
        Ok(())
    }

    /// `IOleLink::Update`. A source that did not run before is let go again
    /// (inferred: Learn has the bind context keep it). One that cannot be
    /// bound to is the moniker's error, not Learn's
    /// `OLE_E_CANT_BINDTOSOURCE` (D1403).
    pub fn update(&self, pbc: u64) -> Answer {
        let ran = self.bound()?.is_some();
        self.bind(0, pbc)?;
        let r = (|| {
            let b = self.bound()?.ok_or(hr::OLE_E_CANT_BINDTOSOURCE)?;
            if pbc != 0 {
                invoke!(pbc, IBindCtxVtbl.register_object_bound(&b.object))?;
            }
            let data = b.data.ok_or(hr::OLE_E_CANT_BINDTOSOURCE)?;
            let r = self.cache.update(data.addr(), ALL_BUT_NODATA)?;
            let source = self.source()?.and_then(|m| changed_at(&m).ok()).unwrap_or(0);
            self.state(|s| {
                s.kept.touch();
                s.link.times = [now(), now(), source];
            })?;
            Ok(r)
        })();
        if !ran {
            self.unbind()?;
        }
        r
    }

    /// `IOleObject::IsUpToDate`.
    pub fn is_current(&self) -> Answer {
        let m = self.source()?.ok_or(hr::MK_E_UNAVAILABLE)?;
        let source = changed_at(&m)?;
        let same = self.state(|s| {
            s.link.times[1] = now();
            s.link.times[2] == source
        })?;
        if same { OK } else { FALSE }
    }

    /// Write the link's part of the storage.
    pub fn save_link(&self, storage: u64) -> Result<(), u32> {
        self.container_moved(None)?;
        let (relative, absolute, clsid, update, times) = self.state(|s| {
            let l = &s.link;
            (l.relative.clone(), l.absolute.clone(), l.clsid, l.update, l.times)
        })?;
        let relative = relative.as_ref().map(bytes_of).transpose()?;
        let name = absolute.as_ref().and_then(|m| display_name(m).ok());
        let absolute = absolute.as_ref().map(bytes_of).transpose()?;
        let mut display = Vector::new_in(HEAP);
        for c in name.iter().flatten() {
            append(&mut display, &c.to_le_bytes())?;
        }
        let link = oleds::Link {
            relative: relative.as_deref(),
            absolute: absolute.as_deref(),
            clsid,
            display_name: &display,
            times,
        };
        let b = Ole { flags: FLAG_LINK, update, reserved: None, link: Some(link) }.write(&HEAP)?;
        stamps::put_stream(storage, oleds::OLE, &b)
    }
}

fn display_name(m: &Com) -> Result<Vector<u16>, u32> {
    let mut p: Ptr = 0;
    invoke!(m.addr(), IMonikerVtbl.get_display_name(&context(0)?, 0u64, addr_of(&mut p)))?;
    text(CoTaskBlock::from_raw(wide(p)).ok_or(hr::E_UNEXPECTED)?.addr())
}

interface! {
    pub LinkVt: IOleLinkVtbl for Embedded[5] {
        fn set_update_options(s, options: u32) {
            if !matches!(options, OLEUPDATE_ALWAYS | OLEUPDATE_ONCALL) {
                return Err(hr::E_INVALIDARG);
            }
            s.state(|s| {
                if s.link.update != options {
                    s.kept.touch();
                }
                s.link.update = options;
            })?;
            if options == OLEUPDATE_ALWAYS { s.follow()? } else { s.cache.on_stop()? }
            OK
        }
        fn get_update_options(s, out: P) {
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            ptr::write_u32(out, s.state(|s| s.link.update)?);
            OK
        }
        fn set_source_moniker(s, m: P, clsid: P) {
            s.set_source(Com::of(m), if clsid == 0 { NULL_CLASS } else { read_guid(clsid) })?;
            OK
        }
        fn get_source_moniker(s, out: P) {
            clear(out)?;
            s.source()?.ok_or(hr::MK_E_UNAVAILABLE)?.give(out);
            OK
        }
        fn set_source_display_name(s, name: P) {
            if name == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let name = with_nul(&text(name)?)?;
            let (pbc, mut n, mut m) = (bind::new_context()?, 0u32, 0);
            let at = narrow(name.as_ptr() as u64);
            let r = parse::MkParseDisplayName(narrow(pbc.addr()), at, narrow(addr_of(&mut n)), narrow(addr_of(&mut m)));
            let m = Com::from_raw(wide(m));
            object::check(r)?;
            let class = s.state(|s| s.link.clsid)?;
            s.set_source(m, class)?;
            // One that runs is bound at once (D1403); that an error of it is
            // none of this is inferred.
            let _bound = s.bind_if_running();
            OK
        }
        fn get_source_display_name(s, out: P) {
            clear(out)?;
            let m = s.source()?.ok_or(hr::E_FAIL)?;
            invoke!(m.addr(), IMonikerVtbl.get_display_name(&context(0)?, 0u64, out))
        }
        fn bind_to_source(s, flags: u32, pbc: P) {
            s.bind(flags, pbc)
        }
        fn bind_if_running(s) {
            s.bind_if_running()
        }
        fn get_bound_source(s, out: P) {
            clear(out)?;
            s.bound()?.ok_or(hr::E_FAIL)?.object.give(out);
            OK
        }
        fn unbind_source(s) {
            s.unbind()?;
            OK
        }
        fn update(s, pbc: P) {
            s.update(pbc)
        }
    }
}

// ------------------------------------------------------------ listening to the source

/// The sink of a link's connection with its source. It may outlive the link.
#[derive(Debug)]
pub struct Watch(Weak<Embedded>);

impl Class for Watch {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [WatchVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        (*iid == IID_IADVISESINK).then_some(0)
    }
}

impl Watch {
    pub fn new() -> Result<Shared<Watch>, u32> {
        create(Watch(Weak::new()))
    }

    pub fn start(&self, e: &Shared<Embedded>) {
        self.0.set(e);
    }

    pub fn end(&self) {
        self.0.clear();
    }

    /// The link, which stays while it is told something.
    fn link(&self) -> Option<Shared<Embedded>> {
        self.0.get()
    }
}

interface! {
    WatchVt: IAdviseSinkVtbl for Watch[0] {
        // The cache and the program's sinks have connections of their own.
        fn on_data_change(s, _etc: P, _m: P) {
            OK
        }
        fn on_view_change(s, _aspect: u32, _lindex: i32) {
            OK
        }
        // The program's sinks are not told of it (native run r2).
        fn on_rename(s, m: P) {
            if let (Some(e), Some(m)) = (s.link(), Com::of(m)) {
                let relative = relative_to(e.container()?.as_ref(), &m);
                let same = e.state(|s| s.link.absolute.clone())?.is_some_and(|a| same_object(a.addr(), m.addr()));
                let _old = e.state(|s| {
                    if !same {
                        s.kept.touch();
                    }
                    let l = &mut s.link;
                    (l.absolute.replace(m), core::mem::replace(&mut l.relative, relative))
                })?;
            }
            OK
        }
        fn on_save(s) {
            if let Some(e) = s.link() {
                e.refresh_automatic()?;
                e.sinks.saved()?;
            }
            OK
        }
        fn on_close(s) {
            if let Some(e) = s.link() {
                e.unbind()?;
                e.sinks.closed()?;
            }
            OK
        }
    }
}
