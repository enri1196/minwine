//! The objects of a container that ole32 makes itself (P14, D1319, D1485): the
//! default handler, linked objects (`link.rs`) and static pictures.
//!
//! There are no servers in other processes (D319), and an embedded object's
//! server is one: the default handler never gets its object to run. It
//! keeps the object's storage and cache, answers from the registry, and
//! says `OLE_E_NOTRUNNING` or `REGDB_E_CLASSNOTREG` for the rest.

use com::guid::{CLSID_PICTURE_ENHMETAFILE, CLSID_STATICDIB, CLSID_STATICMETAFILE, CLSID_STDOLELINK};
use com::hr;
use guest_common::com::{
    Com, Guid, IAdviseSink, IBindCtx, IDataObject, IEnumFORMATETC, IEnumOLEVERB, IEnumSTATDATA, IMoniker,
    IOleClientSite, IOleLink, IOleObject, IPersist, IPersistStorage, IRunnableObject, IStorage, IUnknown, Identified,
    received,
};
use guest_common::implement;
use guest_common::object::{Answer, Called, Class, FALSE, Implements, OK, Shared, Table, check, code, create};
use nt_types::Ptr;
use nt_types::abi::{FormatEtc, LogPalette, Msg, Rect, Size, StgMedium};

use crate::advise::{DataSinks, OleSinks};
use crate::base::{Kept, cleared, enumerate, give, handed, task_text, touch_object};
use crate::cache::{self, ALL_BUT_NODATA, Cache};
use crate::classes;
use crate::clipboard::asked;
use crate::enums::Format;
use crate::handle::Hwnd;
use crate::imports::{self as k, CoTaskBlock, ProcessHeap, RwLock};
use crate::keep::OwnStorage;
use crate::link::{Bound, Link, Watch};
use crate::ptr::GuestPtr;

const OLEMISC_STATIC: u32 = 8;
const OLEMISC_CANTLINKINSIDE: u32 = 0x10;
const OLEMISC_ISLINKOBJECT: u32 = 0x40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Handler,
    Link,
    Picture,
}

/// What changes. Its lock is held for no more than that: what is the program's
/// in it can be cloned without its code.
#[derive(Default)]
pub struct State {
    pub site: Option<Shared<Kept<IOleClientSite>>>,
    pub kept: OwnStorage,
    pub link: Link,
}

/// One of ole32's objects. Its first interface is its own `IUnknown`.
pub struct Embedded {
    /// The controlling `IUnknown`, or NULL.
    outer: GuestPtr<IUnknown>,
    clsid: Guid,
    kind: Kind,
    pub cache: Shared<Cache>,
    pub sinks: OleSinks,
    pub data: DataSinks,
    pub state: RwLock<State>,
    /// What listens to a link's source.
    pub watch: Shared<Watch>,
}

impl core::fmt::Debug for Embedded {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Embedded({:?})", self.kind)
    }
}

/// Its interfaces depend on its kind, so that `class!` cannot list them.
impl Class for Embedded {
    type Heads = [Ptr; 6];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 6] {
        [
            <Embedded as Table<IUnknown>>::vtable(),
            <Embedded as Table<IOleObject>>::vtable(),
            <Embedded as Table<IDataObject>>::vtable(),
            <Embedded as Table<IPersistStorage>>::vtable(),
            <Embedded as Table<IRunnableObject>>::vtable(),
            <Embedded as Table<IOleLink>>::vtable(),
        ]
    }
    fn find(&self, iid: &Guid) -> Option<usize> {
        if IOleObject::is(iid) {
            Some(<Embedded as Implements<IOleObject>>::PLACE)
        } else if IDataObject::is(iid) {
            Some(<Embedded as Implements<IDataObject>>::PLACE)
        } else if IPersistStorage::is(iid) {
            Some(<Embedded as Implements<IPersistStorage>>::PLACE)
        } else if IRunnableObject::is(iid) && self.kind != Kind::Picture {
            // A picture has no other state to go to.
            Some(<Embedded as Implements<IRunnableObject>>::PLACE)
        } else if IOleLink::is(iid) && self.kind == Kind::Link {
            Some(<Embedded as Implements<IOleLink>>::PLACE)
        } else {
            None
        }
    }
    fn outer(&self) -> u64 {
        self.outer.addr()
    }
    fn part(&self, iid: &Guid) -> Result<Com<IUnknown>, u32> {
        cache::part(&self.cache, iid)
    }
    fn end(&self) {
        // The source may keep the sink.
        self.watch.end();
        let _done = self.unbind();
    }
}

