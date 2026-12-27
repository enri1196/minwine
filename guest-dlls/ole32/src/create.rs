//! Objects for a container (P14, D1319): new ones, those from files, data
//! and storages, links, and what a container does with them.

use com::guid::{
    CLSID_PICTURE_ENHMETAFILE, CLSID_STATICDIB, CLSID_STATICMETAFILE, CLSID_STDOLELINK, IID_IDATAOBJECT, IID_IOLECACHE,
    IID_IOLECACHE2, IID_IOLELINK, IID_IOLEOBJECT, IID_IPERSISTSTORAGE, IID_IRUNNABLEOBJECT, IID_IUNKNOWN,
    IID_IVIEWOBJECT,
};
use com::hr;
use guest_common::invoke;
use guest_common::object::{self, Answer, Com, FALSE, OK, code, read_guid, write_guid};
use nt_types::abi::{
    FormatEtc, IDataObjectVtbl, IOleCache2Vtbl, IOleLinkVtbl, IOleObjectVtbl, IPersistStorageVtbl, IRunnableObjectVtbl,
    IStorageVtbl, IStreamVtbl, IViewObject2Vtbl, StgMedium,
};
use nt_types::{Ptr, narrow, wide};
use ole_core::doc;

use crate::advise::{ADVF_PRIMEFIRST, clear};
use crate::base::{self, Vector, give, text, to_units, with_nul};
use crate::cache::PICTURES;
use crate::clipboard::formats_of;
use crate::dragdrop::log;
use crate::enums::Format;
use crate::imports::{self as k, CoTaskBlock};
use crate::medium::{
    CF_DIB, CF_ENHMETAFILE, CF_METAFILEPICT, HGLOBAL, ISTORAGE, ISTREAM, Medium, natural, with_global,
};
use crate::ptr::{self, GuestPtr, addr_of};
use crate::stamps::class_of_storage;
use crate::{classes, embed, moniker, parse, stamps, storage};

const CLSCTX_INPROC: u32 = 3;
const NULL_CLASS: [u8; 16] = [0; 16];

// ------------------------------------------------------------ what is to be cached

const OLERENDER_DRAW: u32 = 1;
const OLERENDER_FORMAT: u32 = 2;
const OLERENDER_ASIS: u32 = 3;
const OLECREATE_LEAVERUNNING: u32 = 1;

/// The arguments the functions that make objects have in common.
struct Wanted {
    iid: [u8; 16],
    leave_running: bool,
    render: u32,
    /// For `OLERENDER_FORMAT`: how many `FORMATETC`s, at `etc`, with the
    /// `ADVF`s at `advf`. Without `advf` it is one, to be filled first.
    n: u32,
    advf: u64,
    etc: u64,
    sink: u64,
    connections: u64,
    site: u64,
    storage: u64,
}

impl Wanted {
    /// Those of the functions with one format.
    fn one(iid: Ptr, render: u32, etc: Ptr, site: Ptr, storage: Ptr) -> Result<Wanted, u32> {
        Wanted::many(iid, 0, render, (1, 0, etc), (0, 0), (site, storage))
    }

    fn many(
        iid: Ptr,
        flags: u32,
        render: u32,
        (n, advf, etc): (u32, Ptr, Ptr),
        (sink, connections): (Ptr, Ptr),
        (site, storage): (Ptr, Ptr),
    ) -> Result<Wanted, u32> {
        let formats = render != OLERENDER_FORMAT || n != 0 && etc != 0;
        if iid == 0 || storage == 0 || render > OLERENDER_ASIS || !formats {
            return Err(hr::E_INVALIDARG);
        }
        Ok(Wanted {
            iid: read_guid(wide(iid)),
            leave_running: flags & OLECREATE_LEAVERUNNING != 0,
            render,
            n,
            advf: wide(advf),
            etc: wide(etc),
            sink: wide(sink),
            connections: wide(connections),
            site: wide(site),
            storage: wide(storage),
        })
    }

    fn caches(&self) -> bool {
        matches!(self.render, OLERENDER_DRAW | OLERENDER_FORMAT)
    }

