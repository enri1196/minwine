//! Calls of functions that are only known at run time: `DispCallFunc`,
//! `ITypeInfo::Invoke`, and the helpers for an object's own `IDispatch`
//! (D1321).

use automation::typelib::{FUNC_DISPATCH, Leaf, Shape, kind, param, ty};
use com::hr;
use com::variant::{Val, known, vt};
use guest_common::field;
use guest_common::object::{self, Answer, OK, Object, Shared, code, received};
use guest_common::ptr::{GuestPtr, GuestSlice, addr_of, read_ptr, write_u32};
use nt_types::abi::{DispParams, ExcepInfo, IDispatchVtbl, IErrorInfoVtbl, ITypeInfo2Vtbl, Variant};
use nt_types::{Ptr, wide};

use super::args::Args;
use super::info::{INVOKE_PUT, func_of};
use super::real::{self, Kind, Real};
use super::{Info, desc, record, there};
use crate::base::{HEAP, Vector, push};
use crate::convert::How;
use crate::imports::{self as k, ProcessHeap};
use crate::old::{ptr_value, record_info, set_vt, vt_of};
use crate::safearray::{SafeArrayCreateVector, SafeArrayPutElement};
use crate::variant::{Held, VariantChangeTypeEx};

/// `DISPID_PROPERTYPUT`.
const PROPERTYPUT: i32 = -3;
/// `FUNCFLAG_FRESTRICTED`.
const RESTRICTED: u16 = 1;

fn value_at(v: u64) -> u64 {
    field!(GuestPtr::<Variant>::new(v), Variant.value).addr()
}

/// Method `offset` bytes into the table of the object at `this`.
fn method(this: u64, offset: usize) -> u64 {
    read_ptr(GuestPtr::<u8>::new(read_ptr(this)).add(offset).addr())
}

/// The value of type `t` that a function returned.
fn returned(t: u16, r: crate::ptr::Returned) -> Held {
    let bits = match t {
        // On x86 the value was stored as a double.
        vt::R4 if size_of::<Ptr>() == 4 => (f64::from_bits(r.float) as f32).to_bits().into(),
        vt::R4 => r.float & u64::from(u32::MAX),
        vt::R8 | vt::DATE => r.float,
        t => match real::size_of_value(t).unwrap_or(size_of::<Ptr>() as u32) {
            n @ 1..8 => r.value & ((1 << (8 * n)) - 1),
            _ => r.value,
        },
    };
    Held::bits(t, bits)
}

fn is_float(t: u16) -> bool {
    matches!(t, vt::R4 | vt::R8 | vt::DATE)
}

/// What a function of the program returns when it is a VARIANT or a DECIMAL:
/// the caller has room for it, whose address comes after `this`.
fn is_big(t: u16) -> bool {
    matches!(t, vt::VARIANT | vt::DECIMAL)
}

/// `HRESULT DispCallFunc(void *pvInstance, ULONG_PTR oVft, CALLCONV cc,
/// VARTYPE vtReturn, UINT cActuals, VARTYPE *prgvt, VARIANTARG **prgpvarg,
/// VARIANT *pvargResult)`. Without an object `offset` is the function itself
/// (inferred: Learn does not say it).
#[allow(clippy::too_many_arguments)]
pub extern "system" fn DispCallFunc(
    this: Ptr,
    offset: Ptr,
    convention: u32,
    result: u16,
    n: u32,
    types: Ptr,
    args: Ptr,
    out: Ptr,
) -> u32 {
    const CC_CDECL: u32 = 1;
    const CC_STDCALL: u32 = 4;
    code((|| {
        let (this, out) = (wide(this), wide(out));
        if n != 0 && (types == 0 || args == 0) || !matches!(convention, CC_CDECL | CC_STDCALL) {
            return Err(hr::E_INVALIDARG);
        }
        let result = if result == ty::VOID { vt::EMPTY } else { result };
        let f = if this == 0 { wide(offset) } else { method(this, offset as usize) };
        if f == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let mut a = Args::new();
        if this != 0 {
            a.word(this)?;
        }
        let mut room = Held::new();
        if is_big(result) {
            a.word(room.addr())?;
        }
        let types = GuestSlice::<u16>::new(GuestPtr::new(wide(types)), n as usize);
        let args = GuestSlice::<Ptr>::new(GuestPtr::new(wide(args)), n as usize);
        for (t, v) in types.iter().zip(args.iter()) {
            let v = wide(v);
            match t {
                t if t & (vt::BYREF | vt::ARRAY) != 0 => a.word(ptr_value(v))?,
                vt::VARIANT => a.value(v, size_of::<Variant>())?,
                vt::DECIMAL => a.value(v, 16)?,
                vt::RECORD => a.word(ptr_value(v))?,
                t => a.value(value_at(v), real::size_of_value(t).ok_or(hr::DISP_E_BADVARTYPE)? as usize)?,
            }
        }
        let r = a.call(f, is_float(result));
        let v = match result {
            vt::EMPTY => Held::new(),
            vt::VARIANT => room,
            vt::DECIMAL => {
                set_vt(room.addr(), vt::DECIMAL);
                room
            }
            ty::HRESULT => returned(vt::ERROR, r),
            t => returned(t, r),
        };
        if out != 0 {
            v.give_to(out);
        }
        OK
    })())
}

