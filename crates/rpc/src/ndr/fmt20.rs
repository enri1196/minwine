//! MIDL's `/Oicf` NDR 2.0 format strings (Learn: "MIDL Format Strings",
//! "Oif Header", "Parameter Descriptors", "Type Format Strings").
//!
//! Implemented codes (D965): the base types, `FC_RP`/`FC_UP`/`FC_OP`
//! (simple and full forms), `FC_STRUCT`, `FC_CSTRUCT`, `FC_BOGUS_STRUCT`
//! and `FC_FORCED_BOGUS_STRUCT` with their member layouts
//! (`FC_POINTER`, `FC_EMBEDDED_COMPLEX`, `FC_ALIGNM*`, `FC_STRUCTPAD*`,
//! `FC_PAD`), `FC_CARRAY`, `FC_CVARRAY`, `FC_SMFARRAY`, `FC_LGFARRAY`,
//! `FC_BOGUS_ARRAY`, `FC_C_CSTRING`/`FC_C_WSTRING` (sized or not),
//! `FC_ENCAPSULATED_UNION`, and correlations of the normal, pointer,
//! top-level and constant kinds with no operator or `FC_DEREFERENCE`,
//! `FC_DIV_2`, `FC_MULT_2`, `FC_ADD_1`, `FC_SUB_1`. Anything else is
//! [`unsupported`].

use super::*;

/// The `FC_*` codes this parser reads.
pub mod fc {
    pub const BYTE: u8 = 0x01;
    pub const CHAR: u8 = 0x02;
    pub const SMALL: u8 = 0x03;
    pub const USMALL: u8 = 0x04;
    pub const WCHAR: u8 = 0x05;
    pub const SHORT: u8 = 0x06;
    pub const USHORT: u8 = 0x07;
    pub const LONG: u8 = 0x08;
    pub const ULONG: u8 = 0x09;
    pub const FLOAT: u8 = 0x0a;
    pub const HYPER: u8 = 0x0b;
    pub const DOUBLE: u8 = 0x0c;
    pub const ENUM16: u8 = 0x0d;
    pub const ENUM32: u8 = 0x0e;
    pub const ERROR_STATUS_T: u8 = 0x10;
    pub const RP: u8 = 0x11;
    pub const UP: u8 = 0x12;
    pub const OP: u8 = 0x13;
    pub const FP: u8 = 0x14;
    pub const STRUCT: u8 = 0x15;
    pub const CSTRUCT: u8 = 0x17;
    pub const BOGUS_STRUCT: u8 = 0x1a;
    pub const CARRAY: u8 = 0x1b;
    pub const CVARRAY: u8 = 0x1c;
    pub const SMFARRAY: u8 = 0x1d;
    pub const LGFARRAY: u8 = 0x1e;
    pub const BOGUS_ARRAY: u8 = 0x21;
    pub const C_CSTRING: u8 = 0x22;
    pub const C_WSTRING: u8 = 0x25;
    pub const ENCAPSULATED_UNION: u8 = 0x2a;
    pub const BIND_PRIMITIVE: u8 = 0x32;
    pub const POINTER: u8 = 0x36;
    pub const ALIGNM2: u8 = 0x37;
    pub const ALIGNM4: u8 = 0x38;
    pub const ALIGNM8: u8 = 0x39;
    pub const STRUCTPAD1: u8 = 0x3d;
    pub const STRUCTPAD7: u8 = 0x43;
    pub const STRING_SIZED: u8 = 0x44;
    pub const PP: u8 = 0x4b;
    pub const EMBEDDED_COMPLEX: u8 = 0x4c;
    pub const END: u8 = 0x5b;
    pub const PAD: u8 = 0x5c;
    pub const DEREFERENCE: u8 = 0x54;
    pub const DIV_2: u8 = 0x55;
    pub const MULT_2: u8 = 0x56;
    pub const ADD_1: u8 = 0x57;
    pub const SUB_1: u8 = 0x58;
    pub const FORCED_BOGUS_STRUCT: u8 = 0xb1;
    pub const INT3264: u8 = 0xb8;
    pub const UINT3264: u8 = 0xb9;
}