    /// Have `object` cache, or tell the sink of, what is wanted.
    fn set_up(&self, object: &Com) -> Result<(), u32> {
        if self.render == OLERENDER_DRAW {
            // Only the aspect and the device mean something.
            let asked = if self.etc == 0 { FormatEtc::default() } else { GuestPtr::new(self.etc).read() };
            let aspect = if self.etc == 0 { 1 } else { asked.aspect };
            let mut etc = FormatEtc { ptd: asked.ptd, aspect, lindex: -1, ..Default::default() };
            let cache = object.query(&IID_IOLECACHE)?;
            invoke!(cache.addr(), IOleCache2Vtbl.cache(addr_of(&mut etc), ADVF_PRIMEFIRST, 0u64))?;
            return Ok(());
        }
        if self.render != OLERENDER_FORMAT {
            return Ok(());
        }
        let formats = base::array::<FormatEtc>(self.etc, self.n as usize);
        let advfs = (self.advf != 0).then(|| base::array::<u32>(self.advf, self.n as usize));
        let numbers = (self.connections != 0).then(|| base::array::<u32>(self.connections, self.n as usize));
        for i in 0..self.n as usize {
            let (mut etc, mut number) = (formats.get(i), 0u32);
            let advf = advfs.as_ref().map_or(ADVF_PRIMEFIRST, |a| a.get(i));
            let (etc, at) = (addr_of(&mut etc), addr_of(&mut number));
            if self.sink == 0 {
                let cache = object.query(&IID_IOLECACHE)?;
                invoke!(cache.addr(), IOleCache2Vtbl.cache(etc, advf, at))?;
            } else {
                let data = object.query(&IID_IDATAOBJECT)?;
                invoke!(data.addr(), IDataObjectVtbl.d_advise(etc, advf, self.sink, at))?;
            }
            if let Some(n) = &numbers {
                n.set(i, number);
            }
        }
        Ok(())
    }

    /// Fill the caches from the data the object was made of.
    fn fill(&self, object: &Com, from: u64) {
        if self.caches()
            && self.sink == 0
            && let Ok(c) = object.query(&IID_IOLECACHE2)
        {
            // What the data does not have waits for the object to run.
            let _some = invoke!(c.addr(), IOleCache2Vtbl.init_cache(from));
        }
    }

    fn give_site(&self, object: &Com) -> Result<(), u32> {
        if self.site != 0 {
            invoke!(object.query(&IID_IOLEOBJECT)?.addr(), IOleObjectVtbl.set_client_site(self.site))?;
        }
        Ok(())
    }

    /// The end of every function: the object, as the program asked for it.
    /// `OLECREATE_LEAVERUNNING` runs a link only (native run r2), and what did
    /// run is left so without it too (inferred).
    fn finish(&self, object: Com, out: u64) -> Answer {
        give(object.query(&self.iid), out)
    }

    /// Note in the storage what is in it.
    fn stamp(&self, clsid: &[u8; 16], cf: u32) -> Result<(), u32> {
        let mut c = *clsid;
        invoke!(self.storage, IStorageVtbl.set_class(addr_of(&mut c)))?;
        const FULL: u32 = 1;
        let name = classes::user_type(clsid, FULL).unwrap_or(Vector::new_in(base::HEAP));
        stamps::write_user_type(self.storage, cf, &name)
    }

    /// Load the storage's object.
    fn load(&self) -> Result<Com, u32> {
        let o = handler_of(&class_of_storage(self.storage)?)?;
        self.give_site(&o)?;
        let p = o.query(&IID_IPERSISTSTORAGE)?;
        invoke!(p.addr(), IPersistStorageVtbl.load(self.storage))?;
        Ok(o)
    }

    /// A blank object of ours or a server's, in the storage, which gets its
    /// class.
    fn init(&self, o: &Com, clsid: &[u8; 16]) -> Result<(), u32> {
        self.give_site(o)?;
        let p = o.query(&IID_IPERSISTSTORAGE)?;
        invoke!(p.addr(), IPersistStorageVtbl.init_new(self.storage))?;
        let mut c = *clsid;
        invoke!(self.storage, IStorageVtbl.set_class(addr_of(&mut c)))?;
        Ok(())
    }
}

/// An object of `clsid` in this process: its server's or handler's, or the
/// default handler of a class without either.
fn handler_of(clsid: &[u8; 16]) -> Result<Com, u32> {
    match parse::create(clsid, CLSCTX_INPROC, &IID_IUNKNOWN) {
        Err(hr::REGDB_E_CLASSNOTREG | hr::CO_E_DLLNOTFOUND) => embed::handler(*clsid, 0),
        r => r,
    }
}

