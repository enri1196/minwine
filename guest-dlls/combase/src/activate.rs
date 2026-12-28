//! Activation (D319, D1481, runs r2 to r5): where a class is ([`Class`]), the
//! server DLLs, registered class objects, `CoGetClassObject`,
//! `CoCreateInstance(Ex)`, unloading.

use core::ffi::CStr;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use com::apartment::{self, Caller, Model, Place};
use com::guid::{OLE32_CLASSES, OLEAUT32_CLASSES};
use com::hr;
use guest_common::com::{Com, Guid, IClassFactory, IUnknown, Identified, Interface};
use guest_common::object::{OK, Shared, check, code, create as new_object};
use guest_common::{class, field};
use manifest::blob::{self, Blob};
use nt_types::abi::{ActCtxSectionKeyedData, MultiQi};

use crate::apt::{self, Apt};
use crate::base::{List, Wide, made, path_with};
use crate::call::{self, Ask, To};
use crate::guid;
use crate::handle::{ClassCookie, Key, Loaded, export};
use crate::imports::{self as k, ProcessHeap, RwLock};
use crate::marshal::{self, Crossing};
use crate::ptr::{self, GuestPtr};
use crate::stub::{self, Kind};

const CLSCTX_INPROC_SERVER: u32 = 1;
/// Every `CLSCTX_*` bit `CoRegisterClassObject` knows.
const CLSCTX_KNOWN: u32 = 0x00FF_FFFF;
const REGCLS_SINGLEUSE: u32 = 0;
/// The bits that say how often a class object is used.
const REGCLS_USE: u32 = 3;
const REGCLS_KNOWN: u32 = 0x1F;

// ------------------------------------------------------------ the server DLLs

/// A server DLL that activation loaded, for the process (D322, run r5:
/// `CoFreeUnusedLibraries` unloads a server whichever apartment loaded it).
#[derive(Debug)]
struct Module {
    dll: Loaded,
    /// Its number, which never comes back; a later module's is larger.
    id: u64,
    /// How many activations are in it now, and how many ever were.
    running: AtomicU32,
    started: AtomicU32,
}

class! { Module in ProcessHeap { IUnknown } }

static MODULES: RwLock<List<Shared<Module>>> = RwLock::new(List::new());

/// An activation is in the DLL, which stays loaded until it is done.
#[derive(Debug)]
#[must_use = "the DLL can be unloaded when it drops"]
struct Use(Shared<Module>);

impl Use {
    /// With [`MODULES`] locked, so that nobody unloads it meanwhile.
    fn begin(module: &Shared<Module>) -> Use {
        module.running.fetch_add(1, Ordering::Relaxed);
        module.started.fetch_add(1, Ordering::Relaxed);
        Use(module.clone())
    }
}

impl Drop for Use {
    fn drop(&mut self) {
        self.0.running.fetch_sub(1, Ordering::Release);
    }
}

fn load(path: &Wide) -> Result<Use, u32> {
    static LAST: AtomicU64 = AtomicU64::new(0);
    // Its `DllMain` runs here, with no lock of ours.
    let new = new_object(Module {
        dll: Loaded::load(path)?,
        id: LAST.fetch_add(1, Ordering::Relaxed) + 1,
        running: AtomicU32::new(0),
        started: AtomicU32::new(0),
    })?;
    let mut all = MODULES.write();
    // Loaded already: this reference to the DLL drops with `new`, after the lock.
    if let Some(there) = all.iter().find(|m| m.dll.handle() == new.dll.handle()) {
        return Ok(Use::begin(there));
    }
    all.push(new.clone()).map_err(|_entry| hr::E_OUTOFMEMORY)?;
    Ok(Use::begin(&new))
}