// ------------------------------------------------------------ ITypeInfo::Invoke

/// A parameter, and what is passed when the program gives nothing.
struct Formal {
    shape: Shape<ProcessHeap>,
    flags: u16,
    default: Option<Held>,
}

/// The function that is called.
struct Called {
    slot: usize,
    result: Shape<ProcessHeap>,
    params: Vector<Formal>,
    optional: i16,
    lcid: u32,
}

fn called(i: &Info, n: usize) -> Result<Called, u32> {
    i.read(|l, t| {
        let f = &t.funcs[n];
        let mut params = Vector::new_in(HEAP);
        for p in &f.params {
            let default = p.default.as_ref().map(desc::value).transpose()?;
            push(&mut params, Formal { shape: real::copy(&p.shape)?, flags: p.flags, default })?;
        }
        Ok(Called { slot: f.slot.into(), result: real::copy(&f.result)?, params, optional: f.optional, lcid: l.lcid })
    })
}

/// The arguments of a call, and what is made for it.
struct Call {
    args: Args,
    /// Values that were converted. Their addresses are given away, so there is
    /// room for all from the start.
    made: Vector<Held>,
    how: How,
}

impl Call {
    /// Keep a value until the call is over.
    fn keep(&mut self, v: Held) -> u64 {
        // One more would move the others.
        debug_assert!(self.made.len() < self.made.capacity());
        self.made.push(v);
        self.made.last_mut().map_or(0, Held::addr)
    }

    /// Pass the VARIANT at `v`, which has the type that is wanted.
    fn same(&mut self, want: &Real, v: u64) -> Result<(), u32> {
        if want.array {
            return self.args.word(ptr_value(v));
        }
        match &want.kind {
            Kind::Value(vt::VARIANT) => self.args.value(v, size_of::<Variant>()),
            Kind::Value(vt::DECIMAL) => self.args.value(v, 16),
            Kind::Value(t) => {
                self.args.value(value_at(v), real::size_of_value(*t).ok_or(hr::DISP_E_BADVARTYPE)? as usize)
            }
            Kind::Object(..) => self.args.word(ptr_value(v)),
            Kind::Record(_) => self.args.value(ptr_value(v), want.kind.size()? as usize),
        }
    }

    /// Where the value of the VARIANT at `v` is, for a pointer to it.
    fn place(want: &Real, v: u64) -> u64 {
        match &want.kind {
            Kind::Value(vt::VARIANT | vt::DECIMAL) if !want.array => v,
            Kind::Record(_) if !want.array => ptr_value(v),
            _ => value_at(v),
        }
    }

