//! From names and files to monikers and objects (D1319, D1483): a file's
//! class, display names, and objects made from files, storages and streams.

use com::hr;
use guest_common::com::{
    Com, Guid, IBindCtx, IClassFactory, IMoniker, IParseDisplayName, IPersistStorage, IPersistStream, IStorage,
    IStream, IUnknown, Identified, received,
};
use guest_common::object::{self, Answer, OK, Shared, check, code};
use guest_common::{class, field, implement};
use nt_types::abi::{BindOpts, MultiQi};
use ole_core::Bytes;
use ole_core::moniker::{self as wire, Pattern};
use ole_core::path::{is_absolute, same_text};

use crate::base::{HEAP, Vector, Wide, cleared, give, push, text, touch_text, wanted, wanted_as, zeroed};
use crate::imports::{self as k, ProcessHeap};
use crate::ptr::{GuestPtr, GuestSlice};
use crate::reg::{Key, ascii};
use crate::source::{Disk, GENERIC_READ, How, OPEN_EXISTING, Others};
use crate::stamps::{class_in_stream, class_of_storage};
use crate::storage::{is_storage, open_storage, write_all};
use crate::{bind, embed, moniker};

pub const NULL_CLASS: Guid = [0; 16];

/// A `COSERVERINFO`: another machine, which there is none of here.
pub enum ServerInfo {}

/// `CoCreateInstance`.
pub fn create<I: Identified>(clsid: &Guid, context: u32) -> Result<Com<I>, u32> {
    let mut clsid = *clsid;
    wanted(|iid, out| k::CoCreateInstance(GuestPtr::of(&mut clsid), GuestPtr::null(), context, iid, out))
}

/// `CoGetClassObject`.
pub fn class_object<I: Identified>(clsid: &Guid, context: u32) -> Result<Com<I>, u32> {
    let mut clsid = *clsid;
    wanted(|iid, out| k::CoGetClassObject(GuestPtr::of(&mut clsid), context, GuestPtr::null(), iid, out))
}

/// As [`class_object`], for an IID that the program gave.
pub fn class_object_as(clsid: &Guid, context: u32, iid: &Guid) -> Result<Com<IUnknown>, u32> {
    let mut clsid = *clsid;
    wanted_as(iid, |iid, out| k::CoGetClassObject(GuestPtr::of(&mut clsid), context, GuestPtr::null(), iid, out))
}

// ------------------------------------------------------------ a file's class

/// The class of a text: a CLSID in braces or a ProgID.
pub fn class_of_text(s: &[u16]) -> Option<Guid> {
    let (text, mut c) = (Wide::of(s).ok()?, NULL_CLASS);
    (!s.is_empty() && k::CLSIDFromString(text.ptr(), GuestPtr::of(&mut c)) == hr::S_OK).then_some(c)
}

