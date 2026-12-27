//! Objects for a container (P14, D1319, D1485): new ones, those from files,
//! data and storages, links, and what a container does with them.

use com::guid::{CLSID_PICTURE_ENHMETAFILE, CLSID_STATICDIB, CLSID_STATICMETAFILE, CLSID_STDOLELINK};
use com::hr;
use guest_common::com::{
    Com, Guid, HDc, IAdviseSink, IDataObject, IMoniker, IOleCache, IOleCache2, IOleClientSite, IOleLink, IOleObject,
    IPersistStorage, IRunnableObject, IStorage, IStream, IUnknown, IViewObject,
};
use guest_common::log::log;
use guest_common::object::{Answer, FALSE, OK, check, code};
use nt_types::abi::{FormatEtc, Rect, StgMedium};
use ole_core::doc;

use crate::advise::ADVF_PRIMEFIRST;
use crate::base::{HEAP, Vector, Wide, cleared, push, text, to_units, touch_object};
use crate::cache::PICTURES;
use crate::clipboard::formats_of;
use crate::enums::Format;
use crate::imports as k;
use crate::medium::{CF_DIB, CF_ENHMETAFILE, CF_METAFILEPICT, HGLOBAL, ISTORAGE, ISTREAM, Medium, On, natural};
use crate::parse::{self, NULL_CLASS};
use crate::ptr::{FnPtr, GuestPtr};
use crate::stamps::{self, class_of_storage};
use crate::{classes, embed, moniker, storage};

const CLSCTX_INPROC: u32 = 3;
const DVASPECT_CONTENT: u32 = 1;
/// `USERCLASSTYPE_FULL`.
const FULL: u32 = 1;

// ------------------------------------------------------------ what is to be cached

const OLERENDER_NONE: u32 = 0;
const OLERENDER_DRAW: u32 = 1;
const OLERENDER_FORMAT: u32 = 2;
const OLERENDER_ASIS: u32 = 3;
const OLECREATE_LEAVERUNNING: u32 = 1;

/// What an object is to have in its cache.
enum Render {
    Nothing,
    /// What draws it: of the format's, the aspect and the device mean
    /// something. Without one it is the contents, for the screen.
    Draw(Option<FormatEtc>),
    /// Each format with its `ADVF`s.
    Formats(Vector<(FormatEtc, u32)>),
    /// What it was made of, which it has without a cache.
    AsIs,
}

/// The program's arguments for it. Without `advf` it is one format, to be
/// filled first.
struct Formats {
    n: u32,
    advf: GuestPtr<u32>,
    etc: GuestPtr<FormatEtc>,
}

impl Render {
    /// The program's arrays are read here, once.
    fn read(render: u32, f: &Formats) -> Result<Render, u32> {
        match render {
            OLERENDER_NONE => Ok(Render::Nothing),
            OLERENDER_ASIS => Ok(Render::AsIs),
            OLERENDER_DRAW => Ok(Render::Draw((!f.etc.is_null()).then(|| f.etc.read()))),
            OLERENDER_FORMAT if f.n != 0 && !f.etc.is_null() => {
                let mut v = Vector::new_in(HEAP);
                for i in 0..f.n as usize {
                    let advf = if f.advf.is_null() { ADVF_PRIMEFIRST } else { f.advf.add(i).read() };
                    push(&mut v, (f.etc.add(i).read(), advf))?;
                }
                Ok(Render::Formats(v))
            }
            _ => Err(hr::E_INVALIDARG),
        }
    }
}

/// The arguments the functions that make objects have in common.
struct Wanted {
    iid: Guid,
    leave_running: bool,
    render: Render,
    /// Who hears of the data, instead of the cache.
    sink: GuestPtr<IAdviseSink>,
    /// Where the connection numbers of the formats go, or NULL.
    connections: GuestPtr<u32>,
    site: GuestPtr<IOleClientSite>,
    storage: GuestPtr<IStorage>,
}

impl Wanted {
    /// Those of the functions with one format.
    fn one(
        iid: GuestPtr<Guid>,
        render: u32,
        etc: GuestPtr<FormatEtc>,
        site: GuestPtr<IOleClientSite>,
        storage: GuestPtr<IStorage>,
    ) -> Result<Wanted, u32> {
        let formats = Formats { n: 1, advf: GuestPtr::null(), etc };
        Wanted::many(iid, 0, render, &formats, (GuestPtr::null(), GuestPtr::null()), (site, storage))
    }

    fn many(
        iid: GuestPtr<Guid>,
        flags: u32,
        render: u32,
        formats: &Formats,
        (sink, connections): (GuestPtr<IAdviseSink>, GuestPtr<u32>),
        (site, storage): (GuestPtr<IOleClientSite>, GuestPtr<IStorage>),
    ) -> Result<Wanted, u32> {
        if iid.is_null() || storage.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        // Bad ones fault here, before there is an object.
        touch_object(sink);
        touch_object(site);
        touch_object(storage);
        let leave_running = flags & OLECREATE_LEAVERUNNING != 0;
        Ok(Wanted {
            iid: iid.read(),
            leave_running,
            render: Render::read(render, formats)?,
            sink,
            connections,
            site,
            storage,
        })
    }

