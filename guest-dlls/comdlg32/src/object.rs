//! What comdlg32's COM objects share (D1344): their method tables, the
//! interfaces a program asks them for, and [`Object`], a counted object with
//! one interface.

use alloc::boxed::Box;
use core::marker::PhantomData;
use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::atomic::Atomic;
use guest_common::handles::HandleTable;
use nt_types::Ptr;
use nt_types::abi::Guid;

pub use guest_common::com::{IFileDialog, IFileDialogCustomize, IPropertyStore, IShellItem, IUnknown};

use crate::imports::ProcessHeap;
use crate::ptr::{self, GuestPtr, Pod};

/// `IClassFactory` (`unknwn.h`).
pub enum IClassFactory {}
/// `IOleWindow` (`oleidl.h`).
pub enum IOleWindow {}
/// `IShellItemArray` (`shobjidl_core.h`).
pub enum IShellItemArray {}
/// `IEnumShellItems` (`shobjidl_core.h`).
pub enum IEnumShellItems {}

pub const S_OK: u32 = 0;
pub const S_FALSE: u32 = 1;
pub const E_NOINTERFACE: u32 = 0x8000_4002;
pub const E_POINTER: u32 = 0x8000_4003;
pub const E_OUTOFMEMORY: u32 = 0x8007_000E;

/// What a method answers: `S_OK` or another success, or its error.
pub type Hr = Result<u32, u32>;

/// The `HRESULT` of `r`.
pub fn hr(r: Hr) -> u32 {
    r.unwrap_or_else(|e| e)
}

const fn ole(data1: u32) -> Guid {
    Guid { data1, data2: 0, data3: 0, data4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46] }
}

pub const IID_IUNKNOWN: Guid = ole(0);
pub const IID_ICLASSFACTORY: Guid = ole(1);
pub const IID_IOLEWINDOW: Guid = ole(0x114);

pub fn read_guid(p: GuestPtr<Guid>) -> Option<Guid> {
    (!p.is_null()).then(|| p.read())
}

/// Where a method puts the object it gives: NULL there until it has one.
/// `E_POINTER` without a place for it.
pub fn cleared<T>(out: GuestPtr<GuestPtr<T>>) -> Result<GuestPtr<GuestPtr<T>>, u32> {
    given(out).inspect(|out| out.write(GuestPtr::null()))
}

/// The place for a method's answer; `E_POINTER` for NULL.
pub fn given<T>(out: GuestPtr<T>) -> Result<GuestPtr<T>, u32> {
    if out.is_null() { Err(E_POINTER) } else { Ok(out) }
}

/// An interface's method table, on the process heap from its first use to the
/// end of the process.
pub struct Vtable<V>(Atomic<GuestPtr<V>>);

impl<V: Pod> Vtable<V> {
    pub const fn new() -> Vtable<V> {
        Vtable(Atomic::zero())
    }

    /// The table, made by `make` at the first call.
    pub fn get(&self, make: impl FnOnce() -> V) -> GuestPtr<V> {
        let made = self.0.load();
        if !made.is_null() {
            return made;
        }
        let new = GuestPtr::of(Box::leak(Box::new_in(make(), ProcessHeap::new())));
        match self.0.compare_exchange(GuestPtr::null(), new) {
            Ok(()) => new,
            // Another thread made one first; this copy stays (a few bytes,
            // once).
            Err(other) => other,
        }
    }
}

/// A method table: `method_table!(IOleWindowVtbl, IOleWindow => DialogRef {
/// get_window(out: GuestPtr<Hwnd>); })` has, for each method, the function
/// that a program calls through an `IOleWindow` pointer, which calls the
/// method of that name on what `DialogRef::of` makes of the pointer.
/// `IUnknown`'s three are in every table.
macro_rules! method_table {
    ($vtbl:ident, $interface:ty => $object:ty { $( $method:ident($($arg:ident: $ty:ty),*); )* }) => {
        $vtbl {
            unknown: {
                extern "system" fn query_interface(
                    this: GuestPtr<$interface>,
                    iid: GuestPtr<Guid>,
                    out: GuestPtr<GuestPtr<IUnknown>>,
                ) -> u32 {
                    hr(<$object>::of(this).query_interface(iid, out))
                }
                extern "system" fn add_ref(this: GuestPtr<$interface>) -> u32 {
                    <$object>::of(this).add_ref()
                }
                extern "system" fn release(this: GuestPtr<$interface>) -> u32 {
                    <$object>::of(this).release()
                }
                IUnknownVtbl {
                    query_interface: query_interface as *const () as nt_types::Ptr,
                    add_ref: add_ref as *const () as nt_types::Ptr,
                    release: release as *const () as nt_types::Ptr,
                }
            },
            $( $method: {
                extern "system" fn $method(this: GuestPtr<$interface> $(, $arg: $ty)*) -> u32 {
                    hr(<$object>::of(this).$method($($arg),*))
                }
                $method as *const () as nt_types::Ptr
            }, )*
        }
    };
}
pub(crate) use method_table;

