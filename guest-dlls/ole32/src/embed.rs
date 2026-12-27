//! The objects of a container that ole32 makes itself (P14, D1319): the
//! default handler, linked objects (`link.rs`) and static pictures.
//!
//! There are no servers in other processes (D319), and an embedded object's
//! server is one: the default handler never gets its object to run. It
//! keeps the object's storage and cache, answers from the registry, and
//! says `OLE_E_NOTRUNNING` or `REGDB_E_CLASSNOTREG` for the rest.

use core::sync::atomic::{AtomicU64, Ordering};

use com::guid::{
    CLSID_PICTURE_ENHMETAFILE, CLSID_STATICDIB, CLSID_STATICMETAFILE, CLSID_STDOLELINK, IID_IDATAOBJECT, IID_IOLELINK,
    IID_IOLEOBJECT, IID_IPERSIST, IID_IPERSISTSTORAGE, IID_IRUNNABLEOBJECT, IID_IUNKNOWN,
};
use com::hr;
use guest_common::com::{Com as TypedCom, Guid, IUnknown};
use guest_common::object::{
    self, Answer, Class, Com, FALSE, OK, Shared, code, create, read_guid, received, write_guid,
};
use guest_common::{interface, invoke};
use nt_types::abi::{
    FormatEtc, IDataObjectVtbl, IOleClientSiteVtbl, IOleObjectVtbl, IPersistStorageVtbl, IRunnableObjectVtbl,
    IStorageVtbl, StgMedium,
};
use nt_types::{Ptr, wide};

use crate::advise::{DataSinks, OleSinks, clear};
use crate::cache::{self, ALL_BUT_NODATA, Cache};
use crate::classes;
use crate::clipboard::asked;
use crate::imports::{self as k, CoTaskBlock, ProcessHeap};
use crate::keep::Kept;
use crate::link::{Link, LinkVt, Watch};
use crate::old::base::{enumerate, give, task_text};
use crate::ptr::{self, GuestPtr, Monitor};

const OLEMISC_STATIC: u32 = 8;
const OLEMISC_CANTLINKINSIDE: u32 = 0x10;
const OLEMISC_ISLINKOBJECT: u32 = 0x40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Handler,
    Link,
    Picture,
}

#[derive(Default)]
pub struct State {
    pub site: Option<Com>,
    pub kept: Kept,
    pub link: Link,
}

/// One of ole32's objects. Its first interface is its own `IUnknown`.
pub struct Embedded {
    outer: AtomicU64,
    clsid: [u8; 16],
    kind: Kind,
    pub cache: Shared<Cache>,
    pub sinks: OleSinks,
    pub data: DataSinks,
    state: Monitor<State>,
    /// What listens to a link's source.
    pub watch: Shared<Watch>,
}

impl core::fmt::Debug for Embedded {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Embedded({:?})", self.kind)
    }
}

impl Class for Embedded {
    type Heads = [Ptr; 6];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 6] {
        [
            object::inner_vtable::<Embedded>(),
            ObjectVt::vtable(),
            DataVt::vtable(),
            StorageVt::vtable(),
            RunnableVt::vtable(),
            LinkVt::vtable(),
        ]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        match *iid {
            IID_IOLEOBJECT => Some(1),
            IID_IDATAOBJECT => Some(2),
            IID_IPERSISTSTORAGE | IID_IPERSIST => Some(3),
            // A picture has no other state to go to.
            IID_IRUNNABLEOBJECT if self.kind != Kind::Picture => Some(4),
            IID_IOLELINK if self.kind == Kind::Link => Some(5),
            _ => None,
        }
    }
    fn outer(&self) -> u64 {
        self.outer.load(Ordering::Acquire)
    }
    fn part(&self, iid: &Guid) -> Result<TypedCom<IUnknown>, u32> {
        cache::part(&self.cache, iid)
    }
    fn end(&self) {
        // The source may keep the sink.
        self.watch.end();
        let _done = self.unbind();
    }
}

fn new(clsid: [u8; 16], kind: Kind, outer: u64) -> Result<Shared<Embedded>, u32> {
    let e = create(Embedded {
        outer: AtomicU64::new(outer),
        clsid,
        kind,
        cache: cache::new(clsid, kind == Kind::Picture)?,
        sinks: OleSinks::default(),
        data: DataSinks::default(),
        state: Monitor::new(State::default()),
        watch: Watch::new()?,
    })?;
    e.watch.start(&e);
    e.cache.aggregate(if outer == 0 { e.head(0) } else { outer });
    Ok(e)
}