    /// Pass what the program gave for a parameter.
    fn give(&mut self, want: &Real, arg: u64) -> Result<(), u32> {
        let t = vt_of(arg);
        if !known(t) {
            return Err(hr::DISP_E_BADVARTYPE);
        }
        let inner = Real { byref: false, ..want.clone() };
        let plain = inner.vartype();
        if let (Kind::Record(r), true) = (&inner.kind, t & !vt::BYREF == vt::RECORD) {
            // Another record has other fields and another size.
            let theirs = record_info(arg);
            if theirs == 0 || !record::of(r)?.matches(theirs)? {
                return Err(hr::DISP_E_TYPEMISMATCH);
            }
        }
        if want.byref {
            // `int` and `long` are one type (`real`).
            let to = match t & !vt::BYREF {
                vt::INT => vt::I4,
                vt::UINT => vt::UI4,
                to => to,
            };
            if t & vt::BYREF != 0 && to == plain {
                return self.args.word(ptr_value(arg));
            }
            // What is changed there stays the program's.
            if plain == vt::VARIANT || t == plain && !matches!(want.kind, Kind::Object(..)) {
                return self.args.word(Self::place(&inner, arg));
            }
            // A reference to something else is refused, also one to a VARIANT
            // that has the right type (Microsoft's KB 244012 and Learn's "In,
            // Out, In-Out, Make Up Your Mind Already"): what the function
            // changes would not reach the program.
            if t & vt::BYREF != 0 {
                return Err(hr::DISP_E_TYPEMISMATCH);
            }
            let v = self.convert(&inner, arg)?;
            return self.args.word(Self::place(&inner, v));
        }
        if plain == vt::VARIANT {
            let of = if t == vt::BYREF | vt::VARIANT { ptr_value(arg) } else { arg };
            return self.same(&inner, of);
        }
        if t == plain && !matches!(want.kind, Kind::Object(..)) {
            return self.same(&inner, arg);
        }
        let v = self.convert(&inner, arg)?;
        self.same(&inner, v)
    }

    /// The program's VARIANT as the type that is wanted.
    fn convert(&mut self, want: &Real, arg: u64) -> Result<u64, u32> {
        let mut v = Held::copy_of(arg)?;
        let t = vt_of(v.addr());
        if want.array || t & vt::ARRAY != 0 || matches!(want.kind, Kind::Record(_)) {
            return if t == want.vartype() { Ok(self.keep(v)) } else { Err(hr::DISP_E_TYPEMISMATCH) };
        }
        match &want.kind {
            Kind::Object(to, iid) => {
                let p = match t {
                    vt::DISPATCH | vt::UNKNOWN => ptr_value(v.addr()),
                    _ => return Err(hr::DISP_E_TYPEMISMATCH),
                };
                let p = match p {
                    0 => 0,
                    p => object::query(p, iid).map_err(|_| hr::DISP_E_TYPEMISMATCH)?.into_raw(),
                };
                Ok(self.keep(Held::bits(*to, p)))
            }
            Kind::Value(to) => {
                let v = v.changed(&self.how, *to)?;
                Ok(self.keep(v))
            }
            Kind::Record(_) => Err(hr::DISP_E_TYPEMISMATCH),
        }
    }

    /// Pass what stands for an argument that was left out: its default, or
    /// (Learn) "parameter not found" in a VARIANT, or nothing at all.
    fn absent(&mut self, want: &Real, default: Option<Held>) -> Result<(), u32> {
        let v = match default {
            Some(v) => v,
            None if want.kind.vartype() == vt::VARIANT && !want.array => Held::of(Val::Error(hr::DISP_E_PARAMNOTFOUND)),
            None => {
                let zero = Held::bits(want.vartype() & !vt::BYREF, 0);
                let at = self.keep(zero);
                return if want.byref { self.args.word(0) } else { self.same(want, at) };
            }
        };
        let at = self.keep(v);
        self.give(want, at)
    }
}

/// The arguments that the program left out by giving "parameter not found".
fn left_out(v: u64) -> bool {
    vt_of(v) == vt::ERROR && guest_common::ptr::read_u32(value_at(v)) == hr::DISP_E_PARAMNOTFOUND
}

/// The error object of the function that failed, as the program's
/// `EXCEPINFO`.
fn raise(e: u32, exception: u64) -> Answer {
    if exception != 0 {
        let mut x = ExcepInfo { scode: e, ..Default::default() };
        if let Ok(i) = received(|o| if k::GetErrorInfo(0, GuestPtr::new(o)) == hr::S_OK { OK } else { Err(hr::E_FAIL) })
        {
            let i = i.addr();
            // What one of them cannot say stays empty.
            let _ = guest_common::invoke!(i, IErrorInfoVtbl.get_source(addr_of(&mut x.source)));
            let _ = guest_common::invoke!(i, IErrorInfoVtbl.get_description(addr_of(&mut x.description)));
            let _ = guest_common::invoke!(i, IErrorInfoVtbl.get_help_file(addr_of(&mut x.help_file)));
            let _ = guest_common::invoke!(i, IErrorInfoVtbl.get_help_context(addr_of(&mut x.help_context)));
        }
        GuestPtr::<ExcepInfo>::new(exception).write(x);
    }
    Err(hr::DISP_E_EXCEPTION)
}