impl Implements<IUnknown> for Embedded {
    const PLACE: usize = 0;
}
impl Implements<IOleObject> for Embedded {
    const PLACE: usize = 1;
}
impl Implements<IDataObject> for Embedded {
    const PLACE: usize = 2;
}
impl Implements<IPersistStorage> for Embedded {
    const PLACE: usize = 3;
}
impl Implements<IRunnableObject> for Embedded {
    const PLACE: usize = 4;
}
impl Implements<IOleLink> for Embedded {
    const PLACE: usize = 5;
}

fn new(clsid: Guid, kind: Kind, outer: GuestPtr<IUnknown>) -> Result<Com<IUnknown>, u32> {
    let e = create(Embedded {
        outer,
        clsid,
        kind,
        cache: cache::new(clsid, kind == Kind::Picture)?,
        sinks: OleSinks::default(),
        data: DataSinks::default(),
        state: RwLock::new(State::default()),
        watch: Watch::new()?,
    })?;
    e.watch.start(&e);
    e.cache.aggregate(if outer.is_null() { e.as_ptr() } else { outer });
    Ok(e.into_com())
}

/// The default handler of class `clsid`; its own `IUnknown`.
pub fn handler(clsid: Guid, outer: GuestPtr<IUnknown>) -> Result<Com<IUnknown>, u32> {
    new(clsid, Kind::Handler, outer)
}

/// Which of ole32's own embeddable classes `clsid` is.
pub fn kind_of(clsid: &Guid) -> Option<Kind> {
    match *clsid {
        CLSID_STDOLELINK => Some(Kind::Link),
        CLSID_STATICDIB | CLSID_STATICMETAFILE | CLSID_PICTURE_ENHMETAFILE => Some(Kind::Picture),
        _ => None,
    }
}

/// A new object of ole32's class `clsid`, blank; its own `IUnknown`.
pub fn instance(clsid: &Guid, outer: GuestPtr<IUnknown>) -> Option<Result<Com<IUnknown>, u32>> {
    kind_of(clsid).map(|kind| new(*clsid, kind, outer))
}

/// `HRESULT OleCreateDefaultHandler(REFCLSID clsid, LPUNKNOWN pUnkOuter,
/// REFIID riid, LPVOID *lplpObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateDefaultHandler(
    clsid: GuestPtr<Guid>,
    outer: GuestPtr<IUnknown>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let run = || {
        cleared(out)?;
        if clsid.is_null() || iid.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let (clsid, iid) = (clsid.read(), iid.read());
        if !outer.is_null() && iid != IUnknown::IID {
            return Err(hr::E_INVALIDARG);
        }
        give(handler(clsid, outer)?.ptr().query_as(&iid), out)
    };
    code(run())
}

impl Embedded {
    pub fn site(&self) -> Option<Shared<Kept<IOleClientSite>>> {
        let state = self.state.read();
        state.site.clone()
    }

    /// The object's own storage.
    fn storage(&self) -> Option<Shared<Kept<IStorage>>> {
        let state = self.state.read();
        state.kept.storage()
    }

    /// The class to look up: a link's is its source's.
    fn user_class(&self) -> Guid {
        if self.kind != Kind::Link {
            return self.clsid;
        }
        let state = self.state.read();
        state.link.clsid
    }

    /// The source's `IDataObject`, while it runs.
    fn live_data(&self) -> Result<Shared<Kept<IDataObject>>, u32> {
        self.bound().and_then(|b| b.data.clone()).ok_or(hr::OLE_E_NOTRUNNING)
    }

    /// The source, when it is an `IOleObject` and runs.
    fn live(&self) -> Result<Live, u32> {
        self.bound().and_then(Live::of).ok_or(hr::OLE_E_NOTRUNNING)
    }

    /// What the running source says, unless that is to look in the registry
    /// or it does not run.
    fn ask(&self, f: impl FnOnce(GuestPtr<IOleObject>) -> u32) -> Result<Option<u32>, u32> {
        let Ok(live) = self.live() else { return Ok(None) };
        match check(f(live.ptr()))? {
            hr::OLE_S_USEREG => Ok(None),
            answer => Ok(Some(answer)),
        }
    }

