//! `CLSID_GameExplorer`: its object, which has no state of its own, so that
//! there is one, and its class object. Both are the DLL's own memory and never
//! end, so nothing is counted.

use core::sync::atomic::AtomicPtr;

use guest_common::com::{IUnknown, Interface};
use nt_types::abi::{IClassFactoryVtbl, IGameExplorer2Vtbl, IGameExplorerVtbl, IUnknownVtbl};

use crate::error::HResult;
use crate::games::{Games, Scope};
use crate::text::folder_of;
use crate::{GuestPtr, Guid, definition};

/// `IGameExplorer` (`gameux.h`).
pub enum IGameExplorer {}
/// `IGameExplorer2` (`gameux.h`).
pub enum IGameExplorer2 {}
/// `IClassFactory` (`unknwn.h`).
pub enum IClassFactory {}

const fn guid(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Guid {
    Guid { data1, data2, data3, data4 }
}

const OLE: [u8; 8] = [0xC0, 0, 0, 0, 0, 0, 0, 0x46];
const IID_IUNKNOWN: Guid = guid(0, 0, 0, OLE);
const IID_ICLASSFACTORY: Guid = guid(1, 0, 0, OLE);
pub const CLSID_GAMEEXPLORER: Guid =
    guid(0x9A5E_A990, 0x3034, 0x4D6F, [0x91, 0x28, 0x01, 0xF3, 0xC6, 0x10, 0x22, 0xBC]);
const IID_IGAMEEXPLORER: Guid = guid(0xE7B2_FB72, 0xD728, 0x49B3, [0xA5, 0xF2, 0x18, 0xEB, 0xF5, 0xF1, 0x34, 0x9E]);
const IID_IGAMEEXPLORER2: Guid = guid(0x8687_4AA7, 0xA1ED, 0x450D, [0xA7, 0xEB, 0xB8, 0x9E, 0x20, 0xB2, 0xFF, 0xF3]);

// ------------------------------------------------------------ the objects

/// An object as the program sees it: it starts with the address of its method
/// table.
#[repr(C)]
struct Object<I: Interface<Vtbl: 'static>> {
    methods: AtomicPtr<I::Vtbl>,
}

impl<I: Interface<Vtbl: 'static>> Object<I> {
    const fn new(methods: &'static I::Vtbl) -> Object<I> {
        Object { methods: AtomicPtr::new(core::ptr::from_ref(methods).cast_mut()) }
    }

    /// The program's pointer to it.
    fn interface(&'static self) -> GuestPtr<I> {
        GuestPtr::new(core::ptr::from_ref(self) as u64)
    }
}

static GAME_EXPLORER: Object<IGameExplorer> = Object::new(&GameExplorer {
    unknown: Unknown { query_interface, add_ref, release },
    add_game,
    remove_game,
    update_game,
    verify_access,
});

static GAME_EXPLORER_2: Object<IGameExplorer2> = Object::new(&GameExplorer2 {
    unknown: Unknown { query_interface, add_ref, release },
    install_game,
    uninstall_game,
    check_access,
});

static FACTORY: Object<IClassFactory> = Object::new(&ClassFactory {
    unknown: Unknown { query_interface: factory_query_interface, add_ref, release },
    create_instance,
    lock_server,
});

