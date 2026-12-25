//! Activation (D319, runs r2 to r5): class lookup, the server DLLs each
//! apartment loaded, registered class objects, `CoGetClassObject`,
//! `CoCreateInstance(Ex)`, unloading.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use com::apartment::{Caller, Model, Place, place};
use core::ffi::CStr;

use com::guid::{IID_ICLASSFACTORY, IID_IUNKNOWN, OLE32_CLASSES, OLEAUT32_CLASSES};
use com::hr;
use guest_common::field;
use manifest::blob::{self, Blob};
use nt_types::abi::{ActCtxSectionKeyedData, IClassFactoryVtbl, MultiQi};

use crate::apt;
use crate::base::{self, Wide, lock, read_guid};
use crate::call::{self, CallRecord, rec};
use crate::imports as k;
use crate::marshal;
use crate::ptr::{self, GuestPtr, addr_of, vtbl, write_ptr, write_u32};
use nt_types::Ptr;

const CLSCTX_INPROC_SERVER: u32 = 1;
/// Every `CLSCTX_*` bit `CoRegisterClassObject` knows.
const CLSCTX_KNOWN: u32 = 0x00FF_FFFF;
const REGCLS_SINGLEUSE: u32 = 0;
const REGCLS_KNOWN: u32 = 0x1F;

pub const HKCR: u64 = 0xFFFF_FFFF_8000_0000;
const KEY_READ: u32 = 0x2_0019;

// ------------------------------------------------------------ the DLL table

/// The server DLLs COM loaded: one `LoadLibraryExW` reference each, for
/// the process (D322, run r5: `CoFreeUnusedLibraries` unloads a server
/// whichever apartment loaded it).
const MAX_DLLS: usize = 128;
static DLL_MOD: [AtomicU64; MAX_DLLS] = [const { AtomicU64::new(0) }; MAX_DLLS];

fn load_dll(path: u64) -> Result<u64, u32> {
    let m = k::LoadLibraryExW(path, 0, 0);
    if m == 0 {
        return Err(hr::from_win32(k::GetLastError()));
    }
    let _g = lock();
    if (0..MAX_DLLS).any(|i| DLL_MOD[i].load(Ordering::Acquire) == m) {
        k::FreeLibrary(m);
    } else if let Some(i) = (0..MAX_DLLS).find(|&i| DLL_MOD[i].load(Ordering::Acquire) == 0) {
        DLL_MOD[i].store(m, Ordering::Release);
    }
    Ok(m)
}