/// The default handler of class `clsid`; its own `IUnknown`.
pub fn handler(clsid: [u8; 16], outer: u64) -> Result<Com, u32> {
    Ok(new(clsid, Kind::Handler, outer)?.into_interface(0))
}

/// Which of ole32's own embeddable classes `clsid` is.
pub fn kind_of(clsid: &[u8; 16]) -> Option<Kind> {
    match *clsid {
        CLSID_STDOLELINK => Some(Kind::Link),
        CLSID_STATICDIB | CLSID_STATICMETAFILE | CLSID_PICTURE_ENHMETAFILE => Some(Kind::Picture),
        _ => None,
    }
}

/// A new object of ole32's class `clsid`, blank; its own `IUnknown`.
pub fn instance(clsid: &[u8; 16], outer: u64) -> Option<Result<Com, u32>> {
    kind_of(clsid).map(|kind| new(*clsid, kind, outer).map(|e| e.into_interface(0)))
}

/// `HRESULT OleCreateDefaultHandler(REFCLSID clsid, LPUNKNOWN pUnkOuter,
/// REFIID riid, LPVOID *lplpObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateDefaultHandler(clsid: Ptr, outer: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let (clsid, outer, iid) = (wide(clsid), wide(outer), wide(iid));
    code(clear(wide(out)).and_then(|out| {
        if clsid == 0 || iid == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let iid = read_guid(iid);
        if outer != 0 && iid != IID_IUNKNOWN {
            return Err(hr::E_INVALIDARG);
        }
        give(handler(read_guid(clsid), outer)?.query(&iid), out)
    }))
}

impl Embedded {
    pub fn state<R>(&self, f: impl FnOnce(&mut State) -> R) -> Result<R, u32> {
        self.state.with(f).ok_or(hr::E_UNEXPECTED)
    }

    pub fn site(&self) -> Result<Option<Com>, u32> {
        self.state(|s| s.site.clone())
    }

    /// The class to look up: a link's is its source's.
    fn user_class(&self) -> Result<[u8; 16], u32> {
        if self.kind == Kind::Link { self.state(|s| s.link.clsid) } else { Ok(self.clsid) }
    }

    /// The source's `IDataObject`, while it runs.
    fn live_data(&self) -> Result<Com, u32> {
        self.bound()?.and_then(|b| b.data).ok_or(hr::OLE_E_NOTRUNNING)
    }

    /// The source's `IOleObject`, while it runs.
    fn live(&self) -> Result<Com, u32> {
        self.bound()?.and_then(|b| b.ole).ok_or(hr::OLE_E_NOTRUNNING)
    }

    /// What the running source says, unless that is to look in the registry
    /// or it does not run.
    fn ask(&self, f: impl FnOnce(&Com) -> Answer) -> Result<Option<u32>, u32> {
        match self.live().map(|o| f(&o)) {
            Err(_) | Ok(Ok(hr::OLE_S_USEREG)) => Ok(None),
            Ok(r) => r.map(Some),
        }
    }

    fn run(&self, pbc: u64) -> Answer {
        match self.kind {
            Kind::Link => self.bind(0, pbc),
            _ => Err(hr::REGDB_E_CLASSNOTREG),
        }
    }

    /// The user type in the object's storage.
    fn stored_user_type(&self) -> Option<CoTaskBlock> {
        let storage = self.state(|s| s.kept.storage()).ok()??;
        let (_, name) = crate::stamps::read_user_type(GuestPtr::new(storage.addr())).ok()?;
        crate::base::task_text(&name).ok()
    }

    fn save(&self, storage: u64, same: bool) -> Answer {
        if storage == 0 {
            return Err(hr::E_INVALIDARG);
        }
        // Of the cache alone it is not refused (D1403).
        if self.state(|s| s.kept.is_away())? {
            return Err(hr::E_INVALIDARG);
        }
        match self.kind {
            Kind::Picture => {}
            Kind::Handler => {
                let own = self.state(|s| s.kept.storage())?;
                if let Some(own) = own.filter(|_| !same) {
                    // The object's own data, which only its server knows.
                    invoke!(own.addr(), IStorageVtbl.copy_to(0u32, 0u64, 0u64, storage))?;
                }
                object::check(crate::stamps::WriteOleStg(
                    GuestPtr::new(storage),
                    GuestPtr::null(),
                    0,
                    GuestPtr::null(),
                ))?;
            }
            Kind::Link => {
                self.refresh_automatic()?;
                self.save_link(storage)?;
            }
        }
        self.cache.save(storage, same)?;
        self.state(|s| s.kept.saved(same))?;
        OK
    }
}

