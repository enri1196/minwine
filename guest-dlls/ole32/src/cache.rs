//! The data cache (P14, D1319): pictures and data of an object, kept in its
//! storage for as long as the object does not run.
//!
//! An entry holds the bytes of its format, a bitmap those of a `CF_DIB` and a
//! metafile its records (D1414). In a storage an enhanced metafile is a Windows
//! one with the enhanced one in it (D1419).

use core::sync::atomic::{AtomicU64, Ordering};

use com::guid::{
    CLSID_PICTURE_ENHMETAFILE, CLSID_STATICMETAFILE, IID_IADVISESINK, IID_IDATAOBJECT, IID_IOLECACHE, IID_IOLECACHE2,
    IID_IOLECACHECONTROL, IID_IPERSIST, IID_IPERSISTSTORAGE, IID_IVIEWOBJECT, IID_IVIEWOBJECT2,
};
use com::hr;
use guest_common::com::{Com as TypedCom, Guid, IUnknown};
use guest_common::object::{self, Answer, Class, Com, FALSE, OK, Shared, Weak, code, create, read_guid, write_guid};
use guest_common::{interface, invoke};
use nt_types::abi::{
    FormatEtc, IAdviseSinkVtbl, IDataObjectVtbl, IOleCache2Vtbl, IOleCacheControlVtbl, IPersistStorageVtbl,
    IStorageVtbl, IViewObject2Vtbl, StgMedium,
};
use nt_types::{Ptr, narrow, wide};
use ole_core::dib::{self, Dib};
use ole_core::doc;
use ole_core::oleds::{self, Presentation};
use ole_core::picture;

use crate::advise::{
    ADVF_DATAONSTOP, ADVF_NODATA, ADVF_ONLYONCE, ADVF_PRIMEFIRST, ADVFCACHE_ONSAVE, Stat, clear, tell,
};
use crate::clipboard::asked;
use crate::enums::Format;
use crate::imports::{CoTaskBlock, ProcessHeap};
use crate::keep::Kept;
use crate::medium::{
    self, CF_BITMAP, CF_DIB, CF_ENHMETAFILE, CF_METAFILEPICT, Flat, HGLOBAL, ISTORAGE, ISTREAM, Medium,
};
use crate::metafile::{self, Place};
use crate::old::base::{HEAP, Vector, copied, enumerate, give, push, to_bytes};
use crate::old::stamps;
use crate::ptr::{self, GuestPtr, Monitor, addr_of};

const READ: u32 = doc::STGM_READ | doc::STGM_SHARE_EXCLUSIVE;
/// A static object's picture, as a file.
const CONTENTS: &str = "CONTENTS";
/// More pictures than any object has.
const MAX_STREAMS: u32 = 1000;

/// The formats of a picture, in the order they are looked for: an enhanced
/// metafile before a Windows one, and that before a bitmap (native run r2; the
/// order of the last two is inferred).
pub const PICTURES: [u32; 4] = [CF_ENHMETAFILE, CF_METAFILEPICT, CF_DIB, CF_BITMAP];

fn is_picture(cf: u32) -> bool {
    PICTURES.contains(&cf)
}

/// One entry.
struct Node {
    id: u32,
    format: Format,
    /// The cache chooses the format: it was asked for a view (format 0).
    view: bool,
    advf: u32,
    data: Option<Vector<u8>>,
    /// Of a bitmap in pixels, of a metafile in hundredths of a millimetre.
    size: [u32; 2],
    /// Its connection with the running object, or 0.
    there: u32,
    frozen: bool,
    /// What came while it was frozen, and its format.
    later: Option<(u32, Flat)>,
    /// Which stream of the object's own storage has data of it: what is
    /// there when the data in memory are discarded.
    stream: Option<u32>,
}

impl Node {
    fn cf(&self) -> u32 {
        u32::from(self.format.etc.cf_format)
    }

    fn is_picture(&self) -> bool {
        is_picture(self.cf())
    }

    /// Whether `etc` is of this entry's view, and its format or one that can
    /// be made of it.
    fn serves(&self, etc: &FormatEtc) -> bool {
        let as_dib = |cf: u32| if cf == CF_BITMAP { CF_DIB } else { cf };
        let e = &self.format.etc;
        (e.aspect, e.lindex) == (etc.aspect, etc.lindex) && as_dib(self.cf()) == as_dib(u32::from(etc.cf_format))
    }

    /// Whether data of `etc` can fill it.
    fn takes(&self, etc: &FormatEtc) -> bool {
        let e = &self.format.etc;
        let open = self.view && self.data.is_none() && is_picture(etc.cf_format.into());
        self.serves(etc) || (e.aspect, e.lindex) == (etc.aspect, etc.lindex) && open
    }

    fn put(&mut self, cf: u32, flat: Flat) {
        if self.frozen {
            self.later = Some((cf, flat));
            return;
        }
        if self.view {
            let cf = if cf == CF_BITMAP { CF_DIB } else { cf };
            self.format.etc = FormatEtc { cf_format: cf as u16, tymed: medium::natural(cf), ..self.format.etc };
        }
        (self.data, self.size) = (Some(flat.data), flat.size);
    }
}

#[derive(Default)]
struct Sink {
    aspects: u32,
    advf: u32,
    sink: Option<Com>,
}

/// Entries and streams.
type Laid = Vector<(u32, u32)>;

struct State {
    next: u32,
    nodes: Vector<Node>,
    kept: Kept,
    /// The entries whose data were written last, with their streams.
    laid: Laid,
    /// The running object's `IDataObject`, whose life its owner sees to.
    source: u64,
    view: Sink,
}

/// The cache. Its first interface is its own `IUnknown`; it is made to be
/// aggregated.
pub struct Cache {
    outer: AtomicU64,
    clsid: [u8; 16],
    /// Of a static object: one picture, in `CONTENTS`.
    fixed: bool,
    state: Monitor<State>,
    /// What listens to the running object.
    ear: Shared<Ear>,
}

impl core::fmt::Debug for Cache {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Cache")
    }
}