/// `INTERPRETER_OPT_FLAGS` and `INTERPRETER_OPT_FLAGS2` bits.
mod opt {
    pub const HAS_PIPES: u8 = 0x08;
    pub const HAS_EXTENSIONS: u8 = 0x40;
    pub const HAS_NEW_CORR_DESC: u8 = 0x01;
}

/// `Oi_*` flags of the procedure header.
mod oi {
    pub const FULL_PTR_USED: u8 = 0x01;
    pub const OBJECT_PROC: u8 = 0x04;
    pub const HAS_RPCFLAGS: u8 = 0x08;
}

/// The base type of an `FC_*` code.
pub fn base(code: u8) -> Option<Base> {
    Some(match code {
        fc::BYTE | fc::USMALL => Base::U8,
        fc::CHAR => Base::Char,
        fc::SMALL => Base::I8,
        fc::WCHAR => Base::WChar,
        fc::SHORT => Base::I16,
        fc::USHORT => Base::U16,
        fc::LONG | fc::ENUM32 => Base::I32,
        fc::ULONG => Base::U32,
        fc::FLOAT => Base::F32,
        fc::HYPER => Base::I64,
        fc::DOUBLE => Base::F64,
        fc::ENUM16 => Base::Enum16,
        fc::ERROR_STATUS_T => Base::ErrorStatus,
        fc::INT3264 => Base::Int3264,
        fc::UINT3264 => Base::UInt3264,
        _ => return None,
    })
}

struct Parser<'m, M: Mem, A: Alloc> {
    mem: &'m mut M,
    types: Types<A>,
    /// Correlation descriptors are 6 bytes with `HasNewCorrDesc`, else 4.
    corr_len: u64,
}

/// Parse the `/Oicf` procedure at `proc_addr`, its types in the type
/// format string at `types_addr`.
pub fn parse_proc<M: Mem, A: Alloc>(
    mem: &mut M,
    proc_addr: u64,
    types_addr: u64,
    a: &A,
) -> Result<Proc<A>, ParseError> {
    let p = proc_addr;
    let handle_type = mem.u8(p)?;
    let oi_flags = mem.u8(p + 1)?;
    if oi_flags & oi::OBJECT_PROC != 0 {
        return Err(unsupported(oi_flags, p + 1));
    }
    if oi_flags & oi::FULL_PTR_USED != 0 {
        return Err(unsupported(oi_flags, p + 1));
    }
    let mut at = p + 2 + if oi_flags & oi::HAS_RPCFLAGS != 0 { 4 } else { 0 };
    let procnum = mem.u16(at)?;
    let stack_size = u32::from(mem.u16(at + 2)?);
    at += 4;
    let handle = match handle_type {
        0 => {
            let code = mem.u8(at)?;
            if code != fc::BIND_PRIMITIVE {
                return Err(unsupported(code, at));
            }
            let off = mem.u16(at + 2)?;
            at += 4;
            Handle::Explicit(u32::from(off))
        }
        fc::BIND_PRIMITIVE => Handle::Implicit,
        other => return Err(unsupported(other, p)),
    };
    let flags = mem.u8(at + 4)?;
    let nparams = mem.u8(at + 5)?;
    at += 6;
    if flags & opt::HAS_PIPES != 0 {
        return Err(unsupported(flags, at - 2));
    }
    let mut corr_len = 4;
    if flags & opt::HAS_EXTENSIONS != 0 {
        let size = mem.u8(at)?;
        if mem.u8(at + 1)? & opt::HAS_NEW_CORR_DESC != 0 {
            corr_len = 6;
        }
        at += u64::from(size);
    }
    let mut ps = Parser { mem, types: Types::new(a), corr_len };
    let mut params = Vec::new_in(a.clone());
    for _ in 0..nparams {
        let attrs = ps.mem.u16(at)?;
        let offset = u32::from(ps.mem.u16(at + 2)?);
        let ty = if attrs & attr::BASETYPE != 0 {
            let code = ps.mem.u8(at + 4)?;
            let b = base(code).ok_or(unsupported(code, at + 4))?;
            ps.types.add(Ty::Base(b))
        } else {
            let off = ps.mem.u16(at + 4)?;
            ps.ty(types_addr + u64::from(off))?
        };
        params.push(Param { attrs, offset, ty });
        at += 6;
    }
    Ok(Proc { ndr64: false, procnum, stack_size, handle, params, types: ps.types })
}

