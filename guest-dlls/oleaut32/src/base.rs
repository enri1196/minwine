//! What oleaut32's objects use: vectors on the process heap, streams, and the
//! out-parameters of interfaces.

use alloc::vec::Vec;

use com::hr;
use guest_common::object::{self, Answer, Com, Item, OK};
use guest_common::ptr::{self, GuestPtr, addr_of};
use nt_types::Ptr;
use nt_types::abi::ISequentialStreamVtbl;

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

/// The program's text at `p`, without its NUL.
pub fn text(p: u64) -> Result<Vector<u16>, u32> {
    units(p, ptr::wcslen(p))
}

pub fn units(p: u64, n: usize) -> Result<Vector<u16>, u32> {
    let mut v = Vec::new_in(HEAP);
    v.try_reserve_exact(n).map_err(|_| hr::E_OUTOFMEMORY)?;
    v.extend(ptr::GuestSlice::<u16>::new(ptr::GuestPtr::new(p), n).iter());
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

/// `out`, NULL until there is something to give; `E_POINTER` for none.
pub fn clear(out: u64) -> Result<u64, u32> {
    if out == 0 {
        return Err(hr::E_POINTER);
    }
    ptr::write_ptr(out, 0);
    Ok(out)
}

/// `out`, which is not NULL.
pub fn place(out: u64) -> Result<u64, u32> {
    if out == 0 { Err(hr::E_POINTER) } else { Ok(out) }
}

/// Interface `iid` of a new object, in `out`.
pub fn hand_out(object: Com, iid: u64, out: u64) -> Answer {
    object.query(&object::read_guid(iid))?.give(out);
    OK
}

// ------------------------------------------------------------ enumerators

struct Items<T>(Vector<T>);
impl<T: Sync + 'static> object::Class for Items<T> {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [object::inner_vtable::<Self>()]
    }
    fn find(&self, _iid: &[u8; 16]) -> Option<usize> {
        None
    }
}
impl<T: Sync + 'static> AsRef<[T]> for Items<T> {
    fn as_ref(&self) -> &[T] {
        &self.0
    }
}

/// An enumerator of the items, at its start.
pub fn enumerate<T: Item>(v: Vector<T>) -> Result<Com, u32> {
    object::Enum::start(object::create(Items(v))?).map(Com::from)
}

// ------------------------------------------------------------ streams

/// Read what a stream has, at most `b.len()` bytes: how many.
pub fn read_some(stream: u64, b: &mut [u8]) -> Result<usize, u32> {
    let mut n = 0;
    while n < b.len() {
        let want = u32::try_from(b.len() - n).unwrap_or(u32::MAX);
        let mut got = 0u32;
        let at = b[n..].as_mut_ptr() as u64;
        guest_common::invoke!(stream, ISequentialStreamVtbl.read(at, want, addr_of(&mut got)))?;
        if got == 0 || got > want {
            break;
        }
        n += got as usize;
    }
    Ok(n)
}

/// Fill `b`; `E_FAIL` when the stream ends before.
pub fn read_all(stream: u64, b: &mut [u8]) -> Result<(), u32> {
    if read_some(stream, b)? == b.len() { Ok(()) } else { Err(hr::E_FAIL) }
}

/// Everything from the stream's place to its end.
pub fn read_rest(stream: u64) -> Result<Vector<u8>, u32> {
    const STEP: usize = 1 << 16;
    let mut v = Vec::new_in(HEAP);
    loop {
        let n = v.len();
        v.try_reserve(STEP).map_err(|_| hr::E_OUTOFMEMORY)?;
        v.resize(n + STEP, 0);
        let got = read_some(stream, &mut v[n..])?;
        v.truncate(n + got);
        if got < STEP {
            return Ok(v);
        }
    }
}

pub fn write_all(stream: u64, b: &[u8]) -> Result<(), u32> {
    let n = u32::try_from(b.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
    let mut done = 0u32;
    guest_common::invoke!(stream, ISequentialStreamVtbl.write(b.as_ptr() as u64, n, addr_of(&mut done)))?;
    if done == n { Ok(()) } else { Err(hr::STG_E_MEDIUMFULL) }
}
