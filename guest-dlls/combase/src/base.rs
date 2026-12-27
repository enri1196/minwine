//! combase's shared helpers: lists, strings and each thread's state (D318,
//! D1481).

use core::iter::Chain;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicU32, Ordering};

use alloc::vec::Vec;
use com::hr;
use guest_common::com::{Com, Guid, IErrorInfo, IMessageFilter, IUnknown, Interface};
use guest_common::object::Answer;

use crate::apt::Apt;
use crate::imports::{self as k, HeapBlock, ProcessHeap};
use crate::ptr::{GuestPtr, Pod, wide_str};

// ------------------------------------------------------------ lists

/// A list without a limit, empty at first. It is behind a lock where threads
/// share it, and a reference to an object of the program's never drops while
/// that lock is held: whoever takes an element out lets go of the lock first.
#[derive(Debug)]
pub struct List<T>(Option<Vec<T, ProcessHeap>>);

impl<T> List<T> {
    pub const fn new() -> List<T> {
        List(None)
    }

    /// Without memory `x` comes back.
    pub fn push(&mut self, x: T) -> Result<(), T> {
        let all = self.0.get_or_insert_with(|| Vec::new_in(ProcessHeap::new()));
        if all.try_reserve(1).is_err() {
            return Err(x);
        }
        all.push(x);
        Ok(())
    }

    /// Take out the first element that is `wanted`.
    pub fn take(&mut self, wanted: impl FnMut(&T) -> bool) -> Option<T> {
        let i = self.iter().position(wanted)?;
        Some(self.remove(i))
    }

    /// Take out element `i`, which is there.
    pub fn remove(&mut self, i: usize) -> T {
        self.0.as_mut().expect("a list with elements").remove(i)
    }
}

impl<T> Default for List<T> {
    fn default() -> List<T> {
        List::new()
    }
}

impl<T> Deref for List<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        self.0.as_deref().unwrap_or_default()
    }
}

impl<T> DerefMut for List<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        self.0.as_deref_mut().unwrap_or_default()
    }
}

// ------------------------------------------------------------ strings

/// A NUL-terminated UTF-16 string on the heap.
#[derive(Debug)]
pub struct Wide(HeapBlock);

impl Wide {
    /// `None` without memory.
    pub fn of(units: impl Iterator<Item = u16> + Clone) -> Option<Wide> {
        HeapBlock::from_units(units).map(Wide)
    }

    pub fn ptr(&self) -> GuestPtr<u16> {
        GuestPtr::new(self.0.addr())
    }

    pub fn units(&self) -> impl Iterator<Item = u16> + Clone {
        units(self.ptr())
    }
}

/// The units of the program's string at `p`.
pub fn units(p: GuestPtr<u16>) -> impl Iterator<Item = u16> + Clone {
    wide_str(p).iter()
}

/// `before`, the text of `id` with its braces, and `after`: a key's path.
pub fn path_with(before: &str, id: &Guid, after: &str) -> impl Iterator<Item = u16> + Clone {
    let id = com::guid::format(id).into_iter().take(com::guid::TEXT_UNITS - 1);
    let path: Chain<_, _> = before.encode_utf16().chain(id);
    path.chain(after.encode_utf16())
}

// ------------------------------------------------------------ interfaces

/// The object that a success gives in its last argument; `E_NOINTERFACE` for a
/// success that gives none.
pub fn made<I: Interface>(f: impl FnOnce(GuestPtr<GuestPtr<I>>) -> Answer) -> Result<Com<I>, u32> {
    let mut out = GuestPtr::null();
    f(GuestPtr::of(&mut out))?;
    Com::from_raw(out).ok_or(hr::E_NOINTERFACE)
}

/// `table!(NAME: IStream [query_interface, add_ref, release] {
/// ISequentialStreamVtbl::read_bytes(read), … })`: the vtable of an interface
/// that `implement!` cannot make. Each function after the first three has its
/// method's type, and is at the method's place.
macro_rules! table {
    ($name:ident: $iface:ident [$query:path, $add_ref:path, $release:path] {
        $($vtbl:ident::$method:ident($f:path)),* $(,)?
    }) => {
        static $name: $crate::ptr::VTable<
            { size_of::<<$iface as guest_common::com::Interface>::Vtbl>() / size_of::<nt_types::Ptr>() },
        > = $crate::ptr::VTable([
            $query as *const (), $add_ref as *const (), $release as *const (), $( $vtbl::$method($f), )*
        ]);
        const _: () = {
            #[allow(unused_mut)]
            let mut place = 3;
            $(
                assert!(core::mem::offset_of!($vtbl, $method) == place * size_of::<nt_types::Ptr>(), stringify!($method));
                place += 1;
            )*
            let whole = size_of::<<$iface as guest_common::com::Interface>::Vtbl>();
            assert!(whole == place * size_of::<nt_types::Ptr>(), stringify!($iface));
        };
    };
}
pub(crate) use table;

// ------------------------------------------------------------ thread state

