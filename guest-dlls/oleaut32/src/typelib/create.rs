//! `ICreateTypeLib2` and `ICreateTypeInfo2`: libraries that a program makes.
//!
//! What the program gives is read before the library is locked, and only changed
//! then. No method keeps a reference to its object, but the one that asks an
//! object of the program's: none of the program's code runs in the others.

use automation::typelib::layout::{Known, NO_ID, lay_out, lay_out_all, simple};
use automation::typelib::{
    Base, Const, Custom, DEEPEST, Doc, Entry, FUNC_DISPATCH, Func, Import, Layer, Leaf, Param, Pick, Place, Shape,
    Target, VAR_CONST, VAR_DISPATCH, Var, WIN64, flag, kind, param, standard, ty, write,
};
use com::hr;
use com::variant::{scalar_size, vt};
use guest_common::com::{BStr, Guid, ICreateTypeInfo, ICreateTypeInfo2, ICreateTypeLib, ICreateTypeLib2, ITypeInfo};
use guest_common::object::{Answer, OK, Shared, code};
use guest_common::ptr::{GuestPtr, GuestSlice};
use guest_common::{field, implement};
use nt_types::abi::{
    ArrayDesc, ElemDesc, FuncDesc, ParamDesc, ParamDescEx, SafeArrayBound, TypeDesc, VarDesc, Variant,
};
use nt_types::{Ptr, wide};

use super::info::{INVOKE_PUT, func_of, program_names};
use super::{Href, Info, Lib, Library, Made, Page, Type, Which, dispatch, load, own_info, same, text, there, wanted};
use crate::base::{HEAP, Vector, copied, copied_in, push, text_len, touch};
use crate::bstr;
use crate::imports::ProcessHeap;
use crate::variant::{Arms, followed, scalar};

const POINTER: u32 = size_of::<Ptr>() as u32;
const ENGLISH: u32 = 0x409;
/// `FUNC_STATIC`.
const FUNC_STATIC: u8 = 3;

/// `HRESULT CreateTypeLib2(SYSKIND syskind, LPCOLESTR szFile, ICreateTypeLib2
/// **ppctlib)`
pub extern "system" fn CreateTypeLib2(
    system: u32,
    file: GuestPtr<u16>,
    out: GuestPtr<GuestPtr<ICreateTypeLib2>>,
) -> u32 {
    code((|| {
        wanted(out)?;
        if system > WIN64.into() {
            return Err(hr::E_INVALIDARG);
        }
        let name = load::full_name(&text(file)?)?;
        let mut l = Library::new(&HEAP, system as u8);
        // What Windows' has before `SetLcid`, on a machine whose language it is
        // (native run r2). That it is not the user's is inferred.
        l.lcid = ENGLISH;
        Lib::made(l, name)?.into_com().give(out);
        OK
    })())
}

/// `HRESULT CreateTypeLib(SYSKIND syskind, LPCOLESTR szFile, ICreateTypeLib
/// **ppctlib)`: Learn's older format has no description; what is saved is in
/// the one that `CreateTypeLib2` has.
pub extern "system" fn CreateTypeLib(system: u32, file: GuestPtr<u16>, out: GuestPtr<GuestPtr<ICreateTypeLib>>) -> u32 {
    // The one derives from the other.
    CreateTypeLib2(system, file, out.cast())
}

// ------------------------------------------------------------ what a program gives

/// The text at `p`, or none.
fn said(p: GuestPtr<u16>) -> Result<Option<Vector<u16>>, u32> {
    if p.is_null() { Ok(None) } else { text(p).map(Some) }
}

/// A constant, a default or custom data. What has no value of its own, nothing
/// and NULL included, is no constant (native run r2, section `constant`); a BSTR
/// that is NULL is one, and another than the empty text (there, `text-null`).
fn constant(p: GuestPtr<Variant>) -> Result<Const<ProcessHeap>, u32> {
    let v = followed(there(p)?.read_once())?;
    match v.vt {
        vt::BSTR => {
            let text = v.pointer::<BStr>();
            if text.is_null() {
                return Ok(Const::NoText);
            }
            bstr::look_at_text(text);
            copied_in(bstr::units(text)).map(Const::Text)
        }
        t if t == vt::DECIMAL || scalar_size(t).is_some() => scalar(&v).map(Const::Val).map_err(|_| hr::E_INVALIDARG),
        _ => Err(hr::DISP_E_BADVARTYPE),
    }
}

