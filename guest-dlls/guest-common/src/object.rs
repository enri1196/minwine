//! COM objects a guest DLL implements, and calls through the interfaces of
//! others (D1318).
//!
//! - [`Com`]: an owned interface pointer: `Release` on drop, `AddRef` on
//!   clone.
//! - [`invoke!`](crate::invoke): a method call through an interface pointer,
//!   by the name the vtable structure gives it.
//! - [`Class`]: the state of a counted object, in one block of the DLL's
//!   heap with a vtable pointer per interface before it; [`create`] makes
//!   one, [`Shared`] is an owned pointer to one of the DLL's own.
//! - [`interface!`](crate::interface): one interface of a class: its
//!   methods, and its vtable, whose slots are checked against the SDK's
//!   vtable structure when the DLL is compiled.
//! - [`Enum`]: `IEnumXXX` over a list, by an [`Item`]'s rules.
//!
//! The rules that make a Rust reference to such a block sound (D1319, an
//! exception to D688's rule 1):
//!
//! 1. The heads are the program's to overwrite: they are in a cell
//!    ([`ptr::Heads`]) that Rust never reads. The reference count is an
//!    atomic, and a class is `Sync`: what changes in it is behind a lock or
//!    an atomic, what is not does not change.
//! 2. There is no `&mut` to a block. What a class does at the end, it does
//!    in [`Class::end`], with a `&self`; its fields are dropped after that,
//!    when nobody can reach the block any more.
//! 3. A `&Object` is borrowed from a [`Shared`], a counted reference: a
//!    method holds one from its first line to its last ([`Called`], which
//!    [`interface!`](crate::interface) makes), so the object outlives what
//!    the program does in a callback, the release of its last pointer
//!    included. So does the object that aggregates it (D1481).
//! 4. What only knows an object, without a reference, has a [`Weak`], which
//!    `end` clears: never an address.
//!
//! An object can be aggregated: its class then answers `outer`, and its
//! first interface is [`inner_vtable`], the `IUnknown` that does not
//! delegate. The object that aggregates it gives its interfaces out in
//! `part`.

use core::alloc::Allocator;
use core::marker::PhantomData;
use core::num::NonZeroU64;
use core::ops::Deref;
use core::sync::atomic::{AtomicU32, Ordering};
use core::{fmt, mem};

use nt_types::abi::IUnknownVtbl;
use nt_types::{Ptr, narrow, wide};

use crate::com::{self, Enumerator, IUnknown, Identified};
use crate::ptr::{self, Arg32, Arg64, GuestFn, GuestPtr, GuestSlice, Heads, VTable, vtbl};
use crate::sync::SpinLock;

/// A method's answer: a success code, or a failed `HRESULT`.
pub type Answer = Result<u32, u32>;
/// `S_OK`.
pub const OK: Answer = Ok(0);
/// `S_FALSE`.
pub const FALSE: Answer = Ok(1);

const E_NOINTERFACE: u32 = 0x8000_4002;
const E_POINTER: u32 = 0x8000_4003;
const E_OUTOFMEMORY: u32 = 0x8007_000E;
const E_INVALIDARG: u32 = 0x8007_0057;

/// `IID_IUnknown`.
pub const IID_IUNKNOWN: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];

/// The `HRESULT` of an [`Answer`].
pub fn code(r: Answer) -> u32 {
    match r {
        Ok(c) | Err(c) => c,
    }
}

/// An `HRESULT` as an [`Answer`].
pub fn check(hr: u32) -> Answer {
    if hr & 0x8000_0000 != 0 { Err(hr) } else { Ok(hr) }
}

pub fn read_guid(p: u64) -> [u8; 16] {
    GuestPtr::<[u8; 16]>::new(p).read()
}

pub fn write_guid(p: u64, g: &[u8; 16]) {
    GuestPtr::<[u8; 16]>::new(p).write(*g);
}

// ------------------------------------------------------------ calls