/// [`handler_of`] for a new object: a class nobody registered has none, and
/// the storage stays as it was. An object that is there already may still be
/// loaded, by the default handler (native run r1 of D1403).
fn new_of(clsid: &[u8; 16]) -> Result<Com, u32> {
    match parse::create(clsid, CLSCTX_INPROC, &IID_IUNKNOWN) {
        Err(hr::REGDB_E_CLASSNOTREG | hr::CO_E_DLLNOTFOUND) => {
            if !classes::has_server(clsid)? {
                return Err(hr::REGDB_E_CLASSNOTREG);
            }
            embed::handler(*clsid, 0)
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
    clsid: Ptr,
    iid: Ptr,
    flags: u32,
    render: u32,
    n: u32,
    advf: Ptr,
    etc: Ptr,
    sink: Ptr,
    connections: Ptr,
    site: Ptr,
    storage: Ptr,
    out: Ptr,
) -> u32 {
    let want = || Wanted::many(iid, flags, render, (n, advf, etc), (sink, connections), (site, storage));
    code(clear(wide(out)).and_then(|out| create(wide(clsid), &want()?, out)))
}

/// The storage gets the class and no user type, which is the object's to
/// write. For its data to be cached the object has to run: a class without a
/// server is refused then (native run r2, for `OLERENDER_FORMAT`; for
/// `OLERENDER_DRAW` it is inferred).
fn create(clsid: u64, w: &Wanted, out: u64) -> Answer {
    if clsid == 0 {
        return Err(hr::E_INVALIDARG);
    }
    let clsid = read_guid(clsid);
    let o = new_of(&clsid)?;
    w.init(&o, &clsid)?;
    if w.caches() {
        object::check(crate::OleRun(narrow(o.addr())))?;
    }
    w.set_up(&o)?;
    w.finish(o, out)
}

/// `HRESULT OleCreate(REFCLSID rclsid, REFIID riid, DWORD renderopt,
/// LPFORMATETC pFormatEtc, LPOLECLIENTSITE pClientSite, LPSTORAGE pStg,
/// LPVOID *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreate(
    clsid: Ptr,
    iid: Ptr,
    render: u32,
    etc: Ptr,
    site: Ptr,
    storage: Ptr,
    out: Ptr,
) -> u32 {
    let want = || Wanted::one(iid, render, etc, site, storage);
    code(clear(wide(out)).and_then(|out| create(wide(clsid), &want()?, out)))
}

// ------------------------------------------------------------ from a file

/// `HRESULT OleCreateFromFileEx(REFCLSID rclsid, LPCOLESTR lpszFileName,
/// REFIID riid, DWORD dwFlags, DWORD renderopt, ULONG cFormats, DWORD
/// *rgAdvf, LPFORMATETC rgFormatEtc, IAdviseSink *lpAdviseSink, DWORD
/// *rgdwConnection, LPOLECLIENTSITE pClientSite, LPSTORAGE pStg, LPVOID
/// *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateFromFileEx(
    _clsid: Ptr,
    name: Ptr,
    iid: Ptr,
    flags: u32,
    render: u32,
    n: u32,
    advf: Ptr,
    etc: Ptr,
    sink: Ptr,
    connections: Ptr,
    site: Ptr,
    storage: Ptr,
    out: Ptr,
) -> u32 {
    let want = || Wanted::many(iid, flags, render, (n, advf, etc), (sink, connections), (site, storage));
    code(clear(wide(out)).and_then(|out| from_file(&file_name(wide(name))?, &want()?, out)))
}

/// `HRESULT OleCreateFromFile(REFCLSID rclsid, LPCOLESTR lpszFileName,
/// REFIID riid, DWORD renderopt, LPFORMATETC lpFormatEtc, LPOLECLIENTSITE
/// pClientSite, LPSTORAGE pStg, LPVOID *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateFromFile(
    _clsid: Ptr,
    name: Ptr,
    iid: Ptr,
    render: u32,
    etc: Ptr,
    site: Ptr,
    storage: Ptr,
    out: Ptr,
) -> u32 {
    let want = || Wanted::one(iid, render, etc, site, storage);
    code(clear(wide(out)).and_then(|out| from_file(&file_name(wide(name))?, &want()?, out)))
}

/// The whole path of the program's file, which must be there.
fn file_name(name: u64) -> Result<Vector<u16>, u32> {
    const INVALID: u32 = u32::MAX;
    const DIRECTORY: u32 = 0x10;
    if name == 0 {
        return Err(hr::E_INVALIDARG);
    }
    let path = crate::source::full_path(&text(name)?).map_err(|_| hr::STG_E_FILENOTFOUND)?;
    let a = k::GetFileAttributesW(with_nul(&path)?.as_ptr() as u64);
    if a == INVALID || a & DIRECTORY != 0 { Err(hr::STG_E_FILENOTFOUND) } else { Ok(path) }
}

