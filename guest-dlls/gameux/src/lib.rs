//! Our gameux.dll (M11, D1209): `CLSID_GameExplorer`, the class a game of
//! Windows Vista's time asks at each start whether the user may play it
//! (`IGameExplorer::VerifyAccess`) and its setup registers it with.
//!
//! Windows 10 has had no Games Explorer since version 1803, and minwine has
//! no parental controls. What is left is what the callers rely on: every
//! file may be played, and a game that was registered can be updated and
//! removed ([`games`]). Nothing shows the list. Windows Server 2025 answers
//! S_OK to every call, a file that is not there and an unknown instance
//! included (native run 51756426351, D1264), so what cannot be done is
//! passed over here too.
//!
//! The object has no state of its own, so there is one, which is never freed.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod games;
mod imports;

use alloc::boxed::Box;
use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::ptr::{GuestPtr, write_ptr};
use nt_types::abi::{Guid, IClassFactoryVtbl, IGameExplorer2Vtbl, IGameExplorerVtbl, IUnknownVtbl};
use nt_types::{Ptr, narrow, wide};

use games::{GIS_ALL_USERS, GIS_CURRENT_USER};
use imports::{self as k, ProcessHeap};

guest_common::explicit_allocators_only!();
guest_common::dll_entry!();

const S_OK: u32 = 0;
const S_FALSE: u32 = 1;
const E_NOINTERFACE: u32 = 0x8000_4002;
const E_POINTER: u32 = 0x8000_4003;
const E_FAIL: u32 = 0x8000_4005;
const E_OUTOFMEMORY: u32 = 0x8007_000E;
const E_INVALIDARG: u32 = 0x8007_0057;
const CLASS_E_NOAGGREGATION: u32 = 0x8004_0110;
const CLASS_E_CLASSNOTAVAILABLE: u32 = 0x8004_0111;

