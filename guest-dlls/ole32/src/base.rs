//! What every part of ole32 uses: vectors on the process heap, the
//! program's texts and buffers, and the lists enumerators go through.

use alloc::vec::Vec;
use core::hint::black_box;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use com::hr;
use guest_common::com::{Com, Guid, IUnknown, Identified, Interface, received};
use guest_common::field;
use guest_common::object::{self, Answer, Class, Item, Shared, inner_vtable};
use nt_types::abi::{FileTime, Teb};
use nt_types::{Ptr, wide};

use crate::imports::{self as k, CoTaskBlock, ProcessHeap};
use crate::ptr::{GuestPtr, GuestSlice, start_of, start_of_mut, this_teb};

pub const HEAP: ProcessHeap = ProcessHeap::new();
/// A vector on the process heap.
pub type Vector<T> = Vec<T, ProcessHeap>;

/// `v.push(t)`, without memory `E_OUTOFMEMORY`.
pub fn push<T>(v: &mut Vector<T>, t: T) -> Result<(), u32> {
    make_room(v)?;
    v.push(t);
    Ok(())
}

/// Room for one more, so that the `v.push(t)` that follows does not fail:
/// without memory [`push`] drops `t` where it is called, which under a lock is
/// no place for a program's object.
pub fn make_room<T>(v: &mut Vector<T>) -> Result<(), u32> {
    v.try_reserve(1).map_err(|_| hr::E_OUTOFMEMORY)
}