/// An object with the file's contents. A compound file is the object's
/// storage already; another is read and saved by the class's server
/// (inferred). There is no packager to hold a file without a class.
fn from_file(path: &[u16], w: &Wanted, out: u64) -> Answer {
    let clsid = parse::class_of_file(path).map_err(|e| {
        log(b"ole32: no object of a file without a class: there is no packager");
        if e == hr::E_OUTOFMEMORY { e } else { hr::OLE_E_CANT_BINDTOSOURCE }
    })?;
    let nul = with_nul(path)?;
    if storage::StgIsStorageFile(narrow(nul.as_ptr() as u64)) == hr::S_OK {
        const MODE: u32 = doc::STGM_READ | doc::STGM_SHARE_DENY_WRITE;
        let from = storage::open_storage(path, MODE)?;
        invoke!(from.addr(), IStorageVtbl.copy_to(0u32, 0u64, 0u64, w.storage))?;
        let mut c = clsid;
        invoke!(w.storage, IStorageVtbl.set_class(addr_of(&mut c)))?;
    } else {
        let o = parse::create(&clsid, CLSCTX_INPROC, &IID_IUNKNOWN)?;
        moniker::load_file(&o, path, 0)?;
        let p = o.query(&IID_IPERSISTSTORAGE)?;
        w.stamp(&clsid, 0)?;
        invoke!(p.addr(), IPersistStorageVtbl.save(w.storage, 0u32))?;
        invoke!(p.addr(), IPersistStorageVtbl.save_completed(0u64))?;
    }
    let o = w.load()?;
    w.set_up(&o)?;
    w.finish(o, out)
}

// ------------------------------------------------------------ from data

/// The registered format `name`.
fn format(name: &str) -> Result<u32, u32> {
    match k::RegisterClipboardFormatW(with_nul(&crate::reg::ascii(name)?)?.as_ptr() as u64) {
        0 => Err(hr::DV_E_CLIPFORMAT),
        cf => Ok(cf),
    }
}

fn etc_of(cf: u32, tymed: u32) -> FormatEtc {
    FormatEtc { cf_format: cf as u16, aspect: 1, lindex: -1, tymed, ..Default::default() }
}

fn has(data: &Com, cf: u32, tymed: u32) -> bool {
    let mut etc = etc_of(cf, tymed);
    invoke!(data.addr(), IDataObjectVtbl.query_get_data(addr_of(&mut etc))) == OK
}

/// The formats a data object lists: it is these that say what can be made of
/// it, and not `QueryGetData` (native run r2). One that lists none has none.
struct Listed(Vector<Format>);