impl Class for Cache {
    type Heads = [Ptr; 6];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 6] {
        [
            object::inner_vtable::<Cache>(),
            CacheVt::vtable(),
            ControlVt::vtable(),
            ViewVt::vtable(),
            StorageVt::vtable(),
            DataVt::vtable(),
        ]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        match *iid {
            IID_IOLECACHE | IID_IOLECACHE2 => Some(1),
            IID_IOLECACHECONTROL => Some(2),
            IID_IVIEWOBJECT | IID_IVIEWOBJECT2 => Some(3),
            IID_IPERSISTSTORAGE | IID_IPERSIST => Some(4),
            IID_IDATAOBJECT => Some(5),
            _ => None,
        }
    }
    fn outer(&self) -> u64 {
        self.outer.load(Ordering::Acquire)
    }
    fn end(&self) {
        // The running object may keep the sink.
        self.ear.cache.clear();
    }
}

/// How many of [`Cache::find`]'s interfaces are the cache's alone, and not
/// also its owner's.
const OWN: usize = 3;

/// A cache for an object of class `clsid`.
pub fn new(clsid: [u8; 16], fixed: bool) -> Result<Shared<Cache>, u32> {
    let state = State {
        next: 0,
        nodes: Vector::new_in(HEAP),
        kept: Kept::default(),
        laid: Vector::new_in(HEAP),
        source: 0,
        view: Sink::default(),
    };
    let ear = create(Ear { cache: Weak::new() })?;
    let c = create(Cache { outer: AtomicU64::new(0), clsid, fixed, state: Monitor::new(state), ear })?;
    c.ear.cache.set(&c);
    Ok(c)
}

/// What an update did.
#[derive(Default)]
struct Updates {
    asked: usize,
    done: usize,
}

impl Updates {
    /// Some that were not are no news: Windows does not answer Learn's
    /// `CACHE_S_SOMECACHES_NOTUPDATED` for a format the object lacks (D1403).
    fn answer(&self) -> Answer {
        if self.done == 0 && self.asked != 0 { Err(hr::CACHE_E_NOCACHE_UPDATED) } else { OK }
    }
}

const UPDFCACHE_NODATACACHE: u32 = 1;
const UPDFCACHE_ONSAVECACHE: u32 = 2;
const UPDFCACHE_ONSTOPCACHE: u32 = 4;
const UPDFCACHE_NORMALCACHE: u32 = 8;
const UPDFCACHE_IFBLANK: u32 = 0x10;
const UPDFCACHE_ONLYIFBLANK: u32 = 0x8000_0000;
/// `UPDFCACHE_ALLBUTNODATACACHE`.
pub const ALL_BUT_NODATA: u32 = 0x7FFF_FFFE;

/// The kind of an entry an `UpdateCache` can choose.
fn kind_of(advf: u32) -> u32 {
    if advf & ADVF_NODATA != 0 {
        UPDFCACHE_NODATACACHE
    } else if advf & ADVFCACHE_ONSAVE != 0 {
        UPDFCACHE_ONSAVECACHE
    } else if advf & ADVF_DATAONSTOP != 0 {
        UPDFCACHE_ONSTOPCACHE
    } else {
        UPDFCACHE_NORMALCACHE
    }
}

/// Whether `etc` names a view a cache can have.
fn cacheable(etc: &FormatEtc) -> Result<(), u32> {
    if etc.lindex != -1 {
        return Err(hr::DV_E_LINDEX);
    }
    if !matches!(etc.aspect, 1 | 2 | 4 | 8) {
        return Err(hr::DV_E_DVASPECT);
    }
    Ok(())
}

/// Whether a format can be on the medium `etc` names.
fn on_its_medium(etc: &FormatEtc) -> bool {
    let media = match (u32::from(etc.cf_format), medium::natural(u32::from(etc.cf_format))) {
        (0, _) => return true,
        (_, HGLOBAL) => HGLOBAL | ISTREAM | ISTORAGE,
        (_, own) => own,
    };
    etc.tymed & media != 0
}

/// The formats, those that are 0 left out, what else is asked for, and the
/// target device.
type Wanted = ([u32; 4], FormatEtc, Option<Vector<u8>>);

impl Cache {
    pub fn aggregate(&self, outer: u64) {
        self.outer.store(outer, Ordering::Release);
    }

    fn state<R>(&self, f: impl FnOnce(&mut State) -> R) -> Result<R, u32> {
        self.state.with(f).ok_or(hr::E_UNEXPECTED)
    }

    /// Run `f` on entry `id`, if it is still there.
    fn node<R>(&self, id: u32, f: impl FnOnce(&mut Node) -> R) -> Result<Option<R>, u32> {
        self.state(|s| s.nodes.iter_mut().find(|n| n.id == id).map(f))
    }

    /// The entries `f` chooses.
    fn ids(&self, f: impl Fn(&Node) -> bool) -> Result<Vector<u32>, u32> {
        self.state(|s| {
            let mut v = Vector::new_in(HEAP);
            s.nodes.iter().filter(|n| f(n)).try_for_each(|n| push(&mut v, n.id)).map(|()| v)
        })?
    }