/// Set the value of a GUID.
fn set_custom(all: &mut Vector<Custom<ProcessHeap>>, guid: Guid, value: Const<ProcessHeap>) -> Result<(), u32> {
    if let Some(c) = all.iter_mut().find(|c| c.guid == guid) {
        c.value = value;
        return Ok(());
    }
    push(all, Custom { guid, value })
}

/// The GUID and the value of `SetCustData` and its kin.
fn custom(guid: GuestPtr<Guid>, value: GuestPtr<Variant>) -> Result<(Guid, Const<ProcessHeap>), u32> {
    Ok((there(guid)?.read(), constant(value)?))
}

impl Lib {
    /// The number by which this library knows a type.
    fn know(&self, t: &Shared<Info>) -> Result<Href, u32> {
        let href = |which| Href { which, partner: false, depth: 0 };
        if core::ptr::eq::<Lib>(&**t.lib, self) {
            return Ok(href(Which::Own(t.key)));
        }
        let mut import = t.read(|l, of| {
            let i = l.index(t.key).unwrap_or(0);
            let pick = match of.guid {
                // Its number is that in Windows' library.
                _ if l.guid == standard::GUID => standard::pick(l, i).ok_or(hr::TYPE_E_UNSUPFORMAT)?,
                g if g == [0; 16] => Pick::Index(i as u32),
                g => Pick::Guid(g),
            };
            Ok(Import {
                library: l.guid,
                lcid: l.lcid,
                version: l.version,
                file: Vector::new_in(HEAP),
                kind: of.kind,
                pick,
            })
        })?;
        let path = t.lib.path();
        let from = path.iter().rposition(|&c| c == u16::from(b'\\')).map_or(0, |i| i + 1);
        import.file = copied(&path[from..])?;
        if import.library == standard::GUID && import.file.is_empty() {
            standard::FILE.bytes().try_for_each(|b| push(&mut import.file, b.into()))?;
        }
        let n = self.change(|m| {
            let like = |i: &Import<ProcessHeap>| {
                (i.library, i.lcid, i.version, i.pick) == (import.library, import.lcid, import.version, import.pick)
            };
            match m.l.imports.iter().position(like) {
                Some(n) => Ok(n),
                None => push(&mut m.l.imports, import).map(|()| m.l.imports.len() - 1),
            }
        })?;
        // Also when another thread made the import and has yet to say what it is.
        if !self.keeps(n) {
            self.join(n, t)?;
        }
        Ok(href(Which::Import(n as u32)))
    }

    /// The type an `HREFTYPE` of this library's names.
    fn target(&self, h: u32) -> Result<Target, u32> {
        let h = Href::of(h).filter(|h| h.depth == 0).ok_or(hr::E_INVALIDARG)?;
        let which = if h.which == Which::Dispatch { self.know(&dispatch()?)?.which } else { h.which };
        self.read(|l| match which {
            Which::Own(key) => l.index(key).map(Target::Own),
            Which::Import(n) => Some(n as usize).filter(|&n| n < l.imports.len()).map(Target::Import),
            _ => None,
        })
        .ok_or(hr::E_INVALIDARG)
    }

    /// Make what has a [`Target`] in it, and put it in the library: once more when a
    /// type went meanwhile, as another may have its place now.
    fn settled<T, R>(
        &self,
        make: impl Fn() -> Result<T, u32>,
        put: impl Fn(&mut Made, T) -> Result<R, u32>,
    ) -> Result<R, u32> {
        loop {
            let gone = self.change(|m| Ok(m.gone))?;
            let made = make()?;
            if let Some(r) = self.change(|m| if m.gone == gone { put(m, made).map(Some) } else { Ok(None) })? {
                return Ok(r);
            }
        }
    }