/// An argument of a method call: a `u64` is an address or a handle, and
/// pointer-sized; a genuinely 64-bit number is an [`Arg64`].
pub trait Arg {
    type Raw: Arg32;
    fn raw(self) -> Self::Raw;
}
impl Arg for u64 {
    type Raw = Ptr;
    fn raw(self) -> Ptr {
        narrow(self)
    }
}
impl Arg for &Com {
    type Raw = Ptr;
    fn raw(self) -> Ptr {
        narrow(self.addr())
    }
}
macro_rules! arg {
    ($($t:ty),*) => { $(impl Arg for $t {
        type Raw = $t;
        fn raw(self) -> $t {
            self
        }
    })* };
}
arg!(u32, i32, u16, Arg64);

/// The arguments after `this`.
pub trait Args {
    /// Call the method at `f` of the object `this`.
    fn call(self, f: u64, this: u64) -> u32;
}
macro_rules! args {
    ($($t:ident $v:ident),*) => {
        impl<$($t: Arg),*> Args for ($($t,)*) {
            fn call(self, f: u64, this: u64) -> u32 {
                let ($($v,)*) = self;
                GuestFn::<extern "system" fn(Ptr, $($t::Raw),*) -> u32>::new(f).call((narrow(this), $($v.raw()),*))
            }
        }
    };
}
args!();
args!(A a);
args!(A a, B b);
args!(A a, B b, C c);
args!(A a, B b, C c, D d);
args!(A a, B b, C c, D d, E e);
args!(A a, B b, C c, D d, E e, F f);
args!(A a, B b, C c, D d, E e, F f, G g);
args!(A a, B b, C c, D d, E e, F f, G g, H h);
args!(A a, B b, C c, D d, E e, F f, G g, H h, I i);
args!(A a, B b, C c, D d, E e, F f, G g, H h, I i, J j);

/// `invoke!(object, IStreamVtbl.read(buf, n, out))`: the method's result, an
/// [`Answer`]. `object` is an address or a [`Com`]'s; the arguments are
/// [`Arg`]s.
#[macro_export]
macro_rules! invoke {
    ($obj:expr, $vt:ident . $m:ident ( $($a:expr),* $(,)? )) => {
        $crate::object::check($crate::object::Args::call(
            ($($a,)*),
            $crate::nt_types::wide($crate::field!($crate::ptr::vtbl::<$vt>($obj), $vt.$m).read()),
            $obj,
        ))
    };
}

pub fn add_ref(obj: u64) -> u32 {
    ().call(wide(crate::field!(vtbl::<IUnknownVtbl>(obj), IUnknownVtbl.add_ref).read()), obj)
}

pub fn release(obj: u64) -> u32 {
    ().call(wide(crate::field!(vtbl::<IUnknownVtbl>(obj), IUnknownVtbl.release).read()), obj)
}

/// An owned interface pointer.
pub struct Com(NonZeroU64);

impl Com {
    /// Take over the reference `p` holds; `None` for NULL.
    pub fn from_raw(p: u64) -> Option<Com> {
        NonZeroU64::new(p).map(Com)
    }

    /// Another reference to the caller's `p`; `None` for NULL.
    pub fn of(p: u64) -> Option<Com> {
        let c = NonZeroU64::new(p)?;
        add_ref(p);
        Some(Com(c))
    }

    pub fn addr(&self) -> u64 {
        self.0.get()
    }

    /// Hand the reference to someone else.
    pub fn into_raw(self) -> u64 {
        let p = self.addr();
        mem::forget(self);
        p
    }

    /// Give the reference to the program, in its out-parameter.
    pub fn give(self, out: u64) {
        ptr::write_ptr(out, self.into_raw());
    }

    pub fn query(&self, iid: &[u8; 16]) -> Result<Com, u32> {
        query(self.addr(), iid)
    }
}

/// `obj->QueryInterface(iid)`.
pub fn query(obj: u64, iid: &[u8; 16]) -> Result<Com, u32> {
    let mut out: Ptr = 0;
    let mut iid = *iid;
    crate::invoke!(obj, IUnknownVtbl.query_interface(ptr::addr_of(&mut iid), ptr::addr_of(&mut out)))?;
    Com::from_raw(wide(out)).ok_or(E_NOINTERFACE)
}

/// Whether two interface pointers are of one object (COM's identity rule).
pub fn same_object(a: u64, b: u64) -> bool {
    a == b
        || match (query(a, &IID_IUNKNOWN), query(b, &IID_IUNKNOWN)) {
            (Ok(a), Ok(b)) => a.addr() == b.addr(),
            _ => false,
        }
}