/// The class whose byte patterns under `FileType` the file matches. Only the
/// machine's are looked at: Windows does not find one of the user's (D1403,
/// native run r1; that it reads the machine's key is inferred).
fn class_by_pattern(f: &mut Disk) -> Result<Option<Guid>, u32> {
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
pub fn class_of_file(path: &[u16]) -> Result<Guid, u32> {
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
        let c = class_of_storage(open_storage(path, MODE)?.ptr())?;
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
pub extern "system" fn GetClassFile(name: GuestPtr<u16>, clsid: GuestPtr<Guid>) -> u32 {
    if name.is_null() || clsid.is_null() {
        return hr::E_INVALIDARG;
    }
    clsid.write(NULL_CLASS);
    match text(name).and_then(|n| class_of_file(&n)) {
        Ok(c) => {
            clsid.write(c);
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
fn running_prefix(context: GuestPtr<IBindCtx>, s: &[u16]) -> Result<usize, u32> {
    let table = bind::table_of(context)?;
    let list = received(|out| table.ptr().enum_running(out))?;
    let mut best = 0;
    while let Some(m) = bind::next_moniker(&list)? {
        if let Some(p) = moniker::file_path(m.ptr())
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
        let a = k::GetFileAttributesW(Wide::of(&s[..n])?.ptr());
        if a != INVALID && (n == s.len() || a & DIRECTORY == 0) {
            return Ok(Some(n));
        }
    }
    Ok(None)
}

/// A moniker, and how many units of the display name it is.
struct Named {
    moniker: Com<IMoniker>,
    units: usize,
}

/// `ParseDisplayName` for the rest `s` of a name, by the method that `f` calls.
fn parsed(
    s: &[u16],
    f: impl FnOnce(GuestPtr<u16>, GuestPtr<u32>, GuestPtr<GuestPtr<IMoniker>>) -> u32,
) -> Result<Named, u32> {
    let (s, mut eaten) = (Wide::of(s)?, 0u32);
    let moniker = received(|out| f(s.ptr(), GuestPtr::of(&mut eaten), out))?;
    Ok(Named { moniker, units: eaten as usize })
}

/// A moniker the class `clsid` makes of the display name.
fn by_class(context: GuestPtr<IBindCtx>, clsid: &Guid, s: &[u16]) -> Result<Named, u32> {
    let how = bind::options(context)?.class_context;
    let parser: Com<IParseDisplayName> = match class_object(clsid, how) {
        Err(hr::E_NOINTERFACE) => create(clsid, how),
        r => r,
    }?;
    parsed(s, |name, eaten, out| parser.ptr().parse_display_name(context, name, eaten, out))
}

/// The moniker the name begins with, and how much of the name it is.
fn first(context: GuestPtr<IBindCtx>, s: &[u16]) -> Result<Named, u32> {
    let named = |moniker: Result<_, u32>, units| Ok(Named { moniker: moniker?, units });
    if let Some((clsid, params, n)) = wire::parse_class_name(s) {
        return named(moniker::class(clsid, params), n);
    }
    if let Some((b, n)) = wire::parse_objref_name(&HEAP, s)? {
        return named(moniker::objref(b), n);
    }
    let n = running_prefix(context, s)?;
    if n > 0 {
        return named(moniker::file(&s[..n]), n);
    }
    let in_progid =
        |c: u16| char::from_u32(c.into()).is_some_and(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_');
    if let [0x40, rest @ ..] = s {
        let n = rest.iter().position(|&c| !in_progid(c)).unwrap_or(rest.len());
        let clsid = class_of_text(&rest[..n]).ok_or(hr::CO_E_CLASSSTRING)?;
        return by_class(context, &clsid, s);
    }
    if let Some(n) = file_prefix(s)? {
        // The working directory may change before it is bound.
        return named(moniker::file(&crate::source::full_path(&s[..n])?), n);
    }
    // `ProgID:rest`, as Learn documents it for WMI's `winmgmts:`; one letter
    // is a drive.
    let n = s.iter().position(|&c| !in_progid(c)).unwrap_or(s.len());
    if n > 1
        && s.get(n) == Some(&0x3A)
        && let Some(clsid) = class_of_text(&s[..n])
    {
        return by_class(context, &clsid, s);
    }
    // A full path and one from the working folder on, `.\`, are files that
    // cannot be opened; a bare name and `folder\name` are no names at all
    // (native run r2; that `..\` is as `.\` is inferred).
    let from_here = matches!(s, [0x2E, 0x5C | 0x2F, ..] | [0x2E, 0x2E, 0x5C | 0x2F, ..]);
    Err(if from_here || is_absolute(s) { hr::MK_E_CANTOPENFILE } else { hr::MK_E_SYNTAX })
}

/// How far a display name is parsed: what an error leaves is given to the
/// program too.
#[derive(Default)]
struct Parsing {
    so_far: Option<Com<IMoniker>>,
    eaten: usize,
}

impl Parsing {
    /// Parse all of `s`.
    fn run(&mut self, context: GuestPtr<IBindCtx>, s: &[u16]) -> Result<(), u32> {
        let Named { moniker, units } = first(context, s)?;
        self.so_far = Some(moniker);
        self.eaten = units.min(s.len());
        while self.eaten < s.len() {
            let left = self.so_far.as_ref().ok_or(hr::MK_E_SYNTAX)?;
            let next = parsed(&s[self.eaten..], |name, eaten, out| {
                left.ptr().parse_display_name(context, GuestPtr::null(), name, eaten, out)
            })?;
            if next.units == 0 {
                return Err(hr::MK_E_SYNTAX);
            }
            let mut all = GuestPtr::null();
            check(left.ptr().compose_with(next.moniker.ptr(), 0, GuestPtr::of(&mut all)))?;
            self.so_far = Com::from_raw(all);
            self.eaten = self.eaten.saturating_add(next.units).min(s.len());
        }
        Ok(())
    }
}

/// `HRESULT MkParseDisplayName(LPBC pbc, LPCOLESTR szUserName, ULONG
/// *pchEaten, LPMONIKER *ppmk)`
#[unsafe(no_mangle)]
pub extern "system" fn MkParseDisplayName(
    context: GuestPtr<IBindCtx>,
    name: GuestPtr<u16>,
    eaten: GuestPtr<u32>,
    out: GuestPtr<GuestPtr<IMoniker>>,
) -> u32 {
    let run = || {
        cleared(out)?;
        if eaten.is_null() || context.is_null() || name.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let s = text(name)?;
        if s.is_empty() {
            return Err(hr::E_INVALIDARG);
        }
        eaten.write(0);
        let mut parsing = Parsing::default();
        let r = parsing.run(context, &s);
        eaten.write(parsing.eaten as u32);
        if let Some(m) = parsing.so_far {
            m.give(out);
        }
        r?;
        OK
    };
    code(run())
}

/// `HRESULT BindMoniker(LPMONIKER pmk, DWORD grfOpt, REFIID iidResult,
/// LPVOID *ppvResult)`
#[unsafe(no_mangle)]
pub extern "system" fn BindMoniker(
    moniker: GuestPtr<IMoniker>,
    options: u32,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let run = || {
        cleared(out)?;
        if moniker.is_null() || iid.is_null() || options != 0 {
            return Err(hr::E_INVALIDARG);
        }
        let context = bind::new_context()?;
        check(moniker.bind_to_object(context.ptr(), GuestPtr::null(), iid, out))
    };
    code(run())
}

/// `HRESULT CoGetObject(LPCWSTR pszName, BIND_OPTS *pBindOptions, REFIID
/// riid, void **ppv)`
#[unsafe(no_mangle)]
pub extern "system" fn CoGetObject(
    name: GuestPtr<u16>,
    options: GuestPtr<BindOpts>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let run = || {
        cleared(out)?;
        if name.is_null() || iid.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        touch_text(name);
        let context = bind::new_context()?;
        if !options.is_null() {
            check(context.ptr().set_bind_options(options))?;
        }
        let mut parsing = Parsing::default();
        parsing.run(context.ptr(), &text(name)?)?;
        let moniker = parsing.so_far.ok_or(hr::MK_E_SYNTAX)?;
        check(moniker.ptr().bind_to_object(context.ptr(), GuestPtr::null(), iid, out))
    };
    code(run())
}

// ------------------------------------------------------------ objects from files and storages

/// The program's `MULTI_QI`s, each of which is read once, before anything is
/// made for them.
struct Wishes {
    results: GuestSlice<MultiQi>,
    /// The interfaces; `None` for a NULL.
    iids: Vector<Option<Guid>>,
}

impl Wishes {
    /// They get nothing yet. `E_INVALIDARG` when one has a pointer already
    /// (Learn: it must be NULL; native run r1).
    fn of(count: u32, results: GuestPtr<MultiQi>) -> Result<Wishes, u32> {
        if count == 0 || results.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let results = GuestSlice::new(results, count as usize);
        let mut iids = Vector::new_in(HEAP);
        for wish in results.iter() {
            if wish.itf != 0 {
                return Err(hr::E_INVALIDARG);
            }
            let iid = GuestPtr::<Guid>::new(nt_types::wide(wish.iid));
            push(&mut iids, (!iid.is_null()).then(|| iid.read()))?;
        }
        let wishes = Wishes { results, iids };
        (0..wishes.iids.len()).for_each(|i| wishes.answer(i, GuestPtr::null(), hr::E_NOINTERFACE));
        Ok(wishes)
    }

    fn answer(&self, i: usize, object: GuestPtr<IUnknown>, hr: u32) {
        let result = self.results.ptr().add(i);
        field!(result, MultiQi.itf).write(object.arg());
        field!(result, MultiQi.hr).write(hr);
    }

    /// Ask `object` for them all.
    fn ask(&self, object: &Com<IUnknown>) -> Answer {
        let mut found = 0;
        for (i, iid) in self.iids.iter().enumerate() {
            match iid.as_ref().ok_or(hr::E_INVALIDARG).and_then(|iid| object.ptr().query_as(iid)) {
                Ok(c) => {
                    found += 1;
                    self.answer(i, c.into_raw(), hr::S_OK);
                }
                Err(e) => self.answer(i, GuestPtr::null(), e),
            }
        }
        match found {
            0 => Err(hr::E_NOINTERFACE),
            n if n == self.iids.len() => OK,
            _ => Ok(hr::CO_S_NOTALLINTERFACES),
        }
    }
}

/// A new object as `CoCreateInstanceEx` makes it.
fn instance(
    server: GuestPtr<ServerInfo>,
    mut clsid: Guid,
    outer: GuestPtr<IUnknown>,
    context: u32,
) -> Result<Com<IUnknown>, u32> {
    let mut iid = IUnknown::IID;
    let mut one = MultiQi { iid: GuestPtr::of(&mut iid).arg(), ..Default::default() };
    let (clsid, result) = (GuestPtr::of(&mut clsid), GuestPtr::of(&mut one));
    check(k::CoCreateInstanceEx(clsid, outer, context, server, 1, result))?;
    Com::from_raw(GuestPtr::new(nt_types::wide(one.itf))).ok_or(hr::E_NOINTERFACE)
}

/// `HRESULT CoGetInstanceFromFile(COSERVERINFO *pServerInfo, CLSID *pClsid,
/// IUnknown *punkOuter, DWORD dwClsCtx, DWORD grfMode, OLECHAR *pwszName,
/// DWORD dwCount, MULTI_QI *pResults)`
#[unsafe(no_mangle)]
pub extern "system" fn CoGetInstanceFromFile(
    server: GuestPtr<ServerInfo>,
    clsid: GuestPtr<Guid>,
    outer: GuestPtr<IUnknown>,
    context: u32,
    mode: u32,
    name: GuestPtr<u16>,
    count: u32,
    results: GuestPtr<MultiQi>,
) -> u32 {
    let run = || {
        touch_text(name);
        let wishes = Wishes::of(count, results)?;
        if name.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let name = text(name)?;
        let clsid = if clsid.is_null() { class_of_file(&name)? } else { clsid.read() };
        let object = instance(server, clsid, outer, context)?;
        moniker::load_file(&object, &name, mode)?;
        wishes.ask(&object)
    };
    code(run())
}

/// `HRESULT CoGetInstanceFromIStorage(COSERVERINFO *pServerInfo, CLSID
/// *pClsid, IUnknown *punkOuter, DWORD dwClsCtx, IStorage *pstg, DWORD
/// dwCount, MULTI_QI *pResults)`: `IPersistStorage::Load`, where Learn's
/// text says `IPersistFile`, which takes no storage.
#[unsafe(no_mangle)]
pub extern "system" fn CoGetInstanceFromIStorage(
    server: GuestPtr<ServerInfo>,
    clsid: GuestPtr<Guid>,
    outer: GuestPtr<IUnknown>,
    context: u32,
    storage: GuestPtr<IStorage>,
    count: u32,
    results: GuestPtr<MultiQi>,
) -> u32 {
    let run = || {
        let wishes = Wishes::of(count, results)?;
        if storage.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let clsid = if clsid.is_null() { class_of_storage(storage)? } else { clsid.read() };
        let object = instance(server, clsid, outer, context)?;
        check(object.query::<IPersistStorage>()?.ptr().load_from(storage))?;
        wishes.ask(&object)
    };
    code(run())
}

// ------------------------------------------------------------ objects in streams

/// `CLSCTX_INPROC | CLSCTX_LOCAL_SERVER`.
const IN_STREAM: u32 = 7;

/// A new object of `clsid`, loaded from the stream.
pub fn load_object(clsid: &Guid, stream: GuestPtr<IStream>) -> Result<Com<IPersistStream>, u32> {
    let o: Com<IPersistStream> = create(clsid, IN_STREAM)?;
    check(o.ptr().load_from(stream))?;
    Ok(o)
}

/// `HRESULT OleLoadFromStream(LPSTREAM pStm, REFIID iidInterface, LPVOID
/// *ppvObj)`: `S_OK` and NULL for `CLSID_NULL`.
#[unsafe(no_mangle)]
pub extern "system" fn OleLoadFromStream(
    stream: GuestPtr<IStream>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let run = || {
        cleared(out)?;
        if stream.is_null() || iid.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let iid = iid.read();
        let clsid = class_in_stream(stream)?;
        // No class of its own (native run r2).
        if clsid == NULL_CLASS {
            return Err(hr::REGDB_E_CLASSNOTREG);
        }
        let object = match moniker::load(&clsid, stream, 0) {
            Some(m) => m?.ptr().query_as(&iid),
            None => load_object(&clsid, stream)?.ptr().query_as(&iid),
        };
        give(object, out)
    };
    code(run())
}

/// `HRESULT OleSaveToStream(LPPERSISTSTREAM pPStm, LPSTREAM pStm)`
#[unsafe(no_mangle)]
pub extern "system" fn OleSaveToStream(object: GuestPtr<IPersistStream>, stream: GuestPtr<IStream>) -> u32 {
    let run = || {
        if object.is_null() || stream.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let mut clsid = NULL_CLASS;
        check(object.base().get_class_id(GuestPtr::of(&mut clsid)))?;
        write_all(stream.base(), &clsid)?;
        check(object.save(stream, 1))
    };
    code(run())
}

// ------------------------------------------------------------ class objects

/// The class object of one of ole32's own classes.
#[derive(Debug)]
struct Factory(Guid);

class! { Factory in ProcessHeap { IClassFactory } }

implement! {
    IClassFactory for Factory {
        fn create_instance(
            s: Uncounted, outer: GuestPtr<IUnknown>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>,
        ) {
            cleared(out)?;
            if iid.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let (iid, clsid) = (iid.read(), s.0);
            // A moniker is never part of another object; who aggregates one
            // of the others needs its own IUnknown.
            if !outer.is_null() && (iid != IUnknown::IID || embed::kind_of(&clsid).is_none()) {
                return Err(hr::CLASS_E_NOAGGREGATION);
            }
            let object = match embed::instance(&clsid, outer) {
                Some(o) => o?.ptr().query_as(&iid),
                None => moniker::instance(&clsid).ok_or(hr::CLASS_E_CLASSNOTAVAILABLE)??.ptr().query_as(&iid),
            };
            give(object, out)
        }
        fn lock_server(s: Uncounted, _lock: u32) {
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
pub extern "system" fn Ole32DllGetClassObject(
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
        if !com::guid::OLE32_CLASSES.contains(&clsid) {
            return Err(hr::CLASS_E_CLASSNOTAVAILABLE);
        }
        let factory: Com<IClassFactory> = object::create(Factory(clsid)).map(Shared::into_com)?;
        give(factory.ptr().query_as(&iid), out)
    };
    code(run())
}