pub fn append<T: Copy>(v: &mut Vector<T>, s: &[T]) -> Result<(), u32> {
    v.try_reserve(s.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
    v.extend_from_slice(s);
    Ok(())
}

pub fn copied<T: Copy>(s: &[T]) -> Result<Vector<T>, u32> {
    let mut v = Vec::new_in(HEAP);
    append(&mut v, s)?;
    Ok(v)
}

pub fn zeroed(n: usize) -> Result<Vector<u8>, u32> {
    let mut v = Vec::new_in(HEAP);
    v.try_reserve_exact(n).map_err(|_| hr::E_OUTOFMEMORY)?;
    v.resize(n, 0);
    Ok(v)
}

// ------------------------------------------------------------ texts

/// Read the program's text at `p` up to its NUL, so that a bad one faults here,
/// before anything is made that nobody would free then: for the second text of
/// a call before the first is copied. How long it is, at most `max` units.
pub fn touch_units(p: GuestPtr<u16>, max: usize) -> usize {
    // Read also when nobody asks how long it is.
    black_box((0..max).take_while(|&i| p.add(i).read() != 0).count())
}

/// [`touch_units`] of a whole text, of which NULL is none.
pub fn touch_text(p: GuestPtr<u16>) -> usize {
    if p.is_null() { 0 } else { touch_units(p, usize::MAX) }
}

/// The program's text at `p`, without its NUL; unaligned texts too. The
/// program can change it meanwhile without harm: what is copied ends where its
/// NUL is by then.
pub fn text(p: GuestPtr<u16>) -> Result<Vector<u16>, u32> {
    let mut v = Vec::new_in(HEAP);
    v.try_reserve_exact(touch_text(p)).map_err(|_| hr::E_OUTOFMEMORY)?;
    let mut at = p;
    loop {
        match at.read() {
            0 => return Ok(v),
            c => push(&mut v, c)?,
        }
        at = at.add(1);
    }
}

/// A text with a NUL at its end, for a call that takes a pointer to one.
#[derive(Debug)]
pub struct Wide(Vector<u16>);

impl Wide {
    pub fn of(s: &[u16]) -> Result<Wide, u32> {
        let mut v = Vec::new_in(HEAP);
        v.try_reserve_exact(s.len() + 1).map_err(|_| hr::E_OUTOFMEMORY)?;
        v.extend_from_slice(s);
        v.push(0);
        Ok(Wide(v))
    }

    pub fn from_str(s: &str) -> Result<Wide, u32> {
        let mut v = Vec::new_in(HEAP);
        s.encode_utf16().chain([0]).try_for_each(|c| push(&mut v, c))?;
        Ok(Wide(v))
    }

    pub fn ptr(&self) -> GuestPtr<u16> {
        start_of(&self.0)
    }

    /// The text without its NUL.
    pub fn units(&self) -> &[u16] {
        &self.0[..self.0.len() - 1]
    }
}

/// A copy of the text for the program, which frees it with `CoTaskMemFree`.
pub fn task_text(s: &[u16]) -> Result<CoTaskBlock, u32> {
    CoTaskBlock::from_units(s.iter().copied()).ok_or(hr::E_OUTOFMEMORY)
}

/// A copy of `b` for the program, as [`task_text`]'s; of no bytes, an empty
/// block.
pub fn task_bytes(b: &[u8]) -> Result<CoTaskBlock, u32> {
    let block = CoTaskBlock::new(b.len().max(1) as u64).ok_or(hr::E_OUTOFMEMORY)?;
    GuestSlice::new(place(&block), b.len()).copy_from(b);
    Ok(block)
}

/// Where the block is, whose contents are a `T`.
pub fn place<T>(block: &CoTaskBlock) -> GuestPtr<T> {
    GuestPtr::new(block.addr())
}

/// The block is the program's from now on.
pub fn handed<T>(block: CoTaskBlock) -> GuestPtr<T> {
    GuestPtr::new(block.into_raw())
}

/// The block at `p` is ole32's from now on, which frees it; `None` for NULL.
pub fn taken<T>(p: GuestPtr<T>) -> Option<CoTaskBlock> {
    CoTaskBlock::from_raw(p.addr())
}

/// `s` in code page `cp`; a character it does not have is its default one.
pub fn to_bytes(cp: u32, s: &[u16]) -> Result<Vector<u8>, u32> {
    let len = i32::try_from(s.len()).map_err(|_| hr::E_INVALIDARG)?;
    if len == 0 {
        return zeroed(0);
    }
    let none = GuestPtr::null();
    let call =
        |out, room| k::WideCharToMultiByte(cp, 0, start_of(s), len, out, room, GuestPtr::null(), GuestPtr::null());
    let mut v = zeroed(call(none, 0).max(0) as usize)?;
    let room = v.len() as i32;
    let n = call(start_of_mut(&mut v), room);
    if n <= 0 {
        return Err(last_error());
    }
    v.truncate(n as usize);
    Ok(v)
}

/// The text `s` of code page `cp`.
pub fn to_units(cp: u32, s: &[u8]) -> Result<Vector<u16>, u32> {
    let len = i32::try_from(s.len()).map_err(|_| hr::E_INVALIDARG)?;
    let mut v = Vec::new_in(HEAP);
    if len == 0 {
        return Ok(v);
    }
    let call = |out, room| k::MultiByteToWideChar(cp, 0, start_of(s), len, out, room);
    let n = call(GuestPtr::null(), 0);
    if n <= 0 {
        return Err(last_error());
    }
    v.try_reserve_exact(n as usize).map_err(|_| hr::E_OUTOFMEMORY)?;
    v.resize(n as usize, 0);
    call(start_of_mut(&mut v), n);
    Ok(v)
}

/// A `FILETIME` from its number.
pub fn file_time(t: u64) -> FileTime {
    FileTime { low_date_time: t as u32, high_date_time: (t >> 32) as u32 }
}

pub fn now() -> u64 {
    let mut t = 0u64;
    k::GetSystemTimeAsFileTime(GuestPtr::of(&mut t));
    t
}

/// The last error as an `HRESULT`, never a success.
pub fn last_error() -> u32 {
    match k::GetLastError() {
        0 => hr::E_UNEXPECTED,
        e => hr::from_win32(e),
    }
}

// ------------------------------------------------------------ the program's buffers

const PAGE: usize = 4096;

/// Read a byte of each page of the program's buffer, so that a bad one faults
/// here, before anything has changed and while nothing is held.
pub fn touch(data: GuestSlice<u8>) {
    for page in data.chunks(PAGE) {
        let _ = black_box((page.ptr().read(), page.ptr().add(page.len() - 1).read()));
    }
}

/// As [`touch`], for a buffer that will be written.
pub fn probe(out: GuestSlice<u8>) {
    for page in out.chunks(PAGE) {
        page.ptr().probe_write();
        page.ptr().add(page.len() - 1).probe_write();
    }
}

/// Read what the program's object begins with, the address of its vtable and
/// that of its first method: a bad pointer faults here, while nothing is held.
pub fn touch_object<I: Interface>(p: GuestPtr<I>) {
    if !p.is_null() {
        let table = p.cast::<Ptr>().read();
        let _ = black_box(GuestPtr::<Ptr>::new(nt_types::wide(table)).read());
    }
}

/// Call `f` with parts of a buffer of ole32's of up to `n` bytes: where each
/// begins, and its bytes. The program's memory is not touched while a lock is
/// held, so a bad address in it leaves nothing locked. `f` answers how many
/// bytes it did, fewer than asked at the end.
pub fn parts(n: u64, mut f: impl FnMut(u64, &mut [u8]) -> Result<usize, u32>) -> Result<u64, u32> {
    const SMALL: usize = 512;
    const BIG: u64 = 1 << 16;
    let mut small = [0u8; SMALL];
    let mut big = Vector::new_in(HEAP);
    if n > SMALL as u64 {
        big = zeroed(n.min(BIG) as usize).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
    }
    let mut done = 0;
    while done < n {
        let buf = if big.is_empty() { &mut small[..] } else { &mut big[..] };
        let want = (n - done).min(buf.len() as u64) as usize;
        let got = f(done, &mut buf[..want])?;
        done += got as u64;
        if got < want {
            break;
        }
    }
    Ok(done)
}

// ------------------------------------------------------------ calls that call the program

/// A call that the program's code runs in, by a number of its own in its frame.
/// That code can end it with a crash that the program catches, and then nothing
/// of ours is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Call {
    thread: u32,
    /// Where the number is in the frame.
    mark: GuestPtr<u64>,
    number: u64,
}