    /// `IOleCache::Cache`.
    pub fn add(&self, etc: u64, advf: u32) -> Result<(u32, u32), u32> {
        let etc = asked(etc)?;
        cacheable(&etc)?;
        let format = Format::of(etc)?;
        let (id, code) = self.state(|s| {
            let same = |n: &&mut Node| n.format.device() == format.device() && n.view == (etc.cf_format == 0);
            if let Some(n) =
                s.nodes.iter_mut().filter(same).find(|n| n.view && n.format.etc.aspect == etc.aspect || n.serves(&etc))
            {
                n.advf = advf;
                return Ok((n.id, hr::CACHE_S_SAMECACHE));
            }
            if self.fixed && !s.nodes.is_empty() {
                return Err(hr::OLE_E_STATIC);
            }
            s.next += 1;
            s.kept.touch();
            push(
                &mut s.nodes,
                Node {
                    id: s.next,
                    view: etc.cf_format == 0,
                    format,
                    advf,
                    data: None,
                    size: [0; 2],
                    there: 0,
                    frozen: false,
                    later: None,
                    stream: None,
                },
            )?;
            Ok((s.next, hr::S_OK))
        })??;
        if code != hr::S_OK {
            return Ok((id, code));
        }
        // Without an object only a picture is sure to be one of its formats
        // (native run r1 of D1403: a text and a registered format are not).
        let known = match self.state(|s| Com::of(s.source))? {
            Some(source) => self.connect(source.addr(), id)?,
            // Nor is one on a medium it cannot be on, which is an entry all
            // the same (native run r2).
            None => on_its_medium(&etc) && (is_picture(u32::from(etc.cf_format)) || etc.cf_format == 0),
        };
        Ok((id, if known { hr::S_OK } else { hr::CACHE_S_FORMATETC_NOTSUPPORTED }))
    }

    /// The formats to ask an object for, the best first.
    fn wanted(&self, id: u32) -> Result<Wanted, u32> {
        let found = self.node(id, |n| {
            let cfs = match n.cf() {
                _ if n.view && n.data.is_none() => PICTURES,
                CF_DIB => [CF_DIB, CF_BITMAP, 0, 0],
                cf => [cf, 0, 0, 0],
            };
            n.format.device().map(copied).transpose().map(|d| (cfs, n.format.etc, d))
        })?;
        found.ok_or(hr::OLE_E_NOCONNECTION)?
    }

    /// Run `f` with each format entry `id` can have, until one succeeds.
    fn try_each<R>(&self, id: u32, mut f: impl FnMut(u32, &mut FormatEtc) -> Result<R, u32>) -> Result<Option<R>, u32> {
        let (cfs, etc, device) = self.wanted(id)?;
        for cf in cfs.into_iter().filter(|&cf| cf != 0) {
            let tymed = match medium::natural(cf) {
                HGLOBAL if cf == CF_DIB || etc.tymed == 0 => HGLOBAL,
                HGLOBAL => etc.tymed,
                own => own,
            };
            let ptd = device.as_ref().map_or(0, |d| narrow(d.as_ptr() as u64));
            let mut e = FormatEtc { cf_format: cf as u16, tymed, ptd, ..etc };
            if let Ok(r) = f(cf, &mut e) {
                return Ok(Some(r));
            }
        }
        Ok(None)
    }

    /// Fill entry `id` with an object's data now. A view has the first format
    /// the object says it has, and nothing when it then does not give it
    /// (native run r2).
    fn fetch(&self, object: &Com, id: u32) -> Result<bool, u32> {
        let view = self.node(id, |n| n.view && n.data.is_none())? == Some(true);
        let got = self.try_each(id, |cf, etc| {
            if view && invoke!(object.addr(), IDataObjectVtbl.query_get_data(addr_of(etc))) != OK {
                return Err(hr::DV_E_FORMATETC);
            }
            let data = Medium::get(object, etc).and_then(|m| m.bytes(cf)).map(|d| (cf, d));
            if view { Ok(data.ok()) } else { data.map(Some) }
        })?;
        let Some((cf, data)) = got.flatten() else { return Ok(false) };
        self.fill(id, cf, data)?;
        Ok(true)
    }

    fn fill(&self, id: u32, cf: u32, data: Flat) -> Result<(), u32> {
        let aspect = self.node(id, |n| {
            n.put(cf, data);
            (n.is_picture() && !n.frozen).then_some(n.format.etc.aspect)
        })?;
        self.state(|s| s.kept.touch())?;
        if let Some(Some(aspect)) = aspect {
            self.view_changed(aspect)?;
        }
        Ok(())
    }

    fn view_changed(&self, aspect: u32) -> Result<(), u32> {
        let sink = self.state(|s| {
            let once = s.view.advf & ADVF_ONLYONCE != 0;
            let hears = s.view.aspects & aspect != 0;
            if hears && once { core::mem::take(&mut s.view).sink } else { s.view.sink.clone().filter(|_| hears) }
        })?;
        if let Some(sink) = sink {
            tell!(sink, on_view_change(aspect, -1i32));
        }
        Ok(())
    }

    /// The entry `SetData` puts data for `etc` into.
    fn place(&self, etc: &FormatEtc) -> Result<u32, u32> {
        if self.fixed && etc.ptd != 0 {
            return Err(hr::DV_E_DVTARGETDEVICE);
        }
        let ids = self.ids(|n| n.takes(etc))?;
        let id = *ids.first().ok_or(hr::OLE_E_BLANK)?;
        cacheable(etc)?;
        if on_its_medium(etc) { Ok(id) } else { Err(hr::DV_E_TYMED) }
    }

    /// `UpdateCache`.
    pub fn update(&self, object: u64, flags: u32) -> Answer {
        let object = match object {
            0 => self.state(|s| Com::of(s.source))?,
            o => Com::of(o),
        };
        let object = object.ok_or(hr::OLE_E_NOTRUNNING)?.query(&IID_IDATAOBJECT)?;
        let chosen = self.ids(|n| {
            let blank = n.data.is_none() && n.stream.is_none();
            let kind = flags & kind_of(n.advf) != 0 || blank && flags & UPDFCACHE_IFBLANK != 0;
            kind && (blank || flags & UPDFCACHE_ONLYIFBLANK == 0)
        })?;
        let mut u = Updates { asked: chosen.len(), done: 0 };
        for id in chosen {
            u.done += usize::from(self.fetch(&object, id)?);
        }
        u.answer()
    }