/// Call a function that gives an interface pointer in its last argument.
pub fn received(f: impl FnOnce(u64) -> Answer) -> Result<Com, u32> {
    let mut out: Ptr = 0;
    f(ptr::addr_of(&mut out))?;
    Com::from_raw(wide(out)).ok_or(E_POINTER)
}

impl Clone for Com {
    fn clone(&self) -> Com {
        add_ref(self.addr());
        Com(self.0)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        release(self.addr());
    }
}

impl fmt::Debug for Com {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Com({:#x})", self.0)
    }
}

// ------------------------------------------------------------ objects

/// The state of an object.
pub trait Class: Sync + Sized + 'static {
    /// One vtable address per interface: `[Ptr; N]`.
    type Heads: Copy + Sync + 'static;
    type Heap: Allocator + Default;
    fn heads() -> Self::Heads;
    /// Which interface `iid` is; `IUnknown`, the first, is known already.
    fn find(&self, iid: &[u8; 16]) -> Option<usize>;
    /// The controlling `IUnknown` of an aggregated object, or 0. It calls
    /// nothing of the program's: `AddRef` and `Release` ask it.
    fn outer(&self) -> u64 {
        0
    }
    /// Whether a method holds the outer object while it runs ([`Called`]).
    const HOLDS_OUTER: bool = true;
    /// Interface `iid`, which `find` does not know, of an object that this one
    /// aggregates (D1482). A failure is what the program gets.
    ///
    /// The `Com<IUnknown>` holds a pointer to the interface `iid`, whose type
    /// nobody here knows: whoever calls this hands it out as that interface
    /// and nothing else, and does not compare it to tell objects apart.
    fn part(&self, _iid: &com::Guid) -> Result<com::Com<IUnknown>, u32> {
        Err(E_NOINTERFACE)
    }
    /// The last reference is gone: what the object still has to do, instead
    /// of a `Drop`, which would have a `&mut` while the program's code runs.
    /// It clears every [`Weak`] to the object. The fields are dropped after
    /// it.
    fn end(&self) {}
}

/// An object's block: the program's interface pointers are the addresses of
/// its heads.
#[repr(C)]
pub struct Object<T: Class> {
    heads: Heads<T::Heads>,
    refs: AtomicU32,
    state: T,
}

const HEAD: u64 = mem::size_of::<Ptr>() as u64;
/// The count while [`Class::end`] runs: what it calls may take and release
/// references, and no [`Weak`] gives one.
const ENDING: u32 = 1 << 30;

/// The address of the reference count of the block at `addr`.
fn refs_of<T: Class>(addr: u64) -> u64 {
    addr + mem::offset_of!(Object<T>, refs) as u64
}

impl<T: Class> Object<T> {
    /// Interface `i` of the object, without a new reference.
    pub fn head(&self, i: usize) -> u64 {
        core::ptr::from_ref(self) as u64 + HEAD * i as u64
    }

    /// Interface `i`, with a reference.
    pub fn interface(&self, i: usize) -> Com {
        let p = self.head(i);
        add_ref(p);
        Com(NonZeroU64::new(p).expect("an object's address"))
    }

    /// The object itself, with a reference.
    pub fn shared(&self) -> Shared<T> {
        self.refs.fetch_add(1, Ordering::Relaxed);
        Shared { addr: self.head(0), _class: PhantomData }
    }
}

impl<T: Class> Deref for Object<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.state
    }
}

/// An owned pointer to an object of the DLL's own; its references are the
/// object's, whether it is aggregated or not.
pub struct Shared<T: Class> {
    addr: u64,
    _class: PhantomData<fn() -> T>,
}

impl<T: Class> Shared<T> {
    /// Interface `i`, which takes the reference over. Not for an aggregated
    /// object's delegating interfaces.
    pub fn into_interface(self, i: usize) -> Com {
        let p = self.head(i);
        mem::forget(self);
        Com(NonZeroU64::new(p).expect("an object's address"))
    }
}

impl<T: Class> Deref for Shared<T> {
    type Target = Object<T>;
    fn deref(&self) -> &Object<T> {
        ptr::object_at(&self.addr)
    }
}

impl<T: Class> Clone for Shared<T> {
    fn clone(&self) -> Self {
        self.shared()
    }
}