    /// The type a `TYPEDESC` describes.
    fn shape(&self, mut d: TypeDesc) -> Result<Shape<ProcessHeap>, u32> {
        let mut layers = Vector::new_in(HEAP);
        loop {
            if layers.len() == DEEPEST {
                return Err(hr::TYPE_E_SIZETOOBIG);
            }
            match d.vt {
                ty::PTR | ty::SAFEARRAY => {
                    push(&mut layers, if d.vt == ty::PTR { Layer::Ptr } else { Layer::SafeArray })?;
                    d = there(GuestPtr::<TypeDesc>::new(wide(d.value)))?.read();
                }
                ty::CARRAY => {
                    let at = there(GuestPtr::<ArrayDesc>::new(wide(d.value)))?;
                    let a = at.read();
                    let from = field!(at, ArrayDesc.bounds).cast::<SafeArrayBound>();
                    let mut bounds = Vector::new_in(HEAP);
                    for b in GuestSlice::new(from, a.dims.into()).iter() {
                        push(&mut bounds, (b.elements, b.lbound))?;
                    }
                    push(&mut layers, Layer::Array(bounds))?;
                    d = a.element;
                }
                ty::USERDEFINED => {
                    let h = u32::try_from(wide(d.value)).map_err(|_| hr::E_INVALIDARG)?;
                    return Ok(Shape { layers, leaf: Leaf::Ref(self.target(h)?) });
                }
                t if simple(t, POINTER).is_some() => return Ok(Shape { layers, leaf: Leaf::Simple(t) }),
                // So are 37, 38, 64 and 72 (native run r2, section `simple`).
                _ => return Err(hr::DISP_E_BADVARTYPE),
            }
        }
    }

    fn func(&self, f: FuncDesc) -> Result<Func<ProcessHeap>, u32> {
        let mut params = Vector::new_in(HEAP);
        let n = usize::try_from(f.param_count).map_err(|_| hr::E_INVALIDARG)?;
        let given = GuestSlice::<ElemDesc>::new(GuestPtr::new(wide(f.params)), n);
        if n != 0 {
            there(given.ptr())?;
        }
        for e in given.iter() {
            let default = if e.param.flags & param::HAS_DEFAULT != 0 {
                let at = there(GuestPtr::<ParamDescEx>::new(wide(e.param.ex)))?;
                Some(constant(field!(at, ParamDescEx.default))?)
            } else {
                None
            };
            let p = Param {
                name: None,
                shape: self.shape(e.tdesc)?,
                flags: e.param.flags,
                default,
                custom: Vector::new_in(HEAP),
            };
            push(&mut params, p)?;
        }
        Ok(Func {
            name: None,
            id: f.memid,
            kind: f.kind as u8 & 7,
            invoke: f.invoke as u8 & 0xF,
            conv: f.call_conv as u8 & 0xF,
            flags: f.flags,
            slot: 0,
            placed: false,
            optional: f.optional,
            result: self.shape(f.result.tdesc)?,
            params,
            doc: Doc::NONE,
            entry: None,
            custom: Vector::new_in(HEAP),
        })
    }

    /// Give every member its place: of the type with number `which`, or of all.
    /// `then` looks at the library before anything else changes.
    fn lay_out<R>(&self, which: Option<u32>, then: impl Fn(&Library) -> Result<R, u32>) -> Result<R, u32> {
        loop {
            let (imports, pointer) = self.read(|l| (l.imports.len(), l.pointer()));
            // Each import, and the numbers of the functions that it has.
            let mut types: Vector<(Known, Vector<i32>)> = Vector::new_in(HEAP);
            for n in 0..imports {
                push(&mut types, self.link(n)?.known(pointer)?)?;
            }
            let mut known = Vector::new_in(HEAP);
            for (k, ids) in &types {
                push(&mut known, Known { ids, ..*k })?;
            }
            let done = self.change(|m| {
                // Another thread has added one: that must be known too.
                if m.l.imports.len() != imports {
                    return Ok(None);
                }
                match which {
                    None => lay_out_all(&HEAP, &mut m.l, &known)?,
                    Some(key) => {
                        let i = m.index(key)?;
                        lay_out(&HEAP, &mut m.l, i, &known)?;
                    }
                }
                then(&m.l).map(Some)
            })?;
            if let Some(r) = done {
                return Ok(r);
            }
        }
    }
}