/// Which of the program's arguments each parameter gets.
struct Given {
    /// By parameter: the index in `rgvarg`.
    of: Vector<Option<u32>>,
    /// Those of a function that takes any number, in their order.
    more: Vector<u32>,
}

/// Put the program's arguments in the parameters' order. `shown` is how many
/// parameters it can give; `most` how many there are before those of a
/// function that takes any number. `Err` has the index of the wrong one.
fn arrange(p: &DispParams, shown: usize, most: Option<usize>, put: bool) -> Result<Given, (u32, Option<u32>)> {
    let (count, named) = (p.arg_count as usize, p.named_count as usize);
    let memory = |_| (hr::E_OUTOFMEMORY, None);
    let mut g = Given { of: Vector::new_in(HEAP), more: Vector::new_in(HEAP) };
    for _ in 0..shown {
        push(&mut g.of, None).map_err(memory)?;
    }
    if most.is_none() && count > shown {
        return Err((hr::DISP_E_BADPARAMCOUNT, None));
    }
    for i in 0..count - named {
        let at = (count - 1 - i) as u32;
        if i < most.unwrap_or(shown) {
            g.of[i] = Some(at);
        } else {
            push(&mut g.more, at).map_err(memory)?;
        }
    }
    let mut value = !put;
    for (i, id) in GuestSlice::<i32>::new(GuestPtr::new(wide(p.named)), named).iter().enumerate() {
        let to = match id {
            PROPERTYPUT if put => {
                value = true;
                shown.checked_sub(1)
            }
            id => usize::try_from(id).ok(),
        };
        match to.and_then(|to| g.of.get_mut(to)) {
            Some(to @ None) => *to = Some(i as u32),
            _ => return Err((hr::DISP_E_PARAMNOTFOUND, Some(i as u32))),
        }
    }
    // The value of an assignment has a name (Learn).
    if value { Ok(g) } else { Err((hr::DISP_E_PARAMNOTFOUND, Some(0))) }
}

/// The arguments beyond the last parameter's place, as an array of VARIANTs.
fn many(p: &DispParams, more: &[u32]) -> Result<Held, u32> {
    let array = SafeArrayCreateVector(vt::VARIANT, 0, more.len() as u32);
    if array.is_null() {
        return Err(hr::E_OUTOFMEMORY);
    }
    let held = Held::bits(vt::ARRAY | vt::VARIANT, array.addr());
    for (i, &at) in more.iter().enumerate() {
        let mut i = i as i32;
        let from = GuestPtr::<Variant>::new(wide(p.args)).add(at as usize);
        object::check(SafeArrayPutElement(array, GuestPtr::of(&mut i), from.cast()))?;
    }
    Ok(held)
}

/// `ITypeInfo::Invoke`: call member `id` of the object at `this`.
#[allow(clippy::too_many_arguments)]
pub fn invoke(
    s: &Object<Info>,
    this: u64,
    id: i32,
    flags: u16,
    params: u64,
    result: u64,
    exception: u64,
    wrong: u64,
) -> Answer {
    if this == 0 || params == 0 {
        return Err(hr::E_INVALIDARG);
    }
    let p = GuestPtr::<DispParams>::new(params).read();
    if p.arg_count != 0 && p.args == 0 || p.named_count != 0 && p.named == 0 || p.named_count > p.arg_count {
        return Err(hr::E_INVALIDARG);
    }
    let kinds = (flags & 0xF) as u8;
    let kind = s.kind()?;
    let view = s.view()?;
    // What a dispinterface has, only its object's own `Invoke` can call.
    if kind == kind::DISPATCH && !s.read(|_, t| Ok(t.dual()))? {
        let there =
            s.read(|_, t| Ok(kinds != 0 && func_of(t, id, kinds).is_some() || t.vars.iter().any(|v| v.id == id)))?;
        if !there {
            return Err(hr::DISP_E_MEMBERNOTFOUND);
        }
        let (mut none, lcid) = ([0u8; 16], s.lib.read(|l| l.lcid));
        return guest_common::invoke!(
            this,
            IDispatchVtbl.invoke(id, addr_of(&mut none), lcid, flags, params, result, exception, wrong)
        );
    }
    let found = match kind {
        kind::INTERFACE | kind::DISPATCH if kinds != 0 => view.find(|t| {
            let i = func_of(t, id, kinds)?;
            let f = &t.funcs[i];
            (f.flags & RESTRICTED == 0 && f.kind != FUNC_DISPATCH).then_some((i, f.invoke))
        })?,
        _ => None,
    };
    let (at, (n, invoked)) = found.ok_or(hr::DISP_E_MEMBERNOTFOUND)?;
    let put = invoked & INVOKE_PUT != 0;
    let result = if put { 0 } else { result };
    match perform(&view.chain[at], n, this, &p, put, result) {
        Ok(None) => OK,
        Ok(Some(e)) => raise(e, exception),
        Err((e, i)) => {
            // Learn: only these two errors say which argument it is.
            let says = matches!(e, hr::DISP_E_TYPEMISMATCH | hr::DISP_E_PARAMNOTFOUND);
            if let (Some(i), true) = (i, says && wrong != 0) {
                write_u32(wrong, i);
            }
            Err(e)
        }
    }
}