    fn caches(&self) -> bool {
        matches!(self.render, Render::Draw(_) | Render::Formats(_))
    }

    /// Have `object` cache, or tell the sink of, what is wanted.
    fn set_up(&self, object: &Com<IUnknown>) -> Result<(), u32> {
        let formats = match &self.render {
            Render::Nothing | Render::AsIs => return Ok(()),
            Render::Draw(asked) => {
                let (aspect, ptd) = asked.map_or((DVASPECT_CONTENT, 0), |a| (a.aspect, a.ptd));
                let mut etc = FormatEtc { ptd, aspect, lindex: -1, ..Default::default() };
                let cache = object.query::<IOleCache>()?;
                check(cache.ptr().cache(GuestPtr::of(&mut etc), ADVF_PRIMEFIRST, GuestPtr::null()))?;
                return Ok(());
            }
            Render::Formats(formats) => formats,
        };
        for (i, (etc, advf)) in formats.iter().enumerate() {
            let (mut etc, mut number) = (*etc, 0u32);
            let (etc, at) = (GuestPtr::of(&mut etc), GuestPtr::of(&mut number));
            check(if self.sink.is_null() {
                object.query::<IOleCache>()?.ptr().cache(etc, *advf, at)
            } else {
                object.query::<IDataObject>()?.ptr().d_advise(etc, *advf, self.sink, at)
            })?;
            if !self.connections.is_null() {
                self.connections.add(i).write(number);
            }
        }
        Ok(())
    }

    /// Fill the caches from the data the object was made of.
    fn fill(&self, object: &Com<IUnknown>, from: &Com<IDataObject>) {
        if self.caches()
            && self.sink.is_null()
            && let Ok(c) = object.query::<IOleCache2>()
        {
            // What the data does not have waits for the object to run.
            let _some = c.ptr().base().init_cache(from.ptr());
        }
    }

    fn give_site(&self, object: &Com<IUnknown>) -> Result<(), u32> {
        if !self.site.is_null() {
            check(object.query::<IOleObject>()?.ptr().set_client_site(self.site))?;
        }
        Ok(())
    }

    /// The end of every function: the object, as the program asked for it.
    /// `OLECREATE_LEAVERUNNING` runs a link only (native run r2), and what did
    /// run is left so without it too (inferred).
    fn finish(&self, object: &Com<IUnknown>, out: GuestPtr<GuestPtr<IUnknown>>) -> Answer {
        object.ptr().query_as(&self.iid)?.give(out);
        OK
    }

    fn set_class(&self, clsid: &Guid) -> Result<(), u32> {
        set_class(self.storage, clsid)
    }

    /// Note in the storage what is in it.
    fn stamp(&self, clsid: &Guid, cf: u32) -> Result<(), u32> {
        self.set_class(clsid)?;
        stamps::write_user_type(self.storage, cf, &name_of(clsid))
    }

    /// Load the storage's object.
    fn load(&self) -> Result<Com<IUnknown>, u32> {
        let o = handler_of(&class_of_storage(self.storage)?)?;
        self.give_site(&o)?;
        check(o.query::<IPersistStorage>()?.ptr().load_from(self.storage))?;
        Ok(o)
    }

    /// A blank object of ours or a server's, in the storage, which gets its
    /// class.
    fn init(&self, o: &Com<IUnknown>, clsid: &Guid) -> Result<(), u32> {
        self.give_site(o)?;
        check(o.query::<IPersistStorage>()?.ptr().init_new(self.storage))?;
        self.set_class(clsid)
    }
}

fn set_class(storage: GuestPtr<IStorage>, clsid: &Guid) -> Result<(), u32> {
    let mut clsid = *clsid;
    check(storage.set_class(GuestPtr::of(&mut clsid))).map(|_| ())
}

/// The user type the registry has for the class, or none.
fn name_of(clsid: &Guid) -> Vector<u16> {
    classes::user_type(clsid, FULL).unwrap_or(Vector::new_in(HEAP))
}

/// An object of `clsid` in this process: its server's or handler's, or the
/// default handler of a class without either.
fn handler_of(clsid: &Guid) -> Result<Com<IUnknown>, u32> {
    match parse::create(clsid, CLSCTX_INPROC) {
        Err(hr::REGDB_E_CLASSNOTREG | hr::CO_E_DLLNOTFOUND) => embed::handler(*clsid, GuestPtr::null()),
        r => r,
    }
}

/// [`handler_of`] for a new object: a class nobody registered has none, and
/// the storage stays as it was. An object that is there already may still be
/// loaded, by the default handler (native run r1 of D1403).
fn new_of(clsid: &Guid) -> Result<Com<IUnknown>, u32> {
    match parse::create(clsid, CLSCTX_INPROC) {
        Err(hr::REGDB_E_CLASSNOTREG | hr::CO_E_DLLNOTFOUND) => {
            if !classes::has_server(clsid)? {
                return Err(hr::REGDB_E_CLASSNOTREG);
            }
            embed::handler(*clsid, GuestPtr::null())
        }
        r => r,
    }
}

// ------------------------------------------------------------ new objects