/// Take what `Own(from)` no longer is out of every description, or say that
/// something needs it.
fn without(l: &mut Library, gone: usize) -> Result<(), u32> {
    fn targets<'a>(t: &'a mut Type) -> impl Iterator<Item = &'a mut Target> {
        let of = |s: &'a mut Shape<ProcessHeap>| if let Leaf::Ref(t) = &mut s.leaf { Some(t) } else { None };
        let funcs =
            t.funcs.iter_mut().flat_map(move |f| f.params.iter_mut().map(|p| &mut p.shape).chain([&mut f.result]));
        let vars = t.vars.iter_mut().map(|v| &mut v.shape);
        let bases = t.bases.iter_mut().map(|b| &mut b.target);
        funcs.chain(vars).chain(t.alias.as_mut()).filter_map(of).chain(bases)
    }
    let needed = |(i, t): (usize, &mut Type)| i != gone && targets(t).any(|t| *t == Target::Own(gone));
    if l.types.iter_mut().enumerate().any(needed) {
        return Err(hr::TYPE_E_INVALIDSTATE);
    }
    l.types.remove(gone);
    for t in l.types.iter_mut().flat_map(targets) {
        if let Target::Own(i) = t
            && *i > gone
        {
            *i -= 1;
        }
    }
    Ok(())
}

implement! {
    /// `ICreateTypeLib2`.
    ICreateTypeLib2 for Lib {
        ICreateTypeLib {
            fn create_type_info(
                s: Uncounted, name: GuestPtr<u16>, kind: u32, out: GuestPtr<GuestPtr<ICreateTypeInfo>>,
            ) {
                there(name)?;
                wanted(out)?;
                let kind = u8::try_from(kind).ok().filter(|&k| k <= kind::UNION).ok_or(hr::E_INVALIDARG)?;
                let name = text(name)?;
                let key = s.change(|m| {
                    if m.l.types.iter().any(|t| same(m.l.lcid, &t.name, &name)) {
                        return Err(hr::TYPE_E_NAMECONFLICT);
                    }
                    let key = m.last;
                    m.keys.try_reserve(1).map_err(|_| hr::E_OUTOFMEMORY)?;
                    push(&mut m.l.types, Type::new(&HEAP, name, kind))?;
                    push(&mut m.keys, key)?;
                    m.last += 1;
                    Ok(key)
                })?;
                Info::new(&s.shared(), key)?.into_com::<ICreateTypeInfo2>().into_base().give(out);
                OK
            }
            fn set_name(s: Uncounted, name: GuestPtr<u16>) {
                let name = text(name)?;
                s.change(|m| {
                    m.l.name = Some(name);
                    OK
                })
            }
            fn set_version(s: Uncounted, major: u16, minor: u16) {
                s.change(|m| {
                    m.l.version = [major, minor];
                    OK
                })
            }
            fn set_guid(s: Uncounted, guid: GuestPtr<Guid>) {
                let g = there(guid)?.read();
                s.change(|m| {
                    m.l.guid = g;
                    OK
                })
            }
            fn set_doc_string(s: Uncounted, text: GuestPtr<u16>) {
                let t = said(text)?;
                s.change(|m| {
                    m.l.doc.text = t;
                    OK
                })
            }
            fn set_help_file_name(s: Uncounted, name: GuestPtr<u16>) {
                let t = said(name)?;
                s.change(|m| {
                    m.l.help_file = t;
                    OK
                })
            }
            fn set_help_context(s: Uncounted, context: u32) {
                s.change(|m| {
                    m.l.doc.context = context;
                    OK
                })
            }
            fn set_lcid(s: Uncounted, lcid: u32) {
                s.change(|m| {
                    m.l.lcid = lcid;
                    OK
                })
            }
            fn set_lib_flags(s: Uncounted, flags: u32) {
                s.change(|m| {
                    m.l.flags = flags as u16;
                    OK
                })
            }
            fn save_all_changes(s: Uncounted) {
                let bytes = s.lay_out(None, |l| write::write(&HEAP, &Page, l))?;
                load::write_file(s.path(), &bytes)
            }
        }
        ICreateTypeLib2 {
            fn delete_type_info(s: Uncounted, name: GuestPtr<u16>) {
                let name = text(name)?;
                s.change(|m| {
                    let i = m.l.types.iter().position(|t| same(m.l.lcid, &t.name, &name));
                    let i = i.ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
                    without(&mut m.l, i)?;
                    m.keys.remove(i);
                    m.gone = m.gone.wrapping_add(1);
                    OK
                })
            }
            fn set_cust_data(s: Uncounted, guid: GuestPtr<Guid>, value: GuestPtr<Variant>) {
                let (g, v) = custom(guid, value)?;
                s.change(|m| set_custom(&mut m.l.custom, g, v).map(|()| 0))
            }
            fn set_help_string_context(s: Uncounted, number: u32) {
                s.change(|m| {
                    m.l.doc.string = number;
                    OK
                })
            }
            fn set_help_string_dll(s: Uncounted, name: GuestPtr<u16>) {
                let t = said(name)?;
                s.change(|m| {
                    m.l.help_dll = t;
                    OK
                })
            }
        }
    }
}

