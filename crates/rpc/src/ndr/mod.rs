//! The NDR stub interpreter (D965).
//!
//! MIDL's `/Oicf` NDR 2.0 format strings ([`fmt20`]) and its NDR64 format
//! structures ([`fmt64`]) are parsed into one type graph ([`Types`]); one
//! engine ([`engine`]) marshals and unmarshals over it in either transfer
//! syntax, and [`call`] drives the client and server halves of a call.
//!
//! Memory, the stub's allocator (`pfnAllocate`/`pfnFree`) and the format
//! strings themselves are reached through [`Mem`], so the host tests run
//! the same code the guest does.
//!
//! A format code outside those implemented fails the call with
//! `RPC_S_INTERNAL_ERROR` ([`Fault::UNSUPPORTED`]), never with a guess.

use alloc::vec::Vec;

use crate::Alloc;
use crate::status::*;

pub mod call;
pub mod engine;
pub mod fmt20;
pub mod fmt64;

/// A failed call: the RPC status the client raises or the server faults
/// with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault(pub u32);

impl Fault {
    /// Malformed or inconsistent stub data.
    pub const BAD_STUB: Fault = Fault(RPC_X_BAD_STUB_DATA);
    /// A format code or construct the interpreter does not implement.
    pub const UNSUPPORTED: Fault = Fault(RPC_S_INTERNAL_ERROR);
    /// A NULL `[ref]` pointer.
    pub const NULL_REF: Fault = Fault(RPC_X_NULL_REF_POINTER);
    /// A size or length out of its bounds.
    pub const BOUND: Fault = Fault(RPC_S_INVALID_BOUND);
    /// No allocation.
    pub const NO_MEMORY: Fault = Fault(RPC_S_OUT_OF_MEMORY);
}

/// Why a format string could not be parsed: the format code and its
/// address, for the runtime's diagnostic, and the fault the call fails
/// with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub fault: Fault,
    pub code: u8,
    pub at: u64,
}

impl From<Fault> for ParseError {
    fn from(fault: Fault) -> Self {
        ParseError { fault, code: 0, at: 0 }
    }
}

/// An unsupported format code at `at`.
pub fn unsupported(code: u8, at: u64) -> ParseError {
    ParseError { fault: Fault::UNSUPPORTED, code, at }
}

/// `RPC_X_ENUM_VALUE_OUT_OF_RANGE`: an `enum16` value over 0x7fff.
pub const RPC_X_ENUM_VALUE_OUT_OF_RANGE: u32 = 1781;

/// The process the interpreter works in: its memory, the format strings
/// in it, and the stub's allocator.
pub trait Mem {
    fn read(&mut self, addr: u64, out: &mut [u8]) -> Result<(), Fault>;
    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), Fault>;
    /// `pfnAllocate`: `size` bytes, not necessarily zeroed.
    fn alloc(&mut self, size: u64) -> Result<u64, Fault>;
    /// `pfnFree`.
    fn free(&mut self, addr: u64);

    fn u8(&mut self, addr: u64) -> Result<u8, Fault> {
        let mut b = [0u8; 1];
        self.read(addr, &mut b)?;
        Ok(b[0])
    }
    fn u16(&mut self, addr: u64) -> Result<u16, Fault> {
        let mut b = [0u8; 2];
        self.read(addr, &mut b)?;
        Ok(u16::from_le_bytes(b))
    }
    fn u32(&mut self, addr: u64) -> Result<u32, Fault> {
        let mut b = [0u8; 4];
        self.read(addr, &mut b)?;
        Ok(u32::from_le_bytes(b))
    }
    fn u64(&mut self, addr: u64) -> Result<u64, Fault> {
        let mut b = [0u8; 8];
        self.read(addr, &mut b)?;
        Ok(u64::from_le_bytes(b))
    }
    fn put_u64(&mut self, addr: u64, v: u64) -> Result<(), Fault> {
        self.write(addr, &v.to_le_bytes())
    }
    /// Allocate `size` bytes through `pfnAllocate` and zero them.
    fn alloc_zeroed(&mut self, size: u64) -> Result<u64, Fault> {
        let p = self.alloc(size.max(1))?;
        if p == 0 {
            return Err(Fault::NO_MEMORY);
        }
        self.zero(p, size)?;
        Ok(p)
    }
    fn zero(&mut self, addr: u64, size: u64) -> Result<(), Fault> {
        let z = [0u8; 64];
        let mut at = 0;
        while at < size {
            let n = (size - at).min(64);
            self.write(addr + at, &z[..n as usize])?;
            at += n;
        }
        Ok(())
    }
}

/// A primitive type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Base {
    U8,
    I8,
    Char,
    U16,
    I16,
    WChar,
    U32,
    I32,
    /// `enum16`: an `int` in memory, 16 bits on the wire.
    Enum16,
    F32,
    ErrorStatus,
    U64,
    I64,
    F64,
    /// `__int3264`: pointer-sized in memory, 32 bits on the NDR 2.0 wire.
    Int3264,
    UInt3264,
}