impl<T: Class> Drop for Shared<T> {
    fn drop(&mut self) {
        inner_release::<T>(narrow(self.addr));
    }
}

impl<T: Class> fmt::Debug for Shared<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Shared({:#x})", self.addr)
    }
}

/// A new object with one reference.
pub fn create<T: Class>(state: T) -> Result<Shared<T>, u32> {
    let o = Object { heads: Heads::new(T::heads()), refs: AtomicU32::new(1), state };
    match ptr::object_new(o, &T::Heap::default()) {
        Ok(addr) => Ok(Shared { addr, _class: PhantomData }),
        Err(o) => {
            o.state.end();
            Err(E_OUTOFMEMORY)
        }
    }
}

/// The object whose interface `I` is `this`, with a reference of its own:
/// what a method is called with. `this` is a pointer the caller holds.
pub fn at<T: Class, const I: usize>(this: Ptr) -> Shared<T> {
    let addr = wide(this) - HEAD * I as u64;
    ptr::fetch_add_u32(refs_of::<T>(addr), 1);
    Shared { addr, _class: PhantomData }
}

/// The object of a method that runs. It and the object it is a part of stay
/// until the method is done, whatever the program's code does meanwhile. For
/// an aggregated object that is an `AddRef` and a `Release` of the program's;
/// for any other it costs nothing more than the [`Shared`]. Windows' default
/// handler takes such references; where Windows takes none, the class says so
/// with [`Class::HOLDS_OUTER`] (native run D1, 52144094260).
pub struct Called<T: Class> {
    // Let go first: the outer object's end lets go of this one's own.
    _outer: Option<Com>,
    own: Shared<T>,
}

impl<T: Class> Called<T> {
    pub fn of(own: Shared<T>) -> Called<T> {
        Called { _outer: if T::HOLDS_OUTER { Com::of(own.outer()) } else { None }, own }
    }

    /// The object whose interface `I` was called with `this`.
    pub fn at<const I: usize>(this: Ptr) -> Called<T> {
        Called::of(at::<T, I>(this))
    }
}

impl<T: Class> Deref for Called<T> {
    type Target = Object<T>;
    fn deref(&self) -> &Object<T> {
        &self.own
    }
}

impl<T: Class> fmt::Debug for Called<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Called({:?})", self.own)
    }
}

/// The controlling `IUnknown` of the object whose interface `I` is `this`,
/// or 0, and the address of its block. It takes no reference, so that the
/// counts `AddRef` and `Release` answer are the program's own.
fn controller<T: Class, const I: usize>(this: Ptr) -> (u64, Ptr) {
    let addr = wide(this) - HEAD * I as u64;
    // The caller's reference keeps the block for these lines, which call
    // nothing of the program's.
    (ptr::object_at::<Object<T>>(&addr).outer(), narrow(addr))
}

/// A pointer to an object that does not keep it: what a sink has of the
/// object that listens with it. The object's [`Class::end`] clears it.
pub struct Weak<T: Class> {
    addr: SpinLock<u64>,
    _class: PhantomData<fn() -> T>,
}

impl<T: Class> Weak<T> {
    /// One that points at nothing yet.
    pub const fn new() -> Weak<T> {
        Weak { addr: SpinLock::new(0), _class: PhantomData }
    }

    pub fn set(&self, o: &Shared<T>) {
        self.addr.with(|a| *a = o.addr);
    }

    /// The object is about to go; after this the pointer is not used again.
    pub fn clear(&self) {
        self.addr.with(|a| *a = 0);
    }

    /// The object, unless its last reference is gone.
    pub fn get(&self) -> Option<Shared<T>> {
        // The block is there while the lock is held: `clear`, which the
        // object's end calls, waits for it.
        self.addr.with(|a| {
            let refs = (*a != 0).then(|| refs_of::<T>(*a))?;
            loop {
                let n = ptr::load_u32(refs);
                if n == 0 || n >= ENDING {
                    return None;
                }
                if ptr::cas_u32(refs, n, n + 1) {
                    return Some(Shared { addr: *a, _class: PhantomData });
                }
            }
        })
    }
}

impl<T: Class> Default for Weak<T> {
    fn default() -> Weak<T> {
        Weak::new()
    }
}

impl<T: Class> fmt::Debug for Weak<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Weak")
    }
}

