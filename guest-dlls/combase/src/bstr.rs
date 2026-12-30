//! A `BSTR` of combase's own making, in oleaut32's layout (`com::bstr`): the
//! [`Header`] with its length in bytes, the string, a NUL.

use com::bstr::{HEADER, Header, block_size};
use guest_common::field;

use crate::imports::HeapBlock;
use crate::ptr::{self, GuestPtr, wide_str};

/// A `BSTR`, freed when it drops.
#[derive(Debug)]
pub struct Bstr(HeapBlock);

impl Bstr {
    /// The `len` bytes at `from`; `None` without memory.
    pub fn new(from: GuestPtr<u16>, len: u32) -> Option<Bstr> {
        let new = Bstr(HeapBlock::new(block_size(len.into())?)?);
        // The padding before the length is not written (D693).
        field!(GuestPtr::<Header>::new(new.0.addr()), Header.byte_len).write(len);
        let text = new.ptr().addr();
        // The NUL, and before it the byte that an odd count leaves of the last
        // unit.
        let end = GuestPtr::<u16>::new(text).add(len as usize / 2);
        end.write(0);
        if !len.is_multiple_of(2) {
            end.add(1).write(0);
        }
        ptr::copy(text, from.addr(), len.into());
        Some(new)
    }

    /// The string at `text`, up to its NUL.
    pub fn of(text: GuestPtr<u16>) -> Option<Bstr> {
        Bstr::new(text, u32::try_from(2 * wide_str(text).len()).ok()?)
    }

    /// A copy of the `BSTR` at `p`, by its length: NULs in it stay.
    pub fn copy(p: GuestPtr<u16>) -> Option<Bstr> {
        let header = GuestPtr::<Header>::new(p.addr() - HEADER);
        Bstr::new(p, field!(header, Header.byte_len).read())
    }

    /// Take over the `BSTR` at `p`, one of [`into_raw`](Self::into_raw)'s or
    /// oleaut32's; `None` for NULL.
    pub fn from_raw(p: GuestPtr<u16>) -> Option<Bstr> {
        if p.is_null() { None } else { HeapBlock::from_raw(p.addr() - HEADER).map(Bstr) }
    }

    pub fn ptr(&self) -> GuestPtr<u16> {
        GuestPtr::new(self.0.addr() + HEADER)
    }

    /// Hand it to the program, which frees it.
    pub fn into_raw(self) -> GuestPtr<u16> {
        let p = self.ptr();
        let _the_program_s = self.0.into_raw();
        p
    }
}
