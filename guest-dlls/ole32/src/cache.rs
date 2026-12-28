//! The data cache (P14, D1319, D1484): pictures and data of an object, kept in
//! its storage for as long as the object does not run.
//!
//! An entry holds the bytes of its format, a bitmap those of a `CF_DIB` and a
//! metafile its records (D1414). In a storage an enhanced metafile is a Windows
//! one with the enhanced one in it (D1419).
//!
//! The lock of a cache is held for no more than its list: what draws, reads and
//! writes storages, asks the object or tells the sink works on what was taken
//! from it, and looks again afterwards whether it still is so.

use core::sync::atomic::{AtomicU64, Ordering};

use com::guid::{CLSID_PICTURE_ENHMETAFILE, CLSID_STATICMETAFILE};
use com::hr;
use guest_common::com::{
    Com, ContinueDraw, Guid, HDc, IAdviseSink, IDataObject, IEnumFORMATETC, IEnumSTATDATA, IMoniker, IOleCache,
    IOleCache2, IOleCacheControl, IPersist, IPersistStorage, IStorage, IUnknown, IViewObject, IViewObject2, Identified,
};
use guest_common::object::{Answer, FALSE, OK, Object, Shared, Weak, check, code, create};
use guest_common::{class, implement};
use nt_types::abi::{DvTargetDevice, FormatEtc, LogPalette, Point, Rect, Size, StgMedium};
use ole_core::dib::{self, Dib};
use ole_core::doc;
use ole_core::oleds::{self, Presentation};
use ole_core::picture;

use crate::advise::{ADVF_DATAONSTOP, ADVF_NODATA, ADVF_ONLYONCE, ADVF_PRIMEFIRST, ADVFCACHE_ONSAVE, Sink, Stat};
use crate::base::{
    HEAP, Kept, Vector, Wide, append, cleared, copied, enumerate, give, handed, make_room, push, task_bytes, to_bytes,
    touch_object,
};
use crate::clipboard::asked;
use crate::enums::Format;
use crate::imports::{CoTaskBlock, ProcessHeap, RwLock};
use crate::keep::OwnStorage;
use crate::medium::{
    self, CF_BITMAP, CF_DIB, CF_ENHMETAFILE, CF_METAFILEPICT, Flat, HGLOBAL, ISTORAGE, ISTREAM, Medium,
};
use crate::metafile::{self, Place, Window};
use crate::ptr::{FnPtr, GuestPtr};
use crate::stamps;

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

/// An entry's data, which the lock's holder and whoever draws them share.
type Data = Shared<Flat>;

/// One entry.
struct Node {
    /// Its connection number. No other entry of the cache ever had it.
    id: u32,
    format: Format,
    /// The cache chooses the format: it was asked for a view (format 0).
    view: bool,
    advf: u32,
    data: Option<Data>,
    /// Of a bitmap in pixels, of a metafile in hundredths of a millimetre;
    /// known also when the data are discarded.
    size: [u32; 2],
    /// Its connection with the running object, or 0.
    there: u32,
    frozen: bool,
    /// What came while it was frozen, and its format.
    later: Option<(u32, Data)>,
    /// Which stream of the object's own storage has data of it: what is
    /// there when the data in memory are discarded.
    stream: Option<u32>,
}

impl Node {
    fn new(format: Format, advf: u32) -> Node {
        let view = format.etc.cf_format == 0;
        Node { id: 0, format, view, advf, data: None, size: [0; 2], there: 0, frozen: false, later: None, stream: None }
    }

    /// One with the data `flat`.
    fn with(format: Format, advf: u32, flat: Flat) -> Result<Node, u32> {
        let size = flat.size;
        Ok(Node { view: false, data: Some(create(flat)?), size, ..Node::new(format, advf) })
    }

    /// A copy to look at without the lock.
    fn try_clone(&self) -> Result<Node, u32> {
        Ok(Node { format: self.format.try_clone()?, data: self.data.clone(), later: None, ..*self })
    }

    fn cf(&self) -> u32 {
        u32::from(self.format.etc.cf_format)
    }

    fn is_picture(&self) -> bool {
        is_picture(self.cf())
    }

    fn is_blank(&self) -> bool {
        self.data.is_none() && self.stream.is_none()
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

    fn put(&mut self, cf: u32, data: Data) {
        if self.frozen {
            self.later = Some((cf, data));
            return;
        }
        if self.view {
            let cf = if cf == CF_BITMAP { CF_DIB } else { cf };
            self.format.etc = FormatEtc { cf_format: cf as u16, tymed: medium::natural(cf), ..self.format.etc };
        }
        self.size = data.size;
        self.data = Some(data);
    }
}

/// Who hears of the view, by `IViewObject::SetAdvise`.
#[derive(Clone, Default)]
struct Viewer {
    aspects: u32,
    advf: u32,
    sink: Option<Sink>,
}

/// The object that runs.
#[derive(Clone)]
pub enum Source {
    /// The program's, whose life it sees to: Windows takes no reference (native
    /// run 52162518846).
    Program(GuestPtr<IDataObject>),
    /// What a link is bound to.
    Link(Shared<Kept<IDataObject>>),
}

impl Source {
    fn ptr(&self) -> GuestPtr<IDataObject> {
        match self {
            Source::Program(p) => *p,
            Source::Link(kept) => kept.ptr(),
        }
    }
}

/// An entry whose data were written to a storage, and the number of the stream.
#[derive(Clone, Copy)]
struct Laid {
    id: u32,
    stream: u32,
}

struct State {
    /// The last number that was given to an entry.
    last: u32,
    nodes: Vector<Node>,
    kept: OwnStorage,
    /// How often something changed that is to be saved.
    changes: u64,
    /// What was written last.
    laid: Vector<Laid>,
    source: Option<Source>,
    viewer: Viewer,
}

/// The cache. Its first interface is its own `IUnknown`; it is made to be
/// aggregated.
pub struct Cache {
    /// The address of the controlling `IUnknown`, or 0. It is told after the
    /// cache is made: the object that has the cache is made with it.
    outer: AtomicU64,
    clsid: Guid,
    /// Of a static object: one picture, in `CONTENTS`.
    fixed: bool,
    state: RwLock<State>,
    /// What listens to the running object.
    ear: Shared<Ear>,
}

impl core::fmt::Debug for Cache {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Cache")
    }
}

