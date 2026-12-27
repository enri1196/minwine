//! From names and files to monikers and objects (D1319): a file's class,
//! display names, and objects made from files, storages and streams.

use com::guid::{IID_ICLASSFACTORY, IID_IPARSEDISPLAYNAME, IID_IPERSISTSTORAGE, IID_IPERSISTSTREAM, IID_IUNKNOWN};
use com::hr;
use guest_common::object::{self, Answer, Class, Com, OK, read_guid, received, write_guid};
use guest_common::{interface, invoke};
use nt_types::Ptr;
use nt_types::abi::{
    IBindCtxVtbl, IClassFactoryVtbl, IMonikerVtbl, IParseDisplayNameVtbl, IPersistStorageVtbl, IPersistStreamVtbl,
    IRunningObjectTableVtbl, MultiQi,
};
use ole_core::Bytes;
use ole_core::moniker::{self as wire, Pattern};
use ole_core::path::{is_absolute, same_text};

use crate::imports::{self as k, ProcessHeap};
use crate::old::base::{self, HEAP, give, text, with_nul, zeroed};
use crate::old::stamps::{class_in_stream, class_of_storage};
use crate::old::storage::{is_storage, open_storage};
use crate::ptr::{self, addr_of};
use crate::reg::{Key, ascii};
use crate::source::{Disk, GENERIC_READ, How, OPEN_EXISTING, Others};
use crate::{bind, embed, moniker};

const NULL_CLASS: [u8; 16] = [0; 16];

fn clear(out: u64) -> Result<(), u32> {
    if out == 0 {
        return Err(hr::E_INVALIDARG);
    }
    ptr::write_ptr(out, 0);
    Ok(())
}

/// `CoCreateInstance`.
pub fn create(clsid: &[u8; 16], context: u32, iid: &[u8; 16]) -> Result<Com, u32> {
    let (mut c, mut i) = (*clsid, *iid);
    received(|p| object::check(k::CoCreateInstance(addr_of(&mut c), 0, context, addr_of(&mut i), p)))
}

/// `CoGetClassObject`.
pub fn class_object(clsid: &[u8; 16], context: u32, iid: &[u8; 16]) -> Result<Com, u32> {
    let (mut c, mut i) = (*clsid, *iid);
    received(|p| object::check(k::CoGetClassObject(addr_of(&mut c), context, 0, addr_of(&mut i), p)))
}

// ------------------------------------------------------------ a file's class

/// The class of a text: a CLSID in braces or a ProgID.
pub fn class_of_text(s: &[u16]) -> Option<[u8; 16]> {
    let (s, mut c) = (with_nul(s).ok()?, NULL_CLASS);
    (s.len() > 1 && k::CLSIDFromString(s.as_ptr() as u64, addr_of(&mut c)) == hr::S_OK).then_some(c)
}

/// The class whose byte patterns under `FileType` the file matches. Only the
/// machine's are looked at: Windows does not find one of the user's (D1403,
/// native run r1; that it reads the machine's key is inferred).
fn class_by_pattern(f: &mut Disk) -> Result<Option<[u8; 16]>, u32> {
    let Some(types) = Key::machine_classes(&ascii("FileType")?) else { return Ok(None) };
    let size = f.size()?;
    let mut classes = 0;
    while let Some(name) = types.subkey(classes) {
        classes += 1;
        let (Some(clsid), Some(key)) = (class_of_text(&name), types.open(&name)) else { continue };
        let mut entries = 0;
        let mut all = true;
        while all && let Some(entry) = key.subkey(entries) {
            entries += 1;
            let value = key.open(&entry).and_then(|k| k.text(&[]));
            let Some(p) = value.map(|v| Pattern::parse(&HEAP, &v)).transpose()?.flatten() else {
                all = false;
                continue;
            };
            all = match p.place(size) {
                Some(at) => {
                    let mut b = zeroed(p.value.len())?;
                    f.read_at(at, &mut b)? == b.len() && p.matches(&b)
                }
                None => false,
            };
        }
        if all && entries > 0 {
            return Ok(Some(clsid));
        }
    }
    Ok(None)
}