extern "system" fn inner_query<T: Class>(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let (iid, out) = (wide(iid), wide(out));
    // A bad pointer crashes in these lines, while nothing is held.
    if out == 0 {
        return E_POINTER;
    }
    ptr::write_ptr(out, 0);
    if iid == 0 {
        return E_INVALIDARG;
    }
    let iid = read_guid(iid);
    let o = at::<T, 0>(this);
    let i = if iid == IID_IUNKNOWN { Some(0) } else { o.find(&iid) };
    match i {
        Some(i) => o.interface(i).give(out),
        None => match o.part(&iid) {
            Ok(p) => p.give(GuestPtr::new(out)),
            Err(e) => return e,
        },
    }
    0
}

extern "system" fn inner_add_ref<T: Class>(this: Ptr) -> u32 {
    ptr::fetch_add_u32(refs_of::<T>(wide(this)), 1) + 1
}

extern "system" fn inner_release<T: Class>(this: Ptr) -> u32 {
    // By its address: with the count goes the right to a reference.
    let refs = refs_of::<T>(wide(this));
    let n = ptr::fetch_add_u32(refs, u32::MAX) - 1;
    if n == 0 {
        ptr::store_u32(refs, ENDING);
        // Not dropped: it stands for the count above.
        let last = mem::ManuallyDrop::new(Shared::<T> { addr: wide(this), _class: PhantomData });
        last.end();
        ptr::object_free::<Object<T>, T::Heap>(wide(this), &T::Heap::default());
    }
    n
}

/// `QueryInterface` of interface `I`.
pub extern "system" fn query_interface<T: Class, const I: usize>(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    match controller::<T, I>(this) {
        (0, own) => inner_query::<T>(own, iid, out),
        (outer, _) => match crate::invoke!(outer, IUnknownVtbl.query_interface(wide(iid), wide(out))) {
            Ok(c) | Err(c) => c,
        },
    }
}

/// `AddRef` of interface `I`.
pub extern "system" fn add_reference<T: Class, const I: usize>(this: Ptr) -> u32 {
    match controller::<T, I>(this) {
        (0, own) => inner_add_ref::<T>(own),
        (outer, _) => add_ref(outer),
    }
}

/// `Release` of interface `I`.
pub extern "system" fn release_reference<T: Class, const I: usize>(this: Ptr) -> u32 {
    match controller::<T, I>(this) {
        (0, own) => inner_release::<T>(own),
        (outer, _) => release(outer),
    }
}

struct Inner<T>(PhantomData<T>);
impl<T: Class> Inner<T> {
    const VT: &'static VTable<3> =
        &VTable([inner_query::<T> as *const (), inner_add_ref::<T> as *const (), inner_release::<T> as *const ()]);
}

/// The vtable of an object's own `IUnknown`, the first interface of a class
/// that can be aggregated or has no other.
pub fn inner_vtable<T: Class>() -> Ptr {
    Inner::<T>::VT.addr()
}