    fn run(&self, context: GuestPtr<IBindCtx>) -> Answer {
        match self.kind {
            Kind::Link => self.bind(0, context),
            _ => Err(hr::REGDB_E_CLASSNOTREG),
        }
    }

    /// The user type in the object's storage.
    fn stored_user_type(&self) -> Option<CoTaskBlock> {
        let (_, name) = crate::stamps::read_user_type(self.storage()?.ptr()).ok()?;
        task_text(&name).ok()
    }

    fn save(&self, storage: GuestPtr<IStorage>, same: bool) -> Answer {
        if storage.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        // Of the cache alone it is not refused (D1403).
        let away = {
            let state = self.state.read();
            state.kept.is_away()
        };
        if away {
            return Err(hr::E_INVALIDARG);
        }
        match self.kind {
            Kind::Picture => {}
            Kind::Handler => {
                if let Some(own) = self.storage().filter(|_| !same) {
                    // The object's own data, which only its server knows.
                    check(own.ptr().copy_to(0, GuestPtr::null(), GuestPtr::null(), storage))?;
                }
                check(crate::stamps::WriteOleStg(storage, GuestPtr::null(), 0, GuestPtr::null()))?;
            }
            Kind::Link => {
                self.refresh_automatic()?;
                self.save_link(storage)?;
            }
        }
        self.cache.save(storage, same)?;
        let mut state = self.state.write();
        state.kept.saved(same);
        OK
    }

    /// A link that follows its source has its caches as new as the source.
    pub fn refresh_automatic(&self) -> Result<(), u32> {
        if let Ok(data) = self.live_data()
            && self.is_automatic()
        {
            // Formats the source does not have stay as they are.
            let _some = self.cache.update(data.ptr(), ALL_BUT_NODATA);
        }
        Ok(())
    }
}

/// A source that runs and is an `IOleObject`.
struct Live(Shared<Bound>);

impl Live {
    fn of(bound: Shared<Bound>) -> Option<Live> {
        bound.ole.is_some().then_some(Live(bound))
    }

    fn ptr(&self) -> GuestPtr<IOleObject> {
        self.0.ole.as_ref().map_or(GuestPtr::null(), Com::ptr)
    }
}

