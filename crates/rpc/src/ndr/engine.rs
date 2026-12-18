//! Marshalling, unmarshalling and freeing over a [`Types`] graph, in NDR
//! 2.0 or NDR64 (C706 chapter 14; MS-RPCE 2.2.5).
//!
//! The two syntaxes differ here only in sizes: NDR 2.0 carries referent
//! identifiers and array counts in 4 bytes, NDR64 in 8 bytes aligned to
//! 8. The order is C706's: a constructed type's embedded pointees follow
//! the outermost constructed type, each pointee's own pointees right
//! after it; a conformant structure's maximum count comes first.

use alloc::vec::Vec;

use super::*;

/// A pointee whose representation is deferred: its type, the address of
/// the pointer, and the context of the structure that held it.
type Deferred = (TyId, u64, Ctx);

/// The marshaller: memory to stub data.
#[derive(Debug)]
pub struct Enc<'m, M: Mem, A: Alloc> {
    pub mem: &'m mut M,
    pub types: &'m Types<A>,
    pub ndr64: bool,
    pub out: Vec<u8, A>,
    deferred: Vec<Deferred, A>,
    referent: u32,
}

fn int_size(ndr64: bool) -> usize {
    if ndr64 { 8 } else { 4 }
}

impl<'m, M: Mem, A: Alloc> Enc<'m, M, A> {
    pub fn new(mem: &'m mut M, types: &'m Types<A>, ndr64: bool) -> Self {
        let a = types.alloc().clone();
        Enc { mem, types, ndr64, out: Vec::new_in(a.clone()), deferred: Vec::new_in(a), referent: 0 }
    }

    fn align(&mut self, n: usize) {
        let n = n.max(1);
        while !self.out.len().is_multiple_of(n) {
            self.out.push(0);
        }
    }

    fn put_int(&mut self, v: u64, size: usize) {
        self.align(size);
        self.out.extend_from_slice(&v.to_le_bytes()[..size]);
    }

    fn put_count(&mut self, v: u64) {
        self.put_int(v, int_size(self.ndr64));
    }

    fn put_referent(&mut self, nonnull: bool) {
        let id = if nonnull {
            self.referent += 1;
            0x0002_0000 + 4 * u64::from(self.referent)
        } else {
            0
        };
        self.put_count(id);
    }

    fn copy(&mut self, addr: u64, n: u64) -> Result<(), Fault> {
        let start = self.out.len();
        let n = usize::try_from(n).map_err(|_| Fault::BOUND)?;
        if n > crate::pdu::MAX_STUB {
            return Err(Fault::BOUND);
        }
        self.out.resize(start + n, 0);
        self.mem.read(addr, &mut self.out[start..])
    }

    /// Marshal the object at `addr` as a top-level value: its own
    /// embedded pointees follow it.
    pub fn top(&mut self, ty: TyId, addr: u64, ctx: Ctx) -> Result<(), Fault> {
        let saved = core::mem::replace(&mut self.deferred, Vec::new_in(self.types.alloc().clone()));
        let r = self.put(ty, addr, ctx, true);
        let mine = core::mem::replace(&mut self.deferred, saved);
        r?;
        for (t, p, c) in mine {
            self.top(t, p, c)?;
        }
        Ok(())
    }