/// `HRESULT OleCreateEx(REFCLSID rclsid, REFIID riid, DWORD dwFlags, DWORD
/// renderopt, ULONG cFormats, DWORD *rgAdvf, LPFORMATETC rgFormatEtc,
/// IAdviseSink *lpAdviseSink, DWORD *rgdwConnection, LPOLECLIENTSITE
/// pClientSite, LPSTORAGE pStg, LPVOID *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateEx(
    clsid: GuestPtr<Guid>,
    iid: GuestPtr<Guid>,
    flags: u32,
    render: u32,
    n: u32,
    advf: GuestPtr<u32>,
    etc: GuestPtr<FormatEtc>,
    sink: GuestPtr<IAdviseSink>,
    connections: GuestPtr<u32>,
    site: GuestPtr<IOleClientSite>,
    storage: GuestPtr<IStorage>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let formats = Formats { n, advf, etc };
    let want = || Wanted::many(iid, flags, render, &formats, (sink, connections), (site, storage));
    code(cleared(out).and_then(|()| create(clsid, &want()?, out)))
}

/// The storage gets the class and no user type, which is the object's to
/// write. For its data to be cached the object has to run: a class without a
/// server is refused then (native run r2, for `OLERENDER_FORMAT`; for
/// `OLERENDER_DRAW` it is inferred).
fn create(clsid: GuestPtr<Guid>, w: &Wanted, out: GuestPtr<GuestPtr<IUnknown>>) -> Answer {
    if clsid.is_null() {
        return Err(hr::E_INVALIDARG);
    }
    let clsid = clsid.read();
    let o = new_of(&clsid)?;
    w.init(&o, &clsid)?;
    if w.caches() {
        check(crate::OleRun(o.ptr()))?;
    }
    w.set_up(&o)?;
    w.finish(&o, out)
}

/// `HRESULT OleCreate(REFCLSID rclsid, REFIID riid, DWORD renderopt,
/// LPFORMATETC pFormatEtc, LPOLECLIENTSITE pClientSite, LPSTORAGE pStg,
/// LPVOID *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreate(
    clsid: GuestPtr<Guid>,
    iid: GuestPtr<Guid>,
    render: u32,
    etc: GuestPtr<FormatEtc>,
    site: GuestPtr<IOleClientSite>,
    storage: GuestPtr<IStorage>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let want = || Wanted::one(iid, render, etc, site, storage);
    code(cleared(out).and_then(|()| create(clsid, &want()?, out)))
}

// ------------------------------------------------------------ from a file

/// `HRESULT OleCreateFromFileEx(REFCLSID rclsid, LPCOLESTR lpszFileName,
/// REFIID riid, DWORD dwFlags, DWORD renderopt, ULONG cFormats, DWORD
/// *rgAdvf, LPFORMATETC rgFormatEtc, IAdviseSink *lpAdviseSink, DWORD
/// *rgdwConnection, LPOLECLIENTSITE pClientSite, LPSTORAGE pStg, LPVOID
/// *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateFromFileEx(
    _clsid: GuestPtr<Guid>,
    name: GuestPtr<u16>,
    iid: GuestPtr<Guid>,
    flags: u32,
    render: u32,
    n: u32,
    advf: GuestPtr<u32>,
    etc: GuestPtr<FormatEtc>,
    sink: GuestPtr<IAdviseSink>,
    connections: GuestPtr<u32>,
    site: GuestPtr<IOleClientSite>,
    storage: GuestPtr<IStorage>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let formats = Formats { n, advf, etc };
    let want = || Wanted::many(iid, flags, render, &formats, (sink, connections), (site, storage));
    code(cleared(out).and_then(|()| from_file(&file_name(name)?, &want()?, out)))
}

/// `HRESULT OleCreateFromFile(REFCLSID rclsid, LPCOLESTR lpszFileName,
/// REFIID riid, DWORD renderopt, LPFORMATETC lpFormatEtc, LPOLECLIENTSITE
/// pClientSite, LPSTORAGE pStg, LPVOID *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateFromFile(
    _clsid: GuestPtr<Guid>,
    name: GuestPtr<u16>,
    iid: GuestPtr<Guid>,
    render: u32,
    etc: GuestPtr<FormatEtc>,
    site: GuestPtr<IOleClientSite>,
    storage: GuestPtr<IStorage>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let want = || Wanted::one(iid, render, etc, site, storage);
    code(cleared(out).and_then(|()| from_file(&file_name(name)?, &want()?, out)))
}

/// The whole path of the program's file, which must be there.
fn file_name(name: GuestPtr<u16>) -> Result<Vector<u16>, u32> {
    if name.is_null() {
        return Err(hr::E_INVALIDARG);
    }
    whole_path(&text(name)?)
}

fn whole_path(name: &[u16]) -> Result<Vector<u16>, u32> {
    const INVALID: u32 = u32::MAX;
    const DIRECTORY: u32 = 0x10;
    let path = crate::source::full_path(name).map_err(|_| hr::STG_E_FILENOTFOUND)?;
    let a = k::GetFileAttributesW(Wide::of(&path)?.ptr());
    if a == INVALID || a & DIRECTORY != 0 { Err(hr::STG_E_FILENOTFOUND) } else { Ok(path) }
}