implement! {
    IOleObject for Embedded {
        fn set_client_site(s: Uncounted, site: GuestPtr<IOleClientSite>) {
            touch_object(site);
            let s = Called::of(s.shared());
            let site = if site.is_null() { None } else { Some(Kept::of(site)?) };
            let old = {
                let mut state = s.state.write();
                core::mem::replace(&mut state.site, site)
            };
            drop(old);
            OK
        }

        fn get_client_site(s: Uncounted, out: GuestPtr<GuestPtr<IOleClientSite>>) {
            cleared(out)?;
            let s = Called::of(s.shared());
            if let Some(site) = s.site() {
                site.com().give(out);
            }
            OK
        }

        // For the window of the object's server, which there is not; a link
        // has no use for them.
        fn set_host_names(s: Uncounted, application: GuestPtr<u16>, _document: GuestPtr<u16>) {
            if application.is_null() { Err(hr::E_INVALIDARG) } else { OK }
        }

        fn close(s, _option: u32) {
            s.refresh_automatic()?;
            s.unbind()?;
            OK
        }

        fn set_moniker(s: Uncounted, which: u32, name: GuestPtr<IMoniker>) {
            const CONTAINER: u32 = 1;
            const OBJFULL: u32 = 3;
            if !(CONTAINER..=OBJFULL).contains(&which) {
                return Err(hr::E_INVALIDARG);
            }
            touch_object(name);
            let s = Called::of(s.shared());
            if s.kind == Kind::Link {
                s.container_moved(Com::of(name).filter(|_| which == CONTAINER))?;
            }
            // The sinks are the running object's to tell (D1403).
            OK
        }

        // Without a site it is not Learn's `E_UNEXPECTED` (native run r2). That
        // it does not run is no reason (D1403).
        fn get_moniker(s: Uncounted, assign: u32, which: u32, out: GuestPtr<GuestPtr<IMoniker>>) {
            cleared(out)?;
            let s = Called::of(s.shared());
            check(s.site().ok_or(hr::E_FAIL)?.ptr().get_moniker(assign, which, out))
        }

        fn init_from_data(s, data: GuestPtr<IDataObject>, creation: u32, reserved: u32) {
            check(s.live()?.ptr().init_from_data(data, creation, reserved))
        }

        fn get_clipboard_data(s: Uncounted, reserved: u32, out: GuestPtr<GuestPtr<IDataObject>>) {
            cleared(out)?;
            let s = Called::of(s.shared());
            check(s.live()?.ptr().get_clipboard_data(reserved, out))
        }

        fn do_verb(
            s, verb: i32, message: GuestPtr<Msg>, site: GuestPtr<IOleClientSite>, lindex: i32, parent: Hwnd,
            position: GuestPtr<Rect>,
        ) {
            if s.kind == Kind::Picture {
                return Err(hr::OLE_E_STATIC);
            }
            s.run(GuestPtr::null())?;
            let live = s.live().map_err(|_| hr::OLEOBJ_E_NOVERBS)?;
            check(live.ptr().do_verb(verb, message, site, lindex, parent, position))
        }

        fn enum_verbs(s: Uncounted, out: GuestPtr<GuestPtr<IEnumOLEVERB>>) {
            cleared(out)?;
            if s.kind == Kind::Picture {
                return Err(hr::OLEOBJ_E_NOVERBS);
            }
            let s = Called::of(s.shared());
            if let Some(answer) = s.ask(|o| o.enum_verbs(out))? {
                return Ok(answer);
            }
            give(enumerate(classes::verbs(&s.user_class())?), out)
        }

        fn update(s) {
            match s.kind {
                Kind::Picture => OK,
                // It has to run to give new data, and cannot.
                Kind::Handler => s.run(GuestPtr::null()),
                Kind::Link => s.update(GuestPtr::null()),
            }
        }

        fn is_up_to_date(s) {
            match s.kind {
                Kind::Picture => OK,
                Kind::Handler => Err(hr::OLE_E_NOTRUNNING),
                Kind::Link => s.is_current(),
            }
        }

        fn get_user_class_id(s: Uncounted, out: GuestPtr<Guid>) {
            if out.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            out.write(s.user_class());
            OK
        }

        // The registry's; then the one in the storage; the last is not Learn's
        // "Unknown Object" (native run r2).
        fn get_user_type(s: Uncounted, form: u32, out: GuestPtr<GuestPtr<u16>>) {
            cleared(out)?;
            let s = Called::of(s.shared());
            if let Some(answer) = s.ask(|o| o.get_user_type(form, out))? {
                return Ok(answer);
            }
            let name = match classes::user_type(&s.user_class(), form) {
                Ok(t) if !t.is_empty() => task_text(&t)?,
                Err(e @ (hr::E_INVALIDARG | hr::E_OUTOFMEMORY)) => return Err(e),
                _ => match s.stored_user_type() {
                    Some(name) => name,
                    None => task_text(&crate::reg::ascii("Unknown")?)?,
                },
            };
            out.write(handed(name));
            OK
        }

        // Learn: a link's size is its source's, and a picture's is fixed.
        fn set_extent(s: Uncounted, _aspect: u32, _extent: GuestPtr<Size>) {
            if s.kind == Kind::Handler { Err(hr::OLE_E_NOTRUNNING) } else { Err(hr::E_FAIL) }
        }

        fn get_extent(s: Uncounted, aspect: u32, out: GuestPtr<Size>) {
            if out.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            out.write(Size::default());
            let s = Called::of(s.shared());
            if let Ok(live) = s.live() {
                let mut size = Size::default();
                if let Ok(answer) = check(live.ptr().get_extent(aspect, GuestPtr::of(&mut size))) {
                    out.write(size);
                    return Ok(answer);
                }
            }
            out.write(s.cache.extent(aspect)?);
            OK
        }

        fn advise(s: Uncounted, sink: GuestPtr<IAdviseSink>, connection: GuestPtr<u32>) {
            if connection.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            connection.write(0);
            touch_object(sink);
            let s = Called::of(s.shared());
            connection.write(s.sinks.add(Kept::of(sink)?)?);
            OK
        }

        fn unadvise(s, connection: u32) {
            s.sinks.remove(connection)
        }

        fn enum_advise(s: Uncounted, out: GuestPtr<GuestPtr<IEnumSTATDATA>>) {
            cleared(out)?;
            let s = Called::of(s.shared());
            s.sinks.list_all(out)
        }

        fn get_misc_status(s: Uncounted, aspect: u32, out: GuestPtr<u32>) {
            if out.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            // A link is one whatever its source is: it says so with an error
            // too (D1403).
            let own = match s.kind {
                Kind::Picture => OLEMISC_STATIC | OLEMISC_CANTLINKINSIDE,
                Kind::Link => OLEMISC_ISLINKOBJECT | OLEMISC_CANTLINKINSIDE,
                Kind::Handler => 0,
            };
            out.write(own);
            if s.kind == Kind::Picture {
                return OK;
            }
            let s = Called::of(s.shared());
            let mut bits = 0;
            if s.ask(|o| o.get_misc_status(aspect, GuestPtr::of(&mut bits)))?.is_none() {
                bits = classes::misc_status(&s.user_class(), aspect)?;
            }
            out.write(bits | own);
            OK
        }

        fn set_color_scheme(s, palette: GuestPtr<LogPalette>) {
            if palette.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            check(s.live()?.ptr().set_color_scheme(palette))
        }
    }
}