    /// Marshal the object at `addr`. `top` is set for a parameter's own
    /// pointer and for pointers that are pointees: a `[ref]` one has no
    /// representation and its pointee follows at once.
    pub fn put(&mut self, ty: TyId, addr: u64, ctx: Ctx, top: bool) -> Result<(), Fault> {
        match self.types.get(ty) {
            Ty::Base(b) => self.put_base(*b, addr),
            Ty::Blob { align, size } => {
                self.align(usize::from(*align));
                self.copy(addr, u64::from(*size))
            }
            Ty::Struct(s) => self.put_struct(s, addr, ctx),
            Ty::Array(a) => {
                let a = *a;
                self.put_array(&a, addr, ctx, None)
            }
            Ty::String { wide, size } => {
                let (wide, size) = (*wide, *size);
                self.put_string(wide, size, addr, ctx, None)
            }
            Ty::Ptr { kind, pointee } => {
                let (kind, pointee) = (*kind, *pointee);
                let p = self.mem.u64(addr)?;
                if kind == PtrKind::Ref && p == 0 {
                    return Err(Fault::NULL_REF);
                }
                if top {
                    if kind == PtrKind::Unique {
                        self.put_referent(p != 0);
                    }
                    if p != 0 {
                        self.top(pointee, p, ctx)?;
                    }
                } else {
                    self.put_referent(p != 0);
                    if p != 0 {
                        self.deferred.push((pointee, p, ctx));
                    }
                }
                Ok(())
            }
            Ty::Union(u) => self.put_union(u, addr, ctx),
            Ty::Pending => Err(Fault::UNSUPPORTED),
        }
    }

    fn put_base(&mut self, b: Base, addr: u64) -> Result<(), Fault> {
        let v = read_value(self.mem, b, addr)?;
        if b == Base::Enum16 && v > 0x7fff {
            return Err(Fault(RPC_X_ENUM_VALUE_OUT_OF_RANGE));
        }
        self.put_int(v, b.wire_size(self.ndr64) as usize);
        Ok(())
    }

    fn put_struct(&mut self, s: &Struct<A>, addr: u64, ctx: Ctx) -> Result<(), Fault> {
        let sctx = Ctx { st: Some((addr, s.size)), ..ctx };
        let conf_max = match s.conf {
            Some(c) => {
                let max = self.conf_max(c, addr + u64::from(s.size), sctx)?;
                self.put_count(max);
                Some(max)
            }
            None => None,
        };
        self.align(usize::from(s.align));
        for m in &s.members {
            match *m {
                Member::Field { offset, ty } => self.put(ty, addr + u64::from(offset), sctx, false)?,
                Member::Align(n) => self.align(usize::from(n)),
            }
        }
        if let (Some(c), Some(max)) = (s.conf, conf_max) {
            let tail = addr + u64::from(s.size);
            match self.types.get(c) {
                Ty::Array(a) => {
                    let a = *a;
                    self.put_array(&a, tail, sctx, Some(max))?;
                }
                Ty::String { wide, size } => {
                    let (wide, size) = (*wide, *size);
                    self.put_string(wide, size, tail, sctx, Some(max))?;
                }
                _ => return Err(Fault::UNSUPPORTED),
            }
        }
        Ok(())
    }

    /// The maximum count of a conformant array or string at `addr`.
    fn conf_max(&mut self, ty: TyId, addr: u64, ctx: Ctx) -> Result<u64, Fault> {
        match self.types.get(ty) {
            Ty::Array(Array { count: Count::Conf(c) | Count::ConfVar(c, _), .. }) => {
                let c = *c;
                eval(self.mem, &c, ctx)
            }
            Ty::String { size: Some(c), .. } => {
                let c = *c;
                eval(self.mem, &c, ctx)
            }
            Ty::String { wide, size: None } => {
                let wide = *wide;
                Ok(strlen(self.mem, addr, wide)? + 1)
            }
            _ => Err(Fault::UNSUPPORTED),
        }
    }

    fn put_array(&mut self, a: &Array, addr: u64, ctx: Ctx, hoisted: Option<u64>) -> Result<(), Fault> {
        let max = match a.count {
            Count::Fixed(n) | Count::Var(n, _) => u64::from(n),
            Count::Conf(c) | Count::ConfVar(c, _) => match hoisted {
                Some(m) => m,
                None => {
                    let m = eval(self.mem, &c, ctx)?;
                    self.put_count(m);
                    m
                }
            },
        };
        let len = match a.count {
            Count::ConfVar(_, v) | Count::Var(_, v) => {
                let len = eval(self.mem, &v, ctx)?;
                if len > max {
                    return Err(Fault::BOUND);
                }
                self.put_count(0);
                self.put_count(len);
                len
            }
            _ => max,
        };
        self.align(usize::from(a.align));
        match a.elem {
            None => self.copy(addr, len.checked_mul(u64::from(a.elem_size)).ok_or(Fault::BOUND)?),
            Some(e) => {
                for i in 0..len {
                    self.put(e, addr + i * u64::from(a.elem_size), ctx, false)?;
                }
                Ok(())
            }
        }
    }