interface! {
    ObjectVt: IOleObjectVtbl for Embedded[1] {
        fn set_client_site(s, site: P) {
            let _old = s.state(|st| core::mem::replace(&mut st.site, Com::of(site)))?;
            OK
        }
        fn get_client_site(s, out: P) {
            clear(out)?;
            ptr::write_ptr(out, s.site()?.map_or(0, Com::into_raw));
            OK
        }
        // For the window of the object's server, which there is not; a link
        // has no use for them.
        fn set_host_names(s, app: P, _object: P) {
            if app == 0 { Err(hr::E_INVALIDARG) } else { OK }
        }
        fn close(s, _save: u32) {
            s.refresh_automatic()?;
            s.unbind()?;
            OK
        }
        fn set_moniker(s, which: u32, moniker: P) {
            const CONTAINER: u32 = 1;
            const OBJFULL: u32 = 3;
            if !(CONTAINER..=OBJFULL).contains(&which) {
                return Err(hr::E_INVALIDARG);
            }
            if s.kind == Kind::Link {
                s.container_moved(Com::of(moniker).filter(|_| which == CONTAINER))?;
            }
            // The sinks are the running object's to tell (D1403).
            OK
        }
        // Without a site it is not Learn's `E_UNEXPECTED` (native run r2). That
        // it does not run is no reason (D1403).
        fn get_moniker(s, assign: u32, which: u32, out: P) {
            clear(out)?;
            let site = s.site()?.ok_or(hr::E_FAIL)?;
            invoke!(site.addr(), IOleClientSiteVtbl.get_moniker(assign, which, out))
        }
        fn init_from_data(s, data: P, creation: u32, reserved: u32) {
            invoke!(s.live()?.addr(), IOleObjectVtbl.init_from_data(data, creation, reserved))
        }
        fn get_clipboard_data(s, reserved: u32, out: P) {
            clear(out)?;
            invoke!(s.live()?.addr(), IOleObjectVtbl.get_clipboard_data(reserved, out))
        }
        fn do_verb(s, verb: i32, msg: P, site: P, lindex: i32, window: H, bounds: P) {
            match s.kind {
                Kind::Picture => return Err(hr::OLE_E_STATIC),
                Kind::Handler => s.run(0),
                Kind::Link => s.bind(0, 0),
            }?;
            let o = s.live().map_err(|_| hr::OLEOBJ_E_NOVERBS)?;
            invoke!(o.addr(), IOleObjectVtbl.do_verb(verb, msg, site, lindex, window, bounds))
        }
        fn enum_verbs(s, out: P) {
            clear(out)?;
            if s.kind == Kind::Picture {
                return Err(hr::OLEOBJ_E_NOVERBS);
            }
            if let Some(c) = s.ask(|o| invoke!(o.addr(), IOleObjectVtbl.enum_verbs(out)))? {
                return Ok(c);
            }
            give(enumerate(classes::verbs(&s.user_class()?)?), out)
        }
        fn update(s) {
            match s.kind {
                Kind::Picture => OK,
                // It has to run to give new data, and cannot.
                Kind::Handler => s.run(0),
                Kind::Link => s.update(0),
            }
        }
        fn is_up_to_date(s) {
            match s.kind {
                Kind::Picture => OK,
                Kind::Handler => Err(hr::OLE_E_NOTRUNNING),
                Kind::Link => s.is_current(),
            }
        }
        fn get_user_class_id(s, out: P) {
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            write_guid(out, &s.user_class()?);
            OK
        }
        // The registry's; then the one in the storage; the last is not Learn's
        // "Unknown Object" (native run r2).
        fn get_user_type(s, form: u32, out: P) {
            clear(out)?;
            if let Some(c) = s.ask(|o| invoke!(o.addr(), IOleObjectVtbl.get_user_type(form, out)))? {
                return Ok(c);
            }
            let name = match classes::user_type(&s.user_class()?, form) {
                Ok(t) if !t.is_empty() => task_text(&t)?,
                Err(e @ (hr::E_INVALIDARG | hr::E_OUTOFMEMORY)) => return Err(e),
                _ => match s.stored_user_type() {
                    Some(b) => b.into_raw(),
                    None => task_text(&crate::reg::ascii("Unknown")?)?,
                },
            };
            ptr::write_ptr(out, name);
            OK
        }
        // Learn: a link's size is its source's, and a picture's is fixed.
        fn set_extent(s, _aspect: u32, _size: P) {
            if s.kind == Kind::Handler { Err(hr::OLE_E_NOTRUNNING) } else { Err(hr::E_FAIL) }
        }
        fn get_extent(s, aspect: u32, out: P) {
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            GuestPtr::<[u32; 2]>::new(out).write([0; 2]);
            if let Ok(o) = s.live()
                && let Ok(c) = invoke!(o.addr(), IOleObjectVtbl.get_extent(aspect, out))
            {
                return Ok(c);
            }
            GuestPtr::<[u32; 2]>::new(out).write(s.cache.extent(aspect)?);
            OK
        }
        fn advise(s, sink: P, connection: P) {
            if connection == 0 {
                return Err(hr::E_INVALIDARG);
            }
            ptr::write_u32(connection, 0);
            ptr::write_u32(connection, s.sinks.add(sink)?);
            OK
        }
        fn unadvise(s, connection: u32) {
            s.sinks.remove(connection)
        }
        fn enum_advise(s, out: P) {
            s.sinks.list_all(clear(out)?)
        }
        fn get_misc_status(s, aspect: u32, out: P) {
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            ptr::write_u32(out, 0);
            if s.kind == Kind::Picture {
                ptr::write_u32(out, OLEMISC_STATIC | OLEMISC_CANTLINKINSIDE);
                return OK;
            }
            // A link is one whatever its source is: it says so with an error
            // too (D1403).
            let own = if s.kind == Kind::Link { OLEMISC_ISLINKOBJECT | OLEMISC_CANTLINKINSIDE } else { 0 };
            ptr::write_u32(out, own);
            let asked = s.ask(|o| invoke!(o.addr(), IOleObjectVtbl.get_misc_status(aspect, out)));
            let bits = match asked? {
                Some(_) => ptr::read_u32(out),
                None => classes::misc_status(&s.user_class()?, aspect)?,
            };
            ptr::write_u32(out, bits | own);
            OK
        }
        fn set_color_scheme(s, palette: P) {
            if palette == 0 {
                return Err(hr::E_INVALIDARG);
            }
            invoke!(s.live()?.addr(), IOleObjectVtbl.set_color_scheme(palette))
        }
    }
}