/// Call function `n` of `i`: the error that it returned, or why it could not
/// be called and which argument is wrong.
fn perform(
    i: &Shared<Info>,
    n: usize,
    this: u64,
    p: &DispParams,
    put: bool,
    result: u64,
) -> Result<Option<u32>, (u32, Option<u32>)> {
    let all = |e: u32| (e, None);
    let c = called(i, n).map_err(all)?;
    let hidden = |f: u16| f & (param::LCID | param::RETVAL) != 0;
    let shown = c.params.iter().filter(|p| !hidden(p.flags)).count();
    // The array of a function that takes any number of arguments is its last
    // parameter, before the value of an assignment.
    let many_at = (c.optional == -1).then(|| shown.checked_sub(1 + usize::from(put))).flatten();
    let given = arrange(p, shown, many_at, put)?;
    let mut call =
        Call { args: Args::new(), made: Vector::new_in(HEAP), how: How { lcid: c.lcid, flags: 0, words: false } };
    call.made.try_reserve_exact(2 * c.params.len()).map_err(|_| all(hr::E_OUTOFMEMORY))?;
    call.args.word(this).map_err(all)?;

    let is_status = c.result.layers.is_empty() && c.result.leaf == Leaf::Simple(ty::HRESULT);
    let is_void = c.result.layers.is_empty() && c.result.leaf == Leaf::Simple(ty::VOID);
    let direct = if is_status || is_void { None } else { Some(real::real(i, c.result).map_err(all)?) };
    let own = direct.as_ref().map_or(vt::EMPTY, Real::vartype);
    // The value: of `retval`, or a big one that the function returns.
    let mut room = Held::new();
    let mut answer: Option<Real> = None;
    if is_big(own) {
        call.args.word(room.addr()).map_err(all)?;
    }

    let too_few = p.arg_count as usize + usize::from(many_at.is_some()) < c.params.iter().filter(|p| needed(p)).count();
    let mut next = 0;
    for f in c.params {
        if f.flags & param::LCID != 0 {
            call.args.value(addr_of(&mut { c.lcid }), 4).map_err(all)?;
            continue;
        }
        let (must, want) = (needed(&f), real::real(i, f.shape).map_err(all)?);
        if f.flags & param::RETVAL != 0 {
            if !want.byref {
                return Err(all(hr::DISP_E_BADVARTYPE));
            }
            let want = Real { byref: false, ..want };
            if let (Kind::Record(r), false) = (&want.kind, want.array) {
                let info = record::of(r).map_err(all)?;
                room = Held::record_of(info.make().map_err(all)?, info.into_interface(0));
            }
            call.args.word(Call::place(&want, room.addr())).map_err(all)?;
            answer = Some(want);
            continue;
        }
        let at = given.of[next];
        next += 1;
        if many_at == Some(next - 1) && at.is_none() {
            let v = many(p, &given.more).map_err(all)?;
            let v = call.keep(v);
            call.give(&want, v).map_err(all)?;
            continue;
        }
        let address = |i: u32| GuestPtr::<Variant>::new(wide(p.args)).add(i as usize).addr();
        match at {
            // A VARIANT can say by itself that it was left out.
            Some(i) if !left_out(address(i)) || f.default.is_none() && want.kind.vartype() == vt::VARIANT => {
                call.give(&want, address(i)).map_err(|e| (e, Some(i)))?;
            }
            _ if must => {
                let e = if too_few { hr::DISP_E_BADPARAMCOUNT } else { hr::DISP_E_PARAMNOTOPTIONAL };
                return Err((e, at));
            }
            _ => call.absent(&want, f.default).map_err(all)?,
        }
    }

    // An error object from before says nothing of this call.
    k::SetErrorInfo(0, GuestPtr::null());
    let r = call.args.call(method(this, c.slot * size_of::<Ptr>()), is_float(own));
    if is_status && r.value as u32 >> 31 != 0 {
        // What a function that fails leaves in its out parameters is nothing
        // (COM's rule); a record is ours.
        if vt_of(room.addr()) != vt::RECORD {
            core::mem::forget(room);
        }
        return Ok(Some(r.value as u32));
    }
    let v = match (answer, direct) {
        (Some(w), _) => {
            let t = w.vartype();
            if t != vt::VARIANT {
                set_vt(room.addr(), t);
            }
            room
        }
        (None, Some(d)) if is_big(own) => {
            if d.vartype() == vt::DECIMAL {
                set_vt(room.addr(), vt::DECIMAL);
            }
            room
        }
        (None, Some(_)) => returned(own, r),
        (None, None) => room,
    };
    if result != 0 {
        v.give_to(result);
    }
    Ok(None)
}