impl Call {
    /// The call that has the variable `mark`.
    pub fn new(mark: GuestPtr<u64>) -> Call {
        static LAST: AtomicU64 = AtomicU64::new(0);
        let number = LAST.fetch_add(1, Ordering::Relaxed) + 1;
        mark.write(number);
        Call { thread: k::GetCurrentThreadId(), mark, number }
    }

    /// Whether `inner`, which is made now, is called from within this one. If
    /// this one has ended, its place is above the present frames or was used
    /// again since. That of a call on another stack, a fiber's, cannot be looked
    /// at: it counts as one that still runs.
    pub fn encloses(&self, inner: &Call) -> bool {
        let teb = this_teb();
        let stack = wide(field!(teb, Teb.stack_limit).read())..wide(field!(teb, Teb.stack_base).read());
        let is_there = || inner.mark.addr() < self.mark.addr() && self.mark.read() == self.number;
        self.thread == inner.thread && (!stack.contains(&self.mark.addr()) || is_there())
    }
}

/// The [`Call`] that holds a lock. The one who has the lock writes it, and a
/// thread believes only what it wrote itself: so the parts need no order.
#[derive(Debug)]
pub struct Holder {
    /// 0 for nobody.
    thread: AtomicU32,
    mark: AtomicU64,
    number: AtomicU64,
}

impl Holder {
    pub const fn new() -> Holder {
        Holder { thread: AtomicU32::new(0), mark: AtomicU64::new(0), number: AtomicU64::new(0) }
    }

    pub fn set(&self, call: &Call) {
        self.mark.store(call.mark.addr(), Ordering::Relaxed);
        self.number.store(call.number, Ordering::Relaxed);
        self.thread.store(call.thread, Ordering::Relaxed);
    }