const fn guid(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Guid {
    Guid { data1, data2, data3, data4 }
}

const OLE: [u8; 8] = [0xC0, 0, 0, 0, 0, 0, 0, 0x46];
const IID_IUNKNOWN: Guid = guid(0, 0, 0, OLE);
const IID_ICLASSFACTORY: Guid = guid(1, 0, 0, OLE);
const CLSID_GAMEEXPLORER: Guid = guid(0x9A5E_A990, 0x3034, 0x4D6F, [0x91, 0x28, 0x01, 0xF3, 0xC6, 0x10, 0x22, 0xBC]);
const IID_IGAMEEXPLORER: Guid = guid(0xE7B2_FB72, 0xD728, 0x49B3, [0xA5, 0xF2, 0x18, 0xEB, 0xF5, 0xF1, 0x34, 0x9E]);
const IID_IGAMEEXPLORER2: Guid = guid(0x8687_4AA7, 0xA1ED, 0x450D, [0xA7, 0xEB, 0xB8, 0x9E, 0x20, 0xB2, 0xFF, 0xF3]);

/// `HRESULT_FROM_WIN32`.
fn from_win32(e: u32) -> u32 {
    if e == 0 { E_FAIL } else { 0x8007_0000 | (e & 0xFFFF) }
}

// ------------------------------------------------------------ the game definition

/// Whether the file at `path` holds a game definition, resource `__GDF_XML`
/// of type `DATA` in the default language. The rating in it has no reader
/// here.
fn defined(path: u64) -> bool {
    /// `LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE`.
    const AS_DATA: u32 = 0x22;
    static DATA: [u16; 5] = [b'D' as u16, b'A' as u16, b'T' as u16, b'A' as u16, 0];
    static GDF: [u16; 10] = games::w("__GDF_XML");
    let module = k::LoadLibraryExW(path, 0, AS_DATA);
    if module == 0 {
        return false;
    }
    let found = k::FindResourceExW(module, DATA.as_ptr() as u64, GDF.as_ptr() as u64, 0) != 0;
    k::FreeLibrary(module);
    found
}

/// Whether the user may play the game defined in `path`: yes, as there are
/// no parental controls to say otherwise. A file without a definition and one
/// that is not there are S_OK too (`a file with no definition`, `no file`,
/// D1264); that the answer is yes there as well is inferred.
fn access(path: u64, out: u64) -> u32 {
    if path == 0 {
        return E_INVALIDARG;
    }
    if out == 0 {
        return E_POINTER;
    }
    GuestPtr::<u32>::new(out).write(1);
    S_OK
}

// ------------------------------------------------------------ IGameExplorer

extern "system" fn query_interface(_this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    if wide(out) == 0 || wide(iid) == 0 {
        return E_POINTER;
    }
    let (v1, v2) = objects();
    let o = match GuestPtr::<Guid>::new(wide(iid)).read() {
        IID_IUNKNOWN | IID_IGAMEEXPLORER => v1,
        IID_IGAMEEXPLORER2 => v2,
        _ => 0,
    };
    write_ptr(wide(out), o);
    if o != 0 { S_OK } else { E_NOINTERFACE }
}

/// The objects are never freed: nothing is counted.
extern "system" fn add_ref(_this: Ptr) -> u32 {
    2
}

extern "system" fn release(_this: Ptr) -> u32 {
    1
}

/// `HRESULT AddGame(BSTR bstrGDFBinaryPath, BSTR bstrGameInstallDirectory,
/// GAME_INSTALL_SCOPE installScope, GUID *pguidInstanceID)`. In no scope, or
/// of a file without a definition, nothing is registered and the answer is
/// S_OK all the same (D1264).
extern "system" fn add_game(_this: Ptr, gdf: Ptr, dir: Ptr, scope: u32, id: Ptr) -> u32 {
    let (gdf, dir, id) = (wide(gdf), wide(dir), wide(id));
    if gdf == 0 || dir == 0 {
        return E_INVALIDARG;
    }
    if id == 0 {
        return E_POINTER;
    }
    if !matches!(scope, GIS_CURRENT_USER | GIS_ALL_USERS) || !defined(gdf) {
        return S_OK;
    }
    let id = GuestPtr::<Guid>::new(id);
    let mut instance = id.read();
    let r = games::add(gdf, dir, scope, &mut instance);
    if r == S_OK {
        id.write(instance);
    }
    r
}

/// `HRESULT RemoveGame(GUID guidInstanceID)`: S_OK for an unknown instance
/// too (D1264).
extern "system" fn remove_game(_this: Ptr, id: Guid) -> u32 {
    games::by_instance(&id).map_or(S_OK, |g| games::remove(&g))
}

/// `HRESULT UpdateGame(GUID guidInstanceID)`: nothing of the definition is
/// kept, so there is nothing to read again; an unknown instance is S_OK too
/// (D1264).
extern "system" fn update_game(_this: Ptr, _id: Guid) -> u32 {
    S_OK
}

/// `HRESULT VerifyAccess(BSTR bstrGDFBinaryPath, BOOL *pfHasAccess)`.
extern "system" fn verify_access(_this: Ptr, gdf: Ptr, out: Ptr) -> u32 {
    access(wide(gdf), wide(out))
}

// ------------------------------------------------------------ IGameExplorer2

/// `HRESULT InstallGame(LPCWSTR binaryGDFPath, LPCWSTR installDirectory,
/// GAME_INSTALL_SCOPE installScope)`: an update when the file is registered,
/// which looks at neither the folder nor the scope (Learn). Without a folder
/// it is the file's. No file is S_OK (D1264), and so are a file without a
/// definition and no scope, as for [`add_game`] (inferred).
extern "system" fn install_game(_this: Ptr, gdf: Ptr, dir: Ptr, scope: u32) -> u32 {
    let (gdf, dir) = (wide(gdf), wide(dir));
    let scoped = matches!(scope, GIS_CURRENT_USER | GIS_ALL_USERS);
    if gdf == 0 || !scoped || !defined(gdf) || games::by_gdf(gdf).is_some() {
        return S_OK;
    }
    let mut id = Guid::default();
    if dir != 0 {
        return games::add(gdf, dir, scope, &mut id);
    }
    match games::folder_of(gdf) {
        Ok(folder) => games::add(gdf, folder.as_ptr() as u64, scope, &mut id),
        Err(e) => e,
    }
}

/// `HRESULT UninstallGame(LPCWSTR binaryGDFPath)`: S_OK for a file that is
/// not registered too, where Learn has S_FALSE (D1264).
extern "system" fn uninstall_game(_this: Ptr, gdf: Ptr) -> u32 {
    let gdf = wide(gdf);
    if gdf == 0 {
        return E_INVALIDARG;
    }
    games::by_gdf(gdf).map_or(S_OK, |g| games::remove(&g))
}

/// `HRESULT CheckAccess(LPCWSTR binaryGDFPath, BOOL *pHasAccess)`.
extern "system" fn check_access(_this: Ptr, gdf: Ptr, out: Ptr) -> u32 {
    access(wide(gdf), wide(out))
}

// ------------------------------------------------------------ the class

/// A method's address, for a vtable.
macro_rules! f {
    ($f:expr) => {
        $f as *const () as Ptr
    };
}

/// An object: its one word is its vtable's address, in either width.
struct Object(AtomicU64);

static GAME_EXPLORER: Object = Object(AtomicU64::new(0));
static GAME_EXPLORER_2: Object = Object(AtomicU64::new(0));
static FACTORY: Object = Object(AtomicU64::new(0));

impl Object {
    /// The object's address, its vtable made at the first call; 0 without
    /// memory.
    fn get<V>(&'static self, make: impl FnOnce() -> V) -> u64 {
        if self.0.load(Ordering::Acquire) == 0 {
            let Ok(v) = guest_common::try_box!(make(), ProcessHeap::new()) else { return 0 };
            let v = Box::leak(v) as *mut V as u64;
            // Another thread's stays; this copy is a few bytes, once.
            let _ = self.0.compare_exchange(0, v, Ordering::AcqRel, Ordering::Acquire);
        }
        self.0.as_ptr() as u64
    }
}

/// The addresses of the `IGameExplorer` and the `IGameExplorer2`.
fn objects() -> (u64, u64) {
    let unknown = || IUnknownVtbl { query_interface: f!(query_interface), add_ref: f!(add_ref), release: f!(release) };
    let v1 = GAME_EXPLORER.get(|| IGameExplorerVtbl {
        unknown: unknown(),
        add_game: f!(add_game),
        remove_game: f!(remove_game),
        update_game: f!(update_game),
        verify_access: f!(verify_access),
    });
    let v2 = GAME_EXPLORER_2.get(|| IGameExplorer2Vtbl {
        unknown: unknown(),
        install_game: f!(install_game),
        uninstall_game: f!(uninstall_game),
        check_access: f!(check_access),
    });
    (v1, v2)
}

extern "system" fn cf_query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    if wide(out) == 0 || wide(iid) == 0 {
        return E_POINTER;
    }
    let known = matches!(GuestPtr::<Guid>::new(wide(iid)).read(), IID_IUNKNOWN | IID_ICLASSFACTORY);
    write_ptr(wide(out), if known { wide(this) } else { 0 });
    if known { S_OK } else { E_NOINTERFACE }
}

