//! The structures that describe a type, a function and a variable, each in
//! one block of the heap with all it points at.

use core::marker::PhantomData;

use automation::typelib::{Const, FUNC_DISPATCH, Layer, Leaf, Place, Shape, VAR_CONST, Var, param, ty};
use com::hr;
use com::variant::vt;
use guest_common::field;
use guest_common::ptr::{GuestPtr, GuestSlice, Pod};
use nt_types::abi::{
    ArrayDesc, ElemDesc, FuncDesc, ParamDesc, ParamDescEx, SafeArrayBound, TlibAttr, TypeAttr, TypeDesc, VarDesc,
    Variant,
};
use nt_types::{Ptr, wide};

use super::{Func, Href, Open};
use crate::bstr::Bstr;
use crate::imports::{HeapBlock, ProcessHeap};
use crate::variant::{Held, VariantClear};

const POINTER: usize = size_of::<Ptr>();
/// `STDCALL`.
const STDCALL: u32 = 4;

/// A structure that a program is given in a block, and gives back.
pub trait Description: Pod {
    /// Free the values that it points at in the block; the block itself is
    /// [`Described`]'s.
    fn clear(&self) {}
}

impl Description for TypeAttr {}
impl Description for TlibAttr {}

impl Description for FuncDesc {
    /// The texts of the defaults.
    fn clear(&self) {
        let params = GuestSlice::<ElemDesc>::new(GuestPtr::new(wide(self.params)), self.param_count.max(0) as usize);
        for e in params.iter().filter(|e| e.param.flags & param::HAS_DEFAULT != 0 && e.param.ex != 0) {
            VariantClear(field!(GuestPtr::<ParamDescEx>::new(wide(e.param.ex)), ParamDescEx.default));
        }
    }
}

impl Description for VarDesc {
    fn clear(&self) {
        if self.kind == VAR_CONST.into() && self.value != 0 {
            VariantClear(GuestPtr::new(wide(self.value)));
        }
    }
}

/// A `T` and what it points at, in a block of the heap that this frees.
#[derive(Debug)]
pub struct Described<T: Description>(HeapBlock, PhantomData<T>);

impl<T: Description> Described<T> {
    /// What `fill` puts in a block.
    fn made(fill: impl Fn(&mut Block) -> Result<(), u32>) -> Result<Described<T>, u32> {
        let mut b = Block { base: GuestPtr::null(), len: 0 };
        fill(&mut b)?;
        let block = HeapBlock::new_zeroed(b.len as u64).ok_or(hr::E_OUTOFMEMORY)?;
        let d = Described(block, PhantomData);
        // When it cannot be finished, `d` frees what is in it.
        fill(&mut Block { base: d.ptr().cast(), len: 0 })?;
        Ok(d)
    }

    /// `v`, which points at nothing.
    pub fn of(v: T) -> Result<Described<T>, u32> {
        Described::made(|b| {
            let at = b.take::<T>(1);
            b.put(at, v);
            Ok(())
        })
    }

    /// The one that the program gives back; `None` for NULL.
    pub fn from_raw(p: GuestPtr<T>) -> Option<Described<T>> {
        HeapBlock::from_raw(p.addr()).map(|b| Described(b, PhantomData))
    }

    fn ptr(&self) -> GuestPtr<T> {
        GuestPtr::new(self.0.addr())
    }

    /// Give it to the program, which gives it back when it is done with it.
    pub fn give(self, out: GuestPtr<GuestPtr<T>>) {
        out.write(self.ptr());
        core::mem::forget(self);
    }
}

impl<T: Description> Drop for Described<T> {
    fn drop(&mut self) {
        self.ptr().read().clear();
    }
}

/// A block that is measured first and then written: with no address it only
/// counts.
struct Block {
    base: GuestPtr<u8>,
    len: usize,
}

impl Block {
    /// Room for `n` values, aligned for all of them.
    fn take<T>(&mut self, n: usize) -> GuestPtr<T> {
        let at = self.base.add(self.len).cast();
        self.len += (size_of::<T>() * n).next_multiple_of(8);
        at
    }

    fn put<T: Pod>(&self, at: GuestPtr<T>, v: T) {
        if !self.base.is_null() {
            at.write(v);
        }
    }

    fn put_value(&self, at: GuestPtr<Variant>, v: &Const<ProcessHeap>) -> Result<(), u32> {
        if !self.base.is_null() {
            value(v)?.give(at);
        }
        Ok(())
    }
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
struct Names<'a> {
    l: &'a Open<'a>,
    /// How many bases lie between.
    depth: u32,
}