/// An object with the file's contents. A compound file is the object's
/// storage already; another is read and saved by the class's server
/// (inferred). There is no packager to hold a file without a class.
fn from_file(path: &[u16], w: &Wanted, out: GuestPtr<GuestPtr<IUnknown>>) -> Answer {
    let clsid = parse::class_of_file(path).map_err(|e| {
        log(&[b"ole32: no object of a file without a class: there is no packager"]);
        if e == hr::E_OUTOFMEMORY { e } else { hr::OLE_E_CANT_BINDTOSOURCE }
    })?;
    if crate::storage::StgIsStorageFile(Wide::of(path)?.ptr()) == hr::S_OK {
        const MODE: u32 = doc::STGM_READ | doc::STGM_SHARE_DENY_WRITE;
        let from = storage::open_storage(path, MODE)?;
        check(from.ptr().copy_to(0, GuestPtr::null(), GuestPtr::null(), w.storage))?;
        w.set_class(&clsid)?;
    } else {
        let o = parse::create::<IUnknown>(&clsid, CLSCTX_INPROC)?;
        moniker::load_file(&o, path, 0)?;
        let p = o.query::<IPersistStorage>()?;
        w.stamp(&clsid, 0)?;
        check(p.ptr().save(w.storage, 0))?;
        check(p.ptr().save_completed(GuestPtr::null()))?;
    }
    let o = w.load()?;
    w.set_up(&o)?;
    w.finish(&o, out)
}

// ------------------------------------------------------------ from data

/// The registered format `name`.
fn format(name: &str) -> Result<u32, u32> {
    match k::RegisterClipboardFormatW(Wide::from_str(name)?.ptr()) {
        0 => Err(hr::DV_E_CLIPFORMAT),
        cf => Ok(cf),
    }
}

fn etc_of(cf: u32, tymed: u32) -> FormatEtc {
    FormatEtc { cf_format: cf as u16, aspect: DVASPECT_CONTENT, lindex: -1, tymed, ..Default::default() }
}

fn has(data: &Com<IDataObject>, cf: u32, tymed: u32) -> bool {
    let mut etc = etc_of(cf, tymed);
    data.ptr().query_get_data(GuestPtr::of(&mut etc)) == hr::S_OK
}

/// The formats a data object lists: it is these that say what can be made of
/// it, and not `QueryGetData` (native run r2). One that lists none has none.
struct Listed(Vector<Format>);

impl Listed {
    fn of(data: &Com<IDataObject>) -> Result<Listed, u32> {
        match formats_of(data.ptr()) {
            Err(hr::E_OUTOFMEMORY) => Err(hr::E_OUTOFMEMORY),
            r => Ok(Listed(r.unwrap_or(Vector::new_in(HEAP)))),
        }
    }

    fn has(&self, cf: u32) -> bool {
        self.0.iter().any(|f| u32::from(f.etc.cf_format) == cf)
    }

    fn has_named(&self, name: &str) -> Result<bool, u32> {
        Ok(self.has(format(name)?))
    }

    fn has_file(&self) -> Result<bool, u32> {
        Ok(self.has_named("FileNameW")? || self.has_named("FileName")?)
    }

    fn has_picture(&self) -> bool {
        PICTURES.iter().any(|&cf| self.has(cf))
    }

    /// The first format an embedded object can be made of.
    fn embeddable(&self) -> Result<Option<u32>, u32> {
        for name in ["Embedded Object", "Embed Source"] {
            let cf = format(name)?;
            if self.has(cf) {
                return Ok(Some(cf));
            }
        }
        Ok(None)
    }
}

/// The name of the file the data is.
fn file_in(data: &Com<IDataObject>) -> Result<Option<Vector<u16>>, u32> {
    const CP_ACP: u32 = 0;
    for (name, unit) in [("FileNameW", 2), ("FileName", 1)] {
        let cf = format(name)?;
        if !has(data, cf, HGLOBAL) {
            continue;
        }
        let b = Medium::get(data.ptr(), &etc_of(cf, HGLOBAL))?.bytes(cf)?.data;
        return Ok(Some(if unit == 2 {
            let mut v = Vector::new_in(HEAP);
            for c in b.as_chunks().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&c| c != 0) {
                push(&mut v, c)?;
            }
            v
        } else {
            to_units(CP_ACP, b.split(|&c| c == 0).next().unwrap_or(&[]))?
        }));
    }
    Ok(None)
}

/// `HRESULT OleQueryCreateFromData(LPDATAOBJECT pSrcDataObject)`
#[unsafe(no_mangle)]
pub extern "system" fn OleQueryCreateFromData(data: GuestPtr<IDataObject>) -> u32 {
    let run = || {
        let data = Com::of(data).ok_or(hr::E_INVALIDARG)?;
        let l = Listed::of(&data)?;
        if l.embeddable()?.is_some() || l.has_file()? {
            return OK;
        }
        if l.has_picture() { Ok(hr::OLE_S_STATIC) } else { FALSE }
    };
    code(run())
}

/// `HRESULT OleQueryLinkFromData(LPDATAOBJECT pSrcDataObject)`
#[unsafe(no_mangle)]
pub extern "system" fn OleQueryLinkFromData(data: GuestPtr<IDataObject>) -> u32 {
    let run = || {
        let data = Com::of(data).ok_or(hr::E_INVALIDARG)?;
        let l = Listed::of(&data)?;
        if l.has_named("Link Source")? || l.has_file()? { OK } else { FALSE }
    };
    code(run())
}