    pub fn clear(&self) {
        self.thread.store(0, Ordering::Relaxed);
    }

    /// The holder, if it is a call of the thread that makes `call`.
    pub fn on_thread_of(&self, call: &Call) -> Option<Call> {
        (self.thread.load(Ordering::Relaxed) == call.thread).then(|| Call {
            thread: call.thread,
            mark: GuestPtr::new(self.mark.load(Ordering::Relaxed)),
            number: self.number.load(Ordering::Relaxed),
        })
    }
}

// ------------------------------------------------------------ objects

/// An interface pointer of the program's that several calls of ours use: its
/// `AddRef` is called when it comes and its `Release` when the last of them is
/// done. A [`Shared`] of it can be cloned under a lock, where no code of the
/// program's may run.
#[derive(Debug)]
pub struct Kept<I: Interface>(Com<I>);

impl<I: Interface + 'static> Class for Kept<I> {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [inner_vtable::<Self>()]
    }
    fn find(&self, _iid: &Guid) -> Option<usize> {
        None
    }
}

impl<I: Interface + 'static> Kept<I> {
    pub fn new(p: Com<I>) -> Result<Shared<Kept<I>>, u32> {
        object::create(Kept(p))
    }

    /// One more reference to what the program passed; NULL is `E_INVALIDARG`.
    pub fn of(p: GuestPtr<I>) -> Result<Shared<Kept<I>>, u32> {
        Kept::new(Com::of(p).ok_or(hr::E_INVALIDARG)?)
    }

    pub fn ptr(&self) -> GuestPtr<I> {
        self.0.ptr()
    }

    /// One more reference to the program's object, which it is asked for.
    pub fn com(&self) -> Com<I> {
        self.0.clone()
    }
}

/// Clear the program's out-parameter; NULL is `E_INVALIDARG`.
pub fn cleared<I>(out: GuestPtr<GuestPtr<I>>) -> Result<(), u32> {
    if out.is_null() {
        return Err(hr::E_INVALIDARG);
    }
    out.write(GuestPtr::null());
    Ok(())
}

/// What a function that takes an IID gives for the interface `I`:
/// `wanted(|iid, out| moniker.bind_to_object(context, left, iid, out))`.
pub fn wanted<I: Identified>(
    f: impl FnOnce(GuestPtr<Guid>, GuestPtr<GuestPtr<IUnknown>>) -> u32,
) -> Result<Com<I>, u32> {
    let mut iid = I::IID;
    received(|out: GuestPtr<GuestPtr<I>>| f(GuestPtr::of(&mut iid), out.cast()))
}

/// As [`wanted`], for an IID that the program gave.
pub fn wanted_as(
    iid: &Guid,
    f: impl FnOnce(GuestPtr<Guid>, GuestPtr<GuestPtr<IUnknown>>) -> u32,
) -> Result<Com<IUnknown>, u32> {
    let mut iid = *iid;
    received(|out| f(GuestPtr::of(&mut iid), out))
}

/// The items an enumerator goes through: a list its clones share.
#[derive(Debug)]
pub struct Items<T>(Vector<T>);

impl<T: Sync + 'static> Class for Items<T> {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [inner_vtable::<Self>()]
    }
    fn find(&self, _iid: &[u8; 16]) -> Option<usize> {
        None
    }
}

impl<T> AsRef<[T]> for Items<T> {
    fn as_ref(&self) -> &[T] {
        &self.0
    }
}

/// `IEnumXXX` over `v`.
pub fn enumerate<T: Item>(v: Vector<T>) -> Result<Com<T::Enumerates>, u32> {
    object::Enum::start(object::create(Items(v))?)
}

/// The [`Answer`] of giving `r` to the program at `out`.
pub fn give<I: Interface>(r: Result<Com<I>, u32>, out: GuestPtr<GuestPtr<I>>) -> Answer {
    r?.give(out);
    object::OK
}