impl Listed {
    fn of(data: &Com) -> Result<Listed, u32> {
        match formats_of(data) {
            Err(hr::E_OUTOFMEMORY) => Err(hr::E_OUTOFMEMORY),
            r => Ok(Listed(r.unwrap_or(Vector::new_in(base::HEAP)))),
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
fn file_in(data: &Com) -> Result<Option<Vector<u16>>, u32> {
    const CP_ACP: u32 = 0;
    for (name, unit) in [("FileNameW", 2), ("FileName", 1)] {
        let cf = format(name)?;
        if !has(data, cf, HGLOBAL) {
            continue;
        }
        let m = Medium::get(data, &etc_of(cf, HGLOBAL))?;
        let b = with_global(m.handle(), |p, n| base::copied(ptr::bytes(p, n as usize)))??;
        let path = if unit == 2 {
            let mut v = Vector::new_in(base::HEAP);
            for c in b.as_chunks().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&c| c != 0) {
                base::push(&mut v, c)?;
            }
            v
        } else {
            to_units(CP_ACP, b.split(|&c| c == 0).next().unwrap_or(&[]))?
        };
        return with_nul(&path).map(Some);
    }
    Ok(None)
}

/// `HRESULT OleQueryCreateFromData(LPDATAOBJECT pSrcDataObject)`
#[unsafe(no_mangle)]
pub extern "system" fn OleQueryCreateFromData(data: Ptr) -> u32 {
    let run = || {
        let data = Com::of(wide(data)).ok_or(hr::E_INVALIDARG)?;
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
pub extern "system" fn OleQueryLinkFromData(data: Ptr) -> u32 {
    let run = || {
        let data = Com::of(wide(data)).ok_or(hr::E_INVALIDARG)?;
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
    data: Ptr,
    iid: Ptr,
    flags: u32,
    render: u32,
    n: u32,
    advf: Ptr,
    etc: Ptr,
    sink: Ptr,
    connections: Ptr,
    site: Ptr,
    storage: Ptr,
    out: Ptr,
) -> u32 {
    let want = || Wanted::many(iid, flags, render, (n, advf, etc), (sink, connections), (site, storage));
    code(clear(wide(out)).and_then(|out| from_data(wide(data), &want()?, out)))
}

/// `HRESULT OleCreateFromData(LPDATAOBJECT pSrcDataObj, REFIID riid, DWORD
/// renderopt, LPFORMATETC pFormatEtc, LPOLECLIENTSITE pClientSite, LPSTORAGE
/// pStg, LPVOID *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateFromData(
    data: Ptr,
    iid: Ptr,
    render: u32,
    etc: Ptr,
    site: Ptr,
    storage: Ptr,
    out: Ptr,
) -> u32 {
    let want = || Wanted::one(iid, render, etc, site, storage);
    code(clear(wide(out)).and_then(|out| from_data(wide(data), &want()?, out)))
}

fn from_data(data: u64, w: &Wanted, out: u64) -> Answer {
    let data = Com::of(data).ok_or(hr::E_INVALIDARG)?;
    let listed = Listed::of(&data)?;
    let Some(cf) = listed.embeddable()? else {
        if listed.has_file()?
            && let Some(name) = file_in(&data)?
        {
            return from_file(&file_name(name.as_ptr() as u64)?, w, out);
        }
        return Err(if listed.has_picture() { hr::OLE_E_STATIC } else { hr::DV_E_FORMATETC });
    };
    let mut etc = etc_of(cf, ISTORAGE);
    let mut here = StgMedium { tymed: ISTORAGE, handle: narrow(w.storage), ..Default::default() };
    let put = invoke!(data.addr(), IDataObjectVtbl.get_data_here(addr_of(&mut etc), addr_of(&mut here)));
    if put.is_err() {
        let m = Medium::get(&data, &etc)?;
        invoke!(m.handle(), IStorageVtbl.copy_to(0u32, 0u64, 0u64, w.storage))?;
    }
    let o = w.load()?;
    w.set_up(&o)?;
    w.fill(&o, data.addr());
    w.finish(o, out)
}

/// `HRESULT OleCreateStaticFromData(LPDATAOBJECT pSrcDataObj, REFIID iid,
/// DWORD renderopt, LPFORMATETC pFormatEtc, LPOLECLIENTSITE pClientSite,
/// LPSTORAGE pStg, LPVOID *ppvObj)`: of a bitmap or a metafile, whose format
/// says of which class it is.
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateStaticFromData(
    data: Ptr,
    iid: Ptr,
    render: u32,
    etc: Ptr,
    site: Ptr,
    storage: Ptr,
    out: Ptr,
) -> u32 {
    let run = |out| {
        let data = Com::of(wide(data)).ok_or(hr::E_INVALIDARG)?;
        let w = Wanted::one(iid, render, etc, site, storage)?;
        // There is nothing else to an object like this (the error is inferred).
        if !w.caches() {
            return Err(hr::E_INVALIDARG);
        }
        let etc = if w.etc == 0 { FormatEtc::default() } else { GuestPtr::new(w.etc).read() };
        // No format is on no medium (native run r2).
        if etc.cf_format == 0 && etc.tymed != 0 {
            return Err(hr::DV_E_TYMED);
        }
        let asked = if render == OLERENDER_FORMAT { u32::from(etc.cf_format) } else { 0 };
        let offers = |cf: u32| (asked == 0 || asked == cf) && has(&data, cf, natural(cf));
        // An object may not have what it says it has: then there is none, and
        // no other format is tried (native run r2).
        let cf = PICTURES.into_iter().find(|&cf| offers(cf)).ok_or(hr::DV_E_FORMATETC)?;
        let picture = Medium::get(&data, &etc_of(cf, natural(cf)))?.bytes(cf)?;
        let (clsid, cf) = match cf {
            CF_METAFILEPICT => (CLSID_STATICMETAFILE, cf),
            CF_ENHMETAFILE => (CLSID_PICTURE_ENHMETAFILE, cf),
            _ => (CLSID_STATICDIB, CF_DIB),
        };
        let o = embed::instance(&clsid, 0).ok_or(hr::E_UNEXPECTED)??;
        w.init(&o, &clsid)?;
        w.stamp(&clsid, cf)?;
        let cache = o.query(&IID_IOLECACHE)?;
        let mut etc = etc_of(cf, natural(cf));
        invoke!(cache.addr(), IOleCache2Vtbl.cache(addr_of(&mut etc), 0u32, 0u64))?;
        let m = Medium::of_bytes(&picture, cf, natural(cf))?;
        invoke!(cache.addr(), IOleCache2Vtbl.set_data(addr_of(&mut etc), m.at(), 0u32))?;
        w.finish(o, out)
    };
    code(clear(wide(out)).and_then(run))
}

// ------------------------------------------------------------ links

/// `HRESULT OleCreateLinkEx(LPMONIKER pmkLinkSrc, REFIID riid, DWORD
/// dwFlags, DWORD renderopt, ULONG cFormats, DWORD *rgAdvf, LPFORMATETC
/// rgFormatEtc, IAdviseSink *lpAdviseSink, DWORD *rgdwConnection,
/// LPOLECLIENTSITE pClientSite, LPSTORAGE pStg, LPVOID *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateLinkEx(
    source: Ptr,
    iid: Ptr,
    flags: u32,
    render: u32,
    n: u32,
    advf: Ptr,
    etc: Ptr,
    sink: Ptr,
    connections: Ptr,
    site: Ptr,
    storage: Ptr,
    out: Ptr,
) -> u32 {
    let want = || Wanted::many(iid, flags, render, (n, advf, etc), (sink, connections), (site, storage));
    code(clear(wide(out)).and_then(|out| {
        let source = Com::of(wide(source)).ok_or(hr::E_INVALIDARG)?;
        link_to(&source, NULL_CLASS, 0, &want()?, out)
    }))
}

/// `HRESULT OleCreateLink(LPMONIKER pmkLinkSrc, REFIID riid, DWORD
/// renderopt, LPFORMATETC lpFormatEtc, LPOLECLIENTSITE pClientSite,
/// LPSTORAGE pStg, LPVOID *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateLink(
    source: Ptr,
    iid: Ptr,
    render: u32,
    etc: Ptr,
    site: Ptr,
    storage: Ptr,
    out: Ptr,
) -> u32 {
    let want = || Wanted::one(iid, render, etc, site, storage);
    code(clear(wide(out)).and_then(|out| {
        let source = Com::of(wide(source)).ok_or(hr::E_INVALIDARG)?;
        link_to(&source, NULL_CLASS, 0, &want()?, out)
    }))
}

/// A link to the object `source` names. The caches are filled from `data`,
/// or by binding to the source, which then must succeed; without either the
/// source is left alone (inferred).
fn link_to(source: &Com, clsid: [u8; 16], data: u64, w: &Wanted, out: u64) -> Answer {
    let o = embed::instance(&CLSID_STDOLELINK, 0).ok_or(hr::E_UNEXPECTED)??;
    w.init(&o, &CLSID_STDOLELINK)?;
    w.stamp(&CLSID_STDOLELINK, 0)?;
    let link = o.query(&IID_IOLELINK)?;
    let mut clsid = clsid;
    if clsid == NULL_CLASS
        && let Some(path) = moniker::file_path(source.addr())
    {
        clsid = parse::class_of_file(&path).unwrap_or(NULL_CLASS);
    }
    let class = if clsid == NULL_CLASS { 0 } else { addr_of(&mut clsid) };
    invoke!(link.addr(), IOleLinkVtbl.set_source_moniker(source, class))?;
    w.set_up(&o)?;
    if data != 0 {
        w.fill(&o, data);
    } else if w.caches() {
        match invoke!(link.addr(), IOleLinkVtbl.update(0u64)) {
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
        object::check(crate::OleRun(narrow(o.addr())))?;
    }
    w.finish(o, out)
}

/// `HRESULT OleCreateLinkToFileEx(LPCOLESTR lpszFileName, REFIID riid, DWORD
/// dwFlags, DWORD renderopt, ULONG cFormats, DWORD *rgAdvf, LPFORMATETC
/// rgFormatEtc, IAdviseSink *lpAdviseSink, DWORD *rgdwConnection,
/// LPOLECLIENTSITE pClientSite, LPSTORAGE pStg, LPVOID *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateLinkToFileEx(
    name: Ptr,
    iid: Ptr,
    flags: u32,
    render: u32,
    n: u32,
    advf: Ptr,
    etc: Ptr,
    sink: Ptr,
    connections: Ptr,
    site: Ptr,
    storage: Ptr,
    out: Ptr,
) -> u32 {
    let want = || Wanted::many(iid, flags, render, (n, advf, etc), (sink, connections), (site, storage));
    code(clear(wide(out)).and_then(|out| link_to_file(wide(name), &want()?, out)))
}

/// `HRESULT OleCreateLinkToFile(LPCOLESTR lpszFileName, REFIID riid, DWORD
/// renderopt, LPFORMATETC lpFormatEtc, LPOLECLIENTSITE pClientSite,
/// LPSTORAGE pStg, LPVOID *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateLinkToFile(
    name: Ptr,
    iid: Ptr,
    render: u32,
    etc: Ptr,
    site: Ptr,
    storage: Ptr,
    out: Ptr,
) -> u32 {
    let want = || Wanted::one(iid, render, etc, site, storage);
    code(clear(wide(out)).and_then(|out| link_to_file(wide(name), &want()?, out)))
}

fn link_to_file(name: u64, w: &Wanted, out: u64) -> Answer {
    link_to(&moniker::file(&file_name(name)?)?, NULL_CLASS, 0, w, out)
}

/// `HRESULT OleCreateLinkFromDataEx(LPDATAOBJECT pSrcDataObj, REFIID riid,
/// DWORD dwFlags, DWORD renderopt, ULONG cFormats, DWORD *rgAdvf,
/// LPFORMATETC rgFormatEtc, IAdviseSink *lpAdviseSink, DWORD
/// *rgdwConnection, LPOLECLIENTSITE pClientSite, LPSTORAGE pStg, LPVOID
/// *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateLinkFromDataEx(
    data: Ptr,
    iid: Ptr,
    flags: u32,
    render: u32,
    n: u32,
    advf: Ptr,
    etc: Ptr,
    sink: Ptr,
    connections: Ptr,
    site: Ptr,
    storage: Ptr,
    out: Ptr,
) -> u32 {
    let want = || Wanted::many(iid, flags, render, (n, advf, etc), (sink, connections), (site, storage));
    code(clear(wide(out)).and_then(|out| link_from_data(wide(data), &want()?, out)))
}