/// `GetClassFile`.
pub fn class_of_file(path: &[u16]) -> Result<[u8; 16], u32> {
    let how = How {
        others: Others::Any,
        access: GENERIC_READ,
        share: 7,
        disposition: OPEN_EXISTING,
        delete: false,
        unbuffered: false,
    };
    let mut f = Disk::open(path, how).map_err(|_| hr::MK_E_CANTOPENFILE)?;
    if is_storage(&mut f)? == hr::S_OK {
        // Read while others may write it: the class is in the directory.
        const MODE: u32 =
            ole_core::doc::STGM_READ | ole_core::doc::STGM_SHARE_DENY_NONE | ole_core::doc::STGM_TRANSACTED;
        let c = class_of_storage(open_storage(path, MODE)?.addr())?;
        if c != NULL_CLASS {
            return Ok(c);
        }
    }
    if let Some(c) = class_by_pattern(&mut f)? {
        return Ok(c);
    }
    let name = path.rsplit(|&c| c == 0x5C || c == 0x2F).next().unwrap_or(path);
    let dot = name.iter().rposition(|&c| c == 0x2E).ok_or(hr::MK_E_INVALIDEXTENSION)?;
    let progid = Key::classes(&name[dot..]).and_then(|k| k.text(&[]));
    progid.and_then(|p| class_of_text(&p)).ok_or(hr::MK_E_INVALIDEXTENSION)
}

/// `HRESULT GetClassFile(LPCOLESTR szFilename, CLSID *pclsid)`
#[unsafe(no_mangle)]
pub extern "system" fn GetClassFile(name: Ptr, clsid: Ptr) -> u32 {
    let (name, clsid) = (nt_types::wide(name), nt_types::wide(clsid));
    if name == 0 || clsid == 0 {
        return hr::E_INVALIDARG;
    }
    write_guid(clsid, &NULL_CLASS);
    match text(name).and_then(|n| class_of_file(&n)) {
        Ok(c) => {
            write_guid(clsid, &c);
            hr::S_OK
        }
        Err(e) => e,
    }
}

// ------------------------------------------------------------ display names

/// Whether a path in a display name may end before `s[n]`: at the end, or
/// before what separates it from an item or goes on below it. Before a space
/// or a `?` it does not end (native run r1).
fn may_end(s: &[u16], n: usize) -> bool {
    s.get(n).is_none_or(|&c| b"!\\/".iter().any(|&b| u16::from(b) == c))
}

/// The longest beginning of `s` that is the path of a running file moniker.
fn running_prefix(pbc: u64, s: &[u16]) -> Result<usize, u32> {
    let rot = bind::table_of(pbc)?;
    let list = received(|p| invoke!(rot.addr(), IRunningObjectTableVtbl.enum_running(p)))?;
    let mut best = 0;
    while let Some(m) = bind::next_moniker(&list)? {
        if let Some(p) = moniker::file_path(m.addr())
            && p.len() > best
            && s.get(..p.len()).is_some_and(|b| same_text(b, &p))
            && may_end(s, p.len())
        {
            best = p.len();
        }
    }
    Ok(best)
}

/// The longest beginning of `s` that names an existing file; a directory only
/// counts as the whole name.
fn file_prefix(s: &[u16]) -> Result<Option<usize>, u32> {
    const INVALID: u32 = u32::MAX;
    const DIRECTORY: u32 = 0x10;
    let bad = |c: u16| c < 0x20 || b"<>\"|*?".iter().any(|&b| u16::from(b) == c);
    let most = s.iter().position(|&c| bad(c)).unwrap_or(s.len());
    for n in (1..=most).rev().filter(|&n| may_end(s, n)) {
        let a = k::GetFileAttributesW(with_nul(&s[..n])?.as_ptr() as u64);
        if a != INVALID && (n == s.len() || a & DIRECTORY == 0) {
            return Ok(Some(n));
        }
    }
    Ok(None)
}