    fn put_string(
        &mut self,
        wide: bool,
        size: Option<Corr>,
        addr: u64,
        ctx: Ctx,
        hoisted: Option<u64>,
    ) -> Result<(), Fault> {
        let len = strlen(self.mem, addr, wide)? + 1;
        let max = match (hoisted, size) {
            (Some(m), _) => m,
            (None, Some(c)) => {
                let m = eval(self.mem, &c, ctx)?;
                self.put_count(m);
                m
            }
            (None, None) => {
                self.put_count(len);
                len
            }
        };
        if len > max {
            return Err(Fault::BOUND);
        }
        self.put_count(0);
        self.put_count(len);
        self.copy(addr, len * if wide { 2 } else { 1 })
    }

    fn put_union(&mut self, u: &Union<A>, addr: u64, ctx: Ctx) -> Result<(), Fault> {
        let v = read_value(self.mem, u.switch, addr)?;
        let arm = select(u, v)?;
        self.align(usize::from(u.align));
        self.put_int(v, u.switch.wire_size(self.ndr64) as usize);
        if let Some(t) = arm {
            self.put(t, addr + u64::from(u.body), ctx, false)?;
        }
        Ok(())
    }
}

/// The arm of `u` for discriminant `v`.
fn select<A: Alloc>(u: &Union<A>, v: u64) -> Result<Option<TyId>, Fault> {
    let v = v as i64;
    match u.arms.iter().find(|(c, _)| u.switch.extend(*c as u64) as i64 == v) {
        Some((_, t)) => Ok(*t),
        None => u.default.ok_or(Fault(RPC_S_INVALID_TAG)),
    }
}

/// The length of the NUL-terminated string at `addr`, in characters.
pub fn strlen<M: Mem>(mem: &mut M, addr: u64, wide: bool) -> Result<u64, Fault> {
    let w = if wide { 2 } else { 1 };
    let mut n = 0u64;
    loop {
        let c = if wide { u64::from(mem.u16(addr + n * w)?) } else { u64::from(mem.u8(addr + n)?) };
        if c == 0 {
            return Ok(n);
        }
        n += 1;
        if n > u64::from(u32::MAX) {
            return Err(Fault::BOUND);
        }
    }
}

/// The unmarshaller: stub data to memory.
///
/// Memory for pointees is taken from `pfnAllocate` when the pointer in
/// memory is NULL and reused otherwise: a server's memory starts zeroed,
/// so it always allocates; a client fills the caller's existing pointees.
#[derive(Debug)]
pub struct Dec<'m, 'b, M: Mem, A: Alloc> {
    pub mem: &'m mut M,
    pub types: &'m Types<A>,
    pub ndr64: bool,
    pub b: &'b [u8],
    pub at: usize,
    deferred: Vec<Deferred, A>,
    /// Memory this unmarshaller allocated, for the caller to free on
    /// failure.
    pub allocated: Vec<u64, A>,
}

impl<'m, 'b, M: Mem, A: Alloc> Dec<'m, 'b, M, A> {
    pub fn new(mem: &'m mut M, types: &'m Types<A>, ndr64: bool, b: &'b [u8]) -> Self {
        let a = types.alloc().clone();
        Dec { mem, types, ndr64, b, at: 0, deferred: Vec::new_in(a.clone()), allocated: Vec::new_in(a) }
    }

    fn align(&mut self, n: usize) -> Result<(), Fault> {
        let to = self.at.next_multiple_of(n.max(1));
        if to > self.b.len() {
            return Err(Fault::BAD_STUB);
        }
        self.at = to;
        Ok(())
    }

