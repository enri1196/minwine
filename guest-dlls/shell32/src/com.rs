//! What shell32's COM objects share (D1343): the interfaces that a program
//! holds them by, their method tables and `QueryInterface`'s small parts.
//!
//! An object is a block that the program may hold, so it is reached only
//! through `GuestPtr`s. A program's pointer to it has the interface's type
//! (`GuestPtr<IShellFolder>`); the DLL's own type for the object
//! ([`ShellItem`](crate::idl::ShellItem), `Folder`, `Enumerator`, `ShellLink`)
//! has its methods.

use guest_common::atomic::Atomic;
use nt_types::abi::Guid;
use shell::hr;

pub use guest_common::com::{IPropertyStore, IUnknown};

use crate::imports::CoTaskBlock;
use crate::ptr::{GuestPtr, Pod};

/// `IShellItem` (`shobjidl_core.h`), an object of shell32's or a program's.
pub enum IShellItem {}
/// `IShellFolder` (`shobjidl_core.h`).
pub enum IShellFolder {}
/// `IEnumIDList` (`shobjidl_core.h`).
pub enum IEnumIDList {}
/// `IShellLinkW` (`shobjidl_core.h`).
pub enum IShellLinkW {}
/// `IShellLinkA` (`shobjidl_core.h`).
pub enum IShellLinkA {}
/// `IPersistFile` (`objidl.h`).
pub enum IPersistFile {}
/// `IClassFactory` (`unknwn.h`).
pub enum IClassFactory {}
/// `IMalloc` (`objidl.h`).
pub enum IMalloc {}

pub const E_NOINTERFACE: u32 = 0x8000_4002;

/// A GUID of OLE's own: {`data1`-0000-0000-C000-000000000046}.
pub const fn ole_guid(data1: u32) -> Guid {
    Guid { data1, data2: 0, data3: 0, data4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46] }
}

pub const IID_IUNKNOWN: Guid = ole_guid(0);

/// Does `iid` ask for the interface `id`? NULL asks for none.
pub fn asks_for(iid: GuestPtr<Guid>, id: &Guid) -> bool {
    !iid.is_null() && iid.read() == *id
}

/// What a function made, into `out`, and `S_OK`; or its error, with `out`
/// left alone.
pub fn give<T: Pod>(out: GuestPtr<T>, made: Result<T, u32>) -> u32 {
    match made {
        Ok(v) => {
            out.write(v);
            hr::S_OK
        }
        Err(h) => h,
    }
}

/// An interface's method table, in COM task memory from its first use to the
/// end of the process: `static FOLDER: Vtable<IShellFolderVtbl> =
/// Vtable::new();`.
pub struct Vtable<V>(Atomic<GuestPtr<V>>);

impl<V: Pod> Vtable<V> {
    pub const fn new() -> Vtable<V> {
        Vtable(Atomic::zero())
    }

    /// The table, NULL before the first [`get`](Self::get).
    pub fn made(&self) -> GuestPtr<V> {
        self.0.load()
    }

    /// The table, made by `make` at the first call; `None` without memory.
    pub fn get(&self, make: impl FnOnce() -> V) -> Option<GuestPtr<V>> {
        let made = self.made();
        if !made.is_null() {
            return Some(made);
        }
        let block = CoTaskBlock::new(size_of::<V>() as u64)?;
        let new = GuestPtr::<V>::new(block.addr());
        new.write(make());
        match self.0.compare_exchange(GuestPtr::null(), new) {
            // Kept for the rest of the process.
            Ok(()) => {
                block.into_raw();
                Some(new)
            }
            Err(other) => Some(other),
        }
    }
}

/// A method's address, for a method table.
macro_rules! f {
    ($f:expr) => {
        $f as *const () as nt_types::Ptr
    };
}
pub(crate) use f;
