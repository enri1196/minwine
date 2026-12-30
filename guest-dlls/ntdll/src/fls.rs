//! Fiber-local storage in ntdll (`RtlFls*`, M6): moved here from
//! kernelbase (M4), as Windows 10 has it, so threads can run their FLS
//! callbacks when they end ([`crate::thread::RtlExitUserThread`]).
//!
//! The callbacks are process-wide, one per index. Each thread's values are
//! an array behind `TEB.FlsData`, allocated on its first `RtlFlsSetValue`.
//! Every live array is listed, so `RtlFlsFree` clears its index in all of
//! them (running the callback on each value, on the calling thread, as
//! Windows does).
//!
//! A value goes to one callback, that of `RtlFlsFree` or that of the thread's end,
//! and no callback runs with anything held (D1425, native runs A13 and A14):
//! - `RtlFlsFree` takes the values out of the arrays and calls the callback for each.
//!   Until none is left the index is still good, so that a callback can set
//!   a value, and nobody gets it from `RtlFlsAlloc`. It waits for a callback
//!   of the index that a thread's end runs: nothing of the program's runs for the index
//!   after it returns.
//! - A thread's end leaves the value where it is while its callback runs,
//!   and drops what the callback set there.

use core::ffi::c_void;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use guest_common::field;
use guest_common::ptr::{FnPtr, GuestFn};
use guest_common::sync::SpinLock;
use nt_types::NtStatus;
use nt_types::abi::Teb;

use crate::heap::HeapBlock;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::sync;

/// `FLS_MAXIMUM_AVAILABLE` (10.0.19045).
pub const FLS_SLOTS: usize = 4080;

/// A value of the program's.
type Value = GuestPtr<c_void>;

/// `PFLS_CALLBACK_FUNCTION`.
type Callback = extern "system" fn(Value);

nt_types::abi_struct! {
    #[layout(size = 32640, no_padding)]
    /// A thread's values, one per index: a process-heap block (made zeroed)
    /// behind `TEB.FlsData`, whose size a program can see in a heap walk
    /// (D688 rule 3). `RtlFlsFree` clears an index in every thread's array, so
    /// it is reached only through element projections (D688 rule 1).
    #[repr(C)]
    pub struct FlsArray {
        /// In the place of index 0, which is never handed out: a [`Link`].
        link: u64 = 0,
        values: [u64; FLS_SLOTS - 1] = 8,
    }
}

type ArrayPtr = GuestPtr<FlsArray>;

/// The value for index `i` in the array `a`.
fn value(a: ArrayPtr, i: usize) -> GuestPtr<Value> {
    let values = GuestSlice::from(field!(a, FlsArray.values));
    assert!((1..FLS_SLOTS).contains(&i));
    values.ptr().add(i - 1).cast()
}

/// What an array says besides its values: the next one in the list of the live
/// threads' arrays, and the index whose callback the thread's end is running
/// (0 for none), in the bits above every address.
#[derive(Clone, Copy)]
struct Link(u64);

impl Link {
    const INDEX_SHIFT: u32 = 48;

    fn new(next: ArrayPtr, running: usize) -> Link {
        Link(next.addr() | (running as u64) << Link::INDEX_SHIFT) // raw-address: the pointer shares the word with a count
    }

    fn next(self) -> ArrayPtr {
        ArrayPtr::new(self.0 & ((1 << Link::INDEX_SHIFT) - 1)) // raw-address: the pointer shares the word with a count
    }

    fn running(self) -> usize {
        (self.0 >> Link::INDEX_SHIFT) as usize
    }
}

fn link(a: ArrayPtr) -> Link {
    Link(field!(a, FlsArray.link).read())
}

fn set_link(a: ArrayPtr, l: Link) {
    field!(a, FlsArray.link).write(l.0);
}

/// The arrays of the live threads, by the first one; the lock of their links
/// and of who takes a value out of an array.
static ARRAYS: SpinLock<Arrays> = SpinLock::new(Arrays { first: GuestPtr::null() });

struct Arrays {
    first: ArrayPtr,
}

impl Arrays {
    fn all(&self) -> impl Iterator<Item = ArrayPtr> {
        let some = |a: ArrayPtr| (!a.is_null()).then_some(a);
        core::iter::successors(some(self.first), move |&a| some(link(a).next()))
    }

    fn add(&mut self, a: ArrayPtr) {
        set_link(a, Link::new(self.first, 0));
        self.first = a;
    }

    fn remove(&mut self, a: ArrayPtr) {
        let next = link(a).next();
        if self.first == a {
            self.first = next;
        } else if let Some(before) = self.all().find(|&b| link(b).next() == a) {
            set_link(before, Link::new(next, link(before).running()));
        }
    }