/// An outer object is refused: Windows takes one (`no aggregation 00000000`,
/// D1264), but what its object does then is not observed, and this one would
/// not pass its calls on to it.
extern "system" fn cf_create_instance(this: Ptr, outer: Ptr, iid: Ptr, out: Ptr) -> u32 {
    if wide(out) == 0 {
        return E_POINTER;
    }
    write_ptr(wide(out), 0);
    if wide(outer) != 0 {
        return CLASS_E_NOAGGREGATION;
    }
    let (v1, v2) = objects();
    if v1 == 0 || v2 == 0 {
        return E_OUTOFMEMORY;
    }
    query_interface(this, iid, out)
}

extern "system" fn cf_lock_server(_this: Ptr, _lock: u32) -> u32 {
    S_OK
}

/// `HRESULT DllGetClassObject(REFCLSID, REFIID, LPVOID *)`.
#[unsafe(no_mangle)]
pub extern "system" fn DllGetClassObject(clsid: Ptr, iid: Ptr, out: Ptr) -> u32 {
    if wide(out) == 0 || wide(clsid) == 0 {
        return E_INVALIDARG;
    }
    write_ptr(wide(out), 0);
    if GuestPtr::<Guid>::new(wide(clsid)).read() != CLSID_GAMEEXPLORER {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let factory = FACTORY.get(|| IClassFactoryVtbl {
        unknown: IUnknownVtbl { query_interface: f!(cf_query_interface), add_ref: f!(add_ref), release: f!(release) },
        create_instance: f!(cf_create_instance),
        lock_server: f!(cf_lock_server),
    });
    if factory == 0 {
        return E_OUTOFMEMORY;
    }
    cf_query_interface(narrow(factory), iid, out)
}

/// `HRESULT DllCanUnloadNow(void)`: S_FALSE, always, as the objects are the
/// DLL's own memory.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> u32 {
    S_FALSE
}