/// `HRESULT OleCreateLinkFromData(LPDATAOBJECT pSrcDataObj, REFIID riid,
/// DWORD renderopt, LPFORMATETC pFormatEtc, LPOLECLIENTSITE pClientSite,
/// LPSTORAGE pStg, LPVOID *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateLinkFromData(
    data: Ptr,
    iid: Ptr,
    render: u32,
    etc: Ptr,
    site: Ptr,
    storage: Ptr,
    out: Ptr,
) -> u32 {
    let want = || Wanted::one(iid, render, etc, site, storage);
    code(clear(wide(out)).and_then(|out| link_from_data(wide(data), &want()?, out)))
}

fn link_from_data(data: u64, w: &Wanted, out: u64) -> Answer {
    let data = Com::of(data).ok_or(hr::E_INVALIDARG)?;
    let cf = format("Link Source")?;
    if has(&data, cf, ISTREAM) {
        let m = Medium::get(&data, &etc_of(cf, ISTREAM))?;
        let (source, clsid) = link_source(m.handle()).map_err(|_| hr::OLE_E_CANT_GETMONIKER)?;
        return link_to(&source, clsid, data.addr(), w, out);
    }
    match file_in(&data)? {
        Some(name) => link_to_file(name.as_ptr() as u64, w, out),
        None => Err(hr::DV_E_FORMATETC),
    }
}

