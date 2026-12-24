//! The Microsoft C++ exception engine behind vcruntime140's
//! `__CxxFrameHandler3` and `_CxxThrowException` and vcruntime140_1's
//! `__CxxFrameHandler4` (M8b Task 14, D165, D168).
//!
//! Everything here is pure: the tables are guest data read through the
//! fallible [`Mem`] trait, and every malformed input is an [`Error`], which
//! the DLLs turn into a fast fail (D165). Nothing here calls guest code: the
//! frame algorithm in [`frame`] returns what to do (catch, terminate,
//! continue the search) and asks its [`frame::Env`] for the unwind actions
//! and the catch records.
//!
//! - [`fh3`]: FuncInfo and its maps (magic 0x19930520 to 0x19930522);
//! - [`fh4`]: FuncInfo4 and its compressed maps;
//! - [`throw`]: the ThrowInfo graph, catch matching and the PMD adjustment;
//! - [`frame`]: the search and unwind phases of one frame;
//! - [`x86`]: the tables, matching and search of 32-bit code (D1132);
//! - [`chain`]: the per-thread chain of catch records (D168);
//! - [`rtti`]: `type_info` hashing and ordering, and `dynamic_cast` (D772);
//! - [`undname`]: the undecorated type names `__std_type_info_name` stores (D897).

pub mod chain;
pub mod fh3;
pub mod fh4;
pub mod frame;
pub mod rtti;
pub mod throw;
pub mod undname;
pub mod x86;

use crate::abi::Decode;
use pe_core::image::{
    IMAGE_DOS_SIGNATURE, IMAGE_NT_OPTIONAL_HDR64_MAGIC, IMAGE_NT_SIGNATURE, IMAGE_SCN_MEM_EXECUTE, ImageHeaders, Reader,
};

#[cfg(test)]
mod tests;

/// Guest memory as the engine sees it.
pub trait Mem {
    /// Fill `buf` from `addr`; false if any byte is unreadable.
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool;
}

/// Why the engine refused a table or an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A read at this address failed or was outside what may be read.
    Fault(u64),
    /// A table is malformed or uses a form D165 does not support.
    Table(&'static str),
}

pub type Result<T> = core::result::Result<T, Error>;

/// Most entries any map may have: bounds every loop over guest data.
pub const MAX_ENTRIES: u32 = 0x1_0000;
/// Longest TypeDescriptor name compared.
pub const MAX_NAME: u64 = 4096;

/// `EXCEPTION_RECORD.ExceptionCode` of a C++ exception (`'msc' | 0xE0000000`).
pub const CXX_CODE: u32 = 0xE06D_7363;
/// Parameter 0 of a C++ exception: the oldest and newest magic accepted.
pub const MAGIC_FIRST: u64 = 0x1993_0520;
pub const MAGIC_LAST: u64 = 0x1993_0522;
/// `NumberParameters` of a C++ exception on x64.
pub const CXX_PARAMETERS: u32 = 4;

pub fn read_bytes<M: Mem + ?Sized>(m: &M, addr: u64, buf: &mut [u8]) -> Result<()> {
    if m.read(addr, buf) { Ok(()) } else { Err(Error::Fault(addr)) }
}

pub fn read_u8<M: Mem + ?Sized>(m: &M, addr: u64) -> Result<u8> {
    let mut b = [0u8; 1];
    read_bytes(m, addr, &mut b)?;
    Ok(b[0])
}

pub fn read_u16<M: Mem + ?Sized>(m: &M, addr: u64) -> Result<u16> {
    let mut b = [0u8; 2];
    read_bytes(m, addr, &mut b)?;
    Ok(u16::from_le_bytes(b))
}

pub fn read_u32<M: Mem + ?Sized>(m: &M, addr: u64) -> Result<u32> {
    let mut b = [0u8; 4];
    read_bytes(m, addr, &mut b)?;
    Ok(u32::from_le_bytes(b))
}