    fn take(&mut self, n: usize) -> Result<&'b [u8], Fault> {
        let end = self.at.checked_add(n).ok_or(Fault::BAD_STUB)?;
        let s = self.b.get(self.at..end).ok_or(Fault::BAD_STUB)?;
        self.at = end;
        Ok(s)
    }

    fn get_int(&mut self, size: usize) -> Result<u64, Fault> {
        self.align(size)?;
        let s = self.take(size)?;
        let mut b = [0u8; 8];
        b[..size].copy_from_slice(s);
        Ok(u64::from_le_bytes(b))
    }

    fn get_count(&mut self) -> Result<u64, Fault> {
        let v = self.get_int(int_size(self.ndr64))?;
        if v > u64::from(u32::MAX) {
            return Err(Fault::BAD_STUB);
        }
        Ok(v)
    }

    /// The next count, without consuming it.
    fn peek_count(&self) -> Result<u64, Fault> {
        let n = int_size(self.ndr64);
        let at = self.at.next_multiple_of(n);
        let s = self.b.get(at..at + n).ok_or(Fault::BAD_STUB)?;
        let mut b = [0u8; 8];
        b[..n].copy_from_slice(s);
        Ok(u64::from_le_bytes(b))
    }

    fn alloc(&mut self, size: u64) -> Result<u64, Fault> {
        let p = self.mem.alloc_zeroed(size)?;
        self.allocated.push(p);
        Ok(p)
    }

    /// The memory an object of `ty` about to be unmarshalled needs; a
    /// conformant one's size comes from the count ahead in the stub data.
    pub fn alloc_size(&self, ty: TyId) -> Result<u64, Fault> {
        let elems = |n: u64, e: u32| n.checked_mul(u64::from(e)).ok_or(Fault::BAD_STUB);
        Ok(match self.types.get(ty) {
            Ty::Struct(s) => match s.conf {
                Some(c) => u64::from(s.size) + elems(self.peek_count()?, self.elem_size(c)?)?,
                None => u64::from(s.size),
            },
            Ty::Array(a) if a.count.conformant() => elems(self.peek_count()?, a.elem_size)?,
            Ty::String { wide, .. } => elems(self.peek_count()?, if *wide { 2 } else { 1 })?,
            _ => u64::from(self.types.mem_size(ty)),
        })
    }

    fn elem_size(&self, ty: TyId) -> Result<u32, Fault> {
        match self.types.get(ty) {
            Ty::Array(a) => Ok(a.elem_size),
            Ty::String { wide, .. } => Ok(if *wide { 2 } else { 1 }),
            _ => Err(Fault::UNSUPPORTED),
        }
    }

    /// Unmarshal a top-level object into `addr`, then its pointees.
    pub fn top(&mut self, ty: TyId, addr: u64, ctx: Ctx) -> Result<(), Fault> {
        let saved = core::mem::replace(&mut self.deferred, Vec::new_in(self.types.alloc().clone()));
        let r = self.get(ty, addr, ctx, true);
        let mine = core::mem::replace(&mut self.deferred, saved);
        r?;
        for (t, slot, c) in mine {
            let p = self.pointee(t, slot)?;
            self.top(t, p, c)?;
        }
        Ok(())
    }

    /// The pointee memory for the pointer at `slot`, allocated when NULL.
    pub fn pointee(&mut self, ty: TyId, slot: u64) -> Result<u64, Fault> {
        let p = self.mem.u64(slot)?;
        if p != 0 {
            return Ok(p);
        }
        let size = self.alloc_size(ty)?;
        let p = self.alloc(size)?;
        self.mem.put_u64(slot, p)?;
        Ok(p)
    }

    pub fn get(&mut self, ty: TyId, addr: u64, ctx: Ctx, top: bool) -> Result<(), Fault> {
        match self.types.get(ty) {
            Ty::Base(b) => {
                let b = *b;
                let v = self.get_int(b.wire_size(self.ndr64) as usize)?;
                let v = match b {
                    Base::Enum16 if v > 0x7fff => return Err(Fault(RPC_X_ENUM_VALUE_OUT_OF_RANGE)),
                    Base::Int3264 if !self.ndr64 => v as u32 as i32 as i64 as u64,
                    _ => v,
                };
                self.mem.write(addr, &v.to_le_bytes()[..b.mem_size() as usize])
            }
            Ty::Blob { align, size } => {
                let (align, size) = (*align, *size);
                self.align(usize::from(align))?;
                let s = self.take(size as usize)?;
                self.mem.write(addr, s)
            }
            Ty::Struct(s) => self.get_struct(s, addr, ctx),
            Ty::Array(a) => {
                let a = *a;
                self.get_array(&a, addr, ctx, None)
            }
            Ty::String { wide, .. } => {
                let wide = *wide;
                self.get_string(wide, addr, None)
            }
            Ty::Ptr { kind, pointee } => {
                let (kind, pointee) = (*kind, *pointee);
                if top {
                    if kind == PtrKind::Unique && self.get_count()? == 0 {
                        return self.mem.put_u64(addr, 0);
                    }
                    let p = self.pointee(pointee, addr)?;
                    self.top(pointee, p, ctx)
                } else {
                    let id = self.get_count()?;
                    if id == 0 {
                        if kind == PtrKind::Ref {
                            return Err(Fault::BAD_STUB);
                        }
                        return self.mem.put_u64(addr, 0);
                    }
                    self.deferred.push((pointee, addr, ctx));
                    Ok(())
                }
            }
            Ty::Union(u) => self.get_union(u, addr, ctx),
            Ty::Pending => Err(Fault::UNSUPPORTED),
        }
    }

    fn get_struct(&mut self, s: &Struct<A>, addr: u64, ctx: Ctx) -> Result<(), Fault> {
        let sctx = Ctx { st: Some((addr, s.size)), ..ctx };
        let max = match s.conf {
            Some(_) => Some(self.get_count()?),
            None => None,
        };
        self.align(usize::from(s.align))?;
        for m in &s.members {
            match *m {
                Member::Field { offset, ty } => self.get(ty, addr + u64::from(offset), sctx, false)?,
                Member::Align(n) => self.align(usize::from(n))?,
            }
        }
        if let (Some(c), Some(max)) = (s.conf, max) {
            let tail = addr + u64::from(s.size);
            match self.types.get(c) {
                Ty::Array(a) => {
                    let a = *a;
                    self.get_array(&a, tail, sctx, Some(max))?;
                }
                Ty::String { wide, .. } => {
                    let wide = *wide;
                    self.get_string(wide, tail, Some(max))?;
                }
                _ => return Err(Fault::UNSUPPORTED),
            }
        }
        Ok(())
    }

    fn get_array(&mut self, a: &Array, addr: u64, ctx: Ctx, hoisted: Option<u64>) -> Result<(), Fault> {
        let max = match a.count {
            Count::Fixed(n) | Count::Var(n, _) => u64::from(n),
            Count::Conf(_) | Count::ConfVar(..) => match hoisted {
                Some(m) => m,
                None => self.get_count()?,
            },
        };
        let (offset, len) = match a.count {
            Count::ConfVar(..) | Count::Var(..) => (self.get_count()?, self.get_count()?),
            _ => (0, max),
        };
        if offset.checked_add(len).is_none_or(|end| end > max) {
            return Err(Fault::BAD_STUB);
        }
        self.align(usize::from(a.align))?;
        let base = addr + offset * u64::from(a.elem_size);
        match a.elem {
            None => {
                let n = len.checked_mul(u64::from(a.elem_size)).ok_or(Fault::BAD_STUB)?;
                let s = self.take(usize::try_from(n).map_err(|_| Fault::BAD_STUB)?)?;
                self.mem.write(base, s)
            }
            Some(e) => {
                for i in 0..len {
                    self.get(e, base + i * u64::from(a.elem_size), ctx, false)?;
                }
                Ok(())
            }
        }
    }

    fn get_string(&mut self, wide: bool, addr: u64, hoisted: Option<u64>) -> Result<(), Fault> {
        let max = match hoisted {
            Some(m) => m,
            None => self.get_count()?,
        };
        let offset = self.get_count()?;
        let len = self.get_count()?;
        if offset != 0 || len == 0 || len > max {
            return Err(Fault::BAD_STUB);
        }
        let w = if wide { 2 } else { 1 };
        let s = self.take(usize::try_from(len * w).map_err(|_| Fault::BAD_STUB)?)?;
        if s[s.len() - w as usize..].iter().any(|&c| c != 0) {
            return Err(Fault::BAD_STUB);
        }
        self.mem.write(addr, s)
    }

    fn get_union(&mut self, u: &Union<A>, addr: u64, ctx: Ctx) -> Result<(), Fault> {
        self.align(usize::from(u.align))?;
        let v = self.get_int(u.switch.wire_size(self.ndr64) as usize)?;
        let v = u.switch.extend(v);
        let arm = select(u, v)?;
        self.mem.write(addr, &v.to_le_bytes()[..u.switch.mem_size() as usize])?;
        if let Some(t) = arm {
            self.get(t, addr + u64::from(u.body), ctx, false)?;
        }
        Ok(())
    }
}