impl Info {
    /// What a library that imports this type, and whose pointers have so many bytes,
    /// must know of it; and the numbers of its functions.
    fn known(&self, pointer: u32) -> Result<(Known<'static>, Vector<i32>), u32> {
        let chain = self.view()?.chain;
        let mut ids = Vector::new_in(HEAP);
        for i in &chain {
            i.read(|_, t| t.funcs.iter().try_for_each(|f| push(&mut ids, f.id)))?;
        }
        let k = self.read(|_, t| {
            let dispatch = t.flags & flag::DISPATCHABLE != 0 || t.guid == standard::DISPATCH;
            // Those that are pointers are the library's, not the process's.
            let (size, align) = match t.kind {
                kind::INTERFACE | kind::DISPATCH | kind::COCLASS => (pointer, pointer as u16),
                _ => (t.size, t.align),
            };
            Ok(Known { size, align, slots: t.slots, depth: chain.len() as u16 - 1, dispatch, ids: &[] })
        })?;
        Ok((k, ids))
    }

    /// Change the type.
    fn change(&self, f: impl FnOnce(&mut Type) -> Result<(), u32>) -> Answer {
        self.lib.change(|m| {
            let i = m.index(self.key)?;
            f(&mut m.l.types[i])?;
            OK
        })
    }

    /// The same with something that names other types: [`Lib::settled`].
    fn settled<T>(&self, make: impl Fn() -> Result<T, u32>, put: impl Fn(&mut Type, T) -> Result<(), u32>) -> Answer {
        self.lib.settled(make, |m, made| {
            let i = m.index(self.key)?;
            put(&mut m.l.types[i], made)?;
            OK
        })
    }

    fn change_func(&self, i: u32, f: impl FnOnce(&mut Func<ProcessHeap>) -> Result<(), u32>) -> Answer {
        self.change(|t| f(t.funcs.get_mut(i as usize).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?))
    }

    fn change_var(&self, i: u32, f: impl FnOnce(&mut Var<ProcessHeap>) -> Result<(), u32>) -> Answer {
        self.change(|t| f(t.vars.get_mut(i as usize).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?))
    }
}

/// Put `v` before the `i`th.
fn insert<T>(all: &mut Vector<T>, i: u32, v: T) -> Result<(), u32> {
    let i = i as usize;
    if i > all.len() {
        return Err(hr::TYPE_E_ELEMENTNOTFOUND);
    }
    all.try_reserve(1).map_err(|_| hr::E_OUTOFMEMORY)?;
    all.insert(i, v);
    Ok(())
}

fn take<T>(all: &mut Vector<T>, i: Option<usize>) -> Result<(), u32> {
    let i = i.filter(|&i| i < all.len()).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
    all.remove(i);
    Ok(())
}

/// Whether a function of this kind belongs into a type of a library whose
/// pointers have so many bytes.
fn fits(t: &Type, f: &mut Func<ProcessHeap>, offset: i16, pointer: usize) -> Result<(), u32> {
    let table = match t.kind {
        kind::INTERFACE => f.kind < FUNC_STATIC,
        kind::DISPATCH if t.dual() => f.kind < FUNC_STATIC,
        kind::DISPATCH if f.kind == FUNC_DISPATCH => return Ok(()),
        kind::MODULE if f.kind == FUNC_STATIC => {
            f.id = NO_ID;
            return Ok(());
        }
        kind::DISPATCH | kind::MODULE => false,
        _ => return Err(hr::TYPE_E_WRONGTYPEKIND),
    };
    if !table {
        return Err(hr::TYPE_E_BADMODULEKIND);
    }
    // Its place in the table, when the program says it.
    if offset != 0 && offset != -1 {
        let at = usize::try_from(offset).map_err(|_| hr::E_INVALIDARG)?;
        if !at.is_multiple_of(pointer) {
            return Err(hr::E_INVALIDARG);
        }
        (f.slot, f.placed) = ((at / pointer) as u16, true);
    }
    Ok(())
}