pub fn read_i32<M: Mem + ?Sized>(m: &M, addr: u64) -> Result<i32> {
    Ok(read_u32(m, addr)? as i32)
}

pub fn read_u64<M: Mem + ?Sized>(m: &M, addr: u64) -> Result<u64> {
    let mut b = [0u8; 8];
    read_bytes(m, addr, &mut b)?;
    Ok(u64::from_le_bytes(b))
}

/// The size of `T` as a length in the image: a table's, or a stride.
pub(crate) const fn len<T>() -> u64 {
    core::mem::size_of::<T>() as u64
}

/// Read a table of a fixed layout (`crate::abi`'s EH tables, at most 40
/// bytes) with one bounded read, and decode it (D688 rule 12).
pub fn read_value<T: Decode, M: Mem + ?Sized>(m: &M, addr: u64) -> Result<T> {
    const { assert!(T::SIZE <= 40) };
    let mut b = [0u8; 40];
    let b = &mut b[..T::SIZE];
    read_bytes(m, addr, b)?;
    T::read_from(b).ok_or(Error::Fault(addr))
}

/// A loaded PE image: every RVA is checked against `SizeOfImage`, and code
/// addresses against its executable sections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Image {
    pub base: u64,
    pub size: u64,
}

/// Most sections an image may have (the PE format's limit is 96).
const MAX_SECTIONS: u16 = 96;

/// The image headers as the engine reads them (`pe_core::image`, D688
/// rule 5): through [`Mem`], a failed read being an [`Error::Fault`] at the
/// field's address.
struct Headers<'m, M: ?Sized>(&'m M);

impl<M: Mem + ?Sized> Reader for Headers<'_, M> {
    type Error = Error;

    fn read_u16(&self, at: u64) -> Result<u16> {
        read_u16(self.0, at)
    }

    fn read_u32(&self, at: u64) -> Result<u32> {
        read_u32(self.0, at)
    }
}

impl Image {
    /// The image at `base`, from its headers (`MZ`, `PE\0\0`, PE32+).
    pub fn from_headers<M: Mem + ?Sized>(m: &M, base: u64) -> Result<Image> {
        let r = Headers(m);
        if base == 0 || ImageHeaders::dos_magic(&r, base)? != IMAGE_DOS_SIGNATURE {
            return Err(Error::Table("no MZ header at the image base"));
        }
        let nt = base.checked_add(ImageHeaders::e_lfanew(&r, base)? as u64).ok_or(Error::Table("e_lfanew"))?;
        let h = ImageHeaders::new(&r, nt);
        if h.signature()? != IMAGE_NT_SIGNATURE || h.magic()? != IMAGE_NT_OPTIONAL_HDR64_MAGIC {
            return Err(Error::Table("no PE32+ header"));
        }
        let size = h.size_of_image()? as u64;
        Ok(Image { base, size })
    }

    /// The address of `len` bytes at `rva`, if they lie inside the image.
    pub fn at(&self, rva: u32, len: u64) -> Result<u64> {
        let end = (rva as u64).checked_add(len).ok_or(Error::Table("RVA overflow"))?;
        if rva == 0 || end > self.size {
            return Err(Error::Table("RVA outside the image"));
        }
        Ok(self.base + rva as u64)
    }

