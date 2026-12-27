//! What every part of ole32 uses: vectors on the process heap, the
//! program's texts and buffers, and the lists enumerators go through.

use alloc::vec::Vec;
use core::hint::black_box;

use com::hr;
use guest_common::com::{Com, Interface};
use guest_common::object::{self, Answer, Class, Item, inner_vtable};
use nt_types::Ptr;

use crate::imports::{self as k, CoTaskBlock, ProcessHeap};
use crate::ptr::{GuestPtr, GuestSlice, start_of, start_of_mut};

pub const HEAP: ProcessHeap = ProcessHeap::new();
/// A vector on the process heap.
pub type Vector<T> = Vec<T, ProcessHeap>;

/// `v.push(t)`, without memory `E_OUTOFMEMORY`.
pub fn push<T>(v: &mut Vector<T>, t: T) -> Result<(), u32> {
    v.try_reserve(1).map_err(|_| hr::E_OUTOFMEMORY)?;
    v.push(t);
    Ok(())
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

/// The program's text at `p`, without its NUL; unaligned texts too. Each unit
/// is read once, so the program can change it meanwhile without harm.
pub fn text(p: GuestPtr<u16>) -> Result<Vector<u16>, u32> {
    let mut v = Vec::new_in(HEAP);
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

// ------------------------------------------------------------ objects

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