    /// Have the running object tell of changes; whether it knows the
    /// format. A blank entry is filled at once (inferred).
    fn connect(&self, source: u64, id: u32) -> Result<bool, u32> {
        let Some((advf, blank)) = self.node(id, |n| (n.advf, n.data.is_none() && n.stream.is_none()))? else {
            return Ok(true);
        };
        let ear = self.ear.interface(0);
        let prime = if blank && advf & ADVF_DATAONSTOP == 0 { ADVF_PRIMEFIRST } else { 0 };
        let kept = match kind_of(advf) {
            UPDFCACHE_NODATACACHE | UPDFCACHE_ONSAVECACHE => {
                let known = self.try_each(id, |_, etc| invoke!(source, IDataObjectVtbl.query_get_data(addr_of(etc))));
                return Ok(known?.is_some());
            }
            UPDFCACHE_ONSTOPCACHE => ADVF_NODATA | ADVF_DATAONSTOP,
            _ => advf & (ADVF_PRIMEFIRST | ADVF_ONLYONCE) | prime,
        };
        let there = self.try_each(id, |_, etc| {
            let mut there = 0u32;
            invoke!(source, IDataObjectVtbl.query_get_data(addr_of(etc)))?;
            invoke!(source, IDataObjectVtbl.d_advise(addr_of(etc), kept, &ear, addr_of(&mut there)))?;
            Ok(there)
        })?;
        // The object's code ran: it may have stopped, or the entry be gone.
        let there = there.unwrap_or(0);
        let kept = self.state(|s| {
            let n = s.nodes.iter_mut().find(|n| n.id == id && s.source == source);
            n.map(|n| n.there = there).is_some()
        })?;
        if !kept && there != 0 {
            let _gone = invoke!(source, IDataObjectVtbl.d_unadvise(there));
        }
        Ok(there != 0)
    }

    /// `OnRun`: `source` is the running object's `IDataObject`.
    pub fn on_run(&self, source: u64) -> Result<(), u32> {
        if self.state(|s| core::mem::replace(&mut s.source, source))? == source {
            return Ok(());
        }
        for id in self.ids(|_| true)? {
            self.connect(source, id)?;
        }
        Ok(())
    }

    pub fn on_stop(&self) -> Result<(), u32> {
        let source = self.state(|s| core::mem::take(&mut s.source))?;
        for id in self.ids(|n| n.there != 0)? {
            let there = self.node(id, |n| core::mem::take(&mut n.there))?.unwrap_or(0);
            if source != 0 && there != 0 {
                let _gone = invoke!(source, IDataObjectVtbl.d_unadvise(there));
            }
        }
        Ok(())
    }

    // -------------------------------------------------------- reading

    /// Run `f` on the data of entry `id`, read from the storage when it was
    /// discarded; `None` when there is none.
    fn with_data<R>(&self, id: u32, f: impl FnOnce(&Node, &[u8]) -> R) -> Result<Option<R>, u32> {
        let gone = self.node(id, |n| n.stream.filter(|_| n.data.is_none()))?.flatten();
        if let Some(i) = gone {
            let storage = self.state(|s| s.kept.storage())?.ok_or(hr::OLE_E_BLANK)?;
            let (data, size) = if self.fixed {
                let (_, flat) = read_contents(storage.addr())?;
                (flat.data, flat.size)
            } else {
                let b = read_picture(storage.addr(), i)?.ok_or(hr::OLE_E_BLANK)?;
                let p = Presentation::parse(&b)?;
                (data_in(&p)?, p.extent)
            };
            self.node(id, |n| (n.data, n.size) = (Some(data), size))?;
        }
        Ok(self.node(id, |n| n.data.as_deref().map(|d| f(n, d)))?.flatten())
    }

    /// The entry that shows `aspect`: one for the screen before one for
    /// another device.
    fn shown(&self, aspect: u32) -> Result<u32, u32> {
        let has =
            |n: &Node| n.is_picture() && n.format.etc.aspect == aspect && (n.data.is_some() || n.stream.is_some());
        let screen = self.ids(|n| has(n) && !n.format.has_device())?;
        let any = self.ids(has)?;
        screen.first().or(any.first()).copied().ok_or(hr::OLE_E_BLANK)
    }

    /// `GetData`. What there is no entry for is as one without data (D1403).
    pub fn data(&self, etc: &FormatEtc) -> Result<Medium, u32> {
        let format = Format::of(*etc)?;
        let ids = self.ids(|n| n.serves(etc) && n.format.device() == format.device())?;
        let id = *ids.first().ok_or(hr::OLE_E_BLANK)?;
        let cf = u32::from(etc.cf_format);
        let flat = self.with_data(id, |n, d| Ok::<_, u32>(Flat { data: copied(d)?, size: n.size }))?;
        Medium::of_bytes(&flat.ok_or(hr::OLE_E_BLANK)??, cf, etc.tymed)
    }

    /// `QueryGetData`: `S_FALSE` without the data (D1403).
    pub fn has(&self, etc: &FormatEtc) -> Answer {
        let found = self.ids(|n| n.serves(etc) && (n.data.is_some() || n.stream.is_some()))?;
        let media = match medium::natural(u32::from(etc.cf_format)) {
            HGLOBAL => HGLOBAL | ISTREAM | ISTORAGE,
            own => own,
        };
        match found.first() {
            None => FALSE,
            Some(_) if media & etc.tymed == 0 => Err(hr::DV_E_TYMED),
            Some(_) => OK,
        }
    }

    pub fn extent(&self, aspect: u32) -> Result<[u32; 2], u32> {
        let id = self.shown(aspect)?;
        self.with_data(id, |n, d| match n.cf() {
            CF_DIB | CF_BITMAP => Dib::parse(d).map(|d| d.extent()),
            _ => Ok(n.size),
        })?
        .ok_or(hr::OLE_E_BLANK)?
    }

    // -------------------------------------------------------- the storage

    pub fn init_new(&self, storage: u64) -> Answer {
        let storage = Com::of(storage).ok_or(hr::E_INVALIDARG)?;
        self.state(|s| {
            if s.kept.has_storage() {
                return Err(hr::CO_E_ALREADYINITIALIZED);
            }
            s.kept.begin(storage, true);
            OK
        })?
    }