impl Base {
    pub fn mem_size(self) -> u32 {
        match self {
            Base::U8 | Base::I8 | Base::Char => 1,
            Base::U16 | Base::I16 | Base::WChar => 2,
            Base::U32 | Base::I32 | Base::Enum16 | Base::F32 | Base::ErrorStatus => 4,
            Base::U64 | Base::I64 | Base::F64 | Base::Int3264 | Base::UInt3264 => 8,
        }
    }

    pub fn wire_size(self, ndr64: bool) -> u32 {
        match self {
            Base::Enum16 => 2,
            Base::Int3264 | Base::UInt3264 if !ndr64 => 4,
            other => other.mem_size(),
        }
    }

    fn signed(self) -> bool {
        matches!(self, Base::I8 | Base::I16 | Base::I32 | Base::I64 | Base::Enum16 | Base::Int3264)
    }

    /// Widen a value of this type's memory size to 64 bits.
    pub fn extend(self, raw: u64) -> u64 {
        let bits = self.mem_size() * 8;
        if bits == 64 {
            return raw;
        }
        let raw = raw & ((1u64 << bits) - 1);
        if self.signed() && raw >> (bits - 1) != 0 { raw | (u64::MAX << bits) } else { raw }
    }
}

/// Where a correlation's variable lives (C706 14.3.3.2; MIDL's
/// conformance descriptors).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Src {
    Const(u64),
    /// An offset into the call's argument area (NDR 2.0 top-level).
    Stack(u32),
    /// An offset from the start of the enclosing structure (NDR 2.0
    /// pointer conformance).
    StructStart(i32),
    /// An offset from the end of the structure's fixed part (NDR 2.0
    /// normal conformance: a conformant structure's own array).
    StructEnd(i32),
    /// NDR64: from the enclosing structure's start, or from the argument
    /// area at the top level.
    Rel(u32),
}

/// The operator applied to the variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    None,
    /// The variable is a pointer; the value is what it points at.
    Deref,
    Div2,
    Mul2,
    Add1,
    Sub1,
}

/// A size, length or switch correlation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Corr {
    pub src: Src,
    /// The type of the value finally read.
    pub base: Base,
    pub op: Op,
}

pub type TyId = u32;

/// How many elements an array has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    Fixed(u32),
    Conf(Corr),
    ConfVar(Corr, Corr),
    /// A fixed-size array with a varying part.
    Var(u32, Corr),
}