fn rel(at: u64, off: i16) -> u64 {
    at.wrapping_add(off as i64 as u64)
}

impl<M: Mem, A: Alloc> Parser<'_, M, A> {
    fn i16(&mut self, at: u64) -> Result<i16, ParseError> {
        Ok(self.mem.u16(at)? as i16)
    }

    /// The type described at `at`.
    fn ty(&mut self, at: u64) -> Result<TyId, ParseError> {
        if let Some(id) = self.types.find(at) {
            return Ok(id);
        }
        let id = self.types.reserve(at);
        let ty = self.parse(at)?;
        self.types.set(id, ty);
        Ok(id)
    }

    fn align_of(&mut self, at: u64) -> Result<u8, ParseError> {
        Ok(self.mem.u8(at)?.wrapping_add(1).max(1))
    }

    fn parse(&mut self, at: u64) -> Result<Ty<A>, ParseError> {
        let code = self.mem.u8(at)?;
        if let Some(b) = base(code) {
            return Ok(Ty::Base(b));
        }
        Ok(match code {
            fc::RP | fc::UP | fc::OP => {
                let kind = if code == fc::RP { PtrKind::Ref } else { PtrKind::Unique };
                let flags = self.mem.u8(at + 1)?;
                // FC_SIMPLE_POINTER: the pointee (a base type or an
                // unsized string) follows in place.
                let pointee = if flags & 0x08 != 0 {
                    self.ty(at + 2)?
                } else {
                    let off = self.i16(at + 2)?;
                    self.ty(rel(at + 2, off))?
                };
                Ty::Ptr { kind, pointee }
            }
            fc::STRUCT => Ty::Blob { align: self.align_of(at + 1)?, size: u32::from(self.mem.u16(at + 2)?) },
            fc::CSTRUCT => {
                let align = self.align_of(at + 1)?;
                let size = u32::from(self.mem.u16(at + 2)?);
                let off = self.i16(at + 4)?;
                let conf = self.ty(rel(at + 4, off))?;
                let blob = self.types.add(Ty::Blob { align, size });
                let mut members = Vec::new_in(self.types.alloc().clone());
                members.push(Member::Field { offset: 0, ty: blob });
                Ty::Struct(Struct { align, size, members, conf: Some(conf) })
            }
            fc::BOGUS_STRUCT | fc::FORCED_BOGUS_STRUCT => self.bogus(at)?,
            fc::CARRAY | fc::CVARRAY => {
                let align = self.align_of(at + 1)?;
                let elem_size = u32::from(self.mem.u16(at + 2)?);
                let conf = self.corr(at + 4)?.ok_or(unsupported(code, at))?;
                let mut e = at + 4 + self.corr_len;
                let count = if code == fc::CVARRAY {
                    let var = self.corr(e)?.ok_or(unsupported(code, at))?;
                    e += self.corr_len;
                    Count::ConfVar(conf, var)
                } else {
                    Count::Conf(conf)
                };
                let elem = self.element(e)?;
                Ty::Array(Array { align, elem_size, elem, count })
            }
            fc::SMFARRAY | fc::LGFARRAY => {
                let align = self.align_of(at + 1)?;
                let (size, e) = if code == fc::SMFARRAY {
                    (u32::from(self.mem.u16(at + 2)?), at + 4)
                } else {
                    (self.mem.u32(at + 2)?, at + 6)
                };
                self.element(e)?;
                Ty::Blob { align, size }
            }
            fc::BOGUS_ARRAY => {
                let align = self.align_of(at + 1)?;
                let n = u32::from(self.mem.u16(at + 2)?);
                let conf = self.corr(at + 4)?;
                let var = self.corr(at + 4 + self.corr_len)?;
                let e = at + 4 + 2 * self.corr_len;
                let elem = self.complex_element(e)?;
                let elem_size = self.types.mem_size(elem);
                let count = match (conf, var) {
                    (Some(c), Some(v)) => Count::ConfVar(c, v),
                    (Some(c), None) => Count::Conf(c),
                    (None, Some(v)) => Count::Var(n, v),
                    (None, None) => Count::Fixed(n),
                };
                Ty::Array(Array { align, elem_size, elem: Some(elem), count })
            }
            fc::C_CSTRING | fc::C_WSTRING => {
                let size = if self.mem.u8(at + 1)? == fc::STRING_SIZED {
                    Some(self.corr(at + 2)?.ok_or(unsupported(code, at))?)
                } else {
                    None
                };
                Ty::String { wide: code == fc::C_WSTRING, size }
            }
            fc::ENCAPSULATED_UNION => self.union(at)?,
            other => return Err(unsupported(other, at)),
        })
    }

    /// An array's element description at `e`: plain data gives `None`.
    fn element(&mut self, e: u64) -> Result<Option<TyId>, ParseError> {
        let code = self.mem.u8(e)?;
        if code == fc::PP {
            return Err(unsupported(code, e));
        }
        let t = self.complex_element(e)?;
        Ok(match self.types.get(t) {
            Ty::Base(b) if !matches!(b, Base::Enum16 | Base::Int3264 | Base::UInt3264) => None,
            Ty::Blob { .. } => None,
            _ => Some(t),
        })
    }

    /// A complex array's element: a base type, an embedded complex type,
    /// or a pointer.
    fn complex_element(&mut self, e: u64) -> Result<TyId, ParseError> {
        let code = self.mem.u8(e)?;
        if code == fc::EMBEDDED_COMPLEX {
            let off = self.i16(e + 2)?;
            return self.ty(rel(e + 2, off));
        }
        if base(code).is_some() || matches!(code, fc::RP | fc::UP | fc::OP) {
            return self.ty(e);
        }
        Err(unsupported(code, e))
    }

    fn bogus(&mut self, at: u64) -> Result<Ty<A>, ParseError> {
        let align = self.align_of(at + 1)?;
        let size = u32::from(self.mem.u16(at + 2)?);
        let conf_off = self.i16(at + 4)?;
        let conf = if conf_off == 0 { None } else { Some(self.ty(rel(at + 4, conf_off))?) };
        let ptr_off = self.i16(at + 6)?;
        let mut ptr = if ptr_off == 0 { None } else { Some(rel(at + 6, ptr_off)) };
        let mut members = Vec::new_in(self.types.alloc().clone());
        let mut m = at + 8;
        let mut mo = 0u32;
        loop {
            let code = self.mem.u8(m)?;
            if let Some(b) = base(code) {
                let t = self.types.add(Ty::Base(b));
                members.push(Member::Field { offset: mo, ty: t });
                mo += b.mem_size();
                m += 1;
                continue;
            }
            match code {
                fc::POINTER => {
                    let p = ptr.ok_or(unsupported(code, m))?;
                    let t = self.ty(p)?;
                    ptr = Some(p + 4);
                    members.push(Member::Field { offset: mo, ty: t });
                    mo += 8;
                    m += 1;
                }
                fc::EMBEDDED_COMPLEX => {
                    mo += u32::from(self.mem.u8(m + 1)?);
                    let off = self.i16(m + 2)?;
                    let t = self.ty(rel(m + 2, off))?;
                    members.push(Member::Field { offset: mo, ty: t });
                    mo += self.types.mem_size(t);
                    m += 4;
                }
                fc::ALIGNM2 | fc::ALIGNM4 | fc::ALIGNM8 => {
                    mo = mo.next_multiple_of(1 << (code - fc::ALIGNM2 + 1));
                    m += 1;
                }
                fc::STRUCTPAD1..=fc::STRUCTPAD7 => {
                    mo += u32::from(code - fc::STRUCTPAD1 + 1);
                    m += 1;
                }
                fc::PAD => m += 1,
                fc::END => break,
                other => return Err(unsupported(other, m)),
            }
        }
        Ok(Ty::Struct(Struct { align, size, members, conf }))
    }

    fn union(&mut self, at: u64) -> Result<Ty<A>, ParseError> {
        let sw = self.mem.u8(at + 1)?;
        let switch = base(sw & 0x0f).ok_or(unsupported(sw, at + 1))?;
        let body = u32::from(sw >> 4);
        // The memory size given is the union body's; the encapsulated
        // union starts with its discriminant.
        let size = body + u32::from(self.mem.u16(at + 2)?);
        let info = self.mem.u16(at + 4)?;
        let n = u64::from(info & 0x0fff);
        let align = (((info >> 12) as u8) + 1).max(switch.wire_size(false) as u8);
        let mut arms = Vec::new_in(self.types.alloc().clone());
        let mut a = at + 6;
        for _ in 0..n {
            let case = self.mem.u32(a)?;
            let t = self.arm(a + 4)?;
            arms.push((i64::from(case), t));
            a += 6;
        }
        let def = self.mem.u16(a)?;
        let default = if def == 0xffff { None } else { Some(self.arm(a)?) };
        Ok(Ty::Union(Union { switch, body, size, align, arms, default }))
    }

    fn arm(&mut self, at: u64) -> Result<Option<TyId>, ParseError> {
        let d = self.mem.u16(at)?;
        if d == 0 {
            return Ok(None);
        }
        if d & 0xff00 == 0x8000 {
            let code = d as u8;
            let b = base(code).ok_or(unsupported(code, at))?;
            return Ok(Some(self.types.add(Ty::Base(b))));
        }
        Ok(Some(self.ty(rel(at, d as i16))?))
    }

    /// A correlation descriptor; `None` when absent (all ones).
    fn corr(&mut self, at: u64) -> Result<Option<Corr>, ParseError> {
        if self.mem.u32(at)? == u32::MAX {
            return Ok(None);
        }
        let t = self.mem.u8(at)?;
        let op = self.mem.u8(at + 1)?;
        let off = self.mem.u16(at + 2)?;
        if t & 0xf0 == 0x40 {
            let v = (u64::from(op) << 16) | u64::from(off);
            return Ok(Some(Corr { src: Src::Const(v), base: Base::U32, op: Op::None }));
        }
        let b = base(t & 0x0f).ok_or(unsupported(t, at))?;
        let src = match t & 0xf0 {
            0x00 => Src::StructEnd(i32::from(off as i16)),
            0x10 => Src::StructStart(i32::from(off as i16)),
            0x20 => Src::Stack(u32::from(off)),
            _ => return Err(unsupported(t, at)),
        };
        let op = match op {
            0 => Op::None,
            fc::DEREFERENCE => Op::Deref,
            fc::DIV_2 => Op::Div2,
            fc::MULT_2 => Op::Mul2,
            fc::ADD_1 => Op::Add1,
            fc::SUB_1 => Op::Sub1,
            other => return Err(unsupported(other, at + 1)),
        };
        Ok(Some(Corr { src, base: b, op }))
    }
}