/// Free each server DLL whose `DllCanUnloadNow` answers `S_OK`. It is asked
/// with no lock held, and the answer counts if no activation was in the DLL then
/// or began since (D1496): one may have made an object that is not counted yet.
pub fn free_unused() {
    let mut last = 0;
    loop {
        let next = {
            let all = MODULES.read();
            // Nobody begins one while this lock is held.
            let idle = all.iter().filter(|m| m.id > last && m.running.load(Ordering::Acquire) == 0);
            idle.min_by_key(|m| m.id).map(|m| (m.clone(), m.started.load(Ordering::Relaxed)))
        };
        let Some((module, started)) = next else { break };
        last = module.id;
        type CanUnload = extern "system" fn() -> u32;
        let can_unload = export::<CanUnload>(module.dll.handle(), c"DllCanUnloadNow");
        if can_unload.is_none_or(|f| f.call(()) != hr::S_OK) {
            continue;
        }
        let unused = {
            let mut all = MODULES.write();
            all.take(|m| {
                m.id == module.id
                    && m.running.load(Ordering::Acquire) == 0
                    && m.started.load(Ordering::Relaxed) == started
            })
        };
        drop(unused);
    }
}

/// `void CoFreeUnusedLibraries(void)`
#[unsafe(no_mangle)]
pub extern "system" fn CoFreeUnusedLibraries() {
    if apt::current().is_some() {
        free_unused();
    }
}

/// `void CoFreeUnusedLibrariesEx(DWORD dwUnloadDelay, DWORD dwReserved)`:
/// at once, whatever the delay (run r3).
#[unsafe(no_mangle)]
pub extern "system" fn CoFreeUnusedLibrariesEx(_delay: u32, _reserved: u32) {
    CoFreeUnusedLibraries();
}

/// `void CoFreeAllLibraries(void)`: every server DLL activation loaded, in
/// use or not.
#[unsafe(no_mangle)]
pub extern "system" fn CoFreeAllLibraries() {
    let all = {
        let mut all = MODULES.write();
        core::mem::take(&mut *all)
    };
    drop(all);
}

// ------------------------------------------------------------ registered class objects

/// A class object that the program registered. Only its own apartment gets at
/// it, so it is released there: by the revoke, by an activation that still had
/// it, or by the apartment's end.
#[derive(Debug)]
struct ClassObject(Com<IUnknown>);

class! { ClassObject in ProcessHeap { IUnknown } }

/// What `CoRegisterClassObject` registered.
#[derive(Debug)]
struct Registration {
    cookie: ClassCookie,
    class: Guid,
    apt: Apt,
    /// `None` once its apartment has ended: `CO_E_OBJNOTREG` (run r5).
    object: Option<Shared<ClassObject>>,
    contexts: u32,
    /// `REGCLS_SINGLEUSE`: it serves one activation.
    is_single: bool,
}

struct Registrations {
    last: u32,
    all: List<Registration>,
}

static REGISTERED: RwLock<Registrations> = RwLock::new(Registrations { last: 0, all: List::new() });

/// `HRESULT CoRegisterClassObject(REFCLSID rclsid, LPUNKNOWN pUnk, DWORD dwClsContext,
/// DWORD flags, LPDWORD lpdwRegister)`
#[unsafe(no_mangle)]
pub extern "system" fn CoRegisterClassObject(
    class: GuestPtr<Guid>,
    object: GuestPtr<IUnknown>,
    contexts: u32,
    flags: u32,
    out: GuestPtr<ClassCookie>,
) -> u32 {
    let Some(apt) = apt::own() else { return hr::CO_E_NOTINITIALIZED };
    let unknown = flags & !REGCLS_KNOWN != 0 || contexts & !CLSCTX_KNOWN != 0 || contexts == 0;
    if class.is_null() || out.is_null() || unknown {
        return hr::E_INVALIDARG;
    }
    let class = class.read();
    out.probe_write();
    let Some(object) = Com::of(object) else { return hr::E_INVALIDARG };
    let object = match new_object(ClassObject(object)) {
        Ok(object) => Some(object),
        Err(e) => return e,
    };
    let is_single = flags & REGCLS_USE == REGCLS_SINGLEUSE;
    let entered = {
        let mut registered = REGISTERED.write();
        registered.last += 1;
        let cookie = ClassCookie(registered.last);
        registered.all.push(Registration { cookie, class, apt, object, contexts, is_single }).map(|()| cookie)
    };
    // Without memory the registration drops here.
    let Ok(cookie) = entered else { return hr::E_OUTOFMEMORY };
    out.write(cookie);
    hr::S_OK
}