implement! {
    /// `ICreateTypeInfo2`.
    ICreateTypeInfo2 for Info {
        ICreateTypeInfo {
            fn set_guid(s: Uncounted, guid: GuestPtr<Guid>) {
                let g = there(guid)?.read();
                s.lib.change(|m| {
                    let i = m.index(s.key)?;
                    // Two types have no GUID in common (native run r2, `guid/twice`).
                    if g != [0; 16] && m.l.types.iter().enumerate().any(|(n, t)| n != i && t.guid == g) {
                        return Err(hr::TYPE_E_DUPLICATEID);
                    }
                    m.l.types[i].guid = g;
                    OK
                })
            }
            fn set_type_flags(s: Uncounted, flags: u32) {
                s.change(|t| {
                    if flags as u16 & flag::DUAL != 0 {
                        if t.kind != kind::INTERFACE && t.kind != kind::DISPATCH {
                            return Err(hr::TYPE_E_WRONGTYPEKIND);
                        }
                        // The side of it that a library lists.
                        t.kind = kind::DISPATCH;
                    }
                    t.flags = flags as u16;
                    Ok(())
                })
            }
            fn set_doc_string(s: Uncounted, text: GuestPtr<u16>) {
                let d = said(text)?;
                s.change(|t| {
                    t.doc.text = d;
                    Ok(())
                })
            }
            fn set_help_context(s: Uncounted, context: u32) {
                s.change(|t| {
                    t.doc.context = context;
                    Ok(())
                })
            }
            fn set_version(s: Uncounted, major: u16, minor: u16) {
                s.change(|t| {
                    t.version = [major, minor];
                    Ok(())
                })
            }
            fn add_ref_type_info(s: Uncounted, info: GuestPtr<ITypeInfo>, out: GuestPtr<u32>) {
                touch(there(out)?);
                there(info)?;
                // The program's object is asked whose it is.
                let s = s.shared();
                // Only our own can be found again when the file is read.
                let other = own_info(info).ok_or(hr::E_INVALIDARG)?;
                out.write(s.lib.know(&other)?.word());
                OK
            }
            fn add_func_desc(s: Uncounted, i: u32, desc: GuestPtr<FuncDesc>) {
                let d = there(desc)?.read();
                let pointer = s.lib.read(|l| l.pointer()) as usize;
                s.settled(
                    || s.lib.func(d),
                    |t, mut f| {
                        fits(t, &mut f, d.vtable_offset, pointer)?;
                        insert(&mut t.funcs, i, f)
                    },
                )
            }
            fn add_impl_type(s: Uncounted, i: u32, href: u32) {
                s.lib.settled(
                    || s.lib.target(href),
                    |m, target| {
                        let of = match target {
                            Target::Own(i) => m.l.types.get(i).map(|t| t.kind),
                            Target::Import(i) => m.l.imports.get(i).map(|i| i.kind),
                        };
                        let at = m.index(s.key)?;
                        let t = &mut m.l.types[at];
                        // A class has interfaces only (native run r2, `import/class`).
                        if t.kind == kind::COCLASS && !matches!(of, Some(kind::INTERFACE | kind::DISPATCH)) {
                            return Err(hr::TYPE_E_WRONGTYPEKIND);
                        }
                        let most = match t.kind {
                            kind::COCLASS => u32::MAX,
                            kind::DISPATCH if !t.dual() => 2,
                            kind::INTERFACE | kind::DISPATCH => 1,
                            _ => return Err(hr::TYPE_E_WRONGTYPEKIND),
                        };
                        if i >= most {
                            return Err(hr::E_INVALIDARG);
                        }
                        // One that can have only so many is given a new one.
                        if most != u32::MAX && (i as usize) < t.bases.len() {
                            t.bases.remove(i as usize);
                        }
                        insert(&mut t.bases, i, Base { target, flags: 0, custom: Vector::new_in(HEAP) })?;
                        OK
                    },
                )
            }
            fn set_impl_type_flags(s: Uncounted, i: u32, flags: i32) {
                s.change(|t| {
                    if t.kind != kind::COCLASS {
                        return Err(hr::TYPE_E_BADMODULEKIND);
                    }
                    t.bases.get_mut(i as usize).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?.flags = flags as u32;
                    Ok(())
                })
            }
            fn set_alignment(s: Uncounted, align: u16) {
                s.change(|t| {
                    t.pack = align;
                    Ok(())
                })
            }
            fn set_schema(s: Uncounted, schema: GuestPtr<u16>) { Err(hr::E_NOTIMPL) }
            fn add_var_desc(s: Uncounted, i: u32, desc: GuestPtr<VarDesc>) {
                let d = there(desc)?.read();
                let kind = u8::try_from(d.kind).ok().filter(|&k| k <= VAR_DISPATCH).ok_or(hr::E_INVALIDARG)?;
                let make = || {
                    let place =
                        if kind == VAR_CONST { Place::Is(constant(GuestPtr::new(wide(d.value)))?) } else { Place::At(0) };
                    Ok((s.lib.shape(d.elem.tdesc)?, place))
                };
                s.settled(make, |t, (shape, place)| {
                    let id = match t.kind {
                        kind::DISPATCH => d.memid,
                        kind::ENUM | kind::RECORD | kind::UNION | kind::MODULE => NO_ID,
                        _ => return Err(hr::TYPE_E_WRONGTYPEKIND),
                    };
                    let custom = Vector::new_in(HEAP);
                    let v = Var { name: None, id, kind, flags: d.flags, shape, place, doc: Doc::NONE, custom };
                    insert(&mut t.vars, i, v)
                })
            }
            fn set_func_and_param_names(s: Uncounted, i: u32, names: GuestPtr<GuestPtr<u16>>, n: u32) {
                if n == 0 {
                    return Err(hr::E_INVALIDARG);
                }
                let mut names = program_names(there(names)?, n)?.into_iter();
                s.change_func(i, |f| {
                    let params = f.params.len() - usize::from(f.invoke & INVOKE_PUT != 0 && !f.params.is_empty());
                    // All of them, or none (native run r2, `parameter/no-name`).
                    if names.len() != 1 + params {
                        return Err(hr::TYPE_E_ELEMENTNOTFOUND);
                    }
                    f.name = names.next();
                    f.params.iter_mut().for_each(|p| p.name = names.next());
                    Ok(())
                })
            }
            fn set_var_name(s: Uncounted, i: u32, name: GuestPtr<u16>) {
                let name = text(name)?;
                s.change_var(i, |v| {
                    v.name = Some(name);
                    Ok(())
                })
            }
            fn set_type_desc_alias(s: Uncounted, desc: GuestPtr<TypeDesc>) {
                let d = there(desc)?.read();
                s.settled(
                    || s.lib.shape(d),
                    |t, shape| {
                        if t.kind != kind::ALIAS {
                            return Err(hr::TYPE_E_WRONGTYPEKIND);
                        }
                        t.alias = Some(shape);
                        Ok(())
                    },
                )
            }
            fn define_func_as_dll_entry(s: Uncounted, i: u32, dll: GuestPtr<u16>, name: GuestPtr<u16>) {
                let ordinal = u16::try_from(name.addr()).ok();
                text_len(there(dll)?);
                if ordinal.is_none() {
                    text_len(name);
                }
                let dll = text(dll)?;
                let entry = match ordinal {
                    Some(n) => Entry::Ordinal(n),
                    None => Entry::Name(text(name)?),
                };
                s.change(|t| {
                    if t.kind != kind::MODULE {
                        return Err(hr::TYPE_E_WRONGTYPEKIND);
                    }
                    t.funcs.get_mut(i as usize).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?.entry = Some(entry);
                    t.dll = Some(dll);
                    Ok(())
                })
            }
            fn set_func_doc_string(s: Uncounted, i: u32, text: GuestPtr<u16>) {
                let d = said(text)?;
                s.change_func(i, |f| {
                    f.doc.text = d;
                    Ok(())
                })
            }
            fn set_var_doc_string(s: Uncounted, i: u32, text: GuestPtr<u16>) {
                let d = said(text)?;
                s.change_var(i, |v| {
                    v.doc.text = d;
                    Ok(())
                })
            }
            fn set_func_help_context(s: Uncounted, i: u32, context: u32) {
                s.change_func(i, |f| {
                    f.doc.context = context;
                    Ok(())
                })
            }
            fn set_var_help_context(s: Uncounted, i: u32, context: u32) {
                s.change_var(i, |v| {
                    v.doc.context = context;
                    Ok(())
                })
            }
            fn set_mops(s: Uncounted, i: u32, mops: GuestPtr<BStr>) { Err(hr::E_NOTIMPL) }
            fn set_type_idldesc(s: Uncounted, desc: GuestPtr<ParamDesc>) { Err(hr::E_NOTIMPL) }
            fn lay_out(s: Uncounted) { s.lib.lay_out(Some(s.key), |_| OK) }
        }
        ICreateTypeInfo2 {
            fn delete_func_desc(s: Uncounted, i: u32) { s.change(|t| take(&mut t.funcs, Some(i as usize))) }
            fn delete_func_desc_by_mem_id(s: Uncounted, id: i32, kinds: u32) {
                s.change(|t| {
                    let i = func_of(t, id, kinds as u8);
                    take(&mut t.funcs, i)
                })
            }
            fn delete_var_desc(s: Uncounted, i: u32) { s.change(|t| take(&mut t.vars, Some(i as usize))) }
            fn delete_var_desc_by_mem_id(s: Uncounted, id: i32) {
                s.change(|t| {
                    let i = t.vars.iter().position(|v| v.id == id);
                    take(&mut t.vars, i)
                })
            }
            fn delete_impl_type(s: Uncounted, i: u32) { s.change(|t| take(&mut t.bases, Some(i as usize))) }
            fn set_cust_data(s: Uncounted, guid: GuestPtr<Guid>, value: GuestPtr<Variant>) {
                let (g, v) = custom(guid, value)?;
                s.change(|t| set_custom(&mut t.custom, g, v))
            }
            fn set_func_cust_data(s: Uncounted, i: u32, guid: GuestPtr<Guid>, value: GuestPtr<Variant>) {
                let (g, v) = custom(guid, value)?;
                s.change_func(i, |f| set_custom(&mut f.custom, g, v))
            }
            fn set_param_cust_data(s: Uncounted, i: u32, p: u32, guid: GuestPtr<Guid>, value: GuestPtr<Variant>) {
                let (g, v) = custom(guid, value)?;
                s.change_func(i, |f| {
                    let p = f.params.get_mut(p as usize).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
                    set_custom(&mut p.custom, g, v)
                })
            }
            fn set_var_cust_data(s: Uncounted, i: u32, guid: GuestPtr<Guid>, value: GuestPtr<Variant>) {
                let (g, v) = custom(guid, value)?;
                s.change_var(i, |f| set_custom(&mut f.custom, g, v))
            }
            fn set_impl_type_cust_data(s: Uncounted, i: u32, guid: GuestPtr<Guid>, value: GuestPtr<Variant>) {
                let (g, v) = custom(guid, value)?;
                s.change(|t| {
                    let b = t.bases.get_mut(i as usize).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
                    set_custom(&mut b.custom, g, v)
                })
            }
            fn set_help_string_context(s: Uncounted, number: u32) {
                s.change(|t| {
                    t.doc.string = number;
                    Ok(())
                })
            }
            fn set_func_help_string_context(s: Uncounted, i: u32, number: u32) {
                s.change_func(i, |f| {
                    f.doc.string = number;
                    Ok(())
                })
            }
            fn set_var_help_string_context(s: Uncounted, i: u32, number: u32) {
                s.change_var(i, |v| {
                    v.doc.string = number;
                    Ok(())
                })
            }
            fn invalidate(s: Uncounted) {
                s.change(|t| {
                    (t.size, t.slots) = (0, 0);
                    Ok(())
                })
            }
            fn set_name(s: Uncounted, name: GuestPtr<u16>) {
                let name = text(name)?;
                s.lib.change(|m| {
                    let i = m.index(s.key)?;
                    let other = |(n, t): (usize, &Type)| n != i && same(m.l.lcid, &t.name, &name);
                    if m.l.types.iter().enumerate().any(other) {
                        return Err(hr::TYPE_E_NAMECONFLICT);
                    }
                    m.l.types[i].name = name;
                    OK
                })
            }
        }
    }
}