impl Count {
    pub fn conformant(&self) -> bool {
        matches!(self, Count::Conf(_) | Count::ConfVar(..))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Array {
    /// Wire alignment of the elements, in bytes.
    pub align: u8,
    /// Memory size of one element.
    pub elem_size: u32,
    /// `None`: the elements are plain data, copied as bytes.
    pub elem: Option<TyId>,
    pub count: Count,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Member {
    Field {
        offset: u32,
        ty: TyId,
    },
    /// Align the wire (NDR64 `FC64_BUFFER_ALIGN`).
    Align(u8),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Struct<A: Alloc> {
    pub align: u8,
    /// Memory size of the fixed part.
    pub size: u32,
    pub members: Vec<Member, A>,
    /// The conformant array or string at the end.
    pub conf: Option<TyId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PtrKind {
    Ref,
    Unique,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Union<A: Alloc> {
    pub switch: Base,
    /// Memory offset of the union body from the discriminant.
    pub body: u32,
    /// Memory size of the whole encapsulated union.
    pub size: u32,
    pub align: u8,
    pub arms: Vec<(i64, Option<TyId>), A>,
    /// `None`: no default arm (`RPC_S_INVALID_TAG`); `Some(None)`: empty.
    pub default: Option<Option<TyId>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ty<A: Alloc> {
    Base(Base),
    /// Plain data: wire layout equals memory layout.
    Blob {
        align: u8,
        size: u32,
    },
    Struct(Struct<A>),
    Array(Array),
    /// A conformant varying string, NUL-terminated in memory.
    String {
        wide: bool,
        size: Option<Corr>,
    },
    Ptr {
        kind: PtrKind,
        pointee: TyId,
    },
    Union(Union<A>),
    /// Placeholder while a recursive type is parsed.
    Pending,
}

/// A parsed type graph, nodes memoized by their format address.
#[derive(Clone, Debug)]
pub struct Types<A: Alloc> {
    pub nodes: Vec<Ty<A>, A>,
    memo: Vec<(u64, TyId), A>,
    a: A,
}

impl<A: Alloc> Types<A> {
    pub fn new(a: &A) -> Types<A> {
        Types { nodes: Vec::new_in(a.clone()), memo: Vec::new_in(a.clone()), a: a.clone() }
    }

    pub fn alloc(&self) -> &A {
        &self.a
    }

    pub fn get(&self, id: TyId) -> &Ty<A> {
        &self.nodes[id as usize]
    }

    pub fn add(&mut self, ty: Ty<A>) -> TyId {
        self.nodes.push(ty);
        (self.nodes.len() - 1) as TyId
    }

    /// The node parsed from `key`, if any.
    pub fn find(&self, key: u64) -> Option<TyId> {
        self.memo.iter().find(|(k, _)| *k == key).map(|(_, id)| *id)
    }

    /// Reserve a node for `key` before parsing it (recursive types).
    pub fn reserve(&mut self, key: u64) -> TyId {
        let id = self.add(Ty::Pending);
        self.memo.push((key, id));
        id
    }

    pub fn set(&mut self, id: TyId, ty: Ty<A>) {
        self.nodes[id as usize] = ty;
    }

    /// The memory size of a type's fixed part.
    pub fn mem_size(&self, id: TyId) -> u32 {
        match self.get(id) {
            Ty::Base(b) => b.mem_size(),
            Ty::Blob { size, .. } => *size,
            Ty::Struct(s) => s.size,
            Ty::Array(a) => match a.count {
                Count::Fixed(n) | Count::Var(n, _) => n.saturating_mul(a.elem_size),
                _ => 0,
            },
            Ty::Ptr { .. } | Ty::String { .. } => 8,
            Ty::Union(u) => u.size,
            Ty::Pending => 0,
        }
    }
}

/// `PARAM_ATTRIBUTES` (identical in NDR 2.0 and NDR64).
pub mod attr {
    pub const MUST_SIZE: u16 = 0x0001;
    pub const MUST_FREE: u16 = 0x0002;
    pub const IS_PIPE: u16 = 0x0004;
    pub const IN: u16 = 0x0008;
    pub const OUT: u16 = 0x0010;
    pub const RETURN: u16 = 0x0020;
    pub const BASETYPE: u16 = 0x0040;
    pub const BY_VALUE: u16 = 0x0080;
    pub const SIMPLE_REF: u16 = 0x0100;
    pub const DONT_CALL_FREE_INST: u16 = 0x0200;
    pub const SAVE_FOR_ASYNC_FINISH: u16 = 0x0400;
    /// `ServerAllocSize`, in 8-byte units.
    pub const SERVER_ALLOC_SHIFT: u16 = 13;
}

/// One parameter of a procedure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Param {
    pub attrs: u16,
    pub offset: u32,
    pub ty: TyId,
}

/// How a procedure gets its binding handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    /// An explicit `handle_t` parameter at this argument offset.
    Explicit(u32),
    /// The stub descriptor's implicit primitive handle.
    Implicit,
}

/// A parsed procedure.
#[derive(Clone, Debug)]
pub struct Proc<A: Alloc> {
    pub ndr64: bool,
    pub procnum: u16,
    /// Size of the argument area, return value included.
    pub stack_size: u32,
    pub handle: Handle,
    pub params: Vec<Param, A>,
    pub types: Types<A>,
}

impl<A: Alloc> Proc<A> {
    pub fn has_return(&self) -> bool {
        self.params.iter().any(|p| p.attrs & attr::RETURN != 0)
    }
}

/// The context correlations are evaluated in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ctx {
    /// The argument area.
    pub stack: u64,
    /// The enclosing structure: its address and fixed size.
    pub st: Option<(u64, u32)>,
}

/// Read a value of type `base` at `addr`, widened.
pub fn read_value<M: Mem>(mem: &mut M, base: Base, addr: u64) -> Result<u64, Fault> {
    let n = base.mem_size() as usize;
    let mut b = [0u8; 8];
    mem.read(addr, &mut b[..n])?;
    Ok(base.extend(u64::from_le_bytes(b)))
}

/// Evaluate a correlation to a count: a negative or over-32-bit result is
/// `RPC_S_INVALID_BOUND`.
pub fn eval<M: Mem>(mem: &mut M, c: &Corr, ctx: Ctx) -> Result<u64, Fault> {
    let st = |f: fn(u64, u32) -> u64| ctx.st.map(|(a, s)| f(a, s)).ok_or(Fault::UNSUPPORTED);
    let addr = match c.src {
        Src::Const(v) => return apply(c.op, v as i64),
        Src::Stack(o) => ctx.stack + u64::from(o),
        Src::StructStart(o) => st(|a, _| a)?.wrapping_add(o as i64 as u64),
        Src::StructEnd(o) => st(|a, s| a + u64::from(s))?.wrapping_add(o as i64 as u64),
        Src::Rel(o) => ctx.st.map_or(ctx.stack, |(a, _)| a) + u64::from(o),
    };
    let v = if c.op == Op::Deref {
        let p = mem.u64(addr)?;
        if p == 0 {
            return Err(Fault::NULL_REF);
        }
        read_value(mem, c.base, p)?
    } else {
        read_value(mem, c.base, addr)?
    };
    apply(c.op, v as i64)
}

fn apply(op: Op, v: i64) -> Result<u64, Fault> {
    let v = match op {
        Op::None | Op::Deref => v,
        Op::Div2 => v / 2,
        Op::Mul2 => v.checked_mul(2).ok_or(Fault::BOUND)?,
        Op::Add1 => v.checked_add(1).ok_or(Fault::BOUND)?,
        Op::Sub1 => v - 1,
    };
    if !(0..=i64::from(u32::MAX)).contains(&v) {
        return Err(Fault::BOUND);
    }
    Ok(v as u64)
}