/// A moniker the class `clsid` makes of the display name.
fn by_class(pbc: u64, clsid: &[u8; 16], s: &[u16]) -> Result<(Com, usize), u32> {
    let context = bind::options(pbc)?.class_context;
    let p = match class_object(clsid, context, &IID_IPARSEDISPLAYNAME) {
        Err(hr::E_NOINTERFACE) => create(clsid, context, &IID_IPARSEDISPLAYNAME),
        r => r,
    }?;
    let (s, mut n) = (with_nul(s)?, 0u32);
    let name = s.as_ptr() as u64;
    let m = received(|o| invoke!(p.addr(), IParseDisplayNameVtbl.parse_display_name(pbc, name, addr_of(&mut n), o)))?;
    Ok((m, n as usize))
}

/// The moniker the name begins with, and how much of the name it is.
fn first(pbc: u64, s: &[u16]) -> Result<(Com, usize), u32> {
    if let Some((clsid, params, n)) = wire::parse_class_name(s) {
        return Ok((moniker::class(clsid, params)?, n));
    }
    if let Some((b, n)) = wire::parse_objref_name(&HEAP, s)? {
        return Ok((moniker::objref(b)?, n));
    }
    let n = running_prefix(pbc, s)?;
    if n > 0 {
        return Ok((moniker::file(&s[..n])?, n));
    }
    let in_progid =
        |c: u16| char::from_u32(c.into()).is_some_and(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_');
    if let [0x40, rest @ ..] = s {
        let n = rest.iter().position(|&c| !in_progid(c)).unwrap_or(rest.len());
        let clsid = class_of_text(&rest[..n]).ok_or(hr::CO_E_CLASSSTRING)?;
        return by_class(pbc, &clsid, s);
    }
    if let Some(n) = file_prefix(s)? {
        // The working directory may change before it is bound.
        return Ok((moniker::file(&crate::source::full_path(&s[..n])?)?, n));
    }
    // `ProgID:rest`, as Learn documents it for WMI's `winmgmts:`; one letter
    // is a drive.
    let n = s.iter().position(|&c| !in_progid(c)).unwrap_or(s.len());
    if n > 1
        && s.get(n) == Some(&0x3A)
        && let Some(clsid) = class_of_text(&s[..n])
    {
        return by_class(pbc, &clsid, s);
    }
    // A full path and one from the working folder on, `.\`, are files that
    // cannot be opened; a bare name and `folder\name` are no names at all
    // (native run r2; that `..\` is as `.\` is inferred).
    let from_here = matches!(s, [0x2E, 0x5C | 0x2F, ..] | [0x2E, 0x2E, 0x5C | 0x2F, ..]);
    Err(if from_here || is_absolute(s) { hr::MK_E_CANTOPENFILE } else { hr::MK_E_SYNTAX })
}

/// Parse all of `s`. What was parsed before an error is in `so_far`.
fn parse(pbc: u64, s: &[u16], so_far: &mut Option<Com>, eaten: &mut usize) -> Result<(), u32> {
    let (m, n) = first(pbc, s)?;
    *so_far = Some(m);
    *eaten = n.min(s.len());
    while *eaten < s.len() {
        let m = so_far.as_ref().ok_or(hr::MK_E_SYNTAX)?;
        let (rest, mut n) = (with_nul(&s[*eaten..])?, 0u32);
        let name = rest.as_ptr() as u64;
        let next =
            received(|p| invoke!(m.addr(), IMonikerVtbl.parse_display_name(pbc, 0u64, name, addr_of(&mut n), p)))?;
        if n == 0 {
            return Err(hr::MK_E_SYNTAX);
        }
        let mut all: Ptr = 0;
        invoke!(m.addr(), IMonikerVtbl.compose_with(&next, 0u32, addr_of(&mut all)))?;
        *so_far = Com::from_raw(nt_types::wide(all));
        *eaten = (*eaten).saturating_add(n as usize).min(s.len());
    }
    Ok(())
}

/// `HRESULT MkParseDisplayName(LPBC pbc, LPCOLESTR szUserName, ULONG
/// *pchEaten, LPMONIKER *ppmk)`
#[unsafe(no_mangle)]
pub extern "system" fn MkParseDisplayName(pbc: Ptr, name: Ptr, eaten: Ptr, out: Ptr) -> u32 {
    let (pbc, name) = (nt_types::wide(pbc), nt_types::wide(name));
    let (eaten, out) = (nt_types::wide(eaten), nt_types::wide(out));
    let run = || {
        clear(out)?;
        if eaten == 0 || pbc == 0 || name == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let s = text(name)?;
        if s.is_empty() {
            return Err(hr::E_INVALIDARG);
        }
        ptr::write_u32(eaten, 0);
        let (mut m, mut n) = (None, 0);
        let r = parse(pbc, &s, &mut m, &mut n);
        ptr::write_u32(eaten, n as u32);
        if let Some(m) = m {
            m.give(out);
        }
        r.map(|()| 0)
    };
    object::code(run())
}

/// `HRESULT BindMoniker(LPMONIKER pmk, DWORD grfOpt, REFIID iidResult,
/// LPVOID *ppvResult)`
#[unsafe(no_mangle)]
pub extern "system" fn BindMoniker(moniker: Ptr, options: u32, iid: Ptr, out: Ptr) -> u32 {
    let (moniker, iid, out) = (nt_types::wide(moniker), nt_types::wide(iid), nt_types::wide(out));
    let run = || {
        clear(out)?;
        if moniker == 0 || iid == 0 || options != 0 {
            return Err(hr::E_INVALIDARG);
        }
        let pbc = bind::new_context()?;
        invoke!(moniker, IMonikerVtbl.bind_to_object(&pbc, 0u64, iid, out))
    };
    object::code(run())
}

/// `HRESULT CoGetObject(LPCWSTR pszName, BIND_OPTS *pBindOptions, REFIID
/// riid, void **ppv)`
#[unsafe(no_mangle)]
pub extern "system" fn CoGetObject(name: Ptr, options: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let (name, options, iid) = (nt_types::wide(name), nt_types::wide(options), nt_types::wide(iid));
    let out = nt_types::wide(out);
    let run = || {
        clear(out)?;
        if name == 0 || iid == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let pbc = bind::new_context()?;
        if options != 0 {
            invoke!(pbc.addr(), IBindCtxVtbl.set_bind_options(options))?;
        }
        let (mut m, mut n) = (None, 0);
        parse(pbc.addr(), &text(name)?, &mut m, &mut n)?;
        let m = m.ok_or(hr::MK_E_SYNTAX)?;
        invoke!(m.addr(), IMonikerVtbl.bind_to_object(&pbc, 0u64, iid, out))
    };
    object::code(run())
}

// ------------------------------------------------------------ objects from files and storages

/// Make an object of `clsid`, `load` it, and query it for the interfaces the
/// program's `MULTI_QI`s ask for.
fn instance(
    (server, clsid, outer, context): (u64, [u8; 16], u64, u32),
    (count, results): (u32, u64),
    load: impl FnOnce(&Com) -> Result<(), u32>,
) -> Answer {
    let (mut clsid, mut unk) = (clsid, IID_IUNKNOWN);
    let mut one = MultiQi { iid: nt_types::narrow(addr_of(&mut unk)), ..Default::default() };
    object::check(k::CoCreateInstanceEx(addr_of(&mut clsid), outer, context, server, 1, addr_of(&mut one)))?;
    let o = Com::from_raw(nt_types::wide(one.itf)).ok_or(hr::E_NOINTERFACE)?;
    load(&o)?;
    let all = base::array::<MultiQi>(results, count as usize);
    let mut found = 0;
    for i in 0..count as usize {
        let mut q = all.get(i);
        let r = if q.iid == 0 { Err(hr::E_INVALIDARG) } else { o.query(&read_guid(nt_types::wide(q.iid))) };
        (q.itf, q.hr) = match r {
            Ok(c) => {
                found += 1;
                (nt_types::narrow(c.into_raw()), hr::S_OK)
            }
            Err(e) => (0, e),
        };
        all.set(i, q);
    }
    match found {
        0 => Err(hr::E_NOINTERFACE),
        n if n == count => OK,
        _ => Ok(hr::CO_S_NOTALLINTERFACES),
    }
}

/// The program's `MULTI_QI`s, with nothing in them yet. `E_INVALIDARG` when
/// one has a pointer already (Learn: it must be NULL; native run r1).
fn blank_results(count: u32, results: u64) -> Result<(), u32> {
    if count == 0 || results == 0 {
        return Err(hr::E_INVALIDARG);
    }
    let all = base::array::<MultiQi>(results, count as usize);
    if (0..count as usize).any(|i| all.get(i).itf != 0) {
        return Err(hr::E_INVALIDARG);
    }
    for i in 0..count as usize {
        let q = all.get(i);
        all.set(i, MultiQi { itf: 0, hr: hr::E_NOINTERFACE, ..q });
    }
    Ok(())
}

/// `HRESULT CoGetInstanceFromFile(COSERVERINFO *pServerInfo, CLSID *pClsid,
/// IUnknown *punkOuter, DWORD dwClsCtx, DWORD grfMode, OLECHAR *pwszName,
/// DWORD dwCount, MULTI_QI *pResults)`
#[unsafe(no_mangle)]
pub extern "system" fn CoGetInstanceFromFile(
    server: Ptr,
    clsid: Ptr,
    outer: Ptr,
    context: u32,
    mode: u32,
    name: Ptr,
    count: u32,
    results: Ptr,
) -> u32 {
    let run = || {
        let results = nt_types::wide(results);
        blank_results(count, results)?;
        if name == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let name = text(nt_types::wide(name))?;
        let clsid = if clsid == 0 { class_of_file(&name)? } else { read_guid(nt_types::wide(clsid)) };
        let what = (nt_types::wide(server), clsid, nt_types::wide(outer), context);
        instance(what, (count, results), |o| moniker::load_file(o, &name, mode))
    };
    object::code(run())
}

/// `HRESULT CoGetInstanceFromIStorage(COSERVERINFO *pServerInfo, CLSID
/// *pClsid, IUnknown *punkOuter, DWORD dwClsCtx, IStorage *pstg, DWORD
/// dwCount, MULTI_QI *pResults)`: `IPersistStorage::Load`, where Learn's
/// text says `IPersistFile`, which takes no storage.
#[unsafe(no_mangle)]
pub extern "system" fn CoGetInstanceFromIStorage(
    server: Ptr,
    clsid: Ptr,
    outer: Ptr,
    context: u32,
    storage: Ptr,
    count: u32,
    results: Ptr,
) -> u32 {
    let run = || {
        let (results, storage) = (nt_types::wide(results), nt_types::wide(storage));
        blank_results(count, results)?;
        if storage == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let clsid = if clsid == 0 { class_of_storage(storage)? } else { read_guid(nt_types::wide(clsid)) };
        let what = (nt_types::wide(server), clsid, nt_types::wide(outer), context);
        instance(what, (count, results), |o| {
            let p = o.query(&IID_IPERSISTSTORAGE)?;
            invoke!(p.addr(), IPersistStorageVtbl.load(storage)).map(|_| ())
        })
    };
    object::code(run())
}

// ------------------------------------------------------------ objects in streams

/// `CLSCTX_INPROC | CLSCTX_LOCAL_SERVER`.
const IN_STREAM: u32 = 7;

/// A new object of `clsid`, loaded from the stream.
pub fn load_object(clsid: &[u8; 16], stream: u64) -> Result<Com, u32> {
    let o = create(clsid, IN_STREAM, &IID_IPERSISTSTREAM)?;
    invoke!(o.addr(), IPersistStreamVtbl.load(stream))?;
    Ok(o)
}

/// `HRESULT OleLoadFromStream(LPSTREAM pStm, REFIID iidInterface, LPVOID
/// *ppvObj)`: `S_OK` and NULL for `CLSID_NULL`.
#[unsafe(no_mangle)]
pub extern "system" fn OleLoadFromStream(stream: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let (stream, iid, out) = (nt_types::wide(stream), nt_types::wide(iid), nt_types::wide(out));
    let run = || {
        clear(out)?;
        if stream == 0 || iid == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let clsid = class_in_stream(stream)?;
        // No class of its own (native run r2).
        if clsid == NULL_CLASS {
            return Err(hr::REGDB_E_CLASSNOTREG);
        }
        let o = match moniker::load(&clsid, stream, 0) {
            Some(m) => m?,
            None => load_object(&clsid, stream)?,
        };
        give(o.query(&read_guid(iid)), out)
    };
    object::code(run())
}

/// `HRESULT OleSaveToStream(LPPERSISTSTREAM pPStm, LPSTREAM pStm)`
#[unsafe(no_mangle)]
pub extern "system" fn OleSaveToStream(object: Ptr, stream: Ptr) -> u32 {
    let (object, stream) = (nt_types::wide(object), nt_types::wide(stream));
    let run = || {
        if object == 0 || stream == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let mut clsid = NULL_CLASS;
        invoke!(object, IPersistStreamVtbl.get_class_id(addr_of(&mut clsid)))?;
        crate::old::storage::write_all(stream, &clsid)?;
        invoke!(object, IPersistStreamVtbl.save(stream, 1u32))
    };
    object::code(run())
}

// ------------------------------------------------------------ class objects

/// The class object of one of ole32's own classes.
#[derive(Debug)]
struct Factory([u8; 16]);

impl Class for Factory {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [FactoryVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        (*iid == IID_ICLASSFACTORY).then_some(0)
    }
}

interface! {
    FactoryVt: IClassFactoryVtbl for Factory[0] {
        fn create_instance(s, outer: P, iid: P, out: P) {
            clear(out)?;
            if iid == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let iid = read_guid(iid);
            // A moniker is never part of another object; who aggregates one
            // of the others needs its own IUnknown.
            if outer != 0 && (iid != IID_IUNKNOWN || embed::kind_of(&s.0).is_none()) {
                return Err(hr::CLASS_E_NOAGGREGATION);
            }
            let o = embed::instance(&s.0, outer).or_else(|| moniker::instance(&s.0));
            give(o.ok_or(hr::CLASS_E_CLASSNOTAVAILABLE)??.query(&iid), out)
        }
        fn lock_server(_s, _lock: u32) {
            // ole32 stays loaded.
            OK
        }
    }
}

/// `HRESULT Ole32DllGetClassObject(REFCLSID rclsid, REFIID riid, LPVOID
/// *ppv)`: what a server DLL's `DllGetClassObject` is, for the classes ole32
/// has itself; combase asks here for a class the registry does not have. Not
/// on Learn: inferred from the name.
#[unsafe(no_mangle)]
pub extern "system" fn Ole32DllGetClassObject(clsid: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let (clsid, iid, out) = (nt_types::wide(clsid), nt_types::wide(iid), nt_types::wide(out));
    let run = || {
        clear(out)?;
        if clsid == 0 || iid == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let c = read_guid(clsid);
        if !com::guid::OLE32_CLASSES.contains(&c) {
            return Err(hr::CLASS_E_CLASSNOTAVAILABLE);
        }
        give(object::create(Factory(c))?.into_interface(0).query(&read_guid(iid)), out)
    };
    object::code(run())
}