/// Each thread's state: a zeroed process-heap block found through a TLS slot,
/// which only its own thread uses. It is reached through `GuestPtr`
/// projections ([`ts`], [`ts_get`], [`ts_set`]), never a Rust reference: the
/// program's code runs between its uses.
#[repr(C)]
pub struct ThreadState {
    /// The apartment that the thread is in; the implicit MTA does not count.
    pub apt: Apt,
    /// `CoInitialize(Ex)` count.
    pub init: u32,
    /// The thread's error object (`SetErrorInfo`), a reference of its own.
    pub errinfo: GuestPtr<IErrorInfo>,
    /// `CoRegisterMessageFilter`'s filter, a reference of the thread's.
    pub filter: GuestPtr<IMessageFilter>,
    /// The calling thread of the incoming call this thread runs (0 for none
    /// or an MTA caller).
    pub caller: u32,
    /// 1 on combase's MTA worker threads.
    pub worker: u32,
    /// 1 on minwine's own DLL worker threads (`minwine_com_internal_thread`,
    /// D561): their MTA membership is not the program's.
    pub internal: u32,
    /// How many calls of its own the thread waits for.
    pub waiting: u32,
    /// `CoSwitchCallContext`'s object, which has no reference.
    pub context: GuestPtr<IUnknown>,
    /// COM's own context of the call being served, made when asked for; a
    /// reference of the thread's.
    pub call_object: GuestPtr<IUnknown>,
    /// How many calls the thread serves, one inside the other.
    pub serving: u32,
    /// The logical thread's GUID, zero until it is asked for.
    pub logical: Guid,
}

/// [`ThreadState`]'s fields, as the projections [`ts_get`] and [`ts_set`]
/// take.
pub mod ts {
    use guest_common::com::{Guid, IErrorInfo, IMessageFilter, IUnknown};
    use guest_common::field;

    use super::ThreadState;
    use crate::apt::Apt;
    use crate::ptr::GuestPtr;

    type State = GuestPtr<ThreadState>;

    pub fn apt(s: State) -> GuestPtr<Apt> {
        field!(s, ThreadState.apt)
    }
    pub fn init(s: State) -> GuestPtr<u32> {
        field!(s, ThreadState.init)
    }
    pub fn errinfo(s: State) -> GuestPtr<GuestPtr<IErrorInfo>> {
        field!(s, ThreadState.errinfo)
    }
    pub fn filter(s: State) -> GuestPtr<GuestPtr<IMessageFilter>> {
        field!(s, ThreadState.filter)
    }
    pub fn waiting(s: State) -> GuestPtr<u32> {
        field!(s, ThreadState.waiting)
    }
    pub fn context(s: State) -> GuestPtr<GuestPtr<IUnknown>> {
        field!(s, ThreadState.context)
    }
    pub fn call_object(s: State) -> GuestPtr<GuestPtr<IUnknown>> {
        field!(s, ThreadState.call_object)
    }
    pub fn serving(s: State) -> GuestPtr<u32> {
        field!(s, ThreadState.serving)
    }
    pub fn logical(s: State) -> GuestPtr<Guid> {
        field!(s, ThreadState.logical)
    }
    pub fn caller(s: State) -> GuestPtr<u32> {
        field!(s, ThreadState.caller)
    }
    pub fn worker(s: State) -> GuestPtr<u32> {
        field!(s, ThreadState.worker)
    }
    pub fn internal(s: State) -> GuestPtr<u32> {
        field!(s, ThreadState.internal)
    }
}

static SLOT: AtomicU32 = AtomicU32::new(u32::MAX);

pub fn init_tls() -> bool {
    let s = k::TlsAlloc();
    SLOT.store(s, Ordering::Relaxed);
    s != u32::MAX
}

/// This thread's state if it has one (does not make it), else NULL.
pub fn state_if_any() -> GuestPtr<ThreadState> {
    let slot = SLOT.load(Ordering::Relaxed);
    if slot == u32::MAX {
        return GuestPtr::null();
    }
    let saved = k::GetLastError();
    let state = k::TlsGetValue(slot);
    k::SetLastError(saved);
    state
}

/// This thread's state, made on first use; NULL without memory.
pub fn state() -> GuestPtr<ThreadState> {
    let there = state_if_any();
    let slot = SLOT.load(Ordering::Relaxed);
    if !there.is_null() || slot == u32::MAX {
        return there;
    }
    let saved = k::GetLastError();
    let block = HeapBlock::new_zeroed(size_of::<ThreadState>() as u64);
    // The slot owns it until `drop_state`.
    let made = GuestPtr::new(block.map_or(0, HeapBlock::into_raw));
    if !made.is_null() {
        k::TlsSetValue(slot, made);
    }
    k::SetLastError(saved);
    made
}

pub fn drop_state() {
    if let Some(block) = HeapBlock::from_raw(state_if_any().addr()) {
        k::TlsSetValue(SLOT.load(Ordering::Relaxed), GuestPtr::null());
        drop(block);
    }
}

/// A field ([`ts`]) of this thread's state; 0 if it has none.
pub fn ts_get<F: Pod + Default>(field: fn(GuestPtr<ThreadState>) -> GuestPtr<F>) -> F {
    let state = state_if_any();
    if state.is_null() { F::default() } else { field(state).read() }
}

/// Set a field ([`ts`]) of this thread's state, made on first use.
pub fn ts_set<F: Pod>(field: fn(GuestPtr<ThreadState>) -> GuestPtr<F>, v: F) {
    let state = state();
    if !state.is_null() {
        field(state).write(v);
    }
}

/// Set a field ([`ts`]) of this thread's state: what it was.
pub fn ts_replace<F: Pod + Default>(field: fn(GuestPtr<ThreadState>) -> GuestPtr<F>, v: F) -> F {
    let was = ts_get(field);
    ts_set(field, v);
    was
}