/// `HRESULT CoRevokeClassObject(DWORD dwRegister)`: a cookie that names
/// nothing is `S_OK`; one an apartment's end released `CO_E_OBJNOTREG` (run
/// r5); one of another apartment's `S_OK`, and it stays registered (native run
/// D3, 52155311013). Without an apartment it is `CO_E_NOTINITIALIZED` (run D4,
/// 52156716036).
#[unsafe(no_mangle)]
pub extern "system" fn CoRevokeClassObject(cookie: ClassCookie) -> u32 {
    let Some(here) = apt::current() else { return hr::CO_E_NOTINITIALIZED };
    let gone = {
        let mut registered = REGISTERED.write();
        match registered.all.iter().position(|r| r.cookie == cookie) {
            None => return hr::S_OK,
            Some(i) if registered.all[i].object.is_none() => return hr::CO_E_OBJNOTREG,
            Some(i) if here != registered.all[i].apt => return hr::S_OK,
            Some(i) => registered.all.remove(i),
        }
    };
    drop(gone);
    hr::S_OK
}

/// The class object that apartment `apt` registered for `class`.
fn registered(apt: Apt, class: &Guid) -> Option<Shared<ClassObject>> {
    let mut registered = REGISTERED.write();
    let i = registered.all.iter().position(|r| {
        r.object.is_some() && r.apt == apt && r.class == *class && r.contexts & CLSCTX_INPROC_SERVER != 0
    })?;
    if registered.all[i].is_single {
        // Its cookie then names nothing (run r5: revoking it is S_OK).
        return registered.all.remove(i).object;
    }
    registered.all[i].object.clone()
}

/// Apartment `a` has ended: its class objects are released.
pub fn apartment_ended(a: Apt) {
    loop {
        let next = {
            let mut registered = REGISTERED.write();
            registered.all.iter_mut().find_map(|r| r.object.take_if(|_| r.apt == a))
        };
        let Some(object) = next else { break };
        drop(object);
    }
}

// ------------------------------------------------------------ where a class is

/// The DLL that has a class.
#[derive(Debug)]
pub struct Server {
    path: Wide,
    /// The function that gives its class object: `DllGetClassObject`'s
    /// signature.
    entry: &'static CStr,
    model: Model,
}

const ENTRY: &CStr = c"DllGetClassObject";

/// Where a class's object comes from.
#[derive(Debug)]
enum Class {
    /// The apartment registered it.
    Registered(Shared<ClassObject>),
    Dll(Server),
}

/// What `FindActCtxSection*` fill, up to `ulFlags`: ntdll writes only that far
/// (D689 §4).
pub fn keyed_data() -> ActCtxSectionKeyedData {
    ActCtxSectionKeyedData { cb_size: ActCtxSectionKeyedData::SIZE_TO_FLAGS, ..Default::default() }
}

/// The COM server entry of `class` in the active context, through `f`.
pub fn in_context<R>(class: &Guid, f: impl FnOnce(&Blob, &blob::Found) -> Option<R>) -> Option<R> {
    let (mut data, mut wanted) = (keyed_data(), *class);
    let section = blob::SECTION_COM_SERVER_REDIRECTION;
    if k::FindActCtxSectionGuid(0, GuestPtr::null(), section, GuestPtr::of(&mut wanted), GuestPtr::of(&mut data)) == 0
        || data.section_global_data == 0
    {
        return None;
    }
    let len = data.section_global_data_length as usize;
    let blob = Blob::new(ptr::bytes(nt_types::wide(data.section_global_data), len)).ok()?;
    let found = blob.find_com(class)?;
    f(&blob, &found)
}