/// `HRESULT OleCreateFromDataEx(LPDATAOBJECT pSrcDataObj, REFIID riid, DWORD
/// dwFlags, DWORD renderopt, ULONG cFormats, DWORD *rgAdvf, LPFORMATETC
/// rgFormatEtc, IAdviseSink *lpAdviseSink, DWORD *rgdwConnection,
/// LPOLECLIENTSITE pClientSite, LPSTORAGE pStg, LPVOID *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateFromDataEx(
    data: GuestPtr<IDataObject>,
    iid: GuestPtr<Guid>,
    flags: u32,
    render: u32,
    n: u32,
    advf: GuestPtr<u32>,
    etc: GuestPtr<FormatEtc>,
    sink: GuestPtr<IAdviseSink>,
    connections: GuestPtr<u32>,
    site: GuestPtr<IOleClientSite>,
    storage: GuestPtr<IStorage>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let formats = Formats { n, advf, etc };
    let want = || Wanted::many(iid, flags, render, &formats, (sink, connections), (site, storage));
    code(cleared(out).and_then(|()| from_data(data, &want()?, out)))
}

/// `HRESULT OleCreateFromData(LPDATAOBJECT pSrcDataObj, REFIID riid, DWORD
/// renderopt, LPFORMATETC pFormatEtc, LPOLECLIENTSITE pClientSite, LPSTORAGE
/// pStg, LPVOID *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateFromData(
    data: GuestPtr<IDataObject>,
    iid: GuestPtr<Guid>,
    render: u32,
    etc: GuestPtr<FormatEtc>,
    site: GuestPtr<IOleClientSite>,
    storage: GuestPtr<IStorage>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let want = || Wanted::one(iid, render, etc, site, storage);
    code(cleared(out).and_then(|()| from_data(data, &want()?, out)))
}

fn from_data(data: GuestPtr<IDataObject>, w: &Wanted, out: GuestPtr<GuestPtr<IUnknown>>) -> Answer {
    let data = Com::of(data).ok_or(hr::E_INVALIDARG)?;
    let listed = Listed::of(&data)?;
    let Some(cf) = listed.embeddable()? else {
        if listed.has_file()?
            && let Some(name) = file_in(&data)?
        {
            return from_file(&whole_path(&name)?, w, out);
        }
        return Err(if listed.has_picture() { hr::OLE_E_STATIC } else { hr::DV_E_FORMATETC });
    };
    let mut etc = etc_of(cf, ISTORAGE);
    let mut here = StgMedium { tymed: ISTORAGE, handle: w.storage.arg(), ..Default::default() };
    if check(data.ptr().get_data_here(GuestPtr::of(&mut etc), GuestPtr::of(&mut here))).is_err() {
        let m = Medium::get(data.ptr(), &etc_of(cf, ISTORAGE))?;
        let On::Storage(from) = m.on_it() else { return Err(hr::DV_E_STGMEDIUM) };
        check(from.copy_to(0, GuestPtr::null(), GuestPtr::null(), w.storage))?;
    }
    let o = w.load()?;
    w.set_up(&o)?;
    w.fill(&o, &data);
    w.finish(&o, out)
}

/// `HRESULT OleCreateStaticFromData(LPDATAOBJECT pSrcDataObj, REFIID iid,
/// DWORD renderopt, LPFORMATETC pFormatEtc, LPOLECLIENTSITE pClientSite,
/// LPSTORAGE pStg, LPVOID *ppvObj)`: of a bitmap or a metafile, whose format
/// says of which class it is.
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateStaticFromData(
    data: GuestPtr<IDataObject>,
    iid: GuestPtr<Guid>,
    render: u32,
    etc: GuestPtr<FormatEtc>,
    site: GuestPtr<IOleClientSite>,
    storage: GuestPtr<IStorage>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let run = |()| {
        let data = Com::of(data).ok_or(hr::E_INVALIDARG)?;
        let w = Wanted::one(iid, render, etc, site, storage)?;
        let (etc, only) = match &w.render {
            Render::Draw(etc) => (etc.unwrap_or_default(), None),
            Render::Formats(v) => v.first().map(|(etc, _)| (*etc, Some(u32::from(etc.cf_format)))).unwrap_or_default(),
            // There is nothing else to an object like this (the error is
            // inferred).
            Render::Nothing | Render::AsIs => return Err(hr::E_INVALIDARG),
        };
        // No format is on no medium (native run r2).
        if etc.cf_format == 0 && etc.tymed != 0 {
            return Err(hr::DV_E_TYMED);
        }
        let offers = |cf: u32| only.is_none_or(|only| only == 0 || only == cf) && has(&data, cf, natural(cf));
        // An object may not have what it says it has: then there is none, and
        // no other format is tried (native run r2).
        let cf = PICTURES.into_iter().find(|&cf| offers(cf)).ok_or(hr::DV_E_FORMATETC)?;
        let picture = Medium::get(data.ptr(), &etc_of(cf, natural(cf)))?.bytes(cf)?;
        let (clsid, cf) = match cf {
            CF_METAFILEPICT => (CLSID_STATICMETAFILE, cf),
            CF_ENHMETAFILE => (CLSID_PICTURE_ENHMETAFILE, cf),
            _ => (CLSID_STATICDIB, CF_DIB),
        };
        let o = embed::instance(&clsid, GuestPtr::null()).ok_or(hr::E_UNEXPECTED)??;
        w.init(&o, &clsid)?;
        w.stamp(&clsid, cf)?;
        let cache = o.query::<IOleCache>()?;
        let mut etc = etc_of(cf, natural(cf));
        check(cache.ptr().cache(GuestPtr::of(&mut etc), 0, GuestPtr::null()))?;
        let m = Medium::of_bytes(&picture, cf, natural(cf))?;
        check(cache.ptr().set_data(GuestPtr::of(&mut etc), m.at(), 0))?;
        w.finish(&o, out)
    };
    code(cleared(out).and_then(run))
}

