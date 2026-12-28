//! Calls of functions that are only known at run time: `DispCallFunc`,
//! `ITypeInfo::Invoke`, and the helpers for an object's own `IDispatch`
//! (D1321).

use automation::typelib::{FUNC_DISPATCH, Func, kind, param, ty};
use com::hr;
use com::variant::{Val, known, vt};
use guest_common::com::{IDispatch, IRecordInfo, ITypeInfo, IUnknown, guid_at, received};
use guest_common::field;
use guest_common::object::{Answer, OK, Object, Shared, check, code};
use guest_common::ptr::{GuestPtr, GuestSlice};
use nt_types::abi::{DispParams, ExcepInfo, Variant};
use nt_types::{Ptr, wide};

use super::args::Args;
use super::info::{INVOKE_PUT, func_of};
use super::real::{self, Kind, Real, Shown, Use};
use super::{Info, Open, desc, put, ready, record, there};
use crate::base::{HEAP, Vector, push};
use crate::convert::How;
use crate::imports::{self as k, ProcessHeap};
use crate::ptr::{Code, Returned};
use crate::safearray::{SafeArrayCreateVector, SafeArrayPutElement};
use crate::variant::{Arms, Held, VariantChangeTypeEx};

/// `DISPID_PROPERTYPUT`.
pub const PROPERTYPUT: i32 = -3;
/// `FUNCFLAG_FRESTRICTED`.
const RESTRICTED: u16 = 1;

/// The method `offset` bytes into the table of the object at `this`.
fn method(this: GuestPtr<IUnknown>, offset: usize) -> GuestPtr<Code> {
    this.cast::<GuestPtr<u8>>().read().add(offset).cast::<GuestPtr<Code>>().read()
}

/// The first `n` bytes of a value.
fn low(v: u64, n: u32) -> u64 {
    if n < 8 { v & ((1 << (8 * n)) - 1) } else { v }
}