interface! {
    RunnableVt: IRunnableObjectVtbl for Embedded[4] {
        fn get_running_class(s, out: P) {
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            write_guid(out, &s.user_class()?);
            OK
        }
        fn run(s, pbc: P) {
            s.run(pbc)
        }
        // A BOOL.
        fn is_running(s) {
            Ok(u32::from(s.bound()?.is_some()))
        }
        // A handler that does not run has nothing to lock, and says `S_OK`
        // (D1403); a link's error is inferred.
        fn lock_running(s, lock: u32, last_closes: u32) {
            if s.bound()?.is_none() {
                return if s.kind == Kind::Handler { OK } else { Err(hr::E_FAIL) };
            }
            object::check(k::CoLockObjectExternal(s.head(1), lock, last_closes))
        }
        // It is about references from other processes, which do not exist.
        fn set_contained_object(s, _contained: u32) {
            OK
        }
    }
}

interface! {
    DataVt: IDataObjectVtbl for Embedded[2] {
        fn get_data(s, etc: P, out: P) {
            let e = asked(etc)?;
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            GuestPtr::<StgMedium>::new(out).write(Default::default());
            match s.cache.data(&e) {
                Ok(m) => m.give(out),
                Err(c) if s.kind == Kind::Picture => return Err(c),
                Err(_) => return invoke!(s.live_data()?.addr(), IDataObjectVtbl.get_data(etc, out)),
            }
            OK
        }
        fn get_data_here(s, etc: P, out: P) {
            let e = asked(etc)?;
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            match s.cache.data(&FormatEtc { tymed: crate::medium::HGLOBAL, ..e }) {
                Ok(m) => m.fill(out)?,
                Err(c) if s.kind == Kind::Picture => return Err(c),
                Err(_) => return invoke!(s.live_data()?.addr(), IDataObjectVtbl.get_data_here(etc, out)),
            }
            OK
        }
        fn query_get_data(s, etc: P) {
            match s.cache.has(&asked(etc)?) {
                Err(_) | FALSE if s.kind != Kind::Picture => {
                    invoke!(s.live_data()?.addr(), IDataObjectVtbl.query_get_data(etc))
                }
                r => r,
            }
        }
        fn get_canonical_format_etc(s, etc: P, out: P) {
            let e = asked(etc)?;
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            if s.kind != Kind::Picture {
                return invoke!(s.live_data()?.addr(), IDataObjectVtbl.get_canonical_format_etc(etc, out));
            }
            GuestPtr::<FormatEtc>::new(out).write(FormatEtc { ptd: 0, ..e });
            Ok(crate::clipboard::DATA_S_SAMEFORMATETC)
        }
        fn set_data(s, etc: P, m: P, release: u32) {
            if s.kind == Kind::Picture {
                return Err(hr::OLE_E_STATIC);
            }
            invoke!(s.live_data()?.addr(), IDataObjectVtbl.set_data(etc, m, release))
        }
        fn enum_format_etc(s, direction: u32, out: P) {
            clear(out)?;
            if !matches!(direction, 1 | 2) {
                return Err(hr::E_INVALIDARG);
            }
            if s.kind == Kind::Picture {
                return if direction == 1 { give(enumerate(s.cache.formats()?), out) } else { Err(hr::E_NOTIMPL) };
            }
            if let Ok(d) = s.live_data() {
                match invoke!(d.addr(), IDataObjectVtbl.enum_format_etc(direction, out)) {
                    Ok(hr::OLE_S_USEREG) => {}
                    r => return r,
                }
            }
            give(enumerate(classes::formats(&s.user_class()?, direction)?), out)
        }
        fn d_advise(s, etc: P, advf: u32, sink: P, connection: P) {
            if connection == 0 {
                return Err(hr::E_INVALIDARG);
            }
            ptr::write_u32(connection, 0);
            if s.kind == Kind::Picture {
                return Err(hr::OLE_E_ADVISENOTSUPPORTED);
            }
            // The source gives the first data, now or when it runs.
            let id = s.data.add(0, etc, advf, sink)?;
            if let Ok(d) = s.live_data() {
                s.data.attach_one(&d, id)?;
            }
            ptr::write_u32(connection, id);
            OK
        }
        fn d_unadvise(s, connection: u32) {
            let there = s.data.there(connection);
            s.data.remove(connection)?;
            if there != 0 && let Ok(d) = s.live_data() {
                let _gone = invoke!(d.addr(), IDataObjectVtbl.d_unadvise(there));
            }
            OK
        }
        fn enum_d_advise(s, out: P) {
            s.data.list_all(clear(out)?)
        }
    }
}