// ------------------------------------------------------------ links

/// `HRESULT OleCreateLinkEx(LPMONIKER pmkLinkSrc, REFIID riid, DWORD
/// dwFlags, DWORD renderopt, ULONG cFormats, DWORD *rgAdvf, LPFORMATETC
/// rgFormatEtc, IAdviseSink *lpAdviseSink, DWORD *rgdwConnection,
/// LPOLECLIENTSITE pClientSite, LPSTORAGE pStg, LPVOID *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateLinkEx(
    source: GuestPtr<IMoniker>,
    iid: GuestPtr<Guid>,
    flags: u32,
    render: u32,
    n: u32,
    advf: GuestPtr<u32>,
    etc: GuestPtr<FormatEtc>,
    sink: GuestPtr<IAdviseSink>,
    connections: GuestPtr<u32>,
    site: GuestPtr<IOleClientSite>,
    storage: GuestPtr<IStorage>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let formats = Formats { n, advf, etc };
    let want = || Wanted::many(iid, flags, render, &formats, (sink, connections), (site, storage));
    code(cleared(out).and_then(|()| {
        let source = Com::of(source).ok_or(hr::E_INVALIDARG)?;
        link_to(&source, NULL_CLASS, None, &want()?, out)
    }))
}

/// `HRESULT OleCreateLink(LPMONIKER pmkLinkSrc, REFIID riid, DWORD
/// renderopt, LPFORMATETC lpFormatEtc, LPOLECLIENTSITE pClientSite,
/// LPSTORAGE pStg, LPVOID *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateLink(
    source: GuestPtr<IMoniker>,
    iid: GuestPtr<Guid>,
    render: u32,
    etc: GuestPtr<FormatEtc>,
    site: GuestPtr<IOleClientSite>,
    storage: GuestPtr<IStorage>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let want = || Wanted::one(iid, render, etc, site, storage);
    code(cleared(out).and_then(|()| {
        let source = Com::of(source).ok_or(hr::E_INVALIDARG)?;
        link_to(&source, NULL_CLASS, None, &want()?, out)
    }))
}

/// A link to the object `source` names. The caches are filled from `data`,
/// or by binding to the source, which then must succeed; without either the
/// source is left alone (inferred).
fn link_to(
    source: &Com<IMoniker>,
    clsid: Guid,
    data: Option<&Com<IDataObject>>,
    w: &Wanted,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> Answer {
    let o = embed::instance(&CLSID_STDOLELINK, GuestPtr::null()).ok_or(hr::E_UNEXPECTED)??;
    w.init(&o, &CLSID_STDOLELINK)?;
    w.stamp(&CLSID_STDOLELINK, 0)?;
    let link = o.query::<IOleLink>()?;
    let mut clsid = clsid;
    if clsid == NULL_CLASS
        && let Some(path) = moniker::file_path(source.ptr())
    {
        clsid = parse::class_of_file(&path).unwrap_or(NULL_CLASS);
    }
    let class = if clsid == NULL_CLASS { GuestPtr::null() } else { GuestPtr::of(&mut clsid) };
    check(link.ptr().set_source_moniker(source.ptr(), class))?;
    w.set_up(&o)?;
    if let Some(data) = data {
        w.fill(&o, data);
    } else if w.caches() {
        match check(link.ptr().update(GuestPtr::null())) {
            // It was bound; what it does not have stays blank.
            Err(hr::CACHE_E_NOCACHE_UPDATED) => {}
            // Not the moniker's own error (native run r2 for a source that
            // is not there; inferred for the others).
            r => {
                r.map_err(|_| hr::OLE_E_CANT_BINDTOSOURCE)?;
            }
        }
    }
    if w.leave_running {
        check(crate::OleRun(o.ptr()))?;
    }
    w.finish(&o, out)
}

/// `HRESULT OleCreateLinkToFileEx(LPCOLESTR lpszFileName, REFIID riid, DWORD
/// dwFlags, DWORD renderopt, ULONG cFormats, DWORD *rgAdvf, LPFORMATETC
/// rgFormatEtc, IAdviseSink *lpAdviseSink, DWORD *rgdwConnection,
/// LPOLECLIENTSITE pClientSite, LPSTORAGE pStg, LPVOID *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateLinkToFileEx(
    name: GuestPtr<u16>,
    iid: GuestPtr<Guid>,
    flags: u32,
    render: u32,
    n: u32,
    advf: GuestPtr<u32>,
    etc: GuestPtr<FormatEtc>,
    sink: GuestPtr<IAdviseSink>,
    connections: GuestPtr<u32>,
    site: GuestPtr<IOleClientSite>,
    storage: GuestPtr<IStorage>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let formats = Formats { n, advf, etc };
    let want = || Wanted::many(iid, flags, render, &formats, (sink, connections), (site, storage));
    code(cleared(out).and_then(|()| link_to_file(name, &want()?, out)))
}