    /// Take the values for index `i` out of the arrays, as many as `out` has
    /// room for.
    fn take(&mut self, i: usize, out: &mut [Value]) -> Taken {
        let mine = my_array();
        let mut n = 0;
        let mut runs = false;
        for a in self.all() {
            if link(a).running() == i {
                // This thread's own callback goes on after this call; one of a thread
                // that an exit has ended never does.
                runs |= a != mine && !crate::exit::alone();
                continue;
            }
            if value(a, i).load().is_null() {
                continue;
            }
            if n == out.len() {
                break;
            }
            out[n] = value(a, i).swap(GuestPtr::null());
            n += usize::from(!out[n].is_null());
        }
        match (n, runs) {
            (0, true) => Taken::Runs,
            (0, false) => Taken::Nothing,
            _ => Taken::Values(n),
        }
    }
}

enum Taken {
    /// This many.
    Values(usize),
    /// None, but a callback for one still runs.
    Runs,
    Nothing,
}

/// How far an index is from [`RtlFlsAlloc`] to the end of [`RtlFlsFree`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Free,
    Open,
    /// `RtlFlsFree` runs the callbacks. Values can still be set.
    Closing,
    /// `RtlFlsFree` has found no more values: setting one fails.
    Closed,
}

/// An index's word: the callback (0 for none) in the low 48 bits, more than an
/// address has; how often the index was handed out, in 14 bits, so that a
/// thread can tell its index from the next one of the same number; and the
/// [`Stage`] in the top two.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Index(u64);

impl Index {
    const TURN_SHIFT: u32 = 48;
    const STAGE_SHIFT: u32 = 62;
    const CALLBACK: u64 = (1 << Index::TURN_SHIFT) - 1;
    const TURN: u64 = (1 << Index::STAGE_SHIFT) - 1 - Index::CALLBACK;

    fn stage(self) -> Stage {
        match self.0 >> Index::STAGE_SHIFT {
            0 => Stage::Free,
            1 => Stage::Open,
            2 => Stage::Closing,
            _ => Stage::Closed,
        }
    }

    fn at(self, stage: Stage) -> Index {
        Index(self.0 & (Index::CALLBACK | Index::TURN) | (stage as u64) << Index::STAGE_SHIFT)
    }

    /// Handed out, with `callback`.
    fn opened(self, callback: FnPtr<Callback>) -> Index {
        let turn = (self.0 & Index::TURN).wrapping_add(1 << Index::TURN_SHIFT) & Index::TURN;
        Index(turn | callback.addr()).at(Stage::Open) // raw-address: the callback shares the word with a count
    }

    fn callback(self) -> Option<GuestFn<Callback>> {
        FnPtr::new(self.0 & Index::CALLBACK).get() // raw-address: the callback shares the word with a count
    }

    /// Can values be set and got?
    fn is_good(self) -> bool {
        matches!(self.stage(), Stage::Open | Stage::Closing)
    }

    /// Are these two of one `RtlFlsAlloc`?
    fn is_same(self, other: Index) -> bool {
        self.at(Stage::Free) == other.at(Stage::Free)
    }
}

static INDEXES: [AtomicU64; FLS_SLOTS] = [const { AtomicU64::new(0) }; FLS_SLOTS];

/// Counts the callbacks of ending threads that ended while an `RtlFlsFree` of their
/// index went on, which waits for that.
static ENDED: AtomicU32 = AtomicU32::new(0);

fn ended() -> GuestPtr<u32> {
    GuestPtr::new(ENDED.as_ptr() as u64) // raw-address: where the static is
}

/// Index `i`, if it is one that can be handed out.
fn index(i: u32) -> Option<&'static AtomicU64> {
    INDEXES.get(i as usize).filter(|_| i != 0)
}

fn load(word: &AtomicU64) -> Index {
    Index(word.load(Ordering::SeqCst))
}

fn store(word: &AtomicU64, to: Index) {
    word.store(to.0, Ordering::SeqCst);
}

/// The calling thread's array, NULL before its first value.
fn my_array() -> ArrayPtr {
    ArrayPtr::new(nt_types::wide(field!(ptr::this_teb(), Teb.fls_data).read())) // raw-address: the TEB's layout has numbers
}

/// The calling thread's array, made and listed if it has none; `None` without
/// memory.
fn my_array_made() -> Option<ArrayPtr> {
    let mine = my_array();
    if !mine.is_null() {
        return Some(mine);
    }
    let block = HeapBlock::new_zeroed(size_of::<FlsArray>() as u64)?;
    let array: ArrayPtr = block.start();
    // The thread's (its TEB's) until `FLS_FREE`.
    field!(ptr::this_teb(), Teb.fls_data).write(nt_types::narrow(block.into_raw()));
    ARRAYS.lock().add(array);
    Some(array)
}

/// `NTSTATUS RtlFlsAlloc(PFLS_CALLBACK_FUNCTION Callback, PULONG FlsIndex)`: index 0 is never
/// handed out.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFlsAlloc(callback: FnPtr<Callback>, index: GuestPtr<u32>) -> NtStatus {
    // A fault here takes no index.
    index.write(index.read());
    for (i, word) in INDEXES.iter().enumerate().skip(1) {
        let free = load(word);
        if free.stage() == Stage::Free
            && word.compare_exchange(free.0, free.opened(callback).0, Ordering::SeqCst, Ordering::Relaxed).is_ok()
        {
            index.write(i as u32);
            return NtStatus::SUCCESS;
        }
    }
    NtStatus::NO_MEMORY
}