impl Names<'_> {
    fn tdesc(&self, b: &mut Block, layers: &[Layer<ProcessHeap>], leaf: Leaf) -> Result<TypeDesc, u32> {
        let (value, vt) = match layers.split_first() {
            None => match leaf {
                Leaf::Simple(t) => (0, t),
                Leaf::Ref(t) => (Href::to(self.l, t, false, self.depth).word() as Ptr, ty::USERDEFINED),
            },
            Some((Layer::Array(bounds), rest)) => {
                let extra =
                    bounds.len().saturating_sub(1).div_ceil(size_of::<ArrayDesc>() / size_of::<SafeArrayBound>());
                let at = b.take::<ArrayDesc>(1 + extra);
                let element = self.tdesc(b, rest, leaf)?;
                let dims = u16::try_from(bounds.len()).map_err(|_| hr::TYPE_E_SIZETOOBIG)?;
                b.put(at, ArrayDesc { element, dims, ..Default::default() });
                let to = field!(at, ArrayDesc.bounds).cast::<SafeArrayBound>();
                for (i, &(elements, lbound)) in bounds.iter().enumerate() {
                    b.put(to.add(i), SafeArrayBound { elements, lbound });
                }
                (at.arg(), ty::CARRAY)
            }
            Some((layer, rest)) => {
                let at = b.take::<TypeDesc>(1);
                let inner = self.tdesc(b, rest, leaf)?;
                b.put(at, inner);
                (at.arg(), if matches!(layer, Layer::Ptr) { ty::PTR } else { ty::SAFEARRAY })
            }
        };
        Ok(TypeDesc { value, vt, ..Default::default() })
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
pub fn func(l: &Open, f: &Func, depth: usize, dispatch: bool) -> Result<Described<FuncDesc>, u32> {
    let names = Names { l, depth: depth as u32 };
    let returned = f.params.last().filter(|p| dispatch && p.flags & param::RETVAL != 0);
    let left_out = |flags: u16| dispatch && flags & param::RETVAL != 0;
    Described::made(|b| {
        let at = b.take::<FuncDesc>(1);
        let count = f.params.iter().filter(|p| !left_out(p.flags)).count();
        let params = if count == 0 { GuestPtr::null() } else { b.take::<ElemDesc>(count) };
        let result = match returned {
            Some(p) if matches!(p.shape.layers.first(), Some(Layer::Ptr)) => {
                names.tdesc(b, &p.shape.layers[1..], p.shape.leaf)?
            }
            _ if dispatch && f.result.layers.is_empty() && f.result.leaf == Leaf::Simple(ty::HRESULT) => {
                TypeDesc { vt: ty::VOID, ..Default::default() }
            }
            _ => names.shape(b, &f.result)?,
        };
        let head = FuncDesc {
            memid: f.id,
            params: params.arg(),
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
            let place = params.add(i);
            let tdesc = names.shape(b, &p.shape)?;
            let mut param = ParamDesc { flags: p.flags & !param::HAS_DEFAULT, ..Default::default() };
            // The flag goes with a value that is there.
            b.put(place, ElemDesc { tdesc, param });
            if let Some(v) = &p.default {
                let ex = b.take::<ParamDescEx>(1);
                b.put(ex, ParamDescEx { size: size_of::<ParamDescEx>() as u32, ..Default::default() });
                param = ParamDesc { ex: ex.arg(), flags: p.flags | param::HAS_DEFAULT, ..Default::default() };
                b.put(place, ElemDesc { tdesc, param });
                b.put_value(field!(ex, ParamDescEx.default), v)?;
            }
        }
        Ok(())
    })
}

/// `v` as a `VARDESC`.
pub fn var(l: &Open, v: &Var<ProcessHeap>) -> Result<Described<VarDesc>, u32> {
    Described::made(|b| {
        let at = b.take::<VarDesc>(1);
        let tdesc = Names { l, depth: 0 }.shape(b, &v.shape)?;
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
            Place::At(n) => d.value = *n as Ptr,
            Place::Is(c) => {
                let to = b.take::<Variant>(1);
                d.value = to.arg();
                constant = Some((to, c));
            }
        }
        b.put(at, d);
        constant.map_or(Ok(()), |(to, c)| b.put_value(to, c))
    })
}

/// `head` in a block, with the type that an alias stands for.
pub fn attr(l: &Open, head: TypeAttr, alias: Option<&Shape<ProcessHeap>>) -> Result<Described<TypeAttr>, u32> {
    Described::made(|b| {
        let at = b.take::<TypeAttr>(1);
        let alias = alias.map_or(Ok(TypeDesc::default()), |s| Names { l, depth: 0 }.shape(b, s))?;
        b.put(at, TypeAttr { alias, ..head });
        Ok(())
    })
}