class! { Cache in ProcessHeap {
    IUnknown, IOleCache2, IOleCacheControl, IViewObject2, IPersistStorage, IDataObject
}
    fn outer(&self) -> u64 {
        self.outer.load(Ordering::Acquire)
    }
    /// Windows' takes no reference to it (native run 52162518846).
    const HOLDS_OUTER: bool = false;
    fn end(&self) {
        // The running object may keep the sink.
        self.ear.cache.clear();
    }
}

/// A cache for an object of class `clsid`.
pub fn new(clsid: Guid, fixed: bool) -> Result<Shared<Cache>, u32> {
    let state = State {
        last: 0,
        nodes: Vector::new_in(HEAP),
        kept: OwnStorage::default(),
        changes: 0,
        laid: Vector::new_in(HEAP),
        source: None,
        viewer: Viewer::default(),
    };
    let ear = create(Ear { cache: Weak::new() })?;
    let c = create(Cache { outer: AtomicU64::new(0), clsid, fixed, state: RwLock::new(state), ear })?;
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

/// What to ask an object for.
struct Wanted {
    /// The formats, the best first; those that are 0 are none.
    formats: [u32; 4],
    /// The entry's own.
    format: Format,
}

impl Cache {
    pub fn aggregate(&self, outer: GuestPtr<IUnknown>) {
        self.outer.store(outer.addr(), Ordering::Release);
    }

    /// Run `f` on entry `id`, if it is still there. The lock is held meanwhile.
    fn node<R>(&self, id: u32, f: impl FnOnce(&mut Node) -> R) -> Option<R> {
        let mut state = self.state.write();
        state.nodes.iter_mut().find(|n| n.id == id).map(f)
    }

    /// The entries `f` chooses.
    fn ids(&self, f: impl Fn(&Node) -> bool) -> Result<Vector<u32>, u32> {
        let mut ids = Vector::new_in(HEAP);
        let state = self.state.read();
        state.nodes.iter().filter(|n| f(n)).try_for_each(|n| push(&mut ids, n.id))?;
        Ok(ids)
    }

    /// The object that runs.
    fn source(&self) -> Option<Source> {
        let state = self.state.read();
        state.source.clone()
    }

    /// `IOleCache::Cache`: the entry's number, and the answer.
    fn add(&self, format: Format, advf: u32) -> Result<(u32, u32), u32> {
        let etc = format.etc;
        let id = {
            let mut state = self.state.write();
            let same = |n: &&mut Node| n.format.device() == format.device() && n.view == (etc.cf_format == 0);
            let there = state.nodes.iter_mut().filter(same);
            let mut there = there.filter(|n| n.view && n.format.etc.aspect == etc.aspect || n.serves(&etc));
            if let Some(n) = there.next() {
                n.advf = advf;
                return Ok((n.id, hr::CACHE_S_SAMECACHE));
            }
            if self.fixed && !state.nodes.is_empty() {
                return Err(hr::OLE_E_STATIC);
            }
            make_room(&mut state.nodes)?;
            let id = state.number();
            state.nodes.push(Node { id, ..Node::new(format, advf) });
            state.touch();
            id
        };
        // Without an object only a picture is sure to be one of its formats
        // (native run r1 of D1403: a text and a registered format are not).
        let known = match self.source() {
            Some(source) => self.connect(&source, id)?,
            // Nor is one on a medium it cannot be on, which is an entry all
            // the same (native run r2).
            None => on_its_medium(&etc) && (is_picture(u32::from(etc.cf_format)) || etc.cf_format == 0),
        };
        Ok((id, if known { hr::S_OK } else { hr::CACHE_S_FORMATETC_NOTSUPPORTED }))
    }

    fn wanted(&self, id: u32) -> Result<Wanted, u32> {
        let found = self.node(id, |n| {
            let formats = match n.cf() {
                _ if n.view && n.data.is_none() => PICTURES,
                CF_DIB => [CF_DIB, CF_BITMAP, 0, 0],
                cf => [cf, 0, 0, 0],
            };
            Ok(Wanted { formats, format: n.format.try_clone()? })
        });
        found.ok_or(hr::OLE_E_NOCONNECTION)?
    }

    /// Run `f` with each format entry `id` can have, until one succeeds.
    fn try_each<R>(&self, id: u32, mut f: impl FnMut(u32, &mut FormatEtc) -> Result<R, u32>) -> Result<Option<R>, u32> {
        let Wanted { formats, format } = self.wanted(id)?;
        let own = format.in_place();
        for cf in formats.into_iter().filter(|&cf| cf != 0) {
            let tymed = match medium::natural(cf) {
                HGLOBAL if cf == CF_DIB || own.tymed == 0 => HGLOBAL,
                HGLOBAL => own.tymed,
                natural => natural,
            };
            if let Ok(r) = f(cf, &mut FormatEtc { cf_format: cf as u16, tymed, ..own }) {
                return Ok(Some(r));
            }
        }
        Ok(None)
    }

    /// Fill entry `id` with an object's data now. A view has the first format
    /// the object says it has, and nothing when it then does not give it
    /// (native run r2).
    fn fetch(&self, object: GuestPtr<IDataObject>, id: u32) -> Result<bool, u32> {
        let view = self.node(id, |n| n.view && n.data.is_none()) == Some(true);
        let got = self.try_each(id, |cf, etc| {
            if view && object.query_get_data(GuestPtr::of(etc)) != hr::S_OK {
                return Err(hr::DV_E_FORMATETC);
            }
            let data = Medium::get(object, etc).and_then(|m| m.bytes(cf)).map(|d| (cf, d));
            if view { Ok(data.ok()) } else { data.map(Some) }
        })?;
        let Some((cf, data)) = got.flatten() else { return Ok(false) };
        self.fill(id, cf, create(data)?);
        Ok(true)
    }

    fn fill(&self, id: u32, cf: u32, data: Data) {
        let aspect = {
            let mut state = self.state.write();
            state.touch();
            let node = state.nodes.iter_mut().find(|n| n.id == id);
            node.and_then(|n| {
                n.put(cf, data);
                (n.is_picture() && !n.frozen).then_some(n.format.etc.aspect)
            })
        };
        if let Some(aspect) = aspect {
            self.view_changed(aspect);
        }
    }

    fn view_changed(&self, aspect: u32) {
        let viewer = {
            let mut state = self.state.write();
            if state.viewer.aspects & aspect == 0 {
                return;
            }
            let once = state.viewer.advf & ADVF_ONLYONCE != 0;
            if once { core::mem::take(&mut state.viewer) } else { state.viewer.clone() }
        };
        if let Some(sink) = &viewer.sink {
            sink.ptr().on_view_change(aspect, ALL);
        }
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

    /// `UpdateCache` from `object`, or for NULL from the one that runs.
    pub fn update(&self, object: GuestPtr<IDataObject>, flags: u32) -> Answer {
        let source = if object.is_null() { self.source() } else { Some(Source::Program(object)) };
        let object = source.ok_or(hr::OLE_E_NOTRUNNING)?.ptr().query::<IDataObject>()?;
        let chosen = self.ids(|n| {
            let kind = flags & kind_of(n.advf) != 0 || n.is_blank() && flags & UPDFCACHE_IFBLANK != 0;
            kind && (n.is_blank() || flags & UPDFCACHE_ONLYIFBLANK == 0)
        })?;
        let mut u = Updates { asked: chosen.len(), done: 0 };
        for id in chosen {
            u.done += usize::from(self.fetch(object.ptr(), id)?);
        }
        u.answer()
    }

    /// Have the running object tell of changes; whether it knows the
    /// format. A blank entry is filled at once (inferred).
    fn connect(&self, source: &Source, id: u32) -> Result<bool, u32> {
        let Some((advf, blank)) = self.node(id, |n| (n.advf, n.is_blank())) else { return Ok(true) };
        let object = source.ptr();
        let prime = if blank && advf & ADVF_DATAONSTOP == 0 { ADVF_PRIMEFIRST } else { 0 };
        let how = match kind_of(advf) {
            UPDFCACHE_NODATACACHE | UPDFCACHE_ONSAVECACHE => {
                let known = self.try_each(id, |_, etc| check(object.query_get_data(GuestPtr::of(etc))));
                return Ok(known?.is_some());
            }
            UPDFCACHE_ONSTOPCACHE => ADVF_NODATA | ADVF_DATAONSTOP,
            _ => advf & (ADVF_PRIMEFIRST | ADVF_ONLYONCE) | prime,
        };
        let made = self.try_each(id, |_, etc| {
            let mut there = 0u32;
            check(object.query_get_data(GuestPtr::of(etc)))?;
            check(object.d_advise(GuestPtr::of(etc), how, self.ear.as_ptr(), GuestPtr::of(&mut there)))?;
            Ok(there)
        })?;
        let there = made.unwrap_or(0);
        if there == 0 {
            return Ok(false);
        }
        // The object's code ran: it may have stopped, or the entry be gone, or
        // another thread have connected it.
        let ours = {
            let mut state = self.state.write();
            let runs = state.source.as_ref().is_some_and(|s| s.ptr() == object);
            let node = state.nodes.iter_mut().find(|n| runs && n.id == id && n.there == 0);
            node.map(|n| n.there = there).is_some()
        };
        if !ours {
            let _ = object.d_unadvise(there);
        }
        Ok(true)
    }

    /// `OnRun`. While something runs it changes nothing (native run
    /// 52162518846).
    pub fn on_run(&self, source: Source) -> Result<(), u32> {
        {
            let mut state = self.state.write();
            if state.source.is_some() {
                return Ok(());
            }
            state.source = Some(source.clone());
        }
        for id in self.ids(|_| true)? {
            self.connect(&source, id)?;
        }
        Ok(())
    }

    /// `OnStop`; of `which` alone, when another object may run by now.
    pub fn on_stop(&self, which: Option<GuestPtr<IDataObject>>) -> Result<(), u32> {
        let mut numbers = Vector::new_in(HEAP);
        let source = {
            let mut state = self.state.write();
            if which.is_some_and(|p| state.source.as_ref().is_some_and(|s| s.ptr() != p)) {
                return Ok(());
            }
            numbers.try_reserve(state.nodes.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
            numbers.extend(state.nodes.iter_mut().map(|n| core::mem::take(&mut n.there)));
            state.source.take()
        };
        if let Some(source) = source {
            for there in numbers.into_iter().filter(|n| *n != 0) {
                let _ = source.ptr().d_unadvise(there);
            }
        }
        Ok(())
    }

    // -------------------------------------------------------- reading

    /// The entry `id` with its data, read from the storage when they were
    /// discarded. One without data, or that is gone, is `OLE_E_BLANK`.
    fn filled(&self, id: u32) -> Result<(Node, Data), u32> {
        let mut node = self.node(id, |n| n.try_clone()).ok_or(hr::OLE_E_BLANK)??;
        if node.data.is_none()
            && let Some(stream) = node.stream
        {
            let data = create(self.stored(stream)?)?;
            node.size = data.size;
            node.data = Some(data.clone());
            // Newer data may have come meanwhile, which stay.
            self.node(id, |n| {
                if n.data.is_none() && n.stream == Some(stream) {
                    (n.size, n.data) = (data.size, Some(data));
                }
            });
        }
        let data = node.data.clone().ok_or(hr::OLE_E_BLANK)?;
        Ok((node, data))
    }

    /// The data in stream `i` of the object's own storage.
    fn stored(&self, i: u32) -> Result<Flat, u32> {
        let storage = {
            let state = self.state.read();
            state.kept.storage()
        };
        let storage = storage.ok_or(hr::OLE_E_BLANK)?;
        if self.fixed {
            return Ok(read_contents(storage.ptr())?.1);
        }
        let b = read_picture(storage.ptr(), i)?.ok_or(hr::OLE_E_BLANK)?;
        let p = Presentation::parse(&b)?;
        Ok(Flat { data: data_in(&p)?, size: p.extent })
    }

    /// The entry that shows `aspect`: one for the screen before one for
    /// another device.
    fn shown(&self, aspect: u32) -> Result<u32, u32> {
        let has = |n: &Node| n.is_picture() && n.format.etc.aspect == aspect && !n.is_blank();
        let screen = self.ids(|n| has(n) && !n.format.has_device())?;
        let any = self.ids(has)?;
        screen.first().or(any.first()).copied().ok_or(hr::OLE_E_BLANK)
    }

    /// `GetData`. What there is no entry for is as one without data (D1403).
    pub fn data(&self, format: &Format) -> Result<Medium, u32> {
        let etc = &format.etc;
        let ids = self.ids(|n| n.serves(etc) && n.format.device() == format.device())?;
        let (_, data) = self.filled(*ids.first().ok_or(hr::OLE_E_BLANK)?)?;
        Medium::of_bytes(&data, etc.cf_format.into(), etc.tymed)
    }

    /// `QueryGetData`: `S_FALSE` without the data (D1403).
    pub fn has(&self, etc: &FormatEtc) -> Answer {
        let found = self.ids(|n| n.serves(etc) && !n.is_blank())?;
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

    /// The size of the picture, in hundredths of a millimetre.
    pub fn extent(&self, aspect: u32) -> Result<Size, u32> {
        let (node, data) = self.filled(self.shown(aspect)?)?;
        let size = match node.cf() {
            CF_DIB | CF_BITMAP => Dib::parse(&data.data)?.extent(),
            _ => data.size,
        };
        let [cx, cy] = size.map(u32::cast_signed);
        Ok(Size { cx, cy })
    }

    // -------------------------------------------------------- the storage

    pub fn init_new(&self, storage: GuestPtr<IStorage>) -> Answer {
        self.begin(storage, None)
    }

    pub fn load(&self, storage: GuestPtr<IStorage>) -> Answer {
        if storage.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let has_one = {
            let state = self.state.read();
            state.kept.has_storage()
        };
        if has_one {
            return Err(hr::CO_E_ALREADYINITIALIZED);
        }
        self.begin(storage, Some(self.read(storage)?))
    }

    /// `storage` is the object's own from now on, with what was read from it, or
    /// for a new object without. Another thread's may have been first.
    fn begin(&self, storage: GuestPtr<IStorage>, read: Option<Vector<Node>>) -> Answer {
        let storage = Kept::of(storage)?;
        let mut state = self.state.write();
        if state.kept.has_storage() {
            return Err(hr::CO_E_ALREADYINITIALIZED);
        }
        // It had none.
        let _none = state.kept.begin(storage.clone(), read.is_none());
        if let Some(mut nodes) = read {
            nodes.iter_mut().for_each(|n| n.id = state.number());
            state.nodes = nodes;
        }
        OK
    }

    /// The entries in `storage`, which have no numbers yet.
    fn read(&self, storage: GuestPtr<IStorage>) -> Result<Vector<Node>, u32> {
        let mut nodes = Vector::new_in(HEAP);
        if !self.fixed {
            for i in 0..MAX_STREAMS {
                let Some(b) = read_picture(storage, i)? else { break };
                push(&mut nodes, node_of(i, &Presentation::parse(&b)?)?)?;
            }
            return Ok(nodes);
        }
        // Damaged contents are no error yet: it is their use that fails
        // (native run r2).
        let read = match read_contents(storage) {
            Err(hr::DV_E_CLIPFORMAT) => None,
            r => Some(r?),
        };
        let cf = read.as_ref().map_or(self.fixed_format(), |r| r.0);
        let tymed = medium::natural(cf);
        let format =
            Format::of(FormatEtc { cf_format: cf as u16, aspect: 1, lindex: -1, tymed, ..Default::default() })?;
        let node = match read {
            Some((_, flat)) => Node::with(format, 0, flat)?,
            None => Node::new(format, 0),
        };
        push(&mut nodes, Node { stream: Some(0), ..node })?;
        Ok(nodes)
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
    pub fn save(&self, storage: GuestPtr<IStorage>, same: bool) -> Answer {
        if storage.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let (laid, changes) = self.write(storage)?;
        let mut state = self.state.write();
        state.kept.saved(same);
        state.laid = laid;
        if same {
            state.settle();
        }
        if state.changes != changes {
            // What changed while it was written is not in the storage.
            state.kept.touch();
        }
        OK
    }

    /// Write all entries; those with data and their streams, and how often the
    /// cache had changed by then.
    fn write(&self, storage: GuestPtr<IStorage>) -> Result<(Vector<Laid>, u64), u32> {
        let (mut nodes, mut laid) = (Vector::new_in(HEAP), Vector::new_in(HEAP));
        let changes = {
            let state = self.state.read();
            state.nodes.iter().try_for_each(|n| push(&mut nodes, n.try_clone()?))?;
            state.changes
        };
        // What is only in the old streams, before they are written over.
        for n in nodes.iter_mut().filter(|n| n.data.is_none() && n.stream.is_some()) {
            let (_, data) = self.filled(n.id)?;
            (n.size, n.data) = (data.size, Some(data));
        }
        if self.fixed {
            let node = nodes.first().ok_or(hr::OLE_E_BLANK)?;
            let d = &node.data.as_ref().ok_or(hr::OLE_E_BLANK)?.data;
            let file = match node.cf() {
                CF_METAFILEPICT => picture::to_placeable(&HEAP, d, node.size, picture::HIMETRIC),
                CF_ENHMETAFILE => copied(d),
                _ => dib::to_file(&HEAP, d),
            }?;
            stamps::put_stream(storage, &Wide::from_str(CONTENTS)?, &file)?;
            push(&mut laid, Laid { id: node.id, stream: 0 })?;
            return Ok((laid, changes));
        }
        for (node, i) in nodes.iter().zip(0..) {
            stamps::put_stream(storage, &picture_name(i)?, &saved(node)?)?;
            if node.data.is_some() {
                push(&mut laid, Laid { id: node.id, stream: i })?;
            }
        }
        for i in nodes.len() as u32..MAX_STREAMS {
            if check(storage.destroy_element(picture_name(i)?.ptr())).is_err() {
                break;
            }
        }
        Ok((laid, changes))
    }

    pub fn save_completed(&self, storage: GuestPtr<IStorage>) -> Answer {
        let new = if storage.is_null() { None } else { Some(Kept::of(storage)?) };
        let old = {
            let mut state = self.state.write();
            let (moved, old) = state.kept.completed(new.as_ref())?;
            if moved {
                state.settle();
            }
            old
        };
        drop(old);
        OK
    }

    pub fn hands_off(&self) {
        let old = {
            let mut state = self.state.write();
            state.kept.hands_off()
        };
        drop(old);
    }

    fn is_dirty(&self) -> bool {
        let state = self.state.read();
        state.kept.is_dirty()
    }

    /// Whether it changed since the last `Save`.
    pub fn is_new(&self) -> bool {
        let state = self.state.read();
        state.kept.is_new()
    }

    /// `DiscardCache`. While the object must not write to its storage, it has
    /// none to save in (inferred).
    fn discard(&self, no_save: bool) -> Answer {
        while !no_save && self.is_dirty() {
            let storage = {
                let state = self.state.read();
                state.kept.writable()
            };
            let (laid, changes) = self.write(storage.ok_or(hr::OLE_E_NOSTORAGE)?.ptr())?;
            let mut state = self.state.write();
            if state.changes == changes {
                state.kept.stored();
                state.laid = laid;
                state.settle();
                state.nodes.iter_mut().for_each(|n| n.data = None);
                return OK;
            }
        }
        let mut state = self.state.write();
        state.nodes.iter_mut().for_each(|n| n.data = None);
        OK
    }

    pub fn formats(&self) -> Result<Vector<Format>, u32> {
        let mut formats = Vector::new_in(HEAP);
        let state = self.state.read();
        state.nodes.iter().try_for_each(|n| push(&mut formats, n.format.try_clone()?))?;
        Ok(formats)
    }
}

impl State {
    /// A number for an entry, which none had before.
    fn number(&mut self) -> u32 {
        self.last += 1;
        self.last
    }

    /// Something changed that is to be saved.
    fn touch(&mut self) {
        self.changes += 1;
        self.kept.touch();
    }

    /// The object's own storage is what was written last.
    fn settle(&mut self) {
        let laid = core::mem::replace(&mut self.laid, Vector::new_in(HEAP));
        for n in &mut self.nodes {
            n.stream = laid.iter().find(|l| l.id == n.id).map(|l| l.stream);
        }
    }
}

fn picture_name(i: u32) -> Result<Wide, u32> {
    Wide::of(&oleds::presentation_name(i))
}

/// Stream `i` of the pictures; `None` when there is none.
fn read_picture(storage: GuestPtr<IStorage>, i: u32) -> Result<Option<Vector<u8>>, u32> {
    match stamps::open_stream(storage, &picture_name(i)?, READ) {
        Ok(s) => stamps::read_rest(s.ptr()).map(Some),
        Err(hr::STG_E_FILENOTFOUND) => Ok(None),
        Err(e) => Err(e),
    }
}

/// A static object's picture and its format, which its first bytes tell. The
/// file of an enhanced metafile is one as `CopyEnhMetaFile` writes it
/// (inferred; Learn has only the other two, at `OleSave`).
fn read_contents(storage: GuestPtr<IStorage>) -> Result<(u32, Flat), u32> {
    let s = stamps::open_stream(storage, &Wide::from_str(CONTENTS)?, READ)?;
    let file = stamps::read_rest(s.ptr())?;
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

/// The entry in stream `i`.
fn node_of(i: u32, p: &Presentation<'_>) -> Result<Node, u32> {
    let cf = match p.format {
        oleds::Format::Standard(cf) => cf,
        oleds::Format::Named(name) => stamps::format_of(name)?,
        oleds::Format::None => 0,
    };
    let device = p.target.map(|t| {
        let mut d = copied(&(t.len() as u32 + 4).to_le_bytes())?;
        append(&mut d, t).map(|()| d)
    });
    let cf_format = u16::try_from(cf).map_err(|_| hr::DV_E_CLIPFORMAT)?;
    let etc =
        FormatEtc { cf_format, aspect: p.aspect, lindex: p.lindex, tymed: medium::natural(cf), ..Default::default() };
    if cf == CF_DIB && !p.data.is_empty() {
        Dib::parse(p.data).map_err(|_| hr::DV_E_CLIPFORMAT)?;
    }
    let data = data_in(p)?;
    let format = Format::with_device(etc, device.transpose()?);
    if !p.data.is_empty() {
        return Ok(Node { stream: Some(i), ..Node::with(format, p.advf, Flat { data, size: p.extent })? });
    }
    // An entry nothing filled; a metafile's stands for any picture.
    let mut n = Node { size: p.extent, view: cf == CF_METAFILEPICT, ..Node::new(format, p.advf) };
    if n.view {
        n.format.etc = FormatEtc { cf_format: 0, tymed: 0, ..n.format.etc };
    }
    Ok(n)
}

/// The entry's stream.
fn saved(n: &Node) -> Result<Vector<u8>, u32> {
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
    let mut data = n.data.as_ref().map_or(&[][..], |d| &d.data);
    let windows;
    if n.cf() == CF_ENHMETAFILE && !data.is_empty() {
        windows = metafile::windows_with(data)?;
        data = &windows;
    }
    Presentation { format, target, aspect, lindex, advf: n.advf, extent: n.size, data }.write(&HEAP)
}

// ------------------------------------------------------------ the interfaces

implement! {
    IOleCache2 for Cache {
        IOleCache {
            fn cache(s: Uncounted, format: GuestPtr<FormatEtc>, advf: u32, connection: GuestPtr<u32>) {
                if !connection.is_null() {
                    connection.write(0);
                }
                let etc = asked(format)?;
                cacheable(&etc)?;
                let format = Format::of(etc)?;
                let s = s.shared();
                let (id, answer) = s.add(format, advf)?;
                if !connection.is_null() {
                    connection.write(id);
                }
                Ok(answer)
            }

            fn uncache(s, connection: u32) {
                let (node, source) = {
                    let mut state = s.state.write();
                    let i = state.nodes.iter().position(|n| n.id == connection).ok_or(hr::OLE_E_NOCONNECTION)?;
                    state.touch();
                    (state.nodes.remove(i), state.source.clone())
                };
                if let Some(source) = source.filter(|_| node.there != 0) {
                    let _ = source.ptr().d_unadvise(node.there);
                }
                OK
            }

            fn enum_cache(s: Uncounted, out: GuestPtr<GuestPtr<IEnumSTATDATA>>) {
                cleared(out)?;
                let mut v = Vector::new_in(HEAP);
                {
                    let state = s.state.read();
                    for n in &state.nodes {
                        let format = Some(n.format.try_clone()?);
                        push(&mut v, Stat { format, advf: n.advf, sink: None, connection: n.id })?;
                    }
                }
                give(enumerate(v), out)
            }

            fn init_cache(s, data: GuestPtr<IDataObject>) {
                if data.is_null() { Err(hr::E_INVALIDARG) } else { s.update(data, ALL_BUT_NODATA) }
            }

            fn set_data(s: Uncounted, format: GuestPtr<FormatEtc>, medium: GuestPtr<StgMedium>, release: u32) {
                put_data(s, format, medium, release)
            }
        }
        IOleCache2 {
            fn update_cache(s, data: GuestPtr<IDataObject>, which: u32, reserved: GuestPtr<u8>) {
                if reserved.is_null() { s.update(data, which) } else { Err(hr::E_INVALIDARG) }
            }

            fn discard_cache(s, option: u32) {
                match option {
                    0 | 1 => s.discard(option == 1),
                    _ => Err(hr::E_INVALIDARG),
                }
            }
        }
    }
}

/// `SetData` with the program's medium, which the cache frees when it was
/// given to it.
fn put_data(s: &Object<Cache>, format: GuestPtr<FormatEtc>, medium: GuestPtr<StgMedium>, release: u32) -> Answer {
    let etc = asked(format)?;
    if medium.is_null() {
        return Err(hr::E_INVALIDARG);
    }
    // Without an entry the medium is not looked at (native run r1).
    let id = s.place(&etc)?;
    let from = medium.read();
    let s = s.shared();
    let cf = u32::from(etc.cf_format);
    s.fill(id, cf, create(medium::bytes_on(&from, cf)?)?);
    if release != 0 {
        crate::ReleaseStgMedium(medium);
    }
    OK
}

implement! {
    IOleCacheControl for Cache {
        fn on_run(s, data: GuestPtr<IDataObject>) {
            if data.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            s.on_run(Source::Program(data))?;
            OK
        }

        fn on_stop(s) {
            s.on_stop(None)?;
            OK
        }
    }
}

const VIEW_S_ALREADY_FROZEN: u32 = 0x0004_0140;
/// The aspects a view has, `DVASPECT_CONTENT` to `DVASPECT_DOCPRINT`.
const ASPECTS: u32 = 0xF;
/// The `lindex` of the whole view, the only one there is.
const ALL: i32 = -1;

fn whole(lindex: i32) -> Result<(), u32> {
    if lindex == ALL { Ok(()) } else { Err(hr::DV_E_LINDEX) }
}

implement! {
    IViewObject2 for Cache {
        IViewObject {
            // Learn: `go_on` is asked "periodically during a lengthy drawing
            // operation". A short one does not ask (native run r2), and no
            // drawing here is lengthy.
            fn draw(
                s: Uncounted, aspect: u32, lindex: i32, _extra: GuestPtr<u8>, _device: GuestPtr<DvTargetDevice>,
                _target: HDc, dc: HDc, bounds: GuestPtr<Rect>, window: GuestPtr<Rect>, _go_on: FnPtr<ContinueDraw>,
                _with: usize,
            ) {
                whole(lindex)?;
                let id = s.shown(aspect)?;
                if bounds.is_null() || dc.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                let to = bounds.read();
                // Its origin and its extent, not two corners (Learn).
                let window = (!window.is_null()).then(|| window.read()).map(|w| Window {
                    origin: Point { x: w.left, y: w.top },
                    extent: Size { cx: w.right, cy: w.bottom },
                });
                let s = s.shared();
                let (node, data) = s.filled(id)?;
                match node.cf() {
                    CF_DIB | CF_BITMAP => medium::draw_dib(dc, to, &data.data),
                    cf => metafile::draw(&data.data, data.size, cf, &Place { dc, to, window }),
                }?;
                OK
            }

            // The colours of a bitmap's table; a metafile's are not looked for.
            fn get_color_set(
                s: Uncounted, aspect: u32, lindex: i32, _extra: GuestPtr<u8>, _device: GuestPtr<DvTargetDevice>,
                _target: HDc, out: GuestPtr<GuestPtr<LogPalette>>,
            ) {
                whole(lindex)?;
                cleared(out)?;
                let s = s.shared();
                let (node, data) = s.filled(s.shown(aspect)?)?;
                let palette = if node.cf() == CF_DIB { palette_of(&data.data)? } else { None };
                let Some(palette) = palette else { return FALSE };
                out.write(handed(palette));
                OK
            }

            fn freeze(s: Uncounted, aspect: u32, lindex: i32, _extra: GuestPtr<u8>, out: GuestPtr<u32>) {
                whole(lindex)?;
                let id = s.shown(aspect)?;
                if !out.is_null() {
                    out.write(id);
                }
                let was = s.node(id, |n| core::mem::replace(&mut n.frozen, true)).ok_or(hr::OLE_E_BLANK)?;
                if was { Ok(VIEW_S_ALREADY_FROZEN) } else { OK }
            }

            fn unfreeze(s, freeze: u32) {
                let later = s.node(freeze, |n| core::mem::take(&mut n.frozen).then(|| n.later.take())).flatten();
                if let Some((cf, data)) = later.ok_or(hr::OLE_E_NOCONNECTION)? {
                    s.fill(freeze, cf, data);
                }
                OK
            }

            fn set_advise(s: Uncounted, aspects: u32, advf: u32, sink: GuestPtr<IAdviseSink>) {
                if aspects & !ASPECTS != 0 || aspects == 0 && !sink.is_null() {
                    return Err(hr::DV_E_DVASPECT);
                }
                touch_object(sink);
                let s = s.shared();
                let sink = if sink.is_null() { None } else { Some(Kept::of(sink)?) };
                if advf & ADVF_PRIMEFIRST != 0
                    && let Some(sink) = &sink
                {
                    sink.ptr().on_view_change(aspects, ALL);
                    if advf & ADVF_ONLYONCE != 0 {
                        return OK;
                    }
                }
                let old = {
                    let mut state = s.state.write();
                    core::mem::replace(&mut state.viewer, Viewer { aspects, advf, sink })
                };
                drop(old);
                OK
            }

            fn get_advise(
                s: Uncounted, aspects: GuestPtr<u32>, advf: GuestPtr<u32>, sink: GuestPtr<GuestPtr<IAdviseSink>>,
            ) {
                if !sink.is_null() {
                    sink.write(GuestPtr::null());
                }
                let s = s.shared();
                let viewer = {
                    let state = s.state.read();
                    state.viewer.clone()
                };
                for (out, v) in [(aspects, viewer.aspects), (advf, viewer.advf)] {
                    if !out.is_null() {
                        out.write(v);
                    }
                }
                if let Some(own) = viewer.sink.filter(|_| !sink.is_null()) {
                    own.com().give(sink);
                }
                OK
            }
        }
        IViewObject2 {
            fn get_extent(
                s: Uncounted, aspect: u32, lindex: i32, _device: GuestPtr<DvTargetDevice>, out: GuestPtr<Size>,
            ) {
                if out.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                out.write(Size::default());
                whole(lindex)?;
                let s = s.shared();
                out.write(s.extent(aspect)?);
                OK
            }
        }
    }
}

/// The colour table of a bitmap as a `LOGPALETTE` the program frees.
fn palette_of(dib: &[u8]) -> Result<Option<CoTaskBlock>, u32> {
    const VERSION: u16 = 0x300;
    let colours = Dib::parse(dib)?.colours(dib).as_chunks::<4>().0;
    if colours.is_empty() {
        return Ok(None);
    }
    let mut log = copied(&VERSION.to_le_bytes())?;
    append(&mut log, &(colours.len() as u16).to_le_bytes())?;
    for [blue, green, red, _] in colours {
        // A PALETTEENTRY has them the other way.
        append(&mut log, &[*red, *green, *blue, 0])?;
    }
    task_bytes(&log).map(Some)
}

implement! {
    IPersistStorage for Cache {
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
                if s.is_dirty() { OK } else { FALSE }
            }
            fn init_new(s, storage: GuestPtr<IStorage>) {
                s.init_new(storage)
            }
            fn load_from(s, storage: GuestPtr<IStorage>) {
                s.load(storage)
            }
            fn save(s, storage: GuestPtr<IStorage>, same_as_load: u32) {
                s.save(storage, same_as_load != 0)
            }
            fn save_completed(s, storage: GuestPtr<IStorage>) {
                s.save_completed(storage)
            }
            fn hands_off_storage(s) {
                s.hands_off();
                OK
            }
        }
    }
}

implement! {
    IDataObject for Cache {
        fn get_data(s: Uncounted, format: GuestPtr<FormatEtc>, out: GuestPtr<StgMedium>) {
            let etc = asked(format)?;
            if out.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            out.write(StgMedium::default());
            let format = Format::of(etc)?;
            let s = s.shared();
            s.data(&format)?.give(out);
            OK
        }

        fn get_data_here(s: Uncounted, format: GuestPtr<FormatEtc>, medium: GuestPtr<StgMedium>) {
            let etc = asked(format)?;
            if medium.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let to = medium.read();
            let format = Format::of(FormatEtc { tymed: HGLOBAL, ..etc })?;
            let s = s.shared();
            s.data(&format)?.fill(&to)?;
            OK
        }

        fn query_get_data(s: Uncounted, format: GuestPtr<FormatEtc>) {
            s.has(&asked(format)?)
        }

        fn get_canonical_format_etc(s: Uncounted, format: GuestPtr<FormatEtc>, out: GuestPtr<FormatEtc>) {
            let etc = asked(format)?;
            if out.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            out.write(FormatEtc { ptd: 0, ..etc });
            // Not `DATA_S_SAMEFORMATETC` (D1403).
            OK
        }

        fn set_data(s: Uncounted, format: GuestPtr<FormatEtc>, medium: GuestPtr<StgMedium>, release: u32) {
            put_data(s, format, medium, release)
        }

        fn enum_format_etc(s: Uncounted, direction: u32, out: GuestPtr<GuestPtr<IEnumFORMATETC>>) {
            cleared(out)?;
            if direction != 1 {
                return Err(hr::E_NOTIMPL);
            }
            give(enumerate(s.formats()?), out)
        }

        fn d_advise(
            s: Uncounted, _format: GuestPtr<FormatEtc>, _advf: u32, _sink: GuestPtr<IAdviseSink>,
            connection: GuestPtr<u32>,
        ) {
            if !connection.is_null() {
                connection.write(0);
            }
            Err(hr::OLE_E_ADVISENOTSUPPORTED)
        }

        fn d_unadvise(s: Uncounted, _connection: u32) {
            Err(hr::OLE_E_NOCONNECTION)
        }

        fn enum_d_advise(s: Uncounted, out: GuestPtr<GuestPtr<IEnumSTATDATA>>) {
            cleared(out)?;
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

class! { Ear in ProcessHeap { IAdviseSink } }

impl Ear {
    /// The running object has new data.
    fn hear(&self, etc: &FormatEtc, medium: &StgMedium) -> Result<(), u32> {
        let Some(cache) = self.cache.get().filter(|_| medium.tymed != 0) else { return Ok(()) };
        let cf = u32::from(etc.cf_format);
        let data = create(medium::bytes_on(medium, cf)?)?;
        // The first data come before the connection has its number.
        if cache.source().is_none() {
            return Ok(());
        }
        let hears = |n: &Node| matches!(kind_of(n.advf), UPDFCACHE_NORMALCACHE | UPDFCACHE_ONSTOPCACHE);
        for id in cache.ids(|n| hears(n) && n.takes(etc))? {
            cache.fill(id, cf, data.clone());
            cache.node(id, |n| {
                if n.advf & ADVF_ONLYONCE != 0 {
                    n.there = 0;
                }
            });
        }
        Ok(())
    }
}

implement! {
    IAdviseSink for Ear {
        fn on_data_change(s: Uncounted, format: GuestPtr<FormatEtc>, medium: GuestPtr<StgMedium>) -> () {
            if format.is_null() || medium.is_null() {
                return;
            }
            let (etc, medium) = (format.read(), medium.read());
            let s = s.shared();
            // Data it cannot have leave the entry as it was.
            let _ = s.hear(&etc, &medium);
        }
        fn on_view_change(s: Uncounted, _aspect: u32, _lindex: i32) -> () {}
        fn on_rename(s: Uncounted, _name: GuestPtr<IMoniker>) -> () {}
        fn on_save(s: Uncounted) -> () {}
        fn on_close(s: Uncounted) -> () {}
    }
}

/// The interface `iid` of a cache that is part of another object. The others
/// are the owner's own.
pub fn part(cache: &Shared<Cache>, iid: &Guid) -> Result<Com<IUnknown>, u32> {
    if IOleCache2::is(iid) {
        Ok(cache.as_com::<IOleCache2>().into_base().into_base())
    } else if IOleCacheControl::is(iid) {
        Ok(cache.as_com::<IOleCacheControl>().into_base())
    } else if IViewObject2::is(iid) {
        Ok(cache.as_com::<IViewObject2>().into_base().into_base())
    } else {
        Err(hr::E_NOINTERFACE)
    }
}

/// `HRESULT CreateDataCache(LPUNKNOWN pUnkOuter, REFCLSID rclsid, REFIID
/// iid, LPVOID *ppv)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateDataCache(
    outer: GuestPtr<IUnknown>,
    clsid: GuestPtr<Guid>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let run = || {
        cleared(out)?;
        if clsid.is_null() || iid.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let (clsid, iid) = (clsid.read(), iid.read());
        // Who aggregates it needs its own IUnknown.
        if !outer.is_null() && iid != IUnknown::IID {
            return Err(hr::E_INVALIDARG);
        }
        let cache = new(clsid, false)?;
        cache.aggregate(outer);
        give(cache.into_com::<IUnknown>().ptr().query_as(&iid), out)
    };
    code(run())
}