/// `HRESULT OleCreateLinkToFile(LPCOLESTR lpszFileName, REFIID riid, DWORD
/// renderopt, LPFORMATETC lpFormatEtc, LPOLECLIENTSITE pClientSite,
/// LPSTORAGE pStg, LPVOID *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateLinkToFile(
    name: GuestPtr<u16>,
    iid: GuestPtr<Guid>,
    render: u32,
    etc: GuestPtr<FormatEtc>,
    site: GuestPtr<IOleClientSite>,
    storage: GuestPtr<IStorage>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let want = || Wanted::one(iid, render, etc, site, storage);
    code(cleared(out).and_then(|()| link_to_file(name, &want()?, out)))
}

fn link_to_file(name: GuestPtr<u16>, w: &Wanted, out: GuestPtr<GuestPtr<IUnknown>>) -> Answer {
    link_to_path(&file_name(name)?, w, out)
}

fn link_to_path(path: &[u16], w: &Wanted, out: GuestPtr<GuestPtr<IUnknown>>) -> Answer {
    link_to(&moniker::file(path)?, NULL_CLASS, None, w, out)
}

/// `HRESULT OleCreateLinkFromDataEx(LPDATAOBJECT pSrcDataObj, REFIID riid,
/// DWORD dwFlags, DWORD renderopt, ULONG cFormats, DWORD *rgAdvf,
/// LPFORMATETC rgFormatEtc, IAdviseSink *lpAdviseSink, DWORD
/// *rgdwConnection, LPOLECLIENTSITE pClientSite, LPSTORAGE pStg, LPVOID
/// *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateLinkFromDataEx(
    data: GuestPtr<IDataObject>,
    iid: GuestPtr<Guid>,
    flags: u32,
    render: u32,
    n: u32,
    advf: GuestPtr<u32>,
    etc: GuestPtr<FormatEtc>,
    sink: GuestPtr<IAdviseSink>,
    connections: GuestPtr<u32>,
    site: GuestPtr<IOleClientSite>,
    storage: GuestPtr<IStorage>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let formats = Formats { n, advf, etc };
    let want = || Wanted::many(iid, flags, render, &formats, (sink, connections), (site, storage));
    code(cleared(out).and_then(|()| link_from_data(data, &want()?, out)))
}

/// `HRESULT OleCreateLinkFromData(LPDATAOBJECT pSrcDataObj, REFIID riid,
/// DWORD renderopt, LPFORMATETC pFormatEtc, LPOLECLIENTSITE pClientSite,
/// LPSTORAGE pStg, LPVOID *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateLinkFromData(
    data: GuestPtr<IDataObject>,
    iid: GuestPtr<Guid>,
    render: u32,
    etc: GuestPtr<FormatEtc>,
    site: GuestPtr<IOleClientSite>,
    storage: GuestPtr<IStorage>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let want = || Wanted::one(iid, render, etc, site, storage);
    code(cleared(out).and_then(|()| link_from_data(data, &want()?, out)))
}

fn link_from_data(data: GuestPtr<IDataObject>, w: &Wanted, out: GuestPtr<GuestPtr<IUnknown>>) -> Answer {
    let data = Com::of(data).ok_or(hr::E_INVALIDARG)?;
    let cf = format("Link Source")?;
    if has(&data, cf, ISTREAM) {
        let m = Medium::get(data.ptr(), &etc_of(cf, ISTREAM))?;
        let On::Stream(stream) = m.on_it() else { return Err(hr::DV_E_STGMEDIUM) };
        let (source, clsid) = link_source(stream).map_err(|_| hr::OLE_E_CANT_GETMONIKER)?;
        return link_to(&source, clsid, Some(&data), w, out);
    }
    match file_in(&data)? {
        Some(name) => link_to_path(&whole_path(&name)?, w, out),
        None => Err(hr::DV_E_FORMATETC),
    }
}

/// What a `Link Source` stream has: the moniker as `OleSaveToStream` writes
/// it, then the class of what it names (inferred).
fn link_source(stream: GuestPtr<IStream>) -> Result<(Com<IMoniker>, Guid), u32> {
    stamps::go_to(stream, 0)?;
    let m = moniker::component(stream, 0)?;
    Ok((m, stamps::class_in_stream(stream).unwrap_or(NULL_CLASS)))
}

// ------------------------------------------------------------ loading and saving

/// `HRESULT OleLoad(LPSTORAGE pStg, REFIID riid, LPOLECLIENTSITE
/// pClientSite, LPVOID *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleLoad(
    storage: GuestPtr<IStorage>,
    iid: GuestPtr<Guid>,
    site: GuestPtr<IOleClientSite>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let run = |()| {
        let w = Wanted::one(iid, OLERENDER_NONE, GuestPtr::null(), site, storage)?;
        // Most classes are not to be converted.
        let _converted = convert(w.storage);
        w.finish(&w.load()?, out)
    };
    code(cleared(out).and_then(run))
}