/// The value of type `t` that a function returned.
fn returned(t: u16, r: Returned) -> Held {
    let bits = match t {
        // On x86 the value was stored as a double.
        vt::R4 if size_of::<Ptr>() == 4 => (f64::from_bits(r.float) as f32).to_bits().into(),
        vt::R4 => low(r.float, 4),
        vt::R8 | vt::DATE => r.float,
        t => low(r.value, real::size_of_value(t).unwrap_or(size_of::<Ptr>() as u32)),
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

impl Args {
    /// The value in `v`, as a scalar of type `t` or a pointer that is one.
    fn scalar(&mut self, t: u16, v: &Variant) -> Result<(), u32> {
        let n = real::size_of_value(t).ok_or(hr::DISP_E_BADVARTYPE)?;
        self.bits(low(v.value, n), n as usize)
    }

    /// `v` itself: a VARIANT, or the DECIMAL that its first `n` bytes are.
    fn whole(&mut self, v: &Variant, n: usize) -> Result<(), u32> {
        self.value(GuestPtr::of(&mut { *v }).cast(), n)
    }
}

/// `HRESULT DispCallFunc(void *pvInstance, ULONG_PTR oVft, CALLCONV cc,
/// VARTYPE vtReturn, UINT cActuals, VARTYPE *prgvt, VARIANTARG **prgpvarg,
/// VARIANT *pvargResult)`. Without an object `offset` is the function itself
/// (inferred: Learn does not say it).
#[allow(clippy::too_many_arguments)]
pub extern "system" fn DispCallFunc(
    this: GuestPtr<IUnknown>,
    offset: Ptr,
    convention: u32,
    result: u16,
    n: u32,
    types: GuestPtr<u16>,
    args: GuestPtr<GuestPtr<Variant>>,
    out: GuestPtr<Variant>,
) -> u32 {
    const CC_CDECL: u32 = 1;
    const CC_STDCALL: u32 = 4;
    code((|| {
        if n != 0 && (types.is_null() || args.is_null()) || !matches!(convention, CC_CDECL | CC_STDCALL) {
            return Err(hr::E_INVALIDARG);
        }
        // Windows calls nothing that returns a record, or a type that is only a
        // library's (native runs D29 and D30).
        let is_value = |t: u16| matches!(t, vt::EMPTY | vt::NULL) || real::size_of_value(t).is_some();
        if !is_value(result & !(vt::BYREF | vt::ARRAY)) {
            return Err(hr::E_INVALIDARG);
        }
        let f = if this.is_null() { GuestPtr::new(wide(offset)) } else { method(this, offset as usize) };
        if f.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        // Before there is a result that nobody would free.
        ready(out);
        let mut a = Args::new();
        if !this.is_null() {
            a.pointer(this)?;
        }
        let mut room = Held::new();
        if is_big(result) {
            a.pointer(room.at())?;
        }
        for (t, v) in GuestSlice::new(types, n as usize).iter().zip(GuestSlice::new(args, n as usize).iter()) {
            let v = v.read_once();
            match t {
                t if t & (vt::BYREF | vt::ARRAY) != 0 => a.pointer(v.pointer::<u8>())?,
                vt::VARIANT => a.whole(&v, size_of::<Variant>())?,
                vt::DECIMAL => a.whole(&v, DECIMAL)?,
                vt::RECORD | vt::EMPTY | vt::NULL => a.pointer(v.pointer::<u8>())?,
                // As 32-bit Windows; its 64-bit twin passes a word (native run D30).
                t if !is_value(t) => return Err(hr::E_INVALIDARG),
                t => a.scalar(t, &v)?,
            }
        }
        let r = a.call(f, is_float(result));
        let v = match result {
            vt::EMPTY => Held::new(),
            vt::VARIANT => room,
            vt::DECIMAL => room.retyped(vt::DECIMAL),
            t => returned(t, r),
        };
        if !out.is_null() {
            v.give(out);
        }
        OK
    })())
}

/// The bytes of a DECIMAL.
const DECIMAL: usize = size_of::<nt_types::abi::Decimal>();

// ------------------------------------------------------------ ITypeInfo::Invoke

/// A parameter, and what is passed when the program gives nothing.
struct Formal {
    shown: Shown,
    flags: u16,
    default: Option<Held>,
}

impl Formal {
    /// Whether a call must have it.
    fn needed(&self) -> bool {
        self.flags & (param::LCID | param::RETVAL | param::OPT | param::HAS_DEFAULT) == 0 && self.default.is_none()
    }

    /// Whether the program gives it: not the locale or the place of the result.
    fn given(&self) -> bool {
        self.flags & (param::LCID | param::RETVAL) == 0
    }
}

/// The function that is called.
struct Called {
    slot: usize,
    result: Shown,
    params: Vector<Formal>,
    optional: i16,
    lcid: u32,
    /// An assignment.
    put: bool,
}

impl Called {
    fn of(l: &Open, f: &Func<ProcessHeap>) -> Result<Called, u32> {
        let mut params = Vector::new_in(HEAP);
        for p in &f.params {
            let default = p.default.as_ref().map(desc::value).transpose()?;
            push(&mut params, Formal { shown: Shown::of(l, &p.shape)?, flags: p.flags, default })?;
        }
        let put = f.invoke & INVOKE_PUT != 0;
        let result = Shown::of(l, &f.result)?;
        Ok(Called { slot: f.slot.into(), result, params, optional: f.optional, lcid: l.lcid, put })
    }
}

/// Why a function could not be called, and which of the program's arguments is
/// wrong.
struct Refused {
    error: u32,
    argument: Option<u32>,
}

impl From<u32> for Refused {
    fn from(error: u32) -> Refused {
        Refused { error, argument: None }
    }
}

impl Refused {
    fn at(error: u32, argument: u32) -> Refused {
        Refused { error, argument: Some(argument) }
    }
}

/// An argument: the program's VARIANT, or one that was made for it. It is read
/// once; what a pointer to it is passed for is the VARIANT itself.
struct Argument {
    at: GuestPtr<Variant>,
    v: Variant,
}

impl Argument {
    fn read(at: GuestPtr<Variant>) -> Argument {
        Argument { at, v: at.read_once() }
    }

    /// Whether the program left it out by giving "parameter not found".
    fn left_out(&self) -> bool {
        self.v.vt == vt::ERROR && self.v.value as u32 == hr::DISP_E_PARAMNOTFOUND
    }

    /// Where the value is, for a pointer to it.
    fn place(&self, want: &Real) -> GuestPtr<u8> {
        match &want.kind {
            Kind::Value(vt::VARIANT | vt::DECIMAL) if !want.array => self.at.cast(),
            Kind::Record(_) if !want.array => self.v.pointer(),
            _ => field!(self.at, Variant.value).cast(),
        }
    }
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
    fn keep(&mut self, v: Held) -> Argument {
        // One more would move the others.
        debug_assert!(self.made.len() < self.made.capacity());
        self.made.push(v);
        Argument::read(self.made.last_mut().map_or(GuestPtr::null(), Held::at))
    }

    /// Pass the value of `arg`, which has the type that is wanted.
    fn same(&mut self, want: &Real, arg: &Argument) -> Result<(), u32> {
        let v = &arg.v;
        if want.array {
            return self.args.pointer(v.pointer::<u8>());
        }
        match &want.kind {
            Kind::Value(vt::VARIANT) => self.args.whole(v, size_of::<Variant>()),
            Kind::Value(vt::DECIMAL) => self.args.whole(v, DECIMAL),
            Kind::Value(t) => self.args.scalar(*t, v),
            Kind::Object(..) => self.args.pointer(v.pointer::<u8>()),
            // As `give` says before.
            Kind::Record(_) => Err(hr::DISP_E_BADVARTYPE),
        }
    }

    /// Pass what the program gave for a parameter.
    fn give(&mut self, want: &Real, arg: &Argument) -> Result<(), u32> {
        let t = arg.v.vt;
        // Windows passes a record only by reference (native run D29).
        if !known(t) || !want.byref && want.vartype() == vt::RECORD {
            return Err(hr::DISP_E_BADVARTYPE);
        }
        let inner = Real { byref: false, ..want.clone() };
        let plain = inner.vartype();
        if let (Kind::Record(r), true) = (&inner.kind, t & !vt::BYREF == vt::RECORD) {
            // Another record has other fields and another size.
            let theirs = arg.v.description();
            if theirs.is_null() || !record::of(r)?.matches(theirs)? {
                return Err(hr::DISP_E_TYPEMISMATCH);
            }
        }
        if want.byref {
            // Of exactly this type: also an INT's pointer takes no reference to a
            // VT_INT, as `int` is VT_I4 here (native run D32).
            if t == vt::BYREF | plain {
                return self.args.pointer(arg.v.pointer::<u8>());
            }
            // The program's VARIANT stays what it is: the function gets a copy of the
            // value, except of a record (native run D33).
            if t == vt::RECORD && plain == vt::RECORD {
                return self.args.pointer(arg.place(&inner));
            }
            if plain == vt::VARIANT || t == plain && !matches!(want.kind, Kind::Object(..)) {
                // A reference in a VARIANT still refers to what is the program's.
                let copy = if t & vt::BYREF != 0 { Held::owning(arg.v) } else { Held::copy_value(arg.v)? };
                let copy = self.keep(copy);
                return self.args.pointer(copy.place(&inner));
            }
            // A reference to something else is refused, also one to a VARIANT
            // that has the right type (Microsoft's KB 244012 and Learn's "In,
            // Out, In-Out, Make Up Your Mind Already"): what the function
            // changes would not reach the program.
            if t & vt::BYREF != 0 {
                return Err(hr::DISP_E_TYPEMISMATCH);
            }
            let v = self.convert(&inner, arg.v)?;
            return self.args.pointer(v.place(&inner));
        }
        if plain == vt::VARIANT && t == vt::BYREF | vt::VARIANT {
            return self.same(&inner, &Argument::read(arg.v.pointer()));
        }
        if plain == vt::VARIANT || t == plain && !matches!(want.kind, Kind::Object(..)) {
            return self.same(&inner, arg);
        }
        let v = self.convert(&inner, arg.v)?;
        self.same(&inner, &v)
    }

    /// The program's value `v` as the type that is wanted.
    fn convert(&mut self, want: &Real, v: Variant) -> Result<Argument, u32> {
        let v = Held::copy_value(v)?;
        if want.array || v.vt() & vt::ARRAY != 0 || matches!(want.kind, Kind::Record(_)) {
            return if v.vt() == want.vartype() { Ok(self.keep(v)) } else { Err(hr::DISP_E_TYPEMISMATCH) };
        }
        let made = match &want.kind {
            Kind::Object(to, iid) if matches!(v.vt(), vt::DISPATCH | vt::UNKNOWN) => {
                let p = v.value().pointer::<IUnknown>().non_null().map(|p| p.query_as(iid)).transpose();
                Held::object(*to, p.map_err(|_| hr::DISP_E_TYPEMISMATCH)?)
            }
            Kind::Value(to) => v.changed(&self.how, *to)?,
            Kind::Object(..) | Kind::Record(_) => return Err(hr::DISP_E_TYPEMISMATCH),
        };
        Ok(self.keep(made))
    }

    /// Pass what stands for an argument that was left out: its default, or
    /// (Learn) "parameter not found" in a VARIANT, or nothing at all.
    fn absent(&mut self, want: &Real, default: Option<Held>) -> Result<(), u32> {
        let v = match default {
            Some(v) => v,
            None if want.kind.vartype() == vt::VARIANT && !want.array => Held::of(Val::Error(hr::DISP_E_PARAMNOTFOUND)),
            None if want.byref => return self.args.word(0),
            None => {
                let zero = self.keep(Held::bits(want.vartype(), 0));
                return self.same(want, &zero);
            }
        };
        let v = self.keep(v);
        self.give(want, &v)
    }
}

/// The error object of the function that failed, as the program's
/// `EXCEPINFO`.
fn raise(e: u32, exception: GuestPtr<ExcepInfo>) -> Answer {
    if !exception.is_null() {
        let mut x = ExcepInfo { scode: e, ..Default::default() };
        if let Ok(i) = received(|out| k::GetErrorInfo(0, out)) {
            // What one of them cannot say stays empty.
            _ = i.ptr().get_source(GuestPtr::of(&mut x.source).cast());
            _ = i.ptr().get_description(GuestPtr::of(&mut x.description).cast());
            _ = i.ptr().get_help_file(GuestPtr::of(&mut x.help_file).cast());
            _ = i.ptr().get_help_context(GuestPtr::of(&mut x.help_context));
        }
        exception.write(x);
    }
    Err(hr::DISP_E_EXCEPTION)
}

/// Which of the program's arguments each parameter gets.
struct Given {
    /// By parameter: the index in `rgvarg`.
    of: Vector<Option<u32>>,
    /// Those of a function that takes any number, in their order.
    more: Vector<u32>,
    /// Whether an argument has a name that is no free parameter's, or the value of
    /// an assignment has none.
    misnamed: bool,
}

/// Put the program's arguments in the parameters' order. `shown` is how many
/// parameters it can give; `most` how many there are before those of a
/// function that takes any number.
fn arrange(p: &DispParams, shown: usize, most: Option<usize>, put: bool) -> Result<Given, u32> {
    let (count, named) = (p.arg_count as usize, p.named_count as usize);
    let mut g = Given { of: Vector::new_in(HEAP), more: Vector::new_in(HEAP), misnamed: false };
    for _ in 0..shown {
        push(&mut g.of, None)?;
    }
    if most.is_none() && count > shown {
        return Err(hr::DISP_E_BADPARAMCOUNT);
    }
    for i in 0..count - named {
        let at = (count - 1 - i) as u32;
        if i < most.unwrap_or(shown) {
            g.of[i] = Some(at);
        } else {
            push(&mut g.more, at)?;
        }
    }
    let mut value = !put;
    for (i, id) in names(p).iter().enumerate() {
        let to = match id {
            PROPERTYPUT if put => {
                value = true;
                shown.checked_sub(1)
            }
            id => usize::try_from(id).ok(),
        };
        match to.and_then(|to| g.of.get_mut(to)) {
            Some(to @ None) => *to = Some(i as u32),
            _ => g.misnamed = true,
        }
    }
    // The value of an assignment has a name (Learn).
    g.misnamed |= !value;
    Ok(g)
}

/// The program's arguments, the last one first.
fn arguments(p: &DispParams) -> GuestSlice<Variant> {
    GuestSlice::new(GuestPtr::new(wide(p.args)), p.arg_count as usize)
}

/// The numbers of those that have a name, which come first.
fn names(p: &DispParams) -> GuestSlice<i32> {
    GuestSlice::new(GuestPtr::new(wide(p.named)), p.named_count as usize)
}

/// Whether `p` is what a program may give.
fn whole(p: &DispParams) -> bool {
    let there = |none: bool, n: u32| n == 0 || !none;
    there(arguments(p).is_null(), p.arg_count)
        && there(names(p).is_null(), p.named_count)
        && p.named_count <= p.arg_count
}

/// The arguments beyond the last parameter's place, as an array of VARIANTs.
fn many(p: &DispParams, more: &[u32]) -> Result<Held, u32> {
    let array = SafeArrayCreateVector(vt::VARIANT, 0, more.len() as u32);
    if array.is_null() {
        return Err(hr::E_OUTOFMEMORY);
    }
    let held = Held::array(vt::VARIANT, array);
    for (i, &at) in more.iter().enumerate() {
        let mut i = i as i32;
        let from = arguments(p).ptr().add(at as usize);
        check(SafeArrayPutElement(array, GuestPtr::of(&mut i), from.cast()))?;
    }
    Ok(held)
}

/// `ITypeInfo::Invoke`: call member `id` of the object at `this`. `s` is only the
/// caller's until the program's code runs, and is not used after that.
#[allow(clippy::too_many_arguments)]
pub fn invoke(
    s: &Object<Info>,
    this: GuestPtr<IUnknown>,
    id: i32,
    flags: u16,
    params: GuestPtr<DispParams>,
    result: GuestPtr<Variant>,
    exception: GuestPtr<ExcepInfo>,
    wrong: GuestPtr<u32>,
) -> Answer {
    there(this)?;
    let p = there(params)?.read();
    if !whole(&p) {
        return Err(hr::E_INVALIDARG);
    }
    let kinds = (flags & 0xF) as u8;
    let kind = s.kind()?;
    // What a dispinterface has, only its object's own `Invoke` can call.
    if kind == kind::DISPATCH && !s.read(|_, t| Ok(t.dual()))? {
        let has =
            s.read(|_, t| Ok(kinds != 0 && func_of(t, id, kinds).is_some() || t.vars.iter().any(|v| v.id == id)))?;
        if !has {
            return Err(hr::DISP_E_MEMBERNOTFOUND);
        }
        let lcid = s.lib.read(|l| l.lcid);
        let this = this.cast::<IDispatch>();
        return check(this.invoke(id, guid_at(&[0; 16]), lcid, flags, params, result, exception, wrong));
    }
    // Bad addresses, before there is anything that a crash would lose.
    ready(result);
    ready(exception);
    ready(wrong);
    if let (Some(last), args) = ((p.arg_count as usize).checked_sub(1), arguments(&p)) {
        _ = (args.ptr().read_once(), args.ptr().add(last).read_once());
    }
    if kinds == 0 || !matches!(kind, kind::INTERFACE | kind::DISPATCH) {
        return Err(hr::DISP_E_MEMBERNOTFOUND);
    }
    let view = s.view()?;
    let found = view.find(|l, t| {
        let f = func_of(t, id, kinds).map(|i| &t.funcs[i]);
        let f = f.filter(|f| f.flags & RESTRICTED == 0 && f.kind != FUNC_DISPATCH);
        f.map(|f| Called::of(l, f)).transpose()
    })?;
    let (at, c) = found.ok_or(hr::DISP_E_MEMBERNOTFOUND)?;
    let result = if c.put { GuestPtr::null() } else { result };
    match perform(&view.chain[at], c, this, &p, result) {
        Ok(None) => OK,
        Ok(Some(e)) => raise(e, exception),
        Err(Refused { error, argument }) => {
            // Learn has two errors that say which argument it is. Windows says it whenever it
            // is one, and never of a name (native run D30).
            if let Some(i) = argument {
                put(wrong, i);
            }
            Err(error)
        }
    }
}

/// Call the function `c` of `i`: the error that it returned, or why it could not
/// be called.
fn perform(
    i: &Shared<Info>,
    c: Called,
    this: GuestPtr<IUnknown>,
    p: &DispParams,
    result: GuestPtr<Variant>,
) -> Result<Option<u32>, Refused> {
    let shown = c.params.iter().filter(|p| p.given()).count();
    // The array of a function that takes any number of arguments is its last
    // parameter, before the value of an assignment.
    let many_at = (c.optional == -1).then(|| shown.checked_sub(1 + usize::from(c.put))).flatten();
    let given = arrange(p, shown, many_at, c.put)?;
    if given.misnamed {
        // That a parameter has nothing is said first (native run D30).
        let mut all = c.params.iter().filter(|p| p.given()).zip(&given.of);
        let missing = all.any(|(p, at)| p.needed() && at.is_none());
        return Err(if missing { hr::DISP_E_BADPARAMCOUNT } else { hr::DISP_E_PARAMNOTFOUND }.into());
    }
    let mut call =
        Call { args: Args::new(), made: Vector::new_in(HEAP), how: How { lcid: c.lcid, flags: 0, words: false } };
    call.made.try_reserve_exact(2 * c.params.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
    call.args.pointer(this)?;

    let is_status = c.result.is(ty::HRESULT);
    // What is wrong with it is said after what is wrong with the arguments (native run
    // D29).
    let direct = (!is_status && !c.result.is(ty::VOID)).then(|| real::real(i, c.result, Use::Call)).transpose();
    let own = direct.as_ref().ok().and_then(Option::as_ref).map_or(vt::EMPTY, Real::vartype);
    // The value: of `retval`, or a big one that the function returns.
    let mut room = Held::new();
    let mut answer: Option<Real> = None;
    // So is a CY of a method, though not of a function that `DispCallFunc` calls
    // (native run D33).
    let in_room = is_big(own) || own == vt::CY;
    if let (true, Ok(Some(own))) = (in_room, &direct) {
        call.args.pointer(Argument::read(room.at()).place(own))?;
    }

    let too_few =
        p.arg_count as usize + usize::from(many_at.is_some()) < c.params.iter().filter(|p| p.needed()).count();
    let mut next = 0;
    for f in c.params {
        if f.flags & param::LCID != 0 {
            call.args.word(c.lcid as Ptr)?;
            continue;
        }
        let (must, want) = (f.needed(), real::real(i, f.shown, Use::Call)?);
        if f.flags & param::RETVAL != 0 {
            if !want.byref {
                return Err(hr::DISP_E_BADVARTYPE.into());
            }
            let want = Real { byref: false, ..want };
            if let (Kind::Record(r), false) = (&want.kind, want.array) {
                let info = record::of(r)?;
                room = Held::record(info.make()?, info.into_com::<IRecordInfo>());
            }
            call.args.pointer(Argument::read(room.at()).place(&want))?;
            answer = Some(want);
            continue;
        }
        let at = given.of[next];
        next += 1;
        if many_at == Some(next - 1) && at.is_none() {
            let v = call.keep(many(p, &given.more)?);
            call.give(&want, &v)?;
            continue;
        }
        let arg = at.map(|i| (i, Argument::read(arguments(p).ptr().add(i as usize))));
        match arg {
            // A VARIANT can say by itself that it was left out.
            Some((i, a)) if !a.left_out() || f.default.is_none() && want.kind.vartype() == vt::VARIANT => {
                call.give(&want, &a).map_err(|e| Refused::at(e, i))?;
            }
            _ if must => {
                let error = if too_few { hr::DISP_E_BADPARAMCOUNT } else { hr::DISP_E_PARAMNOTOPTIONAL };
                return Err(Refused { error, argument: at });
            }
            _ => call.absent(&want, f.default)?,
        }
    }

    let direct = direct?;
    // Where a method writes a record that it returns, is not known here: Windows
    // refuses it (native run D29).
    if own == vt::RECORD {
        return Err(hr::E_INVALIDARG.into());
    }

    // An error object from before says nothing of this call.
    k::SetErrorInfo(0, GuestPtr::null());
    let r = call.args.call(method(this, c.slot * size_of::<Ptr>()), is_float(own));
    if is_status && r.value as u32 >> 31 != 0 {
        // What a function that fails leaves in its out parameters is nothing
        // (COM's rule); a record is ours.
        if room.vt() != vt::RECORD {
            _ = room.forgotten();
        }
        // The program's is empty (native run D26).
        if !result.is_null() {
            result.write(Variant::default());
        }
        return Ok(Some(r.value as u32));
    }
    let v = match (answer, direct) {
        (Some(w), _) => match w.vartype() {
            vt::VARIANT => room,
            t => room.retyped(t),
        },
        (None, Some(_)) if own == vt::VARIANT => room,
        (None, Some(_)) if in_room => room.retyped(own),
        (None, Some(_)) => returned(own, r),
        (None, None) => room,
    };
    if !result.is_null() {
        v.give(result);
    }
    Ok(None)
}

// ------------------------------------------------------------ for an object's own IDispatch

/// `HRESULT DispInvoke(void *_this, ITypeInfo *ptinfo, DISPID dispidMember,
/// WORD wFlags, DISPPARAMS *pparams, VARIANT *pvarResult, EXCEPINFO
/// *pexcepinfo, UINT *puArgErr)`
#[allow(clippy::too_many_arguments)]
pub extern "system" fn DispInvoke(
    this: GuestPtr<IUnknown>,
    info: GuestPtr<ITypeInfo>,
    id: i32,
    flags: u16,
    params: GuestPtr<DispParams>,
    result: GuestPtr<Variant>,
    exception: GuestPtr<ExcepInfo>,
    wrong: GuestPtr<u32>,
) -> u32 {
    if this.is_null() || info.is_null() || params.is_null() {
        return hr::E_INVALIDARG;
    }
    info.invoke(this, id, flags, params, result, exception, wrong)
}

/// `HRESULT DispGetIDsOfNames(ITypeInfo *ptinfo, OLECHAR **rgszNames, UINT
/// cNames, DISPID *rgdispid)`
pub extern "system" fn DispGetIDsOfNames(
    info: GuestPtr<ITypeInfo>,
    names: GuestPtr<GuestPtr<u16>>,
    n: u32,
    ids: GuestPtr<i32>,
) -> u32 {
    if info.is_null() { hr::E_INVALIDARG } else { info.get_ids_of_names(names, n, ids) }
}

/// `HRESULT DispGetParam(DISPPARAMS *pdispparams, UINT position, VARTYPE
/// vtTarg, VARIANT *pvarResult, UINT *puArgErr)`
pub extern "system" fn DispGetParam(
    params: GuestPtr<DispParams>,
    position: u32,
    to: u16,
    out: GuestPtr<Variant>,
    wrong: GuestPtr<u32>,
) -> u32 {
    code((|| {
        let (p, out) = (there(params)?.read(), there(out)?);
        if !whole(&p) {
            return Err(hr::E_INVALIDARG);
        }
        let at = if position < p.arg_count - p.named_count {
            p.arg_count - 1 - position
        } else {
            // The value of an assignment is `DISPID_PROPERTYPUT`'s (Learn).
            let i = names(&p).iter().position(|id| id as u32 == position);
            i.ok_or(hr::DISP_E_PARAMNOTFOUND)? as u32
        };
        let r = VariantChangeTypeEx(out, arguments(&p).ptr().add(at as usize), USER_LOCALE, 0, to);
        if r == hr::DISP_E_TYPEMISMATCH {
            put(wrong, at);
        }
        check(r)
    })())
}

/// `LOCALE_USER_DEFAULT`.
const USER_LOCALE: u32 = 0x400;