/// One interface of a [`Class`]:
///
/// ```ignore
/// interface! {
///     /// The storage's `IStorage`.
///     Storage: IStorageVtbl for Store[0] {
///         fn create_stream(s, name: P, mode: u32, r1: u32, r2: u32, out: P) { ...; OK }
///         ...
///     }
/// }
/// ```
///
/// Each method is `s` (the [`Object`], which it holds a reference to while
/// it runs) and its arguments: `P` is a pointer,
/// which the body gets as a `u64`, and `H` a handle; any other type is as
/// written. The body is an [`Answer`], or with `-> P` after the arguments the
/// pointer that the method returns. The methods after `IUnknown`'s must be
/// all of the structure's, in its order (`fn read = sequential.read(...)` for
/// one in a structure within it). `Storage::vtable()` is the vtable's address.
#[macro_export]
macro_rules! interface {
    ($(#[$m:meta])* $vis:vis $name:ident: $vt:ident for $class:ty[$i:literal] {
        $( $(#[$fm:meta])* fn $f:ident $(= $in:ident.$slot:ident)? ($s:ident $(, $a:ident: $t:tt)* $(,)?) $(-> $ret:tt)? $body:block )*
    }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug)]
        $vis struct $name;
        impl $name {
            $(
                $(#[$fm])*
                #[allow(clippy::too_many_arguments)]
                extern "system" fn $f(this: $crate::nt_types::Ptr $(, $a: $crate::interface!(@raw $t))*) -> $crate::interface!(@result $($ret)?) {
                    let own = $crate::object::Called::<$class>::at::<$i>(this);
                    #[allow(unused_variables)]
                    let $s: &$crate::object::Object<$class> = &own;
                    $(let $a = $crate::interface!(@arg $t $a);)*
                    $crate::interface!(@end [$($ret)?] $body)
                }
            )*
            /// The vtable's address.
            pub fn vtable() -> $crate::nt_types::Ptr {
                static VT: $crate::ptr::VTable<{ 3 $(+ $crate::interface!(@one $f))* }> = $crate::ptr::VTable([
                    $crate::object::query_interface::<$class, $i> as *const (),
                    $crate::object::add_reference::<$class, $i> as *const (),
                    $crate::object::release_reference::<$class, $i> as *const (),
                    $($name::$f as *const (),)*
                ]);
                VT.addr()
            }
        }
        const _: () = {
            let word = ::core::mem::size_of::<$crate::nt_types::Ptr>();
            let mut n = 3;
            $(
                assert!($crate::interface!(@slot $vt, $f $(, $in.$slot)?) == n * word, concat!("the slot of ", stringify!($f)));
                n += 1;
            )*
            assert!(::core::mem::size_of::<$vt>() == n * word, "every method");
        };
    };
    (@raw P) => { $crate::nt_types::Ptr };
    (@raw H) => { $crate::nt_types::SPtr };
    (@raw $t:tt) => { $t };
    (@arg P $a:ident) => { $crate::nt_types::wide($a) };
    (@arg H $a:ident) => { $crate::nt_types::wide_s($a) };
    (@arg $t:tt $a:ident) => { $a };
    (@result) => { u32 };
    (@result $t:tt) => { $crate::interface!(@raw $t) };
    (@end [] $body:block) => {{
        #[allow(clippy::redundant_closure_call)]
        $crate::object::code((|| -> $crate::object::Answer { $body })())
    }};
    (@end [P] $body:block) => {{
        #[allow(clippy::redundant_closure_call)]
        $crate::nt_types::narrow((|| -> u64 { $body })())
    }};
    (@one $f:ident) => { 1 };
    (@slot $vt:ident, $f:ident) => { ::core::mem::offset_of!($vt, $f) };
    (@slot $vt:ident, $f:ident, $in:ident.$slot:ident) => { ::core::mem::offset_of!($vt, $in.$slot) };
}

// ------------------------------------------------------------ enumerators

/// What an [`Enum`] enumerates.
pub trait Item: Sync + 'static {
    /// The `IEnumXXX`: its IID, and what the program's array holds for each.
    type Enumerates: Enumerator;
    /// What wrong arguments of `Next` get.
    const BAD: u32 = E_INVALIDARG;
    type Heap: Allocator + Default;
    /// The element for the program, which will own what it points to.
    fn give(&self) -> Result<Element<Self>, u32>;
    /// Free what an element points to, after a later one could not be made.
    /// It is what the program's array has in its place by then: when the
    /// program changed it meanwhile, that is a block of its own, which it said
    /// is an element.
    fn undo(element: Element<Self>);
}

/// What an array for `T`s holds.
pub type Element<T> = <<T as Item>::Enumerates as Enumerator>::Element;

/// A list of items an enumerator goes through (guest-common cannot name
/// `Vec`).
pub trait List<T>: Clone + Sync + 'static {
    fn items(&self) -> &[T];
}

/// The list an object of the DLL's holds, which the enumerator's clones share.
impl<T, C: Class + AsRef<[T]>> List<T> for Shared<C> {
    fn items(&self) -> &[T] {
        (***self).as_ref()
    }
}

/// `IEnumXXX` over a list as it was when the enumerator was made.
#[derive(Debug)]
pub struct Enum<T, L> {
    list: L,
    at: AtomicU32,
    _item: PhantomData<fn() -> T>,
}