/// `HRESULT OleSave(LPPERSISTSTORAGE pPS, LPSTORAGE pStg, BOOL
/// fSameAsLoad)`
#[unsafe(no_mangle)]
pub extern "system" fn OleSave(object: GuestPtr<IPersistStorage>, storage: GuestPtr<IStorage>, same: u32) -> u32 {
    let run = || {
        if object.is_null() || storage.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let mut clsid = NULL_CLASS;
        check(object.base().get_class_id(GuestPtr::of(&mut clsid)))?;
        set_class(storage, &clsid)?;
        check(object.save(storage, same))?;
        check(storage.commit(0))?;
        OK
    };
    code(run())
}

/// Make the storage's object one of the class the registry has for it.
fn convert(storage: GuestPtr<IStorage>) -> Result<Guid, u32> {
    let old = class_of_storage(storage)?;
    let new = classes::converts_to(&old)?;
    if new == old {
        return Ok(new);
    }
    // The format of its data stays what it was.
    let cf = stamps::read_user_type(storage).map_or(0, |(cf, _)| cf);
    set_class(storage, &new)?;
    stamps::write_user_type(storage, u32::from(cf), &name_of(&new))?;
    check(stamps::SetConvertStg(storage, 1))?;
    Ok(new)
}

/// `HRESULT OleDoAutoConvert(LPSTORAGE pStg, LPCLSID pClsidNew)`. A class
/// that is not to be converted has `OleGetAutoConvert`'s error.
#[unsafe(no_mangle)]
pub extern "system" fn OleDoAutoConvert(storage: GuestPtr<IStorage>, new: GuestPtr<Guid>) -> u32 {
    let run = || {
        if storage.is_null() || new.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        new.write(NULL_CLASS);
        new.write(class_of_storage(storage)?);
        new.write(convert(storage)?);
        OK
    };
    code(run())
}

// ------------------------------------------------------------ what a container does

fn runnable(object: GuestPtr<IUnknown>) -> Result<Option<Com<IRunnableObject>>, u32> {
    if object.is_null() {
        return Err(hr::E_INVALIDARG);
    }
    Ok(object.query::<IRunnableObject>().ok())
}

/// `BOOL OleIsRunning(LPOLEOBJECT pObject)`. An object without
/// `IRunnableObject` is one of this process, which always runs (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn OleIsRunning(object: GuestPtr<IOleObject>) -> u32 {
    match runnable(object.base()) {
        Err(_) => 0,
        Ok(None) => 1,
        Ok(Some(r)) => r.ptr().is_running(),
    }
}

/// `HRESULT OleLockRunning(LPUNKNOWN pUnknown, BOOL fLock, BOOL
/// fLastUnlockCloses)`. Without `IRunnableObject` it is
/// `CoLockObjectExternal`, which most of its implementations call
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn OleLockRunning(object: GuestPtr<IUnknown>, lock: u32, last_closes: u32) -> u32 {
    match runnable(object) {
        Err(e) => e,
        Ok(None) => k::CoLockObjectExternal(object, lock, last_closes),
        Ok(Some(r)) => r.ptr().lock_running(lock, last_closes),
    }
}

/// `HRESULT OleSetContainedObject(LPUNKNOWN pUnknown, BOOL fContained)`.
/// There is nothing to tell an object without `IRunnableObject`.
#[unsafe(no_mangle)]
pub extern "system" fn OleSetContainedObject(object: GuestPtr<IUnknown>, contained: u32) -> u32 {
    match runnable(object) {
        Err(e) => e,
        Ok(None) => hr::S_OK,
        Ok(Some(r)) => r.ptr().set_contained_object(contained),
    }
}

/// `HRESULT OleNoteObjectVisible(LPUNKNOWN pUnknown, BOOL fVisible)`. A
/// handler that does not run is `E_UNEXPECTED` (D1403); that other objects
/// that say so are too is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn OleNoteObjectVisible(object: GuestPtr<IUnknown>, visible: u32) -> u32 {
    match runnable(object) {
        Err(e) => e,
        Ok(Some(r)) if r.ptr().is_running() == 0 => hr::E_UNEXPECTED,
        Ok(_) => k::CoLockObjectExternal(object, visible, 1),
    }
}

/// `HRESULT OleDraw(LPUNKNOWN pUnknown, DWORD dwAspect, HDC hdcDraw,
/// LPCRECT lprcBounds)`
#[unsafe(no_mangle)]
pub extern "system" fn OleDraw(object: GuestPtr<IUnknown>, aspect: u32, dc: HDc, bounds: GuestPtr<Rect>) -> u32 {
    let run = || {
        if object.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let v = object.query::<IViewObject>().map_err(|_| hr::DV_E_NOIVIEWOBJECT)?;
        let (none, never) = (GuestPtr::null(), FnPtr::null());
        check(v.ptr().draw(aspect, -1, none, GuestPtr::null(), HDc::NULL, dc, bounds, GuestPtr::null(), never, 0))
    };
    code(run())
}