/// The DLL's full path and the threading model in the active context (D319).
fn from_context(class: &Guid) -> Option<Server> {
    in_context(class, |blob, found| {
        let (model, _progid, dll) = blob.com_entry(found);
        let assembly = blob.assembly((found.roster as usize).checked_sub(1)?);
        let path = blob.units(assembly.directory).chain([u16::from(b'\\')]).chain(blob.units(dll));
        Some(Server { path: Wide::of(path)?, entry: ENTRY, model: Model::from_code(model) })
    })
}

fn from_registry(class: &Guid) -> Option<Server> {
    let key = Key::class(path_with("CLSID\\", class, "\\InprocServer32"))?;
    let path = key.string(GuestPtr::null()).filter(|path| path.units().next().is_some())?;
    let name = Wide::of("ThreadingModel".encode_utf16())?;
    let model = key.string(name.ptr()).map_or(Model::Single, |model| Model::from_text(model.units()));
    Some(Server { path, entry: ENTRY, model })
}

/// A class of ole32's or oleaut32's own, for any apartment (P14, D1319; P15,
/// D1320).
fn own_class(class: &Guid) -> Option<Server> {
    let (dll, entry) = if OLE32_CLASSES.contains(class) {
        ("ole32.dll", c"Ole32DllGetClassObject")
    } else if OLEAUT32_CLASSES.contains(class) {
        ("oleaut32.dll", ENTRY)
    } else {
        return None;
    };
    Some(Server { path: Wide::of(dll.encode_utf16())?, entry, model: Model::Both })
}

fn lookup(apt: Apt, class: &Guid) -> Result<Class, u32> {
    if let Some(object) = registered(apt, class) {
        return Ok(Class::Registered(object));
    }
    let server = from_context(class).or_else(|| from_registry(class)).or_else(|| own_class(class));
    server.map(Class::Dll).ok_or(hr::REGDB_E_CLASSNOTREG)
}

/// The class that stands in for `class` (`CoTreatAsClass`), or `class` itself.
/// Learn: whoever asks for the old class gets the new one.
fn treated_as(class: &Guid) -> Guid {
    let new = || {
        let text = Key::class(path_with("CLSID\\", class, "\\TreatAs"))?.string(GuestPtr::null())?;
        guid::parsed(text.ptr())
    };
    new().unwrap_or(*class)
}

// ------------------------------------------------------------ activation here

/// An object that a class's DLL made, or that was registered.
struct Made<I: Interface> {
    /// Let go first: its `Release` may be the DLL's code.
    object: Com<I>,
    _in_use: Option<Use>,
}

impl Server {
    /// The class object of `class` as interface `I`, which `iid` names.
    fn class_object<I: Interface>(&self, class: &Guid, iid: &Guid) -> Result<Made<I>, u32> {
        type GetClassObject<I> = extern "system" fn(GuestPtr<Guid>, GuestPtr<Guid>, GuestPtr<GuestPtr<I>>) -> u32;
        let in_use = load(&self.path)?;
        let get = export::<GetClassObject<I>>(in_use.0.dll.handle(), self.entry).ok_or(hr::CO_E_ERRORINDLL)?;
        let (mut class, mut iid) = (*class, *iid);
        let object = made(|out| check(get.call((GuestPtr::of(&mut class), GuestPtr::of(&mut iid), out))))?;
        Ok(Made { object, _in_use: Some(in_use) })
    }
}

impl Class {
    /// The class object of `class` as interface `I`, which `iid` names.
    fn class_object<I: Interface>(&self, class: &Guid, iid: &Guid) -> Result<Made<I>, u32> {
        match self {
            Class::Registered(registered) => {
                let mut iid = *iid;
                let object = made(|out| check(registered.0.ptr().query_interface(GuestPtr::of(&mut iid), out)))?;
                Ok(Made { object, _in_use: None })
            }
            Class::Dll(server) => server.class_object(class, iid),
        }
    }
}

