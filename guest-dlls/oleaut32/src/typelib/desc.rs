//! The structures that describe a type, a function and a variable, each in
//! one block of the heap with all it points at.

use automation::typelib::{Const, FUNC_DISPATCH, Layer, Leaf, Shape, VAR_CONST, param, ty};
use com::hr;
use com::variant::vt;
use guest_common::field;
use guest_common::ptr::{GuestPtr, GuestSlice, Pod};
use nt_types::abi::{
    ArrayDesc, ElemDesc, FuncDesc, Guid, ParamDesc, ParamDescEx, SafeArrayBound, TypeAttr, TypeDesc, VarDesc, Variant,
};
use nt_types::{Ptr, narrow, wide};

use super::{Func, Href, Open};
use crate::bstr::Bstr;
use crate::imports::{HeapBlock, ProcessHeap};
use crate::variant::{Held, VariantClear};

const POINTER: usize = size_of::<Ptr>();
/// `STDCALL`.
const STDCALL: u32 = 4;

/// A block that is measured first and then written: with no address it only
/// counts.
struct Block {
    base: u64,
    len: usize,
}

impl Block {
    /// Room for `n` values, aligned for all of them.
    fn take<T>(&mut self, n: usize) -> u64 {
        let at = self.base + self.len as u64;
        self.len += (size_of::<T>() * n).next_multiple_of(8);
        at
    }

    fn put<T: Pod>(&self, at: u64, v: T) {
        if self.base != 0 {
            GuestPtr::<T>::new(at).write(v);
        }
    }

    fn put_value(&self, at: u64, v: &Const<ProcessHeap>) -> Result<(), u32> {
        if self.base != 0 {
            value(v)?.give_to(at);
        }
        Ok(())
    }
}

/// What `fill` puts in a block. `undo` frees what the block owns when it
/// could not be finished.
fn made(fill: impl Fn(&mut Block) -> Result<(), u32>, undo: fn(u64)) -> Result<u64, u32> {
    let mut b = Block { base: 0, len: 0 };
    fill(&mut b)?;
    let base = HeapBlock::new_zeroed(b.len as u64).ok_or(hr::E_OUTOFMEMORY)?.into_raw();
    match fill(&mut Block { base, len: 0 }) {
        Ok(()) => Ok(base),
        Err(e) => {
            undo(base);
            Err(e)
        }
    }
}

/// Free a block that owns nothing else.
pub fn free(p: u64) {
    drop(HeapBlock::from_raw(p));
}

/// A constant as a VARIANT.
pub fn value(v: &Const<ProcessHeap>) -> Result<Held, u32> {
    Ok(match v {
        Const::Text(t) => Held::of_text(Bstr::new(t)?),
        Const::NoText => Held::bits(vt::BSTR, 0),
        Const::Val(v) => Held::of(*v),
    })
}

/// Whose types the descriptions name.
struct From<'a> {
    l: &'a Open<'a>,
    depth: u32,
}

impl From<'_> {
    fn tdesc(&self, b: &mut Block, layers: &[Layer<ProcessHeap>], leaf: Leaf) -> Result<TypeDesc, u32> {
        let (value, vt) = match layers.split_first() {
            None => match leaf {
                Leaf::Simple(t) => (0, t),
                Leaf::Ref(t) => (Href::to(self.l, t, false, self.depth).word().into(), ty::USERDEFINED),
            },
            Some((Layer::Array(bounds), rest)) => {
                let extra =
                    bounds.len().saturating_sub(1).div_ceil(size_of::<ArrayDesc>() / size_of::<SafeArrayBound>());
                let at = b.take::<ArrayDesc>(1 + extra);
                let element = self.tdesc(b, rest, leaf)?;
                let dims = u16::try_from(bounds.len()).map_err(|_| hr::TYPE_E_SIZETOOBIG)?;
                b.put(at, ArrayDesc { element, dims, ..Default::default() });
                let to = field!(GuestPtr::<ArrayDesc>::new(at), ArrayDesc.bounds).cast::<SafeArrayBound>();
                for (i, &(elements, lbound)) in bounds.iter().enumerate() {
                    b.put(to.add(i).addr(), SafeArrayBound { elements, lbound });
                }
                (at, ty::CARRAY)
            }
            Some((layer, rest)) => {
                let at = b.take::<TypeDesc>(1);
                let inner = self.tdesc(b, rest, leaf)?;
                b.put(at, inner);
                (at, if matches!(layer, Layer::Ptr) { ty::PTR } else { ty::SAFEARRAY })
            }
        };
        Ok(TypeDesc { value: narrow(value), vt, ..Default::default() })
    }

    fn shape(&self, b: &mut Block, s: &Shape<ProcessHeap>) -> Result<TypeDesc, u32> {
        self.tdesc(b, &s.layers, s.leaf)
    }
}