/// What a `Link Source` stream has: the moniker as `OleSaveToStream` writes
/// it, then the class of what it names (inferred).
fn link_source(stream: u64) -> Result<(Com, [u8; 16]), u32> {
    invoke!(stream, IStreamVtbl.seek(ptr::Arg64(0), 0u32, 0u64))?;
    let m = moniker::component(stream, 0)?;
    Ok((m, stamps::class_in_stream(stream).unwrap_or(NULL_CLASS)))
}

// ------------------------------------------------------------ loading and saving

/// `HRESULT OleLoad(LPSTORAGE pStg, REFIID riid, LPOLECLIENTSITE
/// pClientSite, LPVOID *ppvObj)`
#[unsafe(no_mangle)]
pub extern "system" fn OleLoad(storage: Ptr, iid: Ptr, site: Ptr, out: Ptr) -> u32 {
    code(clear(wide(out)).and_then(|out| {
        let w = Wanted::one(iid, 0, 0, site, storage)?;
        // Most classes are not to be converted.
        let _converted = convert(w.storage);
        w.finish(w.load()?, out)
    }))
}

/// `HRESULT OleSave(LPPERSISTSTORAGE pPS, LPSTORAGE pStg, BOOL
/// fSameAsLoad)`
#[unsafe(no_mangle)]
pub extern "system" fn OleSave(object: Ptr, storage: Ptr, same: u32) -> u32 {
    let (object, storage) = (wide(object), wide(storage));
    let run = || {
        if object == 0 || storage == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let mut clsid = NULL_CLASS;
        invoke!(object, IPersistStorageVtbl.get_class_id(addr_of(&mut clsid)))?;
        invoke!(storage, IStorageVtbl.set_class(addr_of(&mut clsid)))?;
        invoke!(object, IPersistStorageVtbl.save(storage, same))?;
        invoke!(storage, IStorageVtbl.commit(0u32))?;
        OK
    };
    code(run())
}