    /// Is `addr` inside an executable section of the image?
    pub fn is_code<M: Mem + ?Sized>(&self, m: &M, addr: u64) -> Result<bool> {
        if addr < self.base || addr - self.base >= self.size {
            return Ok(false);
        }
        let rva = addr - self.base;
        let r = Headers(m);
        let h = ImageHeaders::new(&r, self.base + ImageHeaders::e_lfanew(&r, self.base)? as u64);
        let count = h.number_of_sections()?;
        if count > MAX_SECTIONS {
            return Err(Error::Table("too many sections"));
        }
        let first = h.section_table(h.size_of_optional_header()?);
        for i in 0..count as u64 {
            let s = h.section(first, i);
            let (vsize, va, chars) = (s.virtual_size()? as u64, s.virtual_address()? as u64, s.characteristics()?);
            if chars & IMAGE_SCN_MEM_EXECUTE != 0 && rva >= va && rva < va + vsize {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The code address at `rva`, which must lie in an executable section.
    pub fn code<M: Mem + ?Sized>(&self, m: &M, rva: u32) -> Result<u64> {
        let a = self.at(rva, 1)?;
        if self.is_code(m, a)? { Ok(a) } else { Err(Error::Table("code RVA outside an executable section")) }
    }
}

/// An unwind map entry's action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Nothing to do (FH3 action 0, FH4 kind 0).
    None,
    /// A cleanup funclet: called with RCX = 0, RDX = the root frame.
    Funclet(u64),
    /// A destructor called with RCX = root frame + offset (FH4 kind 1).
    DtorObject(u64, i32),
    /// A destructor called with RCX = the u64 at root frame + offset (FH4
    /// kind 2).
    DtorPointer(u64, i32),
}

/// One try block, in either format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TryBlock {
    pub low: i32,
    pub high: i32,
    pub catch_high: i32,
    pub handlers: u32,
    /// Where the handler array or map starts (an address).
    pub(crate) map: u64,
}

/// One catch handler, in either format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handler {
    pub adjectives: u32,
    /// The handler's TypeDescriptor (an address), 0 for `catch (...)`.
    pub type_descriptor: u64,
    /// The catch object's offset from the root frame, if it has one.
    pub catch_object: Option<i32>,
    /// The catch funclet.
    pub funclet: u64,
    /// FH3: the offset from a funclet's establisher frame of the u64 that
    /// holds the root frame.
    pub disp_frame: u32,
    /// FH4: the continuation address, if the entry lists one.
    pub continuation: Option<u64>,
}

/// `HandlerType.adjectives`.
pub mod adjective {
    pub const CONST: u32 = 0x01;
    pub const VOLATILE: u32 = 0x02;
    pub const UNALIGNED: u32 = 0x04;
    pub const REFERENCE: u32 = 0x08;
    pub const ELLIPSIS: u32 = 0x40;
    pub const BAD_ALLOC_COMPAT: u32 = 0x80;
}

impl Handler {
    pub fn is_catch_all(&self) -> bool {
        self.type_descriptor == 0 || self.adjectives & adjective::ELLIPSIS != 0
    }
}

/// What a frame's function is, for its own tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The function itself (or an FH4 funclet with tables of its own whose
    /// root frame is its establisher frame).
    Parent,
    /// A catch funclet of try block `try_block` (FH3): its root frame is
    /// the u64 at its establisher frame + `disp_frame`.
    Catch { try_block: TryBlock, disp_frame: u32 },
    /// An FH4 funclet with a FuncInfo4 of its own (`isCatch`).
    OwnCatch { disp_frame: u32 },
    /// A cleanup funclet: its handler does nothing (D168).
    Cleanup,
}

/// The tables of one function, in either format.
pub trait Tables {
    /// FH3 EHFlags bit 0, FH4 header 0x20: `catch (...)` does not catch
    /// structured exceptions.
    fn ehs(&self) -> bool;
    fn noexcept(&self) -> bool;
    /// The state at `pc` (an address in the function), -1 before the first
    /// entry.
    fn state_from_ip<M: Mem + ?Sized>(&self, m: &M, pc: u64) -> Result<i32>;
    /// `state`'s `toState` and action.
    fn unwind_entry<M: Mem + ?Sized>(&self, m: &M, state: i32) -> Result<(i32, Action)>;
    fn try_count(&self) -> u32;
    fn try_block<M: Mem + ?Sized>(&self, m: &M, i: u32) -> Result<TryBlock>;
    fn handler<M: Mem + ?Sized>(&self, m: &M, t: &TryBlock, j: u32) -> Result<Handler>;
    /// What the function starting at `start` is.
    fn classify<M: Mem + ?Sized>(&self, m: &M, start: u64) -> Result<Kind>;
}