/// Make an object with a class object: its exceptions reach the caller (run
/// r5).
fn instance(factory: &Made<IClassFactory>, outer: GuestPtr<IUnknown>, iid: &Guid) -> Result<Com<IUnknown>, u32> {
    let mut iid = *iid;
    made(|out| check(factory.object.ptr().create_instance(outer, GuestPtr::of(&mut iid), out)))
}

/// An object of `class`, or for `is_factory` its class object, made in this
/// apartment for the one that asked ([`Ask::Activate`]).
pub fn serve(class: &Guid, server: &Server, is_factory: bool) -> Result<Crossing, u32> {
    let factory = server.class_object::<IClassFactory>(class, &IClassFactory::IID)?;
    if is_factory {
        return marshal::cross(factory.object.ptr().base(), &IClassFactory::IID);
    }
    let object = instance(&factory, GuestPtr::null(), &IUnknown::IID)?;
    marshal::cross(object.ptr(), &IUnknown::IID)
}

// ------------------------------------------------------------ activation anywhere

/// `QueryInterface` of a new object for its creator: an interface that
/// cannot cross is `E_NOINTERFACE` (D319).
fn wanted(object: &Com<IUnknown>, iid: &Guid) -> Result<Com<IUnknown>, u32> {
    object.ptr().query_as(iid).map_err(|e| if e == hr::REGDB_E_IIDNOTREG { hr::E_NOINTERFACE } else { e })
}

/// [`serve`] in apartment `to`, and its answer here as interface `iid`.
fn elsewhere(to: To, class: &Guid, server: Server, is_factory: bool, iid: &Guid) -> Result<Com<IUnknown>, u32> {
    let reply = call::make(to, Ask::Activate { class: *class, server, factory: is_factory })?;
    let crossed = if is_factory { &IClassFactory::IID } else { &IUnknown::IID };
    let object = reply.object.ok_or(hr::E_UNEXPECTED)?.arrive(crossed)?;
    wanted(&object, iid)
}

/// Where the objects of a class are for the calling apartment `here`.
enum Target {
    Here,
    Neutral,
    Elsewhere(To),
}

fn target(here: Apt, model: Model) -> Result<Target, u32> {
    let caller = if here.is_sta() { Caller::Sta { main: apt::is_main(here) } } else { Caller::Mta };
    let sta = |sta: Option<Apt>| Ok(Target::Elsewhere(To::Apartment(sta.ok_or(hr::E_OUTOFMEMORY)?)));
    match apartment::place(caller, model) {
        Place::Here => Ok(Target::Here),
        Place::Neutral => Ok(Target::Neutral),
        Place::Mta => Ok(Target::Elsewhere(To::Mta)),
        Place::HostSta => sta(apt::host_sta()),
        Place::MainSta => sta(apt::main_sta()),
    }
}

/// `CoCreateInstance`'s work, for interface `iid`.
fn create(class: &Guid, outer: GuestPtr<IUnknown>, contexts: u32, iid: &Guid) -> Result<Com<IUnknown>, u32> {
    let here = apt::current().ok_or(hr::CO_E_NOTINITIALIZED)?;
    if contexts & CLSCTX_INPROC_SERVER == 0 {
        return Err(hr::REGDB_E_CLASSNOTREG);
    }
    let class = &treated_as(class);
    let from = lookup(here, class)?;
    let target = match &from {
        Class::Registered(_) => Target::Here,
        Class::Dll(server) => target(here, server.model)?,
    };
    let factory = || from.class_object::<IClassFactory>(class, &IClassFactory::IID);
    match (target, outer.is_null()) {
        (Target::Here, _) => instance(&factory()?, outer, iid),
        (_, false) => Err(hr::CLASS_E_NOAGGREGATION),
        (Target::Neutral, true) => {
            let object = instance(&factory()?, GuestPtr::null(), &IUnknown::IID)?;
            let reference = stub::of(object.query()?, Apt::NEUTRAL, Kind::Counted)?;
            wanted(&marshal::arrived(reference, &IUnknown::IID)?, iid)
        }
        (Target::Elsewhere(to), true) => match from {
            Class::Dll(server) => elsewhere(to, class, server, false, iid),
            Class::Registered(_) => Err(hr::E_UNEXPECTED),
        },
    }
}