implement! {
    IRunnableObject for Embedded {
        fn get_running_class(s: Uncounted, out: GuestPtr<Guid>) {
            if out.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            out.write(s.user_class());
            OK
        }

        fn run(s, context: GuestPtr<IBindCtx>) {
            s.run(context)
        }

        fn is_running(s) -> u32 {
            u32::from(s.bound().is_some())
        }

        // A handler that does not run has nothing to lock, and says `S_OK`
        // (D1403); a link's error is inferred.
        fn lock_running(s, lock: u32, last_closes: u32) {
            if s.bound().is_none() {
                return if s.kind == Kind::Handler { OK } else { Err(hr::E_FAIL) };
            }
            check(k::CoLockObjectExternal(s.as_ptr::<IOleObject>().base(), lock, last_closes))
        }

        // It is about references from other processes, which do not exist.
        fn set_contained_object(s: Uncounted, _contained: u32) {
            OK
        }
    }
}

implement! {
    IDataObject for Embedded {
        fn get_data(s: Uncounted, format: GuestPtr<FormatEtc>, out: GuestPtr<StgMedium>) {
            let etc = asked(format)?;
            if out.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            out.write(StgMedium::default());
            let own = Format::of(etc);
            let s = Called::of(s.shared());
            match own.and_then(|own| s.cache.data(&own)) {
                Ok(m) => m.give(out),
                Err(e) if s.kind == Kind::Picture => return Err(e),
                Err(_) => return check(s.live_data()?.ptr().get_data(format, out)),
            }
            OK
        }

        fn get_data_here(s: Uncounted, format: GuestPtr<FormatEtc>, medium: GuestPtr<StgMedium>) {
            let etc = asked(format)?;
            if medium.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let to = medium.read();
            let own = Format::of(FormatEtc { tymed: crate::medium::HGLOBAL, ..etc });
            let s = Called::of(s.shared());
            match own.and_then(|own| s.cache.data(&own)) {
                Ok(m) => m.fill(&to)?,
                Err(e) if s.kind == Kind::Picture => return Err(e),
                Err(_) => return check(s.live_data()?.ptr().get_data_here(format, medium)),
            }
            OK
        }

        fn query_get_data(s: Uncounted, format: GuestPtr<FormatEtc>) {
            match s.cache.has(&asked(format)?) {
                Err(_) | FALSE if s.kind != Kind::Picture => {
                    let s = Called::of(s.shared());
                    check(s.live_data()?.ptr().query_get_data(format))
                }
                answer => answer,
            }
        }

        fn get_canonical_format_etc(s: Uncounted, format: GuestPtr<FormatEtc>, out: GuestPtr<FormatEtc>) {
            let etc = asked(format)?;
            if out.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            if s.kind != Kind::Picture {
                let s = Called::of(s.shared());
                return check(s.live_data()?.ptr().get_canonical_format_etc(format, out));
            }
            out.write(FormatEtc { ptd: 0, ..etc });
            Ok(crate::clipboard::DATA_S_SAMEFORMATETC)
        }

        fn set_data(s, format: GuestPtr<FormatEtc>, medium: GuestPtr<StgMedium>, release: u32) {
            if s.kind == Kind::Picture {
                return Err(hr::OLE_E_STATIC);
            }
            check(s.live_data()?.ptr().set_data(format, medium, release))
        }

        fn enum_format_etc(s: Uncounted, direction: u32, out: GuestPtr<GuestPtr<IEnumFORMATETC>>) {
            const GET: u32 = 1;
            const SET: u32 = 2;
            cleared(out)?;
            if !matches!(direction, GET | SET) {
                return Err(hr::E_INVALIDARG);
            }
            if s.kind == Kind::Picture {
                return if direction == GET { give(enumerate(s.cache.formats()?), out) } else { Err(hr::E_NOTIMPL) };
            }
            let s = Called::of(s.shared());
            if let Ok(data) = s.live_data() {
                match check(data.ptr().enum_format_etc(direction, out)) {
                    Ok(hr::OLE_S_USEREG) => {}
                    answer => return answer,
                }
            }
            give(enumerate(classes::formats(&s.user_class(), direction)?), out)
        }

        fn d_advise(
            s: Uncounted, format: GuestPtr<FormatEtc>, advf: u32, sink: GuestPtr<IAdviseSink>,
            connection: GuestPtr<u32>,
        ) {
            if connection.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            connection.write(0);
            if s.kind == Kind::Picture {
                return Err(hr::OLE_E_ADVISENOTSUPPORTED);
            }
            let format = Format::of(asked(format)?)?;
            touch_object(sink);
            let s = Called::of(s.shared());
            // The source gives the first data, now or when it runs.
            let id = s.data.add(GuestPtr::null(), format, advf, Kept::of(sink)?)?;
            if let Ok(data) = s.live_data() {
                s.data.attach_one(data.ptr(), id)?;
            }
            connection.write(id);
            OK
        }

        fn d_unadvise(s, connection: u32) {
            let there = s.data.remove(connection)?;
            if there != 0
                && let Ok(data) = s.live_data()
            {
                let _ = data.ptr().d_unadvise(there);
            }
            OK
        }

        fn enum_d_advise(s: Uncounted, out: GuestPtr<GuestPtr<IEnumSTATDATA>>) {
            cleared(out)?;
            let s = Called::of(s.shared());
            s.data.list_all(out)
        }
    }
}