    pub fn load(&self, storage: u64) -> Answer {
        let own = Com::of(storage).ok_or(hr::E_INVALIDARG)?;
        if self.state(|s| s.kept.has_storage())? {
            return Err(hr::CO_E_ALREADYINITIALIZED);
        }
        let mut nodes = Vector::new_in(HEAP);
        if self.fixed {
            // Damaged contents are no error yet: it is their use that fails
            // (native run r2).
            let read = match read_contents(storage) {
                Err(hr::DV_E_CLIPFORMAT) => None,
                r => Some(r?),
            };
            let cf = read.as_ref().map_or(self.fixed_format(), |r| r.0);
            let tymed = medium::natural(cf);
            let etc = FormatEtc { cf_format: cf as u16, aspect: 1, lindex: -1, tymed, ..Default::default() };
            let none = Flat { data: Vector::new_in(HEAP), size: [0; 2] };
            let blank = read.is_none();
            let mut n = loaded(1, Format::of(etc)?, 0, read.map_or(none, |r| r.1));
            if blank {
                n.data = None;
            }
            push(&mut nodes, n)?;
        } else {
            for i in 0..MAX_STREAMS {
                let Some(b) = read_picture(storage, i)? else { break };
                push(&mut nodes, node_of(i, &Presentation::parse(&b)?)?)?;
            }
        }
        self.state(|s| {
            s.next = nodes.len() as u32;
            s.kept.begin(own, false);
            s.nodes = nodes;
        })?;
        OK
    }

    /// The format of a static object of this class.
    fn fixed_format(&self) -> u32 {
        match self.clsid {
            CLSID_STATICMETAFILE => CF_METAFILEPICT,
            CLSID_PICTURE_ENHMETAFILE => CF_ENHMETAFILE,
            _ => CF_DIB,
        }
    }

    /// `IPersistStorage::Save`. To another storage it writes a copy, which
    /// the entries' streams have nothing to do with unless `SaveCompleted`
    /// makes that storage the object's own.
    pub fn save(&self, storage: u64, same: bool) -> Answer {
        if storage == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let laid = self.write(storage)?;
        self.state(|s| {
            s.kept.saved(same);
            s.laid = laid;
            if same {
                s.settle();
            }
        })?;
        OK
    }

    /// Write all entries; those with data and their streams.
    fn write(&self, storage: u64) -> Result<Laid, u32> {
        let mut laid = Vector::new_in(HEAP);
        let ids = self.ids(|_| true)?;
        // What is only in the old streams, before they are written over.
        for id in &ids {
            self.with_data(*id, |_, _| ())?;
        }
        if self.fixed {
            let id = *ids.first().ok_or(hr::OLE_E_BLANK)?;
            let file = self.with_data(id, |n, d| match n.cf() {
                CF_METAFILEPICT => picture::to_placeable(&HEAP, d, n.size),
                CF_ENHMETAFILE => copied(d),
                _ => dib::to_file(&HEAP, d),
            })?;
            let file = file.ok_or(hr::OLE_E_BLANK)??;
            stamps::put_stream(storage, CONTENTS, &file)?;
            push(&mut laid, (id, 0))?;
        } else {
            let mut n = 0;
            for id in &ids {
                // One that is gone meanwhile leaves no gap: they are read up
                // to the first stream that is not there.
                let Some((b, full)) = self.node(*id, |n| (saved(n), n.data.is_some()))? else { continue };
                stamps::put_named(storage, &mut picture_name(n), &b?)?;
                if full {
                    push(&mut laid, (*id, n))?;
                }
                n += 1;
            }
            for i in n..MAX_STREAMS {
                let mut name = picture_name(i);
                if invoke!(storage, IStorageVtbl.destroy_element(addr_of(&mut name))).is_err() {
                    break;
                }
            }
        }
        Ok(laid)
    }

    pub fn save_completed(&self, storage: u64) -> Answer {
        let new = Com::of(storage);
        let old = self.state(|s| {
            let (moved, old) = s.kept.completed(new)?;
            if moved {
                s.settle();
            }
            Ok::<_, u32>(old)
        })??;
        drop(old);
        OK
    }

    pub fn hands_off(&self) -> Answer {
        let _old = self.state(|s| s.kept.hands_off())?;
        OK
    }

    pub fn is_dirty(&self) -> bool {
        self.state(|s| s.kept.is_dirty()).unwrap_or(false)
    }

    /// Whether it changed since the last `Save`.
    pub fn is_new(&self) -> bool {
        self.state(|s| s.kept.is_new()).unwrap_or(false)
    }

    /// `DiscardCache`. While the object must not write to its storage, it has
    /// none to save in (inferred).
    fn discard(&self, no_save: bool) -> Answer {
        if !no_save && self.is_dirty() {
            let storage = self.state(|s| s.kept.writable())?.ok_or(hr::OLE_E_NOSTORAGE)?;
            let laid = self.write(storage.addr())?;
            self.state(|s| {
                s.kept.stored();
                s.laid = laid;
                s.settle();
            })?;
        }
        self.state(|s| s.nodes.iter_mut().for_each(|n| n.data = None))?;
        OK
    }

    pub fn formats(&self) -> Result<Vector<Format>, u32> {
        self.state(|s| {
            let mut v = Vector::new_in(HEAP);
            s.nodes.iter().try_for_each(|n| push(&mut v, n.format.try_clone()?)).map(|()| v)
        })?
    }
}

impl State {
    /// The object's own storage is what was written last.
    fn settle(&mut self) {
        let laid = core::mem::replace(&mut self.laid, Vector::new_in(HEAP));
        for n in &mut self.nodes {
            n.stream = laid.iter().find(|(id, _)| *id == n.id).map(|(_, i)| *i);
        }
    }
}

fn picture_name(i: u32) -> [u16; 32] {
    let mut name = [0; 32];
    name[..11].copy_from_slice(&oleds::presentation_name(i));
    name
}

/// Stream `i` of the pictures; `None` when there is none.
fn read_picture(storage: u64, i: u32) -> Result<Option<Vector<u8>>, u32> {
    match stamps::open_named(storage, &mut picture_name(i), READ) {
        Ok(s) => stamps::read_rest(s.addr()).map(Some),
        Err(hr::STG_E_FILENOTFOUND) => Ok(None),
        Err(e) => Err(e),
    }
}

