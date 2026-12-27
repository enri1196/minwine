//! The strings that come from the program and go to it, `RPC_CSTR` and
//! `RPC_WSTR`, and the buffers minwine keeps them in.

use alloc::vec::Vec;
use core::marker::PhantomData;

use rpc::status::RPC_S_OUT_OF_MEMORY;

use crate::heap;
use crate::imports::{HeapBlock, ProcessHeap};
use crate::ptr::{GuestPtr, GuestSlice, Pod, strlen, wide_str};

/// Text, in UTF-16 units.
pub(crate) type Units = Vec<u16, ProcessHeap>;
pub(crate) type Bytes = Vec<u8, ProcessHeap>;

/// `v.push(x)`, or `RPC_S_OUT_OF_MEMORY`.
pub(crate) fn push<T>(v: &mut Vec<T, ProcessHeap>, x: T) -> Result<(), u32> {
    v.try_reserve(1).map_err(|_| RPC_S_OUT_OF_MEMORY)?;
    v.push(x);
    Ok(())
}

pub(crate) fn copy<T: Copy>(from: &[T]) -> Result<Vec<T, ProcessHeap>, u32> {
    let mut v = Vec::new_in(heap());
    v.try_reserve_exact(from.len()).map_err(|_| RPC_S_OUT_OF_MEMORY)?;
    v.extend_from_slice(from);
    Ok(v)
}

/// The character of an A or a W function: `u8` or `u16`. An ANSI string has
/// one character for each unit (D963: the text of string bindings is ASCII;
/// other bytes pass through unchanged both ways).
pub(crate) trait Char: Pod + Default {
    /// The NUL-terminated string at `p`, without the NUL.
    fn string(p: GuestPtr<Self>) -> GuestSlice<Self>;
    fn unit(self) -> u16;
    fn from_unit(unit: u16) -> Self;
}

impl Char for u8 {
    fn string(p: GuestPtr<u8>) -> GuestSlice<u8> {
        GuestSlice::new(p, strlen(p.addr()))
    }

    fn unit(self) -> u16 {
        u16::from(self)
    }

    fn from_unit(unit: u16) -> u8 {
        unit as u8
    }
}

impl Char for u16 {
    fn string(p: GuestPtr<u16>) -> GuestSlice<u16> {
        wide_str(p)
    }

    fn unit(self) -> u16 {
        self
    }

    fn from_unit(unit: u16) -> u16 {
        unit
    }
}

/// The program's string at `p`, or `None` for NULL.
pub(crate) fn text_in<C: Char>(p: GuestPtr<C>) -> Result<Option<Units>, u32> {
    if p.is_null() {
        return Ok(None);
    }
    let text = C::string(p);
    let mut v = Units::new_in(heap());
    v.try_reserve_exact(text.len()).map_err(|_| RPC_S_OUT_OF_MEMORY)?;
    v.extend(text.iter().map(C::unit));
    Ok(Some(v))
}

/// A string for the program, which frees it with `RpcStringFree`.
pub(crate) struct RpcString<C> {
    block: HeapBlock,
    chars: PhantomData<C>,
}

impl<C: Char> RpcString<C> {
    /// A new string of `units` and a NUL.
    pub(crate) fn new(units: &[u16]) -> Result<RpcString<C>, u32> {
        let len = units.len() + 1;
        let block = HeapBlock::new((len * size_of::<C>()) as u64).ok_or(RPC_S_OUT_OF_MEMORY)?;
        let out = GuestPtr::<C>::new(block.addr());
        for (i, &unit) in units.iter().chain(&[0]).enumerate() {
            out.add(i).write(C::from_unit(unit));
        }
        Ok(RpcString { block, chars: PhantomData })
    }

    /// Hand the string to the program.
    pub(crate) fn into_raw(self) -> GuestPtr<C> {
        GuestPtr::new(self.block.into_raw())
    }
}

/// Free the string at `p`, which [`RpcString::into_raw`] handed out.
pub(crate) fn free<C>(p: GuestPtr<C>) {
    drop(HeapBlock::from_raw(p.addr()));
}
