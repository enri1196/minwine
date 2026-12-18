//! MIDL's NDR64 format structures (`ndr64types.h`'s layouts; MS-RPCE
//! 2.2.5 for the wire). Unlike NDR 2.0, every reference is an absolute
//! pointer.
//!
//! Implemented codes (D965): the base types `FC64_UINT8` to
//! `FC64_FLOAT64`, `FC64_CHAR`, `FC64_WCHAR` and `FC64_ERROR_STATUS_T`;
//! `FC64_RP`, `FC64_UP` and `FC64_OP`; `FC64_STRUCT`, `FC64_CONF_STRUCT`,
//! `FC64_BOGUS_STRUCT`, `FC64_FORCED_BOGUS_STRUCT` and the conformant
//! bogus forms with their member layouts (simple members,
//! `FC64_POINTER`, `FC64_EMBEDDED_COMPLEX`, simple regions,
//! `FC64_STRUCTPADN`, `FC64_BUFFER_ALIGN`); `FC64_FIX_ARRAY`,
//! `FC64_CONF_ARRAY`, `FC64_CONFVAR_ARRAY` and the four bogus array
//! forms without an offset descriptor; `FC64_CONF_CHAR_STRING` and
//! `FC64_CONF_WCHAR_STRING`, sized or not; `FC64_ENCAPSULATED_UNION`; and
//! correlation expressions of one variable or constant, with
//! `OP_UNARY_INDIRECTION` and `NOOP` padding. Anything else is
//! [`unsupported`].

use super::*;

/// The `FC64_*` codes this parser reads.
pub mod fc64 {
    pub const UINT8: u8 = 0x01;
    pub const INT8: u8 = 0x02;
    pub const UINT16: u8 = 0x03;
    pub const INT16: u8 = 0x04;
    pub const INT32: u8 = 0x05;
    pub const UINT32: u8 = 0x06;
    pub const INT64: u8 = 0x07;
    pub const UINT64: u8 = 0x08;
    pub const FLOAT32: u8 = 0x0b;
    pub const FLOAT64: u8 = 0x0c;
    pub const CHAR: u8 = 0x10;
    pub const WCHAR: u8 = 0x11;
    pub const ERROR_STATUS_T: u8 = 0x13;
    pub const POINTER: u8 = 0x14;
    pub const RP: u8 = 0x20;
    pub const UP: u8 = 0x21;
    pub const OP: u8 = 0x22;
    pub const STRUCT: u8 = 0x30;
    pub const CONF_STRUCT: u8 = 0x32;
    pub const BOGUS_STRUCT: u8 = 0x34;
    pub const FORCED_BOGUS_STRUCT: u8 = 0x35;
    pub const CONF_BOGUS_STRUCT: u8 = 0x36;
    pub const FORCED_CONF_BOGUS_STRUCT: u8 = 0x37;
    pub const FIX_ARRAY: u8 = 0x40;
    pub const CONF_ARRAY: u8 = 0x41;
    pub const CONFVAR_ARRAY: u8 = 0x43;
    pub const FIX_FORCED_BOGUS_ARRAY: u8 = 0x44;
    pub const FIX_BOGUS_ARRAY: u8 = 0x45;
    pub const FORCED_BOGUS_ARRAY: u8 = 0x46;
    pub const BOGUS_ARRAY: u8 = 0x47;
    pub const ENCAPSULATED_UNION: u8 = 0x50;
    pub const CONF_CHAR_STRING: u8 = 0x63;
    pub const CONF_WCHAR_STRING: u8 = 0x64;
    pub const BIND_PRIMITIVE: u8 = 0x72;
    pub const STRUCTPADN: u8 = 0x90;
    pub const EMBEDDED_COMPLEX: u8 = 0x91;
    pub const BUFFER_ALIGN: u8 = 0x92;
    pub const END: u8 = 0x93;
}

/// Expression tokens of a correlation descriptor.
mod expr {
    pub const CONST32: u8 = 1;
    pub const CONST64: u8 = 2;
    pub const VAR: u8 = 3;
    pub const OPER: u8 = 4;
    pub const NOOP: u8 = 5;
    /// `OP_UNARY_INDIRECTION`.
    pub const OP_INDIRECTION: u8 = 5;
}