/// A static object's picture and its format, which its first bytes tell. The
/// file of an enhanced metafile is one as `CopyEnhMetaFile` writes it
/// (inferred; Learn has only the other two, at `OleSave`).
fn read_contents(storage: u64) -> Result<(u32, Flat), u32> {
    let s = stamps::open_stream(storage, CONTENTS, READ)?;
    let file = stamps::read_rest(s.addr())?;
    let read = || match picture::kind_of(&file).ok_or(hr::DV_E_CLIPFORMAT)? {
        picture::Kind::Bitmap => Ok((CF_DIB, Flat::of(CF_DIB, dib::from_file(&HEAP, &file)?)?)),
        picture::Kind::Placeable => {
            let (wmf, size) = picture::from_placeable(&file)?;
            Ok((CF_METAFILEPICT, Flat { data: copied(wmf)?, size }))
        }
        picture::Kind::Enhanced => Ok((CF_ENHMETAFILE, Flat { data: copied(&file)?, size: picture::frame(&file)? })),
    };
    read().map_err(|e: u32| if e == hr::E_OUTOFMEMORY { e } else { hr::DV_E_CLIPFORMAT })
}

fn loaded(id: u32, format: Format, advf: u32, Flat { data, size }: Flat) -> Node {
    let stream = Some(id - 1);
    Node { id, format, view: false, advf, data: Some(data), size, there: 0, frozen: false, later: None, stream }
}

/// The bytes of a presentation, as an entry has them. Whether a metafile is
/// one is seen here (native run r2): a Windows one whose header does not fit is
/// `E_OUTOFMEMORY`.
fn data_in(p: &Presentation<'_>) -> Result<Vector<u8>, u32> {
    match p.format {
        _ if p.data.is_empty() => copied(p.data),
        oleds::Format::Standard(CF_ENHMETAFILE) => metafile::enhanced_in(p.data, p.extent),
        oleds::Format::Standard(CF_METAFILEPICT) if !picture::is_windows(p.data) => Err(hr::E_OUTOFMEMORY),
        _ => copied(p.data),
    }
}

fn node_of(i: u32, p: &Presentation<'_>) -> Result<Node, u32> {
    let cf = match p.format {
        oleds::Format::Standard(cf) => cf,
        oleds::Format::Named(name) => stamps::format_of(name)?,
        oleds::Format::None => 0,
    };
    let device = p.target.map(|t| {
        let mut d = copied(&(t.len() as u32 + 4).to_le_bytes())?;
        crate::old::base::append(&mut d, t).map(|()| d)
    });
    let cf_format = u16::try_from(cf).map_err(|_| hr::DV_E_CLIPFORMAT)?;
    let etc =
        FormatEtc { cf_format, aspect: p.aspect, lindex: p.lindex, tymed: medium::natural(cf), ..Default::default() };
    if cf == CF_DIB && !p.data.is_empty() {
        Dib::parse(p.data).map_err(|_| hr::DV_E_CLIPFORMAT)?;
    }
    let flat = Flat { data: data_in(p)?, size: p.extent };
    let mut n = loaded(i + 1, Format::with_device(etc, device.transpose()?), p.advf, flat);
    if p.data.is_empty() {
        // An entry nothing filled; a metafile's stands for any picture.
        (n.data, n.stream, n.view) = (None, None, cf == CF_METAFILEPICT);
        if n.view {
            n.format.etc = FormatEtc { cf_format: 0, tymed: 0, ..n.format.etc };
        }
    }
    Ok(n)
}

/// The entry's stream.
fn saved(n: &mut Node) -> Result<Vector<u8>, u32> {
    const CP_ACP: u32 = 0;
    let name = stamps::format_name(n.cf())?.map(|w| to_bytes(CP_ACP, &w)).transpose()?;
    let format = match (&name, n.cf()) {
        (Some(name), _) => oleds::Format::Named(&name[..]),
        // A view nobody filled is saved as the format OLE prefers.
        (None, 0) => oleds::Format::Standard(CF_METAFILEPICT),
        (None, CF_BITMAP) => oleds::Format::Standard(CF_DIB),
        (None, cf) => oleds::Format::Standard(cf),
    };
    let FormatEtc { aspect, lindex, .. } = n.format.etc;
    let target = n.format.device().and_then(|d| d.get(4..));
    let mut data = n.data.as_deref().unwrap_or(&[]);
    let windows;
    if n.cf() == CF_ENHMETAFILE && !data.is_empty() {
        windows = metafile::windows_with(data)?;
        data = &windows;
    }
    Presentation { format, target, aspect, lindex, advf: n.advf, extent: n.size, data }.write(&HEAP)
}

// ------------------------------------------------------------ the interfaces

interface! {
    CacheVt: IOleCache2Vtbl for Cache[1] {
        fn cache(s, etc: P, advf: u32, connection: P) {
            if connection != 0 {
                ptr::write_u32(connection, 0);
            }
            let (id, code) = s.add(etc, advf)?;
            if connection != 0 {
                ptr::write_u32(connection, id);
            }
            Ok(code)
        }
        fn uncache(s, connection: u32) {
            let gone = s.state(|s| {
                let i = s.nodes.iter().position(|n| n.id == connection)?;
                s.kept.touch();
                Some((s.nodes.remove(i), Com::of(s.source)))
            })?;
            let (n, source) = gone.ok_or(hr::OLE_E_NOCONNECTION)?;
            if n.there != 0 && let Some(o) = source {
                let _gone = invoke!(o.addr(), IDataObjectVtbl.d_unadvise(n.there));
            }
            OK
        }
        fn enum_cache(s, out: P) {
            clear(out)?;
            let v = s.state(|s| {
                let mut v = Vector::new_in(HEAP);
                for n in &s.nodes {
                    let format = Some(n.format.try_clone()?);
                    push(&mut v, Stat { format, advf: n.advf, sink: None, connection: n.id })?;
                }
                Ok::<_, u32>(v)
            })??;
            give(enumerate(v), out)
        }
        fn init_cache(s, object: P) {
            if object == 0 { Err(hr::E_INVALIDARG) } else { s.update(object, ALL_BUT_NODATA) }
        }
        fn set_data(s, etc: P, m: P, release: u32) {
            put_data(s, etc, m, release)
        }
        fn update_cache(s, object: P, flags: u32, reserved: P) {
            if reserved != 0 { Err(hr::E_INVALIDARG) } else { s.update(object, flags) }
        }
        fn discard_cache(s, options: u32) {
            match options {
                0 | 1 => s.discard(options == 1),
                _ => Err(hr::E_INVALIDARG),
            }
        }
    }
}