/// `f` as a `FUNCDESC`; `dispatch` when it is seen as a method of an
/// `IDispatch`: what the last parameter returns is what the function does, and
/// that parameter is not there ([MS-OAUT] 2.2.42). One for the locale stays,
/// though the caller of `Invoke` gives none: Windows counts and names it, and
/// describes it with what lay there (run 52106714478); here it is as it was
/// declared. `depth` is how many bases lie between.
pub fn func(l: &Open, f: &Func, depth: usize, dispatch: bool) -> Result<u64, u32> {
    let from = From { l, depth: depth as u32 };
    let returned = f.params.last().filter(|p| dispatch && p.flags & param::RETVAL != 0);
    let left_out = |flags: u16| dispatch && flags & param::RETVAL != 0;
    let fill = |b: &mut Block| {
        let at = b.take::<FuncDesc>(1);
        let count = f.params.iter().filter(|p| !left_out(p.flags)).count();
        let params = if count == 0 { 0 } else { b.take::<ElemDesc>(count) };
        let result = match returned {
            Some(p) if matches!(p.shape.layers.first(), Some(Layer::Ptr)) => {
                from.tdesc(b, &p.shape.layers[1..], p.shape.leaf)?
            }
            _ if dispatch && f.result.layers.is_empty() && f.result.leaf == Leaf::Simple(ty::HRESULT) => {
                TypeDesc { vt: ty::VOID, ..Default::default() }
            }
            _ => from.shape(b, &f.result)?,
        };
        let head = FuncDesc {
            memid: f.id,
            params: narrow(params),
            kind: if dispatch { FUNC_DISPATCH.into() } else { f.kind.into() },
            invoke: f.invoke.into(),
            call_conv: if dispatch { STDCALL } else { f.conv.into() },
            param_count: i16::try_from(count).map_err(|_| hr::TYPE_E_SIZETOOBIG)?,
            optional: f.optional,
            vtable_offset: (usize::from(f.slot) * POINTER) as i16,
            result: ElemDesc { tdesc: result, ..Default::default() },
            flags: f.flags,
            ..Default::default()
        };
        b.put(at, head);
        for (i, p) in f.params.iter().filter(|p| !left_out(p.flags)).enumerate() {
            let place = GuestPtr::<ElemDesc>::new(params).add(i).addr();
            let tdesc = from.shape(b, &p.shape)?;
            let mut param = ParamDesc { flags: p.flags & !param::HAS_DEFAULT, ..Default::default() };
            // The flag goes with a value that is there.
            b.put(place, ElemDesc { tdesc, param });
            if let Some(v) = &p.default {
                let ex = b.take::<ParamDescEx>(1);
                let to = field!(GuestPtr::<ParamDescEx>::new(ex), ParamDescEx.default).addr();
                b.put(ex, ParamDescEx { size: size_of::<ParamDescEx>() as u32, ..Default::default() });
                param = ParamDesc { ex: narrow(ex), flags: p.flags | param::HAS_DEFAULT, ..Default::default() };
                b.put(place, ElemDesc { tdesc, param });
                b.put_value(to, v)?;
            }
        }
        Ok(())
    };
    made(fill, free_func)
}

/// `ReleaseFuncDesc`: the texts of the defaults, and the block.
pub fn free_func(p: u64) {
    if p == 0 {
        return;
    }
    let f = GuestPtr::<FuncDesc>::new(p).read();
    let params = GuestSlice::<ElemDesc>::new(GuestPtr::new(wide(f.params)), f.param_count.max(0) as usize);
    for e in params.iter().filter(|e| e.param.flags & param::HAS_DEFAULT != 0 && e.param.ex != 0) {
        VariantClear(field!(GuestPtr::<ParamDescEx>::new(wide(e.param.ex)), ParamDescEx.default));
    }
    free(p);
}

/// `v` as a `VARDESC`.
pub fn var(l: &Open, v: &automation::typelib::Var<ProcessHeap>) -> Result<u64, u32> {
    let fill = |b: &mut Block| {
        let at = b.take::<VarDesc>(1);
        let tdesc = From { l, depth: 0 }.shape(b, &v.shape)?;
        let mut d = VarDesc {
            memid: v.id,
            elem: ElemDesc { tdesc, ..Default::default() },
            flags: v.flags,
            kind: v.kind.into(),
            ..Default::default()
        };
        let mut constant = None;
        match &v.place {
            // Its first bytes are the offset's.
            automation::typelib::Place::At(n) => d.value = *n as Ptr,
            automation::typelib::Place::Is(c) => {
                let to = b.take::<Variant>(1);
                d.value = narrow(to);
                constant = Some((to, c));
            }
        }
        b.put(at, d);
        constant.map_or(Ok(()), |(to, c)| b.put_value(to, c))
    };
    made(fill, free_var)
}

/// `ReleaseVarDesc`.
pub fn free_var(p: u64) {
    if p == 0 {
        return;
    }
    let v = GuestPtr::<VarDesc>::new(p).read();
    if v.kind == VAR_CONST.into() && v.value != 0 {
        VariantClear(GuestPtr::new(wide(v.value)));
    }
    free(p);
}

/// `head` in a block, with the type that an alias stands for.
pub fn attr(l: &Open, head: TypeAttr, alias: Option<&Shape<ProcessHeap>>) -> Result<u64, u32> {
    let fill = |b: &mut Block| {
        let at = b.take::<TypeAttr>(1);
        let alias = alias.map_or(Ok(TypeDesc::default()), |s| From { l, depth: 0 }.shape(b, s))?;
        b.put(at, TypeAttr { alias, ..head });
        Ok(())
    };
    made(fill, free)
}

/// A value of its own, such as a `TLIBATTR`, in a block.
pub fn block<T: Pod>(v: T) -> Result<u64, u32> {
    let fill = |b: &mut Block| {
        let at = b.take::<T>(1);
        b.put(at, v);
        Ok(())
    };
    made(fill, free)
}

/// A GUID as the structures have it.
pub fn guid(g: &[u8; 16]) -> Guid {
    Guid::from_bytes(*g)
}