/// `NDR64_PROC_FLAGS` bits.
mod proc_flags {
    pub const HANDLE_TYPE: u32 = 0x7;
    pub const IS_OBJECT: u32 = 0x100;
}

pub fn base(code: u8) -> Option<Base> {
    Some(match code {
        fc64::UINT8 => Base::U8,
        fc64::INT8 => Base::I8,
        fc64::UINT16 => Base::U16,
        fc64::INT16 => Base::I16,
        fc64::INT32 => Base::I32,
        fc64::UINT32 => Base::U32,
        fc64::INT64 => Base::I64,
        fc64::UINT64 => Base::U64,
        fc64::FLOAT32 => Base::F32,
        fc64::FLOAT64 => Base::F64,
        fc64::CHAR => Base::Char,
        fc64::WCHAR => Base::WChar,
        fc64::ERROR_STATUS_T => Base::ErrorStatus,
        _ => return None,
    })
}

struct Parser<'m, M: Mem, A: Alloc> {
    mem: &'m mut M,
    types: Types<A>,
}

/// Parse the `NDR64_PROC_FORMAT` at `at`.
pub fn parse_proc<M: Mem, A: Alloc>(mem: &mut M, at: u64, a: &A) -> Result<Proc<A>, ParseError> {
    let flags = mem.u32(at)?;
    if flags & proc_flags::IS_OBJECT != 0 {
        return Err(unsupported(1, at));
    }
    let stack_size = mem.u32(at + 4)?;
    let nparams = mem.u16(at + 20)?;
    let ext = u64::from(mem.u16(at + 22)?);
    let handle = match flags & proc_flags::HANDLE_TYPE {
        0 => {
            let code = mem.u8(at + 24)?;
            if code != fc64::BIND_PRIMITIVE {
                return Err(unsupported(code, at + 24));
            }
            Handle::Explicit(u32::from(mem.u16(at + 26)?))
        }
        // FC64_BIND_PRIMITIVE's slot in the handle-type field.
        2 => Handle::Implicit,
        other => return Err(unsupported(other as u8, at)),
    };
    let mut ps = Parser { mem, types: Types::new(a) };
    let mut params = Vec::new_in(a.clone());
    let mut p = at + 24 + ext;
    for _ in 0..nparams {
        let ty_addr = ps.mem.u64(p)?;
        let attrs = ps.mem.u16(p + 8)?;
        let offset = ps.mem.u32(p + 12)?;
        let ty = ps.ty(ty_addr)?;
        params.push(Param { attrs, offset, ty });
        p += 16;
    }
    // The procedure number is not in an NDR64 format; the caller knows it.
    Ok(Proc { ndr64: true, procnum: 0, stack_size, handle, params, types: ps.types })
}