/// `SetData` with the program's medium, which the cache frees when it was
/// given to it.
fn put_data(s: &Cache, etc: u64, m: u64, release: u32) -> Answer {
    let e = asked(etc)?;
    if m == 0 {
        return Err(hr::E_INVALIDARG);
    }
    // Without an entry the medium is not looked at (native run r1).
    let id = s.place(&e)?;
    let cf = u32::from(e.cf_format);
    s.fill(id, cf, medium::bytes_on(&GuestPtr::<StgMedium>::new(m).read(), cf)?)?;
    if release != 0 {
        crate::ReleaseStgMedium(narrow(m));
    }
    OK
}

interface! {
    ControlVt: IOleCacheControlVtbl for Cache[2] {
        fn on_run(s, source: P) {
            if source == 0 {
                return Err(hr::E_INVALIDARG);
            }
            s.on_run(source)?;
            OK
        }
        fn on_stop(s) {
            s.on_stop()?;
            OK
        }
    }
}

const VIEW_S_ALREADY_FROZEN: u32 = 0x0004_0140;
/// The aspects a view has, `DVASPECT_CONTENT` to `DVASPECT_DOCPRINT`.
const ASPECTS: u32 = 0xF;

fn whole(lindex: i32) -> Result<(), u32> {
    if lindex == -1 { Ok(()) } else { Err(hr::DV_E_LINDEX) }
}

interface! {
    ViewVt: IViewObject2Vtbl for Cache[3] {
        // Learn: `pfnContinue` is asked "periodically during a lengthy drawing
        // operation". A short one does not ask (native run r2), and no drawing
        // here is lengthy.
        fn draw(s, aspect: u32, lindex: i32, _more: P, _ptd: P, _target: P, dc: P, bounds: P, window: P, _go_on: P, _state: P) {
            whole(lindex)?;
            let id = s.shown(aspect)?;
            if bounds == 0 || dc == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let to = GuestPtr::<[i32; 4]>::new(bounds).read();
            let window = (window != 0).then(|| GuestPtr::<[i32; 4]>::new(window).read());
            s.with_data(id, |n, d| match n.cf() {
                CF_DIB | CF_BITMAP => medium::draw_dib(dc, to, d),
                cf => metafile::draw(d, n.size, cf, &Place { dc, to, window }),
            })?
            .ok_or(hr::OLE_E_BLANK)??;
            OK
        }
        // The colours of a bitmap's table; a metafile's are not looked for.
        fn get_color_set(s, aspect: u32, lindex: i32, _more: P, _ptd: P, _target: P, out: P) {
            whole(lindex)?;
            clear(out)?;
            let id = s.shown(aspect)?;
            let log = s.with_data(id, |n, d| if n.cf() == CF_DIB { palette_of(d) } else { Ok(None) })?;
            match log.ok_or(hr::OLE_E_BLANK)?? {
                None => FALSE,
                Some(b) => {
                    ptr::write_ptr(out, b.into_raw());
                    OK
                }
            }
        }
        fn freeze(s, aspect: u32, lindex: i32, _more: P, key: P) {
            whole(lindex)?;
            let id = s.shown(aspect)?;
            let was = s.node(id, |n| core::mem::replace(&mut n.frozen, true))?;
            if key != 0 {
                ptr::write_u32(key, id);
            }
            if was == Some(true) { Ok(VIEW_S_ALREADY_FROZEN) } else { OK }
        }
        fn unfreeze(s, key: u32) {
            let later = s.node(key, |n| core::mem::take(&mut n.frozen).then(|| n.later.take()))?.flatten();
            if let Some((cf, d)) = later.ok_or(hr::OLE_E_NOCONNECTION)? {
                s.fill(key, cf, d)?;
            }
            OK
        }
        fn set_advise(s, aspects: u32, advf: u32, sink: P) {
            if aspects & !ASPECTS != 0 || aspects == 0 && sink != 0 {
                return Err(hr::DV_E_DVASPECT);
            }
            let new = Com::of(sink);
            if advf & ADVF_PRIMEFIRST != 0 && let Some(sink) = &new {
                tell!(sink, on_view_change(aspects, -1i32));
                if advf & ADVF_ONLYONCE != 0 {
                    return OK;
                }
            }
            let _old = s.state(|s| core::mem::replace(&mut s.view, Sink { aspects, advf, sink: new }))?;
            OK
        }
        fn get_advise(s, aspects: P, advf: P, out: P) {
            let (a, f, sink) = s.state(|s| (s.view.aspects, s.view.advf, s.view.sink.clone()))?;
            for (p, v) in [(aspects, a), (advf, f)] {
                if p != 0 {
                    ptr::write_u32(p, v);
                }
            }
            if out != 0 {
                ptr::write_ptr(out, sink.map_or(0, Com::into_raw));
            }
            OK
        }
        fn get_extent(s, aspect: u32, lindex: i32, _ptd: P, out: P) {
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            GuestPtr::<[u32; 2]>::new(out).write([0; 2]);
            whole(lindex)?;
            GuestPtr::<[u32; 2]>::new(out).write(s.extent(aspect)?);
            OK
        }
    }
}