/// What a counted object with one interface holds.
pub trait Served: Sized + 'static {
    /// The interface, and its name.
    type Interface: 'static;
    const IID: Guid;

    /// The interface's method table.
    fn vtable() -> Ptr;

    /// Where the objects alive are.
    fn live() -> &'static impl Live<Self>;
}

/// The table of the objects alive of one kind. It owns them (D682 item 6): a
/// method finds its object there first, so a call after the last `Release`, or
/// a `Release` too many, finds nothing instead of freed memory.
pub type Objects<T, const N: usize> = HandleTable<Box<Object<T>, ProcessHeap>, N, GuestPtr<<T as Served>::Interface>>;

/// [`Objects`] of any size.
pub trait Live<T: Served> {
    fn insert(&self, object: Box<Object<T>, ProcessHeap>) -> Option<GuestPtr<T::Interface>>;
    fn contains(&self, o: GuestPtr<T::Interface>) -> bool;
    fn remove(&self, o: GuestPtr<T::Interface>);
}

impl<T: Served, const N: usize> Live<T> for Objects<T, N> {
    fn insert(&self, object: Box<Object<T>, ProcessHeap>) -> Option<GuestPtr<T::Interface>> {
        HandleTable::insert(self, object).ok()
    }

    fn contains(&self, o: GuestPtr<T::Interface>) -> bool {
        HandleTable::contains(self, o)
    }

    fn remove(&self, o: GuestPtr<T::Interface>) {
        HandleTable::remove(self, o);
    }
}

/// An object as the program sees it: it starts with the address of its method
/// table.
#[repr(C)]
pub struct Object<T> {
    vtbl: Ptr,
    refs: AtomicU32,
    value: T,
}

/// A program's pointer to an [`Object`], good or not: each method looks the
/// object up.
pub struct ObjectRef<T: Served>(GuestPtr<T::Interface>, PhantomData<T>);

impl<T: Served> Clone for ObjectRef<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: Served> Copy for ObjectRef<T> {}

impl<T: Served> ObjectRef<T> {
    pub fn of(this: GuestPtr<T::Interface>) -> ObjectRef<T> {
        ObjectRef(this, PhantomData)
    }

    fn object<'a>(self) -> Option<&'a Object<T>> {
        T::live().contains(self.0).then(|| ptr::leaked(self.0.cast()))
    }

    /// What the object holds; `E_POINTER` when it is not one alive.
    pub fn value<'a>(self) -> Result<&'a T, u32> {
        self.object().map(|o| &o.value).ok_or(E_POINTER)
    }

    pub fn query_interface(self, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> Hr {
        let out = given(out)?;
        let found = self.value().and_then(|_| match read_guid(iid) {
            Some(g) if g == IID_IUNKNOWN || g == T::IID => Ok(self.0.cast()),
            _ => Err(E_NOINTERFACE),
        });
        if found.is_ok() {
            self.add_ref();
        }
        out.write(found.unwrap_or(GuestPtr::null()));
        found.map(|_| S_OK)
    }

    /// The references there are then; 0 for no object.
    pub fn add_ref(self) -> u32 {
        self.object().map_or(0, |o| o.refs.fetch_add(1, Ordering::AcqRel) + 1)
    }

    pub fn release(self) -> u32 {
        let Some(o) = self.object() else { return 0 };
        let n = o.refs.fetch_sub(1, Ordering::AcqRel) - 1;
        if n == 0 {
            T::live().remove(self.0);
        }
        n
    }
}

/// A reference that comdlg32 holds to one of its own objects, released when
/// dropped.
pub struct Held<T: Served>(ObjectRef<T>);

impl<T: Served> Held<T> {
    /// A new object with this reference; `E_OUTOFMEMORY` when as many as there
    /// can be are alive.
    pub fn new(value: T) -> Result<Held<T>, u32> {
        let object = Object { vtbl: T::vtable(), refs: AtomicU32::new(1), value };
        let new = T::live().insert(Box::new_in(object, ProcessHeap::new())).ok_or(E_OUTOFMEMORY)?;
        Ok(Held(ObjectRef::of(new)))
    }

    /// One more reference to `o`; `E_POINTER` when it is not one alive.
    pub fn more(o: ObjectRef<T>) -> Result<Held<T>, u32> {
        if o.add_ref() == 0 { Err(E_POINTER) } else { Ok(Held(o)) }
    }

    pub fn object(&self) -> ObjectRef<T> {
        self.0
    }

    /// The object's interface, for the program while this reference lives.
    pub fn interface(&self) -> GuestPtr<T::Interface> {
        self.0.0
    }

    /// Hand the reference over to the program.
    pub fn into_raw(self) -> GuestPtr<T::Interface> {
        let o = self.interface();
        core::mem::forget(self);
        o
    }

    /// Hand the reference over in `out`.
    pub fn give(self, out: GuestPtr<GuestPtr<T::Interface>>) -> Hr {
        out.write(self.into_raw());
        Ok(S_OK)
    }
}

impl<T: Served> Drop for Held<T> {
    fn drop(&mut self) {
        self.0.release();
    }
}