interface! {
    StorageVt: IPersistStorageVtbl for Embedded[3] {
        fn get_class_id(s, out: P) {
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            write_guid(out, &s.clsid);
            OK
        }
        fn is_dirty(s) {
            if s.cache.is_new() || s.state(|s| s.kept.is_new())? { OK } else { FALSE }
        }
        fn init_new(s, storage: P) {
            let own = Com::of(storage).ok_or(hr::E_INVALIDARG)?;
            s.cache.init_new(storage)?;
            s.state(|s| s.kept.begin(own, true))?;
            OK
        }
        fn load(s, storage: P) {
            let own = Com::of(storage).ok_or(hr::E_INVALIDARG)?;
            if s.state(|s| s.kept.has_storage())? {
                return Err(hr::CO_E_ALREADYINITIALIZED);
            }
            let link = if s.kind == Kind::Link { Some(Link::load(storage)?) } else { None };
            s.cache.load(storage)?;
            s.state(|s| {
                s.kept.begin(own, false);
                if let Some(l) = link {
                    s.link = l;
                }
            })?;
            OK
        }
        fn save(s, storage: P, same: u32) {
            s.save(storage, same != 0)
        }
        // Learn's errors are the cache's alone (D1403): without a `Save`
        // there is nothing to do.
        fn save_completed(s, storage: P) {
            match s.cache.save_completed(storage) {
                Err(hr::E_UNEXPECTED | hr::E_INVALIDARG) => return OK,
                r => r?,
            };
            let new = Com::of(storage);
            let (_, old) = s.state(|s| s.kept.completed(new))??;
            drop(old);
            OK
        }
        fn hands_off_storage(s) {
            s.cache.hands_off()?;
            let _old = s.state(|s| s.kept.hands_off())?;
            OK
        }
    }
}

/// The object's own moniker's parts come from its container: the moniker of
/// the document it is in, when there is one.
pub fn container_moniker(site: &Com) -> Option<Com> {
    const ONLYIFTHERE: u32 = 1;
    const CONTAINER: u32 = 1;
    received(|p| invoke!(site.addr(), IOleClientSiteVtbl.get_moniker(ONLYIFTHERE, CONTAINER, p))).ok()
}

impl Embedded {
    /// A link that follows its source has its caches as new as the source.
    pub fn refresh_automatic(&self) -> Result<(), u32> {
        if let Some(d) = self.bound()?.and_then(|b| b.data)
            && self.state(|s| s.link.is_automatic())?
        {
            // Formats the source does not have stay as they are.
            let _some = self.cache.update(d.addr(), ALL_BUT_NODATA);
        }
        Ok(())
    }
}