/// `NTSTATUS RtlFlsFree(ULONG FlsIndex)`: the index is cleared in every
/// thread, the callback running for each value that was set.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFlsFree(i: u32) -> NtStatus {
    let Some(word) = index(i) else { return NtStatus::INVALID_PARAMETER };
    let open = load(word);
    // One thread frees it.
    if open.stage() != Stage::Open
        || word.compare_exchange(open.0, open.at(Stage::Closing).0, Ordering::SeqCst, Ordering::Relaxed).is_err()
    {
        return NtStatus::INVALID_PARAMETER;
    }
    let mut taken = [GuestPtr::null(); 16];
    loop {
        let seen = ended().load();
        let found = ARRAYS.lock().take(i as usize, &mut taken);
        match found {
            Taken::Values(n) => {
                store(word, open.at(Stage::Closing));
                if let Some(callback) = open.callback() {
                    taken[..n].iter().for_each(|&v| callback.call((v,)));
                }
            }
            Taken::Runs => sync::wait_changed(ended(), seen),
            // A value that a thread sets just now is found the next time, or
            // the thread takes it back.
            Taken::Nothing if load(word).stage() != Stage::Closed => store(word, open.at(Stage::Closed)),
            Taken::Nothing => break,
        }
    }
    store(word, open.at(Stage::Free));
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlFlsGetValue(ULONG FlsIndex, PVOID *FlsData)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFlsGetValue(i: u32, out: GuestPtr<Value>) -> NtStatus {
    if !index(i).is_some_and(|word| load(word).is_good()) {
        return NtStatus::INVALID_PARAMETER;
    }
    let mine = my_array();
    out.write(if mine.is_null() { GuestPtr::null() } else { value(mine, i as usize).load() });
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlFlsSetValue(ULONG FlsIndex, PVOID FlsData)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFlsSetValue(i: u32, v: Value) -> NtStatus {
    let Some(word) = index(i) else { return NtStatus::INVALID_PARAMETER };
    let before = load(word);
    if !before.is_good() {
        return NtStatus::INVALID_PARAMETER;
    }
    let Some(mine) = my_array_made() else { return NtStatus::NO_MEMORY };
    let at = value(mine, i as usize);
    at.store(v);
    // Freed meanwhile, the index may have been searched before the value was
    // there; one that `RtlFlsFree` has taken out was set in time.
    let now = load(word);
    let freed = !now.is_good() || !now.is_same(before);
    if freed && !v.is_null() && at.compare_exchange(v, GuestPtr::null()) {
        return NtStatus::INVALID_PARAMETER;
    }
    NtStatus::SUCCESS
}

/// `RtlProcessFlsData` flags: run the callbacks, free the array.
pub const FLS_RUN_CALLBACKS: u32 = 1;
pub const FLS_FREE: u32 = 2;

/// `VOID RtlProcessFlsData(PVOID FlsData, ULONG Flags)`: run the callbacks
/// for the values in `FlsData` (a thread's array) and/or free it.
#[unsafe(no_mangle)]
pub extern "system" fn RtlProcessFlsData(array: ArrayPtr, flags: u32) {
    if array.is_null() {
        return;
    }
    if flags & FLS_RUN_CALLBACKS != 0 {
        run_callbacks(array);
    }
    if flags & FLS_FREE != 0 {
        ARRAYS.lock().remove(array);
        if my_array() == array {
            field!(ptr::this_teb(), Teb.fls_data).write(0);
        }
        drop(HeapBlock::from_ptr(array));
    }
}

fn run_callbacks(array: ArrayPtr) {
    // A callback that ends its thread does not run again for the same value.
    let running = link(array).running();
    if running != 0 {
        end_callback(array, running);
    }
    for i in 1..FLS_SLOTS {
        if value(array, i).load().is_null() {
            continue;
        }
        if let Some((callback, v)) = begin_callback(array, i) {
            callback.call((v,));
            end_callback(array, i);
        }
    }
}

/// The callback to run for the value of index `i`, which stays there
/// meanwhile, unless `RtlFlsFree` has taken it.
fn begin_callback(array: ArrayPtr, i: usize) -> Option<(GuestFn<Callback>, Value)> {
    let arrays = ARRAYS.lock();
    let v = value(array, i).load();
    let index = load(&INDEXES[i]);
    let callback = index.callback().filter(|_| !v.is_null() && index.stage() != Stage::Free);
    match callback {
        Some(_) => set_link(array, Link::new(link(array).next(), i)),
        None => value(array, i).store(GuestPtr::null()),
    }
    drop(arrays);
    callback.map(|callback| (callback, v))
}

fn end_callback(array: ArrayPtr, i: usize) {
    let arrays = ARRAYS.lock();
    value(array, i).store(GuestPtr::null());
    set_link(array, Link::new(link(array).next(), 0));
    drop(arrays);
    if load(&INDEXES[i]).stage() != Stage::Open {
        ended().fetch_add(1);
        sync::wake_word_all(ended());
    }
}
