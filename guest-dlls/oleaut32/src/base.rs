//! What oleaut32's objects use: vectors on the process heap, streams, and the
//! out-parameters of interfaces.

use alloc::vec::Vec;

use com::hr;
use guest_common::com::{Com, Guid, ISequentialStream};
use guest_common::object::{self, Enum, Item, check, create};
use guest_common::ptr::{self, GuestPtr, GuestSlice, Pod, start_of, start_of_mut};
use guest_common::sync::SpinLock;
use nt_types::Ptr;

use crate::imports::ProcessHeap;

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

/// A copy of the program's `s`.
pub fn copied_in<T: Pod>(s: GuestSlice<T>) -> Result<Vector<T>, u32> {
    guest_common::to_vec_in!(s, HEAP).ok_or(hr::E_OUTOFMEMORY)
}

/// How many units the program's text has. All are read: a bad address is found
/// here, before there is something that a crash would lose. Of two texts, both are
/// measured before the first is copied.
pub fn text_len(p: GuestPtr<u16>) -> usize {
    let mut n = 0;
    while p.add(n).read_once() != 0 {
        n += 1;
    }
    n
}

/// The program's text, without its NUL. Another thread may change it meanwhile:
/// no more is read than what was measured, and it ends at the first NUL.
pub fn read_text(p: GuestPtr<u16>) -> Result<Vector<u16>, u32> {
    let mut v = copied_in(GuestSlice::new(p, text_len(p)))?;
    if let Some(end) = v.iter().position(|&c| c == 0) {
        v.truncate(end);
    }
    Ok(v)
}

/// The text and a NUL, for a call that takes an address.
pub fn with_nul(s: &[u16]) -> Result<Vector<u16>, u32> {
    let mut v = copied(s)?;
    push(&mut v, 0)?;
    Ok(v)
}

/// Find a bad address of an out-parameter before there is something that nobody
/// would free. `GuestPtr::probe_write` is for memory that others write meanwhile:
/// its two locked instructions take longer than most of what is done here.
pub fn touch<T>(out: GuestPtr<T>) {
    let first = out.cast::<u8>();
    for byte in [first, first.add(size_of::<T>().saturating_sub(1))] {
        ptr::write_u8(byte.addr(), ptr::read_u8(byte.addr()));
    }
}

/// Clear the program's out-parameter; `E_POINTER` for none.
pub fn cleared<T>(out: GuestPtr<GuestPtr<T>>) -> Result<(), u32> {
    if out.is_null() {
        return Err(hr::E_POINTER);
    }
    out.write(GuestPtr::null());
    Ok(())
}

/// `out`, which is not NULL.
pub fn there<T>(out: GuestPtr<T>) -> Result<GuestPtr<T>, u32> {
    if out.is_null() { Err(hr::E_POINTER) } else { Ok(out) }
}

/// Run `f` with what `lock` guards when `list`, which is in it, has room for one
/// more. The memory for that is got, and the old given back, while nobody waits for
/// the lock.
pub fn with_room<S, T, R>(
    lock: &SpinLock<S>,
    list: impl Fn(&mut S) -> &mut Vector<T>,
    f: impl FnOnce(&mut S) -> R,
) -> Result<R, u32> {
    let (mut f, mut larger) = (Some(f), Vector::new_in(HEAP));
    loop {
        let done = lock.with(|s| {
            let all = list(s);
            if all.len() == all.capacity() {
                if larger.capacity() <= all.len() {
                    return Err(all.len());
                }
                larger.append(all);
                core::mem::swap(all, &mut larger);
            }
            Ok(f.take().map(|f| f(s)))
        });
        match done {
            Ok(r) => return r.ok_or(hr::E_UNEXPECTED),
            Err(n) => larger.try_reserve_exact((2 * n).max(4)).map_err(|_| hr::E_OUTOFMEMORY)?,
        }
    }
}

// ------------------------------------------------------------ enumerators

struct Items<T>(Vector<T>);
impl<T: Sync + 'static> object::Class for Items<T> {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [object::inner_vtable::<Self>()]
    }
    fn find(&self, _iid: &Guid) -> Option<usize> {
        None
    }
}
impl<T: Sync + 'static> AsRef<[T]> for Items<T> {
    fn as_ref(&self) -> &[T] {
        &self.0
    }
}

/// An enumerator of the items, at its start.
pub fn enumerate<T: Item>(v: Vector<T>) -> Result<Com<T::Enumerates>, u32> {
    Enum::<T, _>::start(create(Items(v))?)
}

// ------------------------------------------------------------ streams

/// Read what a stream has, at most `b.len()` bytes: how many.
pub fn read_some(stream: GuestPtr<ISequentialStream>, b: &mut [u8]) -> Result<usize, u32> {
    let mut n = 0;
    while n < b.len() {
        let part = &mut b[n..];
        let (want, mut got) = (u32::try_from(part.len()).unwrap_or(u32::MAX), 0u32);
        check(stream.read_bytes(start_of_mut(part), want, GuestPtr::of(&mut got)))?;
        if got == 0 || got > want {
            break;
        }
        n += got as usize;
    }
    Ok(n)
}

/// Fill `b`; `E_FAIL` when the stream ends before.
pub fn read_all(stream: GuestPtr<ISequentialStream>, b: &mut [u8]) -> Result<(), u32> {
    if read_some(stream, b)? == b.len() { Ok(()) } else { Err(hr::E_FAIL) }
}

/// At most `most` bytes from the stream's place on. The number can be one that the
/// stream says itself, so there is memory for what comes and not for what is said.
pub fn read_part(stream: GuestPtr<ISequentialStream>, mut most: usize) -> Result<Vector<u8>, u32> {
    const STEP: usize = 1 << 16;
    let mut v = Vec::new_in(HEAP);
    while most != 0 {
        let (at, step) = (v.len(), most.min(STEP));
        v.try_reserve(step).map_err(|_| hr::E_OUTOFMEMORY)?;
        v.resize(at + step, 0);
        let got = read_some(stream, &mut v[at..])?;
        v.truncate(at + got);
        if got < step {
            break;
        }
        most -= step;
    }
    Ok(v)
}

pub fn write_all(stream: GuestPtr<ISequentialStream>, b: &[u8]) -> Result<(), u32> {
    let n = u32::try_from(b.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
    let mut done = 0u32;
    check(stream.write_bytes(start_of(b), n, GuestPtr::of(&mut done)))?;
    if done == n { Ok(()) } else { Err(hr::STG_E_MEDIUMFULL) }
}