implement! {
    IPersistStorage for Embedded {
        IPersist {
            fn get_class_id(s: Uncounted, out: GuestPtr<Guid>) {
                if out.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                out.write(s.clsid);
                OK
            }
        }
        IPersistStorage {
            fn is_dirty(s: Uncounted) {
                let own = {
                    let state = s.state.read();
                    state.kept.is_new()
                };
                if own || s.cache.is_new() { OK } else { FALSE }
            }

            fn init_new(s, storage: GuestPtr<IStorage>) {
                let own = Kept::of(storage)?;
                s.cache.init_new(storage)?;
                let old = {
                    let mut state = s.state.write();
                    state.kept.begin(own, true)
                };
                drop(old);
                OK
            }

            fn load_from(s, storage: GuestPtr<IStorage>) {
                let own = Kept::of(storage)?;
                if s.storage().is_some() {
                    return Err(hr::CO_E_ALREADYINITIALIZED);
                }
                let link = if s.kind == Kind::Link { Some(Link::load(storage)?) } else { None };
                // Of two at once, the cache takes one.
                s.cache.load(storage)?;
                let old = {
                    let mut state = s.state.write();
                    (state.kept.begin(own, false), link.map(|l| core::mem::replace(&mut state.link, l)))
                };
                drop(old);
                OK
            }

            fn save(s, storage: GuestPtr<IStorage>, same_as_load: u32) {
                s.save(storage, same_as_load != 0)
            }

            // Learn's errors are the cache's alone (D1403): without a `Save`
            // there is nothing to do.
            fn save_completed(s, storage: GuestPtr<IStorage>) {
                match s.cache.save_completed(storage) {
                    Err(hr::E_UNEXPECTED | hr::E_INVALIDARG) => return OK,
                    r => r?,
                };
                let new = if storage.is_null() { None } else { Some(Kept::of(storage)?) };
                let old = {
                    let mut state = s.state.write();
                    state.kept.completed(new.as_ref())
                };
                drop(old?);
                OK
            }

            fn hands_off_storage(s) {
                s.cache.hands_off();
                let old = {
                    let mut state = s.state.write();
                    state.kept.hands_off()
                };
                drop(old);
                OK
            }
        }
    }
}

/// The object's own moniker's parts come from its container: the moniker of
/// the document it is in, when there is one.
pub fn container_moniker(site: GuestPtr<IOleClientSite>) -> Option<Com<IMoniker>> {
    const ONLYIFTHERE: u32 = 1;
    const CONTAINER: u32 = 1;
    received(|out| site.get_moniker(ONLYIFTHERE, CONTAINER, out)).ok()
}