/// The colour table of a bitmap as a `LOGPALETTE` the program frees.
fn palette_of(dib: &[u8]) -> Result<Option<CoTaskBlock>, u32> {
    const VERSION: u16 = 0x300;
    let colours = Dib::parse(dib)?.colours(dib);
    if colours.is_empty() {
        return Ok(None);
    }
    let n = colours.len() / 4;
    let mut log = copied(&VERSION.to_le_bytes())?;
    crate::old::base::append(&mut log, &(n as u16).to_le_bytes())?;
    for c in colours.as_chunks::<4>().0 {
        // An RGBQUAD is blue, green, red; a PALETTEENTRY the other way.
        crate::old::base::append(&mut log, &[c[2], c[1], c[0], 0])?;
    }
    let b = CoTaskBlock::new(log.len() as u64).ok_or(hr::E_OUTOFMEMORY)?;
    ptr::copy(b.addr(), log.as_ptr() as u64, log.len() as u64);
    Ok(Some(b))
}

interface! {
    StorageVt: IPersistStorageVtbl for Cache[4] {
        fn get_class_id(s, out: P) {
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            write_guid(out, &s.clsid);
            OK
        }
        fn is_dirty(s) {
            if s.is_dirty() { OK } else { FALSE }
        }
        fn init_new(s, storage: P) {
            s.init_new(storage)
        }
        fn load(s, storage: P) {
            s.load(storage)
        }
        fn save(s, storage: P, same: u32) {
            s.save(storage, same != 0)
        }
        fn save_completed(s, storage: P) {
            s.save_completed(storage)
        }
        fn hands_off_storage(s) {
            s.hands_off()
        }
    }
}

interface! {
    DataVt: IDataObjectVtbl for Cache[5] {
        fn get_data(s, etc: P, out: P) {
            let e = asked(etc)?;
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            GuestPtr::<StgMedium>::new(out).write(Default::default());
            s.data(&e)?.give(out);
            OK
        }
        fn get_data_here(s, etc: P, out: P) {
            let e = asked(etc)?;
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            s.data(&FormatEtc { tymed: HGLOBAL, ..e })?.fill(out)?;
            OK
        }
        fn query_get_data(s, etc: P) {
            s.has(&asked(etc)?)
        }
        fn get_canonical_format_etc(s, etc: P, out: P) {
            let e = asked(etc)?;
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            GuestPtr::<FormatEtc>::new(out).write(FormatEtc { ptd: 0, ..e });
            // Not `DATA_S_SAMEFORMATETC` (D1403).
            OK
        }
        fn set_data(s, etc: P, m: P, release: u32) {
            put_data(s, etc, m, release)
        }
        fn enum_format_etc(s, direction: u32, out: P) {
            clear(out)?;
            if direction != 1 {
                return Err(hr::E_NOTIMPL);
            }
            give(enumerate(s.formats()?), out)
        }
        fn d_advise(s, _etc: P, _advf: u32, _sink: P, connection: P) {
            if connection != 0 {
                ptr::write_u32(connection, 0);
            }
            Err(hr::OLE_E_ADVISENOTSUPPORTED)
        }
        fn d_unadvise(s, _connection: u32) {
            Err(hr::OLE_E_NOCONNECTION)
        }
        fn enum_d_advise(s, out: P) {
            clear(out)?;
            Err(hr::OLE_E_ADVISENOTSUPPORTED)
        }
    }
}

// ------------------------------------------------------------ listening to the running object

/// The sink of a cache's connections. It may outlive the cache.
#[derive(Debug)]
struct Ear {
    cache: Weak<Cache>,
}

impl Class for Ear {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [EarVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        (*iid == IID_IADVISESINK).then_some(0)
    }
}

interface! {
    EarVt: IAdviseSinkVtbl for Ear[0] {
        fn on_data_change(s, etc: P, m: P) {
            let Some(cache) = s.cache.get().filter(|_| etc != 0 && m != 0) else { return OK };
            let (e, m) = (GuestPtr::<FormatEtc>::new(etc).read(), GuestPtr::<StgMedium>::new(m).read());
            if m.tymed != 0 {
                let cf = u32::from(e.cf_format);
                let data = medium::bytes_on(&m, cf)?;
                // The first data come before the connection has its number.
                let running = cache.state(|s| s.source != 0)?;
                let hears = |n: &Node| matches!(kind_of(n.advf), UPDFCACHE_NORMALCACHE | UPDFCACHE_ONSTOPCACHE);
                for id in cache.ids(|n| running && hears(n) && n.takes(&e))? {
                    cache.fill(id, cf, data.try_clone()?)?;
                    cache.node(id, |n| if n.advf & ADVF_ONLYONCE != 0 { n.there = 0 })?;
                }
            }
            OK
        }
        fn on_view_change(s, _aspect: u32, _lindex: i32) {
            OK
        }
        fn on_rename(s, _moniker: P) {
            OK
        }
        fn on_save(s) {
            OK
        }
        fn on_close(s) {
            OK
        }
    }
}

/// The interface `iid` of a cache that is part of another object.
pub fn part(cache: &Shared<Cache>, iid: &Guid) -> Result<TypedCom<IUnknown>, u32> {
    let own = cache.find(iid).filter(|i| *i <= OWN).ok_or(hr::E_NOINTERFACE)?;
    TypedCom::of(GuestPtr::new(cache.head(own))).ok_or(hr::E_NOINTERFACE)
}

/// `HRESULT CreateDataCache(LPUNKNOWN pUnkOuter, REFCLSID rclsid, REFIID
/// iid, LPVOID *ppv)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateDataCache(outer: Ptr, clsid: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let (outer, clsid, iid) = (wide(outer), wide(clsid), wide(iid));
    code(clear(wide(out)).and_then(|out| {
        if clsid == 0 || iid == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let iid = read_guid(iid);
        // Who aggregates it needs its own IUnknown.
        if outer != 0 && iid != com::guid::IID_IUNKNOWN {
            return Err(hr::E_INVALIDARG);
        }
        let c = new(read_guid(clsid), false)?;
        c.aggregate(outer);
        give(c.into_interface(0).query(&iid), out)
    }))
}