impl<M: Mem, A: Alloc> Parser<'_, M, A> {
    fn ty(&mut self, at: u64) -> Result<TyId, ParseError> {
        if at == 0 {
            return Err(Fault::BAD_STUB.into());
        }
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
            fc64::RP | fc64::UP | fc64::OP => {
                let kind = if code == fc64::RP { PtrKind::Ref } else { PtrKind::Unique };
                let pointee = self.mem.u64(at + 8)?;
                Ty::Ptr { kind, pointee: self.ty(pointee)? }
            }
            fc64::STRUCT => Ty::Blob { align: self.align_of(at + 1)?, size: self.mem.u32(at + 4)? },
            fc64::CONF_STRUCT => {
                let align = self.align_of(at + 1)?;
                let size = self.mem.u32(at + 4)?;
                let arr = self.mem.u64(at + 8)?;
                let conf = self.ty(arr)?;
                let blob = self.types.add(Ty::Blob { align, size });
                let mut members = Vec::new_in(self.types.alloc().clone());
                members.push(Member::Field { offset: 0, ty: blob });
                Ty::Struct(Struct { align, size, members, conf: Some(conf) })
            }
            fc64::BOGUS_STRUCT | fc64::FORCED_BOGUS_STRUCT => self.bogus(at, None, at + 32)?,
            fc64::CONF_BOGUS_STRUCT | fc64::FORCED_CONF_BOGUS_STRUCT => {
                let arr = self.mem.u64(at + 32)?;
                self.bogus(at, Some(arr), at + 40)?
            }
            fc64::FIX_ARRAY => {
                if self.mem.u8(at + 2)? & 1 != 0 {
                    return Err(unsupported(code, at));
                }
                Ty::Blob { align: self.align_of(at + 1)?, size: self.mem.u32(at + 4)? }
            }
            fc64::CONF_ARRAY | fc64::CONFVAR_ARRAY => {
                let align = self.align_of(at + 1)?;
                let flags = self.mem.u8(at + 2)?;
                if flags & 1 != 0 {
                    return Err(unsupported(code, at + 2));
                }
                let elem_size = self.mem.u32(at + 4)?;
                let c = self.mem.u64(at + 8)?;
                let conf = self.corr(c)?;
                let (count, info) = if code == fc64::CONFVAR_ARRAY {
                    let v = self.mem.u64(at + 16)?;
                    let var = self.corr(v)?;
                    (Count::ConfVar(conf, var), at + 24)
                } else {
                    (Count::Conf(conf), at + 16)
                };
                // NDR64_ARRAY_ELEMENT_INFO: always after a conformant
                // array, after a conformant varying one only with
                // HasElementInfo.
                let elem = if code == fc64::CONF_ARRAY || flags & 2 != 0 {
                    let e = self.mem.u64(info + 8)?;
                    let t = self.ty(e)?;
                    if self.plain(t) { None } else { Some(t) }
                } else {
                    None
                };
                Ty::Array(Array { align, elem_size, elem, count })
            }
            fc64::FIX_FORCED_BOGUS_ARRAY | fc64::FIX_BOGUS_ARRAY | fc64::FORCED_BOGUS_ARRAY | fc64::BOGUS_ARRAY => {
                let align = self.align_of(at + 1)?;
                let n = self.mem.u32(at + 4)?;
                let e = self.mem.u64(at + 8)?;
                let elem = self.ty(e)?;
                let elem_size = self.types.mem_size(elem);
                let count = if matches!(code, fc64::FIX_FORCED_BOGUS_ARRAY | fc64::FIX_BOGUS_ARRAY) {
                    Count::Fixed(n)
                } else {
                    let (c, v, o) = (self.mem.u64(at + 16)?, self.mem.u64(at + 24)?, self.mem.u64(at + 32)?);
                    if o != 0 {
                        return Err(unsupported(code, at + 32));
                    }
                    match (c, v) {
                        (0, 0) => Count::Fixed(n),
                        (c, 0) => Count::Conf(self.corr(c)?),
                        (0, v) => Count::Var(n, self.corr(v)?),
                        (c, v) => Count::ConfVar(self.corr(c)?, self.corr(v)?),
                    }
                };
                Ty::Array(Array { align, elem_size, elem: Some(elem), count })
            }
            fc64::CONF_CHAR_STRING | fc64::CONF_WCHAR_STRING => {
                let size = if self.mem.u8(at + 1)? & 1 != 0 {
                    let c = self.mem.u64(at + 8)?;
                    Some(self.corr(c)?)
                } else {
                    None
                };
                Ty::String { wide: code == fc64::CONF_WCHAR_STRING, size }
            }
            fc64::ENCAPSULATED_UNION => self.union(at)?,
            other => return Err(unsupported(other, at)),
        })
    }

    fn plain(&self, t: TyId) -> bool {
        matches!(self.types.get(t), Ty::Base(_) | Ty::Blob { .. })
    }

    fn bogus(&mut self, at: u64, conf: Option<u64>, members_at: u64) -> Result<Ty<A>, ParseError> {
        let align = self.align_of(at + 1)?;
        let size = self.mem.u32(at + 4)?;
        let mut ptr = self.mem.u64(at + 24)?;
        let conf = match conf {
            Some(c) => Some(self.ty(c)?),
            None => None,
        };
        let mut members = Vec::new_in(self.types.alloc().clone());
        let mut m = members_at;
        let mut mo = 0u32;
        loop {
            let code = self.mem.u8(m)?;
            if let Some(b) = base(code) {
                let t = self.types.add(Ty::Base(b));
                members.push(Member::Field { offset: mo, ty: t });
                mo += b.mem_size();
                m += 8;
                continue;
            }
            match code {
                fc64::POINTER => {
                    if ptr == 0 {
                        return Err(unsupported(code, m));
                    }
                    let t = self.ty(ptr)?;
                    ptr += 16;
                    members.push(Member::Field { offset: mo, ty: t });
                    mo += 8;
                    m += 8;
                }
                fc64::STRUCT => {
                    let blob = Ty::Blob { align: self.align_of(m + 1)?, size: u32::from(self.mem.u16(m + 2)?) };
                    let t = self.types.add(blob);
                    members.push(Member::Field { offset: mo, ty: t });
                    mo += self.types.mem_size(t);
                    m += 8;
                }
                fc64::EMBEDDED_COMPLEX => {
                    let e = self.mem.u64(m + 8)?;
                    let t = self.ty(e)?;
                    members.push(Member::Field { offset: mo, ty: t });
                    mo += self.types.mem_size(t);
                    m += 16;
                }
                fc64::STRUCTPADN => {
                    mo += u32::from(self.mem.u16(m + 2)?);
                    m += 8;
                }
                fc64::BUFFER_ALIGN => {
                    members.push(Member::Align(self.align_of(m + 1)?));
                    m += 8;
                }
                fc64::END => break,
                other => return Err(unsupported(other, m)),
            }
        }
        Ok(Ty::Struct(Struct { align, size, members, conf }))
    }

    fn union(&mut self, at: u64) -> Result<Ty<A>, ParseError> {
        let align = self.align_of(at + 1)?;
        let sw = self.mem.u8(at + 3)?;
        let switch = base(sw).ok_or(unsupported(sw, at + 3))?;
        let body = self.mem.u32(at + 4)?;
        let size = self.mem.u32(at + 8)?;
        let n = self.mem.u32(at + 20)?;
        let mut arms = Vec::new_in(self.types.alloc().clone());
        let mut a = at + 24;
        for _ in 0..n {
            let case = self.mem.u64(a)? as i64;
            let t = self.mem.u64(a + 8)?;
            let t = if t == 0 { None } else { Some(self.ty(t)?) };
            arms.push((case, t));
            a += 24;
        }
        let default = if self.mem.u32(a)? == u32::MAX {
            None
        } else {
            match self.mem.u64(a)? {
                0 => Some(None),
                t => Some(Some(self.ty(t)?)),
            }
        };
        Ok(Ty::Union(Union { switch, body, size, align, arms, default }))
    }

    /// A correlation descriptor: a 32-bit flags word, then the
    /// expression.
    fn corr(&mut self, at: u64) -> Result<Corr, ParseError> {
        if at == 0 {
            return Err(unsupported(0, at));
        }
        let mut e = at + 4;
        let mut op = Op::None;
        let mut cast = None;
        loop {
            let tok = self.mem.u8(e)?;
            match tok {
                expr::NOOP => e += u64::from(self.mem.u8(e + 1)?.max(4)),
                expr::OPER => {
                    let o = self.mem.u8(e + 1)?;
                    if o != expr::OP_INDIRECTION || op != Op::None {
                        return Err(unsupported(o, e + 1));
                    }
                    op = Op::Deref;
                    let c = self.mem.u8(e + 2)?;
                    cast = Some(base(c).ok_or(unsupported(c, e + 2))?);
                    e += 4;
                }
                expr::VAR => {
                    let vt = self.mem.u8(e + 1)?;
                    let off = self.mem.u32(e + 4)?;
                    let b = match cast {
                        Some(b) => b,
                        None => base(vt).ok_or(unsupported(vt, e + 1))?,
                    };
                    return Ok(Corr { src: Src::Rel(off), base: b, op });
                }
                expr::CONST32 if op == Op::None => {
                    return Ok(Corr { src: Src::Const(u64::from(self.mem.u32(e + 4)?)), base: Base::U32, op });
                }
                expr::CONST64 if op == Op::None => {
                    return Ok(Corr { src: Src::Const(self.mem.u64(e + 8)?), base: Base::U64, op });
                }
                other => return Err(unsupported(other, e)),
            }
        }
    }
}