/// Collect the pointees reachable from the object at `addr` (not `addr`
/// itself), children before parents, for the server to free after the
/// call (`NdrPointerFree`'s walk).
pub fn collect<M: Mem, A: Alloc>(
    mem: &mut M,
    types: &Types<A>,
    ty: TyId,
    addr: u64,
    ctx: Ctx,
    out: &mut Vec<u64, A>,
) -> Result<(), Fault> {
    match types.get(ty) {
        Ty::Ptr { pointee, .. } => {
            let p = mem.u64(addr)?;
            if p != 0 {
                collect(mem, types, *pointee, p, ctx, out)?;
                out.push(p);
            }
        }
        Ty::Struct(s) => {
            let sctx = Ctx { st: Some((addr, s.size)), ..ctx };
            for m in &s.members {
                if let Member::Field { offset, ty } = *m {
                    collect(mem, types, ty, addr + u64::from(offset), sctx, out)?;
                }
            }
            if let Some(c) = s.conf {
                collect(mem, types, c, addr + u64::from(s.size), sctx, out)?;
            }
        }
        Ty::Array(a) => {
            if let Some(e) = a.elem {
                let len = match a.count {
                    Count::Fixed(n) => u64::from(n),
                    Count::Conf(c) => eval(mem, &c, ctx)?,
                    Count::ConfVar(_, v) | Count::Var(_, v) => eval(mem, &v, ctx)?,
                };
                for i in 0..len {
                    collect(mem, types, e, addr + i * u64::from(a.elem_size), ctx, out)?;
                }
            }
        }
        Ty::Union(u) => {
            let v = read_value(mem, u.switch, addr)?;
            if let Ok(Some(t)) = select(u, v) {
                collect(mem, types, t, addr + u64::from(u.body), ctx, out)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// The memory size of an `[out]`-only object the server allocates before
/// the call, its counts from the `[in]` arguments.
pub fn out_size<M: Mem, A: Alloc>(mem: &mut M, types: &Types<A>, ty: TyId, ctx: Ctx) -> Result<u64, Fault> {
    Ok(match types.get(ty) {
        Ty::Array(Array { count: Count::Conf(c) | Count::ConfVar(c, _), elem_size, .. }) => {
            eval(mem, c, ctx)?.checked_mul(u64::from(*elem_size)).ok_or(Fault::BOUND)?
        }
        Ty::String { wide, size: Some(c) } => eval(mem, c, ctx)? * if *wide { 2 } else { 1 },
        Ty::String { size: None, .. } => return Err(Fault::BAD_STUB),
        // A conformant structure's count is one of its own members, unknown
        // before the call: IDL has no `[out]`-only conformant structure.
        Ty::Struct(s) if s.conf.is_some() => return Err(Fault::UNSUPPORTED),
        _ => u64::from(types.mem_size(ty)),
    })
}