/// `CoGetClassObject`'s work, for interface `iid`.
fn class_object(class: &Guid, contexts: u32, iid: &Guid) -> Result<Com<IUnknown>, u32> {
    let class = &treated_as(class);
    let here = apt::current().ok_or(hr::CO_E_NOTINITIALIZED)?;
    if contexts & CLSCTX_INPROC_SERVER == 0 {
        return Err(hr::REGDB_E_CLASSNOTREG);
    }
    let from = lookup(here, class)?;
    if let Class::Dll(server) = from {
        return match target(here, server.model)? {
            Target::Elsewhere(to) => elsewhere(to, class, server, true, iid),
            Target::Here | Target::Neutral => server.class_object(class, iid).map(|made| made.object),
        };
    }
    from.class_object(class, iid).map(|made| made.object)
}

/// A `COSERVERINFO`: another machine, which there is none of here.
pub enum ServerInfo {}

/// `HRESULT CoCreateInstance(REFCLSID rclsid, LPUNKNOWN pUnkOuter, DWORD dwClsContext,
/// REFIID riid, LPVOID *ppv)`
#[unsafe(no_mangle)]
pub extern "system" fn CoCreateInstance(
    class: GuestPtr<Guid>,
    outer: GuestPtr<IUnknown>,
    contexts: u32,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() || iid.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    code(create(&class.read(), outer, contexts, &iid.read()).and_then(|object| {
        object.give(out);
        OK
    }))
}

/// `HRESULT CoGetClassObject(REFCLSID rclsid, DWORD dwClsContext, LPVOID pvReserved,
/// REFIID riid, LPVOID *ppv)`
#[unsafe(no_mangle)]
pub extern "system" fn CoGetClassObject(
    class: GuestPtr<Guid>,
    contexts: u32,
    _server: GuestPtr<ServerInfo>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() || iid.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    code(class_object(&class.read(), contexts, &iid.read()).and_then(|object| {
        object.give(out);
        OK
    }))
}

/// `HRESULT CoCreateInstanceEx(REFCLSID Clsid, IUnknown *punkOuter, DWORD dwClsCtx,
/// COSERVERINFO *pServerInfo, DWORD dwCount, MULTI_QI *pResults)`
#[unsafe(no_mangle)]
pub extern "system" fn CoCreateInstanceEx(
    class: GuestPtr<Guid>,
    outer: GuestPtr<IUnknown>,
    contexts: u32,
    _server: GuestPtr<ServerInfo>,
    count: u32,
    results: GuestPtr<MultiQi>,
) -> u32 {
    if count == 0 || results.is_null() {
        return hr::E_INVALIDARG;
    }
    let entries = || (0..count as usize).map(|i| results.add(i));
    entries().for_each(|entry| field!(entry, MultiQi.itf).write(0));
    let object = match create(&class.read(), outer, contexts, &IUnknown::IID) {
        Ok(object) => object,
        Err(e) => {
            entries().for_each(|entry| field!(entry, MultiQi.hr).write(e));
            return e;
        }
    };
    let mut given = 0;
    for entry in entries() {
        let iid = GuestPtr::<Guid>::new(nt_types::wide(field!(entry, MultiQi.iid).read())).read();
        let answer = object.ptr().query_as(&iid).and_then(|p| {
            field!(entry, MultiQi.itf).write(p.into_raw().arg());
            given += 1;
            OK
        });
        field!(entry, MultiQi.hr).write(code(answer));
    }
    match given {
        0 => hr::E_NOINTERFACE,
        n if n == count => hr::S_OK,
        _ => hr::CO_S_NOTALLINTERFACES,
    }
}
