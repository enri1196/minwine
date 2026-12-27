//! What every part of ole32 uses: vectors on the process heap, the
//! program's texts, and the lists enumerators go through.

use alloc::vec::Vec;

use com::hr;
use guest_common::object::{self, Answer, Com, Item};
use nt_types::Ptr;

use crate::imports::{self as k, CoTaskBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr, GuestSlice};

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

/// The program's text at `p`, without its NUL; unaligned texts too.
pub fn text(p: u64) -> Result<Vector<u16>, u32> {
    let n = ptr::wcslen(p);
    let mut v = Vec::new_in(HEAP);
    v.try_reserve_exact(n).map_err(|_| hr::E_OUTOFMEMORY)?;
    v.extend(array::<u16>(p, n).iter());
    Ok(v)
}

/// The text and a NUL, for a call that takes an address.
pub fn with_nul(s: &[u16]) -> Result<Vector<u16>, u32> {
    let mut v = Vec::new_in(HEAP);
    v.try_reserve_exact(s.len() + 1).map_err(|_| hr::E_OUTOFMEMORY)?;
    v.extend_from_slice(s);
    v.push(0);
    Ok(v)
}

/// The program's `n` `T`s at `p`.
pub fn array<T>(p: u64, n: usize) -> GuestSlice<T> {
    GuestSlice::new(GuestPtr::new(p), n)
}

/// A copy of the text the program frees with `CoTaskMemFree`.
pub fn task_text(s: &[u16]) -> Result<u64, u32> {
    Ok(CoTaskBlock::from_units(s.iter().copied()).ok_or(hr::E_OUTOFMEMORY)?.into_raw())
}

/// `s` in code page `cp`; a character it does not have is its default one.
pub fn to_bytes(cp: u32, s: &[u16]) -> Result<Vector<u8>, u32> {
    let len = i32::try_from(s.len()).map_err(|_| hr::E_INVALIDARG)?;
    if len == 0 {
        return zeroed(0);
    }
    let call = |out: u64, room: i32| k::WideCharToMultiByte(cp, 0, s.as_ptr() as u64, len, out, room, 0, 0);
    let mut v = zeroed(call(0, 0).max(0) as usize)?;
    let n = call(v.as_mut_ptr() as u64, v.len() as i32);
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
    let call = |out: u64, room: i32| k::MultiByteToWideChar(cp, 0, s.as_ptr() as u64, len, out, room);
    let n = call(0, 0);
    if n <= 0 {
        return Err(last_error());
    }
    v.try_reserve_exact(n as usize).map_err(|_| hr::E_OUTOFMEMORY)?;
    v.resize(n as usize, 0);
    call(v.as_mut_ptr() as u64, n);
    Ok(v)
}

pub fn now() -> u64 {
    let mut t = 0u64;
    k::GetSystemTimeAsFileTime(ptr::addr_of(&mut t));
    t
}

/// The last error as an `HRESULT`, never a success.
pub fn last_error() -> u32 {
    match k::GetLastError() {
        0 => hr::E_UNEXPECTED,
        e => hr::from_win32(e),
    }
}

/// The items an enumerator goes through: a list its clones share.
#[derive(Debug)]
pub struct Items<T>(Vector<T>);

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

impl<T> AsRef<[T]> for Items<T> {
    fn as_ref(&self) -> &[T] {
        &self.0
    }
}

/// `IEnumXXX` over `v`.
pub fn enumerate<T: Item>(v: Vector<T>) -> Result<Com, u32> {
    object::Enum::start(object::create(Items(v))?).map(Com::from)
}

/// The [`Answer`] of giving `r` to the program at `out`.
pub fn give(r: Result<Com, u32>, out: u64) -> Answer {
    r?.give(out);
    object::OK
}

/// Whether the interface pointer `p` is one of ole32's with the vtable `vt`.
pub fn is_ours(p: u64, vt: Ptr) -> bool {
    GuestPtr::<Ptr>::new(p).read() == vt
}

/// A counted value without an interface of its own, and what it does at its
/// end.
#[macro_export]
macro_rules! counted {
    ($t:ty) => {
        $crate::counted!($t, |_e| {});
    };
    ($t:ty, |$e:ident| $end:block) => {
        impl guest_common::object::Class for $t {
            type Heads = [nt_types::Ptr; 1];
            type Heap = $crate::imports::ProcessHeap;
            fn heads() -> [nt_types::Ptr; 1] {
                [guest_common::object::inner_vtable::<Self>()]
            }
            fn find(&self, _iid: &[u8; 16]) -> Option<usize> {
                None
            }
            fn end(&self) {
                let $e = self;
                $end
            }
        }
    };
}