/// Declares a method table: a function for each method, of the interface's
/// arguments after `this`, at the place that `nt_types`' table has it.
macro_rules! methods {
    ($( $(#[$doc:meta])* $table:ident($vtbl:ident) for $interface:ident {
        $( $method:ident($($arg:ty),*); )*
    } )*) => { $(
        $(#[$doc])*
        #[repr(C)]
        pub struct $table {
            unknown: Unknown<$interface>,
            $( $method: extern "system" fn(GuestPtr<$interface> $(, $arg)*) -> HResult, )*
        }

        impl Interface for $interface {
            type Vtbl = $table;
        }

        $( const _: () = assert!(core::mem::offset_of!($table, $method) == core::mem::offset_of!($vtbl, $method)); )*
        const _: () = assert!(size_of::<$table>() == size_of::<$vtbl>());
    )* };
}

/// `IUnknown`'s methods, at the start of each interface's table.
#[repr(C)]
struct Unknown<I> {
    query_interface: extern "system" fn(GuestPtr<I>, GuestPtr<Guid>, GuestPtr<GuestPtr<IUnknown>>) -> HResult,
    add_ref: extern "system" fn(GuestPtr<I>) -> u32,
    release: extern "system" fn(GuestPtr<I>) -> u32,
}

const _: () = assert!(size_of::<Unknown<IGameExplorer>>() == size_of::<IUnknownVtbl>());

methods! {
    /// `IGameExplorer`'s.
    GameExplorer(IGameExplorerVtbl) for IGameExplorer {
        add_game(GuestPtr<u16>, GuestPtr<u16>, u32, GuestPtr<Guid>);
        remove_game(Guid);
        update_game(Guid);
        verify_access(GuestPtr<u16>, GuestPtr<u32>);
    }

    /// `IGameExplorer2`'s.
    GameExplorer2(IGameExplorer2Vtbl) for IGameExplorer2 {
        install_game(GuestPtr<u16>, GuestPtr<u16>, u32);
        uninstall_game(GuestPtr<u16>);
        check_access(GuestPtr<u16>, GuestPtr<u32>);
    }

    /// `IClassFactory`'s.
    ClassFactory(IClassFactoryVtbl) for IClassFactory {
        create_instance(GuestPtr<IUnknown>, GuestPtr<Guid>, GuestPtr<GuestPtr<IUnknown>>);
        lock_server(u32);
    }
}

// ------------------------------------------------------------ IUnknown

/// Give the interface that `find` has for `iid`, or NULL and `E_NOINTERFACE`.
fn query(
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
    find: impl Fn(Guid) -> Option<GuestPtr<IUnknown>>,
) -> HResult {
    if out.is_null() || iid.is_null() {
        return HResult::E_POINTER;
    }
    let found = find(iid.read());
    out.write(found.unwrap_or(GuestPtr::null()));
    if found.is_some() { HResult::S_OK } else { HResult::E_NOINTERFACE }
}

extern "system" fn query_interface<I>(
    _this: GuestPtr<I>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> HResult {
    query(iid, out, |iid| match iid {
        IID_IUNKNOWN | IID_IGAMEEXPLORER => Some(GAME_EXPLORER.interface().cast()),
        IID_IGAMEEXPLORER2 => Some(GAME_EXPLORER_2.interface().cast()),
        _ => None,
    })
}

extern "system" fn factory_query_interface(
    this: GuestPtr<IClassFactory>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> HResult {
    query(iid, out, |iid| matches!(iid, IID_IUNKNOWN | IID_ICLASSFACTORY).then(|| this.cast()))
}

extern "system" fn add_ref<I>(_this: GuestPtr<I>) -> u32 {
    2
}

extern "system" fn release<I>(_this: GuestPtr<I>) -> u32 {
    1
}

// ------------------------------------------------------------ IGameExplorer

/// `HRESULT AddGame(BSTR bstrGDFBinaryPath, BSTR bstrGameInstallDirectory,
/// GAME_INSTALL_SCOPE installScope, GUID *pguidInstanceID)`. In no scope, or
/// of a file without a definition, nothing is registered and the answer is
/// S_OK all the same (D1264).
extern "system" fn add_game(
    _this: GuestPtr<IGameExplorer>,
    file: GuestPtr<u16>,
    folder: GuestPtr<u16>,
    scope: u32,
    instance: GuestPtr<Guid>,
) -> HResult {
    let add = || {
        if file.is_null() || folder.is_null() {
            return Err(HResult::E_INVALIDARG);
        }
        if instance.is_null() {
            return Err(HResult::E_POINTER);
        }
        let Some(scope) = Scope::given(scope).filter(|_| definition::is_in(file)) else { return Ok(()) };
        let wanted = instance.read();
        instance.write(Games::lock()?.add(file, folder, scope, wanted)?);
        Ok(())
    };
    add().into()
}

/// `HRESULT RemoveGame(GUID guidInstanceID)`: S_OK for an unknown instance
/// too (D1264).
extern "system" fn remove_game(_this: GuestPtr<IGameExplorer>, instance: Guid) -> HResult {
    let remove = || {
        let games = Games::lock()?;
        games.by_instance(&instance).map_or(Ok(()), |g| games.remove(&g))
    };
    remove().into()
}

/// `HRESULT UpdateGame(GUID guidInstanceID)`: nothing of the definition is
/// kept, so there is nothing to read again; an unknown instance is S_OK too
/// (D1264).
extern "system" fn update_game(_this: GuestPtr<IGameExplorer>, _instance: Guid) -> HResult {
    HResult::S_OK
}

/// `HRESULT VerifyAccess(BSTR bstrGDFBinaryPath, BOOL *pfHasAccess)`.
extern "system" fn verify_access(_this: GuestPtr<IGameExplorer>, file: GuestPtr<u16>, may: GuestPtr<u32>) -> HResult {
    access(file, may)
}

/// Whether the user may play the game defined in `file`: yes, as there are
/// no parental controls to say otherwise. A file without a definition and one
/// that is not there are S_OK too (`a file with no definition`, `no file`,
/// D1264); that the answer is yes there as well is inferred.
fn access(file: GuestPtr<u16>, may: GuestPtr<u32>) -> HResult {
    if file.is_null() {
        return HResult::E_INVALIDARG;
    }
    if may.is_null() {
        return HResult::E_POINTER;
    }
    may.write(1);
    HResult::S_OK
}

// ------------------------------------------------------------ IGameExplorer2

/// `HRESULT InstallGame(LPCWSTR binaryGDFPath, LPCWSTR installDirectory,
/// GAME_INSTALL_SCOPE installScope)`: an update when the file is registered,
/// which looks at neither the folder nor the scope (Learn). Without a folder
/// it is the file's. No file is S_OK (D1264), and so are a file without a
/// definition and no scope, as for [`add_game`] (inferred).
extern "system" fn install_game(
    _this: GuestPtr<IGameExplorer2>,
    file: GuestPtr<u16>,
    folder: GuestPtr<u16>,
    scope: u32,
) -> HResult {
    let install = || {
        let scope = Scope::given(scope).filter(|_| !file.is_null() && definition::is_in(file));
        let Some(scope) = scope else { return Ok(()) };
        let games = Games::lock()?;
        if games.by_file(file).is_some() {
            return Ok(());
        }
        let new = Guid::default();
        if folder.is_null() {
            games.add(file, folder_of(file)?.at(), scope, new)?;
        } else {
            games.add(file, folder, scope, new)?;
        }
        Ok(())
    };
    install().into()
}

/// `HRESULT UninstallGame(LPCWSTR binaryGDFPath)`: S_OK for a file that is
/// not registered too, where Learn has S_FALSE (D1264).
extern "system" fn uninstall_game(_this: GuestPtr<IGameExplorer2>, file: GuestPtr<u16>) -> HResult {
    let uninstall = || {
        if file.is_null() {
            return Err(HResult::E_INVALIDARG);
        }
        let games = Games::lock()?;
        games.by_file(file).map_or(Ok(()), |g| games.remove(&g))
    };
    uninstall().into()
}

/// `HRESULT CheckAccess(LPCWSTR binaryGDFPath, BOOL *pHasAccess)`.
extern "system" fn check_access(_this: GuestPtr<IGameExplorer2>, file: GuestPtr<u16>, may: GuestPtr<u32>) -> HResult {
    access(file, may)
}

// ------------------------------------------------------------ IClassFactory

/// An outer object is refused: Windows takes one (`no aggregation 00000000`,
/// D1264), but what its object does then is not observed, and this one would
/// not pass its calls on to it.
extern "system" fn create_instance(
    _this: GuestPtr<IClassFactory>,
    outer: GuestPtr<IUnknown>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> HResult {
    if out.is_null() {
        return HResult::E_POINTER;
    }
    out.write(GuestPtr::null());
    if !outer.is_null() {
        return HResult::CLASS_E_NOAGGREGATION;
    }
    query_interface(GAME_EXPLORER.interface(), iid, out)
}

extern "system" fn lock_server(_this: GuestPtr<IClassFactory>, _lock: u32) -> HResult {
    HResult::S_OK
}

/// Give the class object's interface `iid`.
pub fn factory(iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> HResult {
    factory_query_interface(FACTORY.interface(), iid, out)
}