/// Make the storage's object one of the class the registry has for it.
fn convert(storage: u64) -> Result<[u8; 16], u32> {
    let old = class_of_storage(storage)?;
    let mut new = classes::converts_to(&old)?;
    if new == old {
        return Ok(new);
    }
    let (mut cf, mut name) = (0u16, 0);
    // The format of its data stays what it was.
    stamps::ReadFmtUserTypeStg(narrow(storage), narrow(addr_of(&mut cf)), narrow(addr_of(&mut name)));
    drop(CoTaskBlock::from_raw(wide(name)));
    invoke!(storage, IStorageVtbl.set_class(addr_of(&mut new)))?;
    const FULL: u32 = 1;
    let name = classes::user_type(&new, FULL).unwrap_or(Vector::new_in(base::HEAP));
    stamps::write_user_type(storage, u32::from(cf), &name)?;
    object::check(stamps::SetConvertStg(narrow(storage), 1))?;
    Ok(new)
}

/// `HRESULT OleDoAutoConvert(LPSTORAGE pStg, LPCLSID pClsidNew)`. A class
/// that is not to be converted has `OleGetAutoConvert`'s error.
#[unsafe(no_mangle)]
pub extern "system" fn OleDoAutoConvert(storage: Ptr, new: Ptr) -> u32 {
    let (storage, new) = (wide(storage), wide(new));
    let run = || {
        if storage == 0 || new == 0 {
            return Err(hr::E_INVALIDARG);
        }
        write_guid(new, &NULL_CLASS);
        write_guid(new, &class_of_storage(storage)?);
        write_guid(new, &convert(storage)?);
        OK
    };
    code(run())
}

// ------------------------------------------------------------ what a container does

fn runnable(unk: u64) -> Result<Option<Com>, u32> {
    if unk == 0 {
        return Err(hr::E_INVALIDARG);
    }
    Ok(object::query(unk, &IID_IRUNNABLEOBJECT).ok())
}

/// `BOOL OleIsRunning(LPOLEOBJECT pObject)`. An object without
/// `IRunnableObject` is one of this process, which always runs (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn OleIsRunning(object: Ptr) -> u32 {
    match runnable(wide(object)) {
        Err(_) => 0,
        Ok(None) => 1,
        // A BOOL.
        Ok(Some(r)) => code(invoke!(r.addr(), IRunnableObjectVtbl.is_running())),
    }
}

/// `HRESULT OleLockRunning(LPUNKNOWN pUnknown, BOOL fLock, BOOL
/// fLastUnlockCloses)`. Without `IRunnableObject` it is
/// `CoLockObjectExternal`, which most of its implementations call
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn OleLockRunning(object: Ptr, lock: u32, last_closes: u32) -> u32 {
    match runnable(wide(object)) {
        Err(e) => e,
        Ok(None) => k::CoLockObjectExternal(wide(object), lock, last_closes),
        Ok(Some(r)) => code(invoke!(r.addr(), IRunnableObjectVtbl.lock_running(lock, last_closes))),
    }
}

/// `HRESULT OleSetContainedObject(LPUNKNOWN pUnknown, BOOL fContained)`.
/// There is nothing to tell an object without `IRunnableObject`.
#[unsafe(no_mangle)]
pub extern "system" fn OleSetContainedObject(object: Ptr, contained: u32) -> u32 {
    match runnable(wide(object)) {
        Err(e) => e,
        Ok(None) => hr::S_OK,
        Ok(Some(r)) => code(invoke!(r.addr(), IRunnableObjectVtbl.set_contained_object(contained))),
    }
}

/// `HRESULT OleNoteObjectVisible(LPUNKNOWN pUnknown, BOOL fVisible)`. A
/// handler that does not run is `E_UNEXPECTED` (D1403); that other objects
/// that say so are too is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn OleNoteObjectVisible(object: Ptr, visible: u32) -> u32 {
    match runnable(wide(object)) {
        Err(e) => e,
        Ok(Some(_)) if OleIsRunning(object) == 0 => hr::E_UNEXPECTED,
        Ok(_) => k::CoLockObjectExternal(wide(object), visible, 1),
    }
}

/// `HRESULT OleDraw(LPUNKNOWN pUnknown, DWORD dwAspect, HDC hdcDraw,
/// LPCRECT lprcBounds)`
#[unsafe(no_mangle)]
pub extern "system" fn OleDraw(object: Ptr, aspect: u32, dc: Ptr, bounds: Ptr) -> u32 {
    let run = || {
        if object == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let v = object::query(wide(object), &IID_IVIEWOBJECT).map_err(|_| hr::DV_E_NOIVIEWOBJECT)?;
        let (none, dc) = (0u64, wide(dc));
        invoke!(v.addr(), IViewObject2Vtbl.draw(aspect, -1i32, none, none, none, dc, wide(bounds), none, none, none))
    };
    code(run())
}