/// Whether a call must have it.
fn needed(f: &Formal) -> bool {
    f.flags & (param::LCID | param::RETVAL | param::OPT | param::HAS_DEFAULT) == 0 && f.default.is_none()
}

// ------------------------------------------------------------ for an object's own IDispatch

/// `HRESULT DispInvoke(void *_this, ITypeInfo *ptinfo, DISPID dispidMember,
/// WORD wFlags, DISPPARAMS *pparams, VARIANT *pvarResult, EXCEPINFO
/// *pexcepinfo, UINT *puArgErr)`
#[allow(clippy::too_many_arguments)]
pub extern "system" fn DispInvoke(
    this: Ptr,
    info: Ptr,
    id: i32,
    flags: u16,
    params: Ptr,
    result: Ptr,
    exception: Ptr,
    wrong: Ptr,
) -> u32 {
    if this == 0 || info == 0 || params == 0 {
        return hr::E_INVALIDARG;
    }
    let (this, params, result) = (wide(this), wide(params), wide(result));
    code(guest_common::invoke!(
        wide(info),
        ITypeInfo2Vtbl.invoke(this, id, flags, params, result, wide(exception), wide(wrong))
    ))
}

/// `HRESULT DispGetIDsOfNames(ITypeInfo *ptinfo, OLECHAR **rgszNames, UINT
/// cNames, DISPID *rgdispid)`
pub extern "system" fn DispGetIDsOfNames(info: Ptr, names: Ptr, n: u32, ids: Ptr) -> u32 {
    if info == 0 {
        return hr::E_INVALIDARG;
    }
    code(guest_common::invoke!(wide(info), ITypeInfo2Vtbl.get_ids_of_names(wide(names), n, wide(ids))))
}

/// `HRESULT DispGetParam(DISPPARAMS *pdispparams, UINT position, VARTYPE
/// vtTarg, VARIANT *pvarResult, UINT *puArgErr)`
pub extern "system" fn DispGetParam(params: Ptr, position: u32, to: u16, out: Ptr, wrong: Ptr) -> u32 {
    code((|| {
        there(wide(params))?;
        there(wide(out))?;
        let p = GuestPtr::<DispParams>::new(wide(params)).read();
        let (count, named) = (p.arg_count, p.named_count);
        if count != 0 && p.args == 0 || named != 0 && p.named == 0 || named > count {
            return Err(hr::E_INVALIDARG);
        }
        let at = if position < count - named {
            count - 1 - position
        } else {
            let ids = GuestSlice::<i32>::new(GuestPtr::new(wide(p.named)), named as usize);
            // The value of an assignment is `DISPID_PROPERTYPUT`'s (Learn).
            let i = ids.iter().position(|id| id as u32 == position);
            i.ok_or(hr::DISP_E_PARAMNOTFOUND)? as u32
        };
        let from = GuestPtr::<Variant>::new(wide(p.args)).add(at as usize);
        let r = VariantChangeTypeEx(GuestPtr::new(wide(out)), from, USER_LOCALE, 0, to);
        if r == hr::DISP_E_TYPEMISMATCH && wrong != 0 {
            write_u32(wide(wrong), at);
        }
        object::check(r)
    })())
}

/// `LOCALE_USER_DEFAULT`.
const USER_LOCALE: u32 = 0x400;