/// Free each server DLL whose `DllCanUnloadNow` answers `S_OK`.
fn free_unused() {
    for slot in &DLL_MOD {
        let m = slot.load(Ordering::Acquire);
        if m == 0 {
            continue;
        }
        let f = k::GetProcAddress(m, c"DllCanUnloadNow".as_ptr() as u64);
        if f == 0 || ptr::call0(f) as u32 != hr::S_OK {
            continue;
        }
        let ours = {
            let _g = lock();
            slot.compare_exchange(m, 0, Ordering::AcqRel, Ordering::Acquire).is_ok()
        };
        if ours {
            k::FreeLibrary(m);
        }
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
    for slot in &DLL_MOD {
        let m = {
            let _g = lock();
            slot.swap(0, Ordering::AcqRel)
        };
        if m != 0 {
            k::FreeLibrary(m);
        }
    }
}

// ------------------------------------------------------------ registered class objects

const MAX_REG: usize = 64;
const REG_FREE: u32 = 0;
const REG_LIVE: u32 = 1;
/// Released by the apartment's last `CoUninitialize` (`CO_E_OBJNOTREG`).
const REG_GONE: u32 = 2;
static REG_STATE: [AtomicU32; MAX_REG] = [const { AtomicU32::new(0) }; MAX_REG];
static REG_COOKIE: [AtomicU32; MAX_REG] = [const { AtomicU32::new(0) }; MAX_REG];
static REG_CLSID: [[AtomicU64; 2]; MAX_REG] = [const { [const { AtomicU64::new(0) }; 2] }; MAX_REG];
static REG_APT: [AtomicU32; MAX_REG] = [const { AtomicU32::new(0) }; MAX_REG];
static REG_OBJ: [AtomicU64; MAX_REG] = [const { AtomicU64::new(0) }; MAX_REG];
static REG_CTX: [AtomicU32; MAX_REG] = [const { AtomicU32::new(0) }; MAX_REG];
static REG_SINGLE: [AtomicU32; MAX_REG] = [const { AtomicU32::new(0) }; MAX_REG];
static NEXT_COOKIE: AtomicU32 = AtomicU32::new(0);

fn halves(g: &[u8; 16]) -> (u64, u64) {
    (
        u64::from_le_bytes(g[..8].try_into().unwrap_or([0; 8])), // byte-offset: a CLSID as two words, a key
        u64::from_le_bytes(g[8..].try_into().unwrap_or([0; 8])), // byte-offset: a CLSID as two words, a key
    )
}

/// `HRESULT CoRegisterClassObject(REFCLSID rclsid, LPUNKNOWN pUnk, DWORD dwClsContext,
/// DWORD flags, LPDWORD lpdwRegister)`
#[unsafe(no_mangle)]
pub extern "system" fn CoRegisterClassObject(clsid: Ptr, unk: Ptr, ctx: u32, flags: u32, cookie: Ptr) -> u32 {
    let clsid = nt_types::wide(clsid);
    let unk = nt_types::wide(unk);
    let cookie = nt_types::wide(cookie);
    let Some(a) = apt::own() else { return hr::CO_E_NOTINITIALIZED };
    if clsid == 0 || unk == 0 || cookie == 0 || flags & !REGCLS_KNOWN != 0 || ctx & !CLSCTX_KNOWN != 0 || ctx == 0 {
        return hr::E_INVALIDARG;
    }
    let (lo, hi) = halves(&read_guid(clsid));
    base::add_ref(unk);
    let _g = lock();
    let Some(i) = (0..MAX_REG).find(|&i| REG_STATE[i].load(Ordering::Acquire) == REG_FREE) else {
        base::release(unk);
        return hr::E_OUTOFMEMORY;
    };
    let c = NEXT_COOKIE.fetch_add(1, Ordering::Relaxed) + 1;
    REG_COOKIE[i].store(c, Ordering::Release);
    REG_CLSID[i][0].store(lo, Ordering::Release);
    REG_CLSID[i][1].store(hi, Ordering::Release);
    REG_APT[i].store(a as u32 + 1, Ordering::Release);
    REG_OBJ[i].store(unk, Ordering::Release);
    REG_CTX[i].store(ctx, Ordering::Release);
    REG_SINGLE[i].store(u32::from(flags & 3 == REGCLS_SINGLEUSE), Ordering::Release);
    REG_STATE[i].store(REG_LIVE, Ordering::Release);
    write_u32(cookie, c);
    hr::S_OK
}

/// `HRESULT CoRevokeClassObject(DWORD dwRegister)`: a cookie that names
/// nothing is `S_OK`; one an apartment's end released `CO_E_OBJNOTREG`
/// (run r5).
#[unsafe(no_mangle)]
pub extern "system" fn CoRevokeClassObject(cookie: u32) -> u32 {
    let obj = {
        let _g = lock();
        let Some(i) = (0..MAX_REG).find(|&i| {
            REG_STATE[i].load(Ordering::Acquire) != REG_FREE && REG_COOKIE[i].load(Ordering::Acquire) == cookie
        }) else {
            return hr::S_OK;
        };
        if REG_STATE[i].load(Ordering::Acquire) == REG_GONE {
            return hr::CO_E_OBJNOTREG;
        }
        REG_STATE[i].store(REG_FREE, Ordering::Release);
        REG_OBJ[i].swap(0, Ordering::AcqRel)
    };
    if obj != 0 {
        base::release(obj);
    }
    hr::S_OK
}

/// A class object apartment `a` registered for `clsid`, with a reference.
fn registered(a: usize, g: &[u8; 16]) -> Option<u64> {
    let (lo, hi) = halves(g);
    let _g = lock();
    let i = (0..MAX_REG).find(|&i| {
        REG_STATE[i].load(Ordering::Acquire) == REG_LIVE
            && REG_APT[i].load(Ordering::Acquire) as usize == a + 1
            && REG_CLSID[i][0].load(Ordering::Acquire) == lo
            && REG_CLSID[i][1].load(Ordering::Acquire) == hi
            && REG_CTX[i].load(Ordering::Acquire) & CLSCTX_INPROC_SERVER != 0
    })?;
    let obj = REG_OBJ[i].load(Ordering::Acquire);
    if REG_SINGLE[i].load(Ordering::Acquire) != 0 {
        // REGCLS_SINGLEUSE serves one activation; its cookie then names
        // nothing (run r5: revoking it is S_OK).
        REG_STATE[i].store(REG_FREE, Ordering::Release);
        REG_OBJ[i].store(0, Ordering::Release);
        return Some(obj);
    }
    base::add_ref(obj);
    Some(obj)
}

/// Apartment `a` ended: its class objects are released, its DLLs freed.
pub fn apartment_ended(a: usize) {
    for i in 0..MAX_REG {
        let obj = {
            let _g = lock();
            if REG_STATE[i].load(Ordering::Acquire) != REG_LIVE || REG_APT[i].load(Ordering::Acquire) as usize != a + 1
            {
                continue;
            }
            REG_STATE[i].store(REG_GONE, Ordering::Release);
            REG_OBJ[i].swap(0, Ordering::AcqRel)
        };
        if obj != 0 {
            base::release(obj);
        }
    }
    // An STA's end unloads what it no longer needs; the MTA's does not
    // (run r5: the server stayed loaded after the MTA's last thread left).
    if a != apt::MTA {
        free_unused();
    }
}

// ------------------------------------------------------------ lookup

/// Where a class's server is.
pub enum Class {
    /// A class object the apartment registered (with a reference).
    Registered(u64),
    /// A DLL (its path, on the heap) and threading model.
    Server(Wide, Model),
    /// A class of ole32's or oleaut32's own, for any apartment (P14, D1319;
    /// P15, D1320): the DLL, and the function that has its class object.
    Own(&'static str, &'static CStr),
}

/// `CLSID\{clsid}\<sub>` under HKCR, opened for reading.
fn clsid_key(g: &[u8; 16], sub: &str) -> Option<u64> {
    let text = com::guid::format(g);
    let path = "CLSID\\"
        .encode_utf16()
        .chain(text[..38].iter().copied())
        .chain(if sub.is_empty() { "" } else { "\\" }.encode_utf16())
        .chain(sub.encode_utf16());
    let w = Wide::of(path)?;
    let mut h = 0u64;
    (k::RegOpenKeyExW(HKCR, w.addr(), 0, KEY_READ, addr_of(&mut h)) == 0).then_some(h)
}

/// A string value of an open key (expanded if `REG_EXPAND_SZ`).
pub fn reg_string(key: u64, name: u64) -> Option<Wide> {
    let mut buf = [0u16; 520];
    let mut size = (2 * buf.len() - 2) as u32;
    let mut ty = 0u32;
    if k::RegQueryValueExW(key, name, 0, addr_of(&mut ty), addr_of(&mut buf), addr_of(&mut size)) != 0
        || (ty != 1 && ty != 2)
    {
        return None;
    }
    let n = (size as usize / 2).min(buf.len() - 1);
    let n = buf[..n].iter().position(|&c| c == 0).unwrap_or(n);
    let w = Wide::of(buf[..n].iter().copied())?;
    if ty == 2 {
        let mut out = [0u16; 520];
        let r = k::ExpandEnvironmentStringsW(w.addr(), addr_of(&mut out), out.len() as u32);
        if r == 0 || r as usize > out.len() {
            return None;
        }
        let m = out.iter().position(|&c| c == 0).unwrap_or(0);
        return Wide::of(out[..m].iter().copied());
    }
    Some(w)
}

/// An `ACTCTX_SECTION_KEYED_DATA` for a section lookup, in the 0x48 form
/// combase passes (`cbSize` up to `ulFlags`, no AssemblyMetadata): ntdll
/// writes only that far (D689 §4).
pub fn keyed_data() -> ActCtxSectionKeyedData {
    ActCtxSectionKeyedData { cb_size: ActCtxSectionKeyedData::SIZE_TO_FLAGS, ..Default::default() }
}

/// The active context's COM server entry for `g`: the DLL's full path and
/// the threading model (D319).
fn from_context(g: &[u8; 16]) -> Option<(Wide, Model)> {
    let mut data = keyed_data();
    let mut clsid = *g;
    if k::FindActCtxSectionGuid(0, 0, blob::SECTION_COM_SERVER_REDIRECTION, addr_of(&mut clsid), addr_of(&mut data))
        == 0
    {
        return None;
    }
    let base_addr = data.section_global_data;
    let len = data.section_global_data_length as usize;
    if base_addr == 0 || len == 0 {
        return None;
    }
    let b = Blob::new(ptr::bytes(nt_types::wide(base_addr), len)).ok()?;
    let f = b.find_com(g)?;
    let (model, _progid, dll) = b.com_entry(&f);
    let a = b.assembly((f.roster as usize).checked_sub(1)?);
    let path = b.units(a.directory).chain([u16::from(b'\\')]).chain(b.units(dll));
    Some((Wide::of(path)?, Model::from_code(model)))
}

fn from_registry(g: &[u8; 16]) -> Option<(Wide, Model)> {
    let key = clsid_key(g, "InprocServer32")?;
    let path = reg_string(key, 0);
    let model = Wide::of("ThreadingModel".encode_utf16())
        .and_then(|n| reg_string(key, n.addr()))
        .map_or(Model::Single, |m| Model::from_text(base::units(m.addr())));
    k::RegCloseKey(key);
    let path = path?;
    (ptr::read_u16(path.addr()) != 0).then_some((path, model))
}

pub fn lookup(a: usize, g: &[u8; 16]) -> Result<Class, u32> {
    if let Some(obj) = registered(a, g) {
        return Ok(Class::Registered(obj));
    }
    if let Some((p, m)) = from_context(g) {
        return Ok(Class::Server(p, m));
    }
    match from_registry(g) {
        Some((p, m)) => Ok(Class::Server(p, m)),
        None if OLE32_CLASSES.contains(g) => Ok(Class::Own("ole32.dll", c"Ole32DllGetClassObject")),
        None if OLEAUT32_CLASSES.contains(g) => Ok(Class::Own("oleaut32.dll", c"DllGetClassObject")),
        None => Err(hr::REGDB_E_CLASSNOTREG),
    }
}

// ------------------------------------------------------------ activation here

/// The class object for `g` in this apartment `a`, as interface `iid`.
pub fn class_object_here(g: &[u8; 16], class: Class, iid: &[u8; 16]) -> Result<u64, u32> {
    let (dll, name) = match class {
        Class::Registered(obj) => {
            let r = base::qi(obj, iid);
            base::release(obj);
            return r;
        }
        Class::Server(path, _) => (path, c"DllGetClassObject"),
        Class::Own(dll, name) => (Wide::of(dll.encode_utf16()).ok_or(hr::E_OUTOFMEMORY)?, name),
    };
    let m = load_dll(dll.addr())?;
    let f = k::GetProcAddress(m, name.as_ptr() as u64);
    if f == 0 {
        return Err(hr::CO_E_ERRORINDLL);
    }
    let (mut c, mut i, mut out) = (*g, *iid, 0u64);
    let r = ptr::call3(f, addr_of(&mut c), addr_of(&mut i), addr_of(&mut out)) as u32;
    if base::failed(r) {
        return Err(r);
    }
    if out == 0 { Err(hr::E_NOINTERFACE) } else { Ok(out) }
}

/// Make the object in this apartment: the factory's `CreateInstance`,
/// whose exceptions reach the caller (run r5).
pub fn create_here(g: &[u8; 16], class: Class, outer: u64, iid: &[u8; 16]) -> Result<u64, u32> {
    let f = class_object_here(g, class, &IID_ICLASSFACTORY)?;
    let mut i = *iid;
    let mut out = 0u64;
    let create = field!(vtbl::<IClassFactoryVtbl>(f), IClassFactoryVtbl.create_instance).read();
    let r = ptr::call4(nt_types::wide(create), f, outer, addr_of(&mut i), addr_of(&mut out)) as u32;
    base::release(f);
    if base::failed(r) {
        return Err(r);
    }
    if out == 0 { Err(hr::E_NOINTERFACE) } else { Ok(out) }
}

/// The method of an activation record (D319): run in the target
/// apartment, make the object (or the class object) and marshal it.
pub fn remote_activate(r: u64) -> u32 {
    let a = field!(rec(r), CallRecord.apt).read() as usize;
    let g = read_guid(call::arg_ptr(r, 1).addr());
    let want_factory = call::arg(r, 0) != 0;
    // The caller's resolved server (its activation context, D322), or a
    // lookup here.
    let path = call::arg(r, 3);
    let class = if path != 0 {
        match Wide::of(base::units(path)) {
            Some(w) => Class::Server(w, Model::from_code(call::arg(r, 4) as u32)),
            None => return hr::E_OUTOFMEMORY,
        }
    } else {
        match lookup(a, &g) {
            Ok(c) => c,
            Err(e) => return e,
        }
    };
    let made = if want_factory {
        class_object_here(&g, class, &IID_ICLASSFACTORY)
    } else {
        create_here(&g, class, 0, &IID_IUNKNOWN)
    };
    let obj = match made {
        Ok(o) => o,
        Err(e) => return e,
    };
    let iid = if want_factory { IID_ICLASSFACTORY } else { IID_IUNKNOWN };
    let res = marshal::marshal_into_record(r, obj, &iid);
    base::release(obj);
    res
}

/// Activate `g` across apartments: the record runs in `target`; the result
/// is unmarshaled here as interface `iid`.
fn activate_in(target: usize, g: &[u8; 16], class: &Class, factory: bool, iid: &[u8; 16]) -> Result<u64, u32> {
    let Some(record) = call::new_record(marshal::M_ACTIVATE) else {
        return Err(hr::E_OUTOFMEMORY);
    };
    let r = record.addr();
    call::set_arg(r, 0, u64::from(factory));
    base::write_guid(call::arg_ptr(r, 1).addr(), g);
    if let Class::Server(path, model) = class {
        call::set_arg(r, 3, path.addr());
        call::set_arg(r, 4, model_code(*model));
    }
    let res = call::call(target, &record);
    let out = if base::failed(res) {
        Err(res)
    } else {
        let base_iid = if factory { IID_ICLASSFACTORY } else { IID_IUNKNOWN };
        marshal::unmarshal_record(r, &base_iid).and_then(|p| {
            let q = marshal::qi_for_creation(p, iid);
            base::release(p);
            q
        })
    };
    drop(record);
    out
}

fn model_code(m: Model) -> u64 {
    match m {
        Model::Single => 0,
        Model::Apartment => 1,
        Model::Free => 2,
        Model::Both => 3,
        Model::Neutral => 4,
    }
}

fn caller(a: usize) -> Caller {
    if apt::is_sta(a) { Caller::Sta { main: apt::is_main(a) } } else { Caller::Mta }
}

/// The class that stands in for `g` (`CoTreatAsClass`), or `g` itself.
/// Learn: whoever asks for the old class gets the new one.
fn treated_as(g: &[u8; 16]) -> [u8; 16] {
    let Some(key) = clsid_key(g, "TreatAs") else { return *g };
    let text = reg_string(key, 0);
    k::RegCloseKey(key);
    let mut new = [0; 16];
    let parsed = text.is_some_and(|t| {
        let units = base::units(t.addr());
        com::guid::parse_braced(|i| units.clone().nth(i).unwrap_or(0), &mut new)
    });
    if parsed { new } else { *g }
}

/// Where class `class` puts its object for the calling apartment `a`.
fn placement(a: usize, class: &Class) -> Place {
    match class {
        Class::Registered(_) | Class::Own(..) => Place::Here,
        Class::Server(_, m) => place(caller(a), *m),
    }
}

fn target_of(p: Place) -> Option<usize> {
    match p {
        Place::Mta => Some(apt::MTA),
        Place::HostSta => apt::host_sta(),
        Place::MainSta => apt::main_sta(),
        Place::Here | Place::Neutral => None,
    }
}

/// `CoCreateInstance`'s work, for interface `iid`.
pub fn create(g: &[u8; 16], outer: u64, ctx: u32, iid: &[u8; 16]) -> Result<u64, u32> {
    let a = apt::current().ok_or(hr::CO_E_NOTINITIALIZED)?;
    if ctx & CLSCTX_INPROC_SERVER == 0 {
        return Err(hr::REGDB_E_CLASSNOTREG);
    }
    let g = &treated_as(g);
    let class = lookup(a, g)?;
    match placement(a, &class) {
        Place::Here => create_here(g, class, outer, iid),
        Place::Neutral => {
            if outer != 0 {
                return Err(hr::CLASS_E_NOAGGREGATION);
            }
            let obj = create_here(g, class, 0, &IID_IUNKNOWN)?;
            let p = marshal::neutral_proxy(obj);
            base::release(obj);
            let p = p?;
            let q = marshal::qi_for_creation(p, iid);
            base::release(p);
            q
        }
        other => {
            if let Class::Registered(o) = class {
                base::release(o);
                return Err(hr::E_UNEXPECTED);
            }
            if outer != 0 {
                return Err(hr::CLASS_E_NOAGGREGATION);
            }
            let t = target_of(other).ok_or(hr::E_OUTOFMEMORY)?;
            activate_in(t, g, &class, false, iid)
        }
    }
}

/// `HRESULT CoCreateInstance(REFCLSID rclsid, LPUNKNOWN pUnkOuter, DWORD dwClsContext,
/// REFIID riid, LPVOID *ppv)`
#[unsafe(no_mangle)]
pub extern "system" fn CoCreateInstance(clsid: Ptr, outer: Ptr, ctx: u32, iid: Ptr, out: Ptr) -> u32 {
    let clsid = nt_types::wide(clsid);
    let outer = nt_types::wide(outer);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 || iid == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
    let g = read_guid(clsid);
    match create(&g, outer, ctx, &read_guid(iid)) {
        Ok(p) => {
            write_ptr(out, p);
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// `HRESULT CoGetClassObject(REFCLSID rclsid, DWORD dwClsContext, LPVOID pvReserved,
/// REFIID riid, LPVOID *ppv)`
#[unsafe(no_mangle)]
pub extern "system" fn CoGetClassObject(clsid: Ptr, ctx: u32, _server: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let clsid = nt_types::wide(clsid);
    let _server = nt_types::wide(_server);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 || iid == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
    let g = treated_as(&read_guid(clsid));
    let want = read_guid(iid);
    let Some(a) = apt::current() else { return hr::CO_E_NOTINITIALIZED };
    if ctx & CLSCTX_INPROC_SERVER == 0 {
        return hr::REGDB_E_CLASSNOTREG;
    }
    let class = match lookup(a, &g) {
        Ok(c) => c,
        Err(e) => return e,
    };
    let r = match placement(a, &class) {
        Place::Here | Place::Neutral => class_object_here(&g, class, &want),
        other => match target_of(other) {
            Some(t) => activate_in(t, &g, &class, true, &want),
            None => Err(hr::E_OUTOFMEMORY),
        },
    };
    match r {
        Ok(p) => {
            write_ptr(out, p);
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// `HRESULT CoCreateInstanceEx(REFCLSID Clsid, IUnknown *punkOuter, DWORD dwClsCtx,
/// COSERVERINFO *pServerInfo, DWORD dwCount, MULTI_QI *pResults)`
#[unsafe(no_mangle)]
pub extern "system" fn CoCreateInstanceEx(clsid: Ptr, outer: Ptr, ctx: u32, _server: Ptr, count: u32, mqi: Ptr) -> u32 {
    let clsid = nt_types::wide(clsid);
    let outer = nt_types::wide(outer);
    let _server = nt_types::wide(_server);
    let mqi = nt_types::wide(mqi);
    if count == 0 || mqi == 0 {
        return hr::E_INVALIDARG;
    }
    // Each entry's fields are separate stores, in this order, as before.
    let entry = |i: u32| GuestPtr::<MultiQi>::new(mqi).add(i as usize);
    for i in 0..count {
        field!(entry(i), MultiQi.itf).write(0);
    }
    let g = read_guid(clsid);
    let obj = match create(&g, outer, ctx, &IID_IUNKNOWN) {
        Ok(o) => o,
        Err(e) => {
            for i in 0..count {
                field!(entry(i), MultiQi.hr).write(e);
            }
            return e;
        }
    };
    let mut ok = 0;
    for i in 0..count {
        let iid = read_guid(nt_types::wide(field!(entry(i), MultiQi.iid).read()));
        match base::qi(obj, &iid) {
            Ok(p) => {
                field!(entry(i), MultiQi.itf).write(nt_types::narrow(p));
                field!(entry(i), MultiQi.hr).write(hr::S_OK);
                ok += 1;
            }
            Err(e) => field!(entry(i), MultiQi.hr).write(e),
        }
    }
    base::release(obj);
    if ok == count {
        hr::S_OK
    } else if ok == 0 {
        hr::E_NOINTERFACE
    } else {
        hr::CO_S_NOTALLINTERFACES
    }
}