impl<T: Item, L: List<T>> Class for Enum<T, L> {
    type Heads = [Ptr; 1];
    type Heap = T::Heap;
    fn heads() -> [Ptr; 1] {
        [Self::VT.addr()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        T::Enumerates::is(iid).then_some(0)
    }
}

impl<T: Item, L: List<T>> Enum<T, L> {
    const VT: &'static VTable<7> = &VTable([
        query_interface::<Self, 0> as *const (),
        add_reference::<Self, 0> as *const (),
        release_reference::<Self, 0> as *const (),
        Self::next as *const (),
        Self::skip as *const (),
        Self::reset as *const (),
        Self::clone_out as *const (),
    ]);

    /// The enumerator, at its start.
    pub fn start(list: L) -> Result<com::Com<T::Enumerates>, u32> {
        Self::from(list, 0)
    }

    fn from(list: L, at: u32) -> Result<com::Com<T::Enumerates>, u32> {
        let new = create(Enum { list, at: AtomicU32::new(at), _item: PhantomData })?;
        let this = GuestPtr::new(new.head(0));
        mem::forget(new);
        Ok(com::Com::from_raw(this).expect("an object's address"))
    }

    /// The enumerator that `this` is a pointer to, by the caller's reference:
    /// for what calls nothing of the program's.
    fn uncounted(this: GuestPtr<T::Enumerates>) -> mem::ManuallyDrop<Shared<Self>> {
        mem::ManuallyDrop::new(Shared { addr: this.addr(), _class: PhantomData })
    }

    /// Take up to `n` items; where they begin, and how many.
    fn take(&self, n: u32) -> (usize, usize) {
        let len = self.list.items().len();
        let mut from = 0;
        let mut got = 0;
        let _ = self.at.try_update(Ordering::AcqRel, Ordering::Acquire, |at| {
            from = (at as usize).min(len);
            got = (n as usize).min(len - from);
            Some((from + got) as u32)
        });
        (from, got)
    }

    /// Put back what [`take`](Self::take) gave, unless another call has moved
    /// the enumerator since: its place is that call's then.
    fn put_back(&self, (from, got): (usize, usize)) {
        let _moved = self.at.compare_exchange((from + got) as u32, from as u32, Ordering::AcqRel, Ordering::Relaxed);
    }

    extern "system" fn next(
        this: GuestPtr<T::Enumerates>,
        n: u32,
        out: GuestPtr<Element<T>>,
        given: GuestPtr<u32>,
    ) -> u32 {
        if out.is_null() && n != 0 || given.is_null() && n != 1 {
            return T::BAD;
        }
        // Bad pointers crash in these lines, while nothing is held.
        if !given.is_null() {
            given.write(0);
        }
        let own = Self::uncounted(this);
        let left = own.list.items().len().saturating_sub(own.at.load(Ordering::Acquire) as usize);
        (0..left.min(n as usize)).for_each(|k| out.add(k).probe_write());

        // An element's making can call the program: an AddRef.
        let o = own.shared();
        let (from, got) = o.take(n);
        let places = GuestSlice::new(out, got);
        for (k, item) in o.list.items()[from..from + got].iter().enumerate() {
            match item.give() {
                Ok(element) => places.set(k, element),
                Err(e) => {
                    // Learn, IEnumConnections::Next: no entry is valid then,
                    // and none is to be released. A program that looks finds
                    // nothing.
                    for k in 0..k {
                        let element = places.get(k);
                        places.set(k, Element::<T>::default());
                        T::undo(element);
                    }
                    o.put_back((from, got));
                    return e;
                }
            }
        }
        if !given.is_null() {
            given.write(got as u32);
        }
        u32::from(got < n as usize)
    }

    extern "system" fn skip(this: GuestPtr<T::Enumerates>, n: u32) -> u32 {
        u32::from(Self::uncounted(this).take(n).1 < n as usize)
    }

    extern "system" fn reset(this: GuestPtr<T::Enumerates>) -> u32 {
        Self::uncounted(this).at.store(0, Ordering::Release);
        0
    }

    extern "system" fn clone_out(this: GuestPtr<T::Enumerates>, out: GuestPtr<GuestPtr<T::Enumerates>>) -> u32 {
        if out.is_null() {
            return T::BAD;
        }
        out.write(GuestPtr::null());
        let o = Self::uncounted(this);
        match Self::from(o.list.clone(), o.at.load(Ordering::Acquire)) {
            Ok(c) => {
                c.give(out);
                0
            }
            Err(e) => e,
        }
    }
}

mod typed;
pub use typed::*;
