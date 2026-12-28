//! `ITypeInfo2` and the `ITypeComp` of a type.

use automation::typelib::{Custom, Doc, Entry, Pick, Target, Var, flag, kind, param, standard};
use com::hr;
use guest_common::com::{BStr, Guid, ITypeComp, ITypeInfo, ITypeInfo2, ITypeLib, IUnknown, Member};
use guest_common::implement;
use guest_common::object::{Answer, OK, Shared, check};
use guest_common::ptr::{GuestPtr, GuestSlice, start_of};
use nt_types::Ptr;
use nt_types::abi::{self, CustData, DispParams, ExcepInfo, FuncDesc, TypeAttr, VarDesc, Variant};

use super::desc::Described;
use super::{
    Func, Href, Info, Lib, Type, View, Which, as_com, bstr, custom, desc, give, lib_com, library, put, ready, same,
    text, there, wanted,
};
use crate::active;
use crate::base::{HEAP, Vector, copied, push, text_len, touch};
use crate::bstr::Bstr;
use crate::handle::Loaded;
use crate::imports::{self as k, ProcessHeap};

/// `MEMBERID_NIL` and `DISPID_UNKNOWN`.
pub const NIL: i32 = -1;
/// `INVOKEKIND`.
pub const INVOKE_PROPERTYGET: u8 = 2;
pub const INVOKE_PUT: u8 = 4 | 8;
/// `DESCKIND`.
pub const DESCKIND_NONE: u32 = 0;
pub const DESCKIND_FUNCDESC: u32 = 1;
pub const DESCKIND_VARDESC: u32 = 2;
pub const DESCKIND_TYPECOMP: u32 = 3;
pub const DESCKIND_IMPLICITAPPOBJ: u32 = 4;
/// `TYPEFLAG_FAPPOBJECT`.
pub const TYPEFLAG_FAPPOBJECT: u16 = 1;

/// The function with a member number, `kinds` of it if there are several; and
/// where.
pub fn func_of(t: &Type, id: i32, kinds: u8) -> Option<usize> {
    t.funcs.iter().position(|f| f.id == id && (kinds == 0 || f.invoke & kinds != 0))
}

/// A member's or a parameter's names, in their order.
fn names(f: &Func, dispatch: bool) -> impl Iterator<Item = &[u16]> {
    let seen = move |flags: u16| !dispatch || flags & param::RETVAL == 0;
    let put = f.invoke & INVOKE_PUT != 0;
    let n = f.params.len();
    // The right side of an assignment has no name.
    let params = f.params.iter().enumerate().filter(move |(i, p)| seen(p.flags) && !(put && i + 1 == n));
    f.name.as_deref().into_iter().chain(params.map_while(|(_, p)| p.name.as_deref()))
}

/// What a documentation call answers.
pub struct Said {
    pub name: Option<Bstr>,
    pub text: Option<Bstr>,
    pub context: u32,
    pub string: u32,
}

impl Said {
    pub fn of(name: Option<&[u16]>, doc: &Doc<ProcessHeap>) -> Result<Said, u32> {
        Ok(Said { name: bstr(name)?, text: bstr(doc.text.as_deref())?, context: doc.context, string: doc.string })
    }
}

impl Info {
    fn attr(&self) -> Result<Described<TypeAttr>, u32> {
        let view = self.view()?;
        let funcs = u16::try_from(view.count()?).map_err(|_| hr::TYPE_E_SIZETOOBIG)?;
        self.read(|l, t| {
            let kind = self.kind_of(t);
            let word = l.word() as u16;
            let vtable_size = match kind {
                // Its own table is `IDispatch`'s: this process', also of a library that
                // describes its types for another (native run D28).
                kind::DISPATCH => 7 * size_of::<Ptr>() as u16,
                kind::INTERFACE => t.slots.saturating_mul(word),
                _ => 0,
            };
            let bases = match kind {
                // One that was made without a base has none, and the interface that it
                // stands for is none (native runs D29 and D32).
                kind::DISPATCH if !t.dual() => t.bases.len().min(1),
                kind::DISPATCH => 1,
                kind::INTERFACE if t.dual() => 1,
                _ => t.bases.len(),
            };
            let head = TypeAttr {
                guid: abi::Guid::from_bytes(t.guid),
                lcid: l.lcid,
                constructor: NIL,
                destructor: NIL,
                instance_size: match kind {
                    // A pointer.
                    kind::INTERFACE | kind::DISPATCH | kind::COCLASS => word.into(),
                    _ => t.size,
                },
                kind: kind.into(),
                funcs,
                vars: t.vars.len() as u16,
                impl_types: bases as u16,
                vtable_size,
                alignment: t.align,
                flags: self.flags_of(t),
                major: t.version[0],
                minor: t.version[1],
                ..Default::default()
            };
            desc::attr(l, head, t.alias.as_ref())
        })
    }

    /// What is `TYPEFLAG_FOLEAUTOMATION` of a dual interface is its interface
    /// side, and what is dispatchable its other.
    fn flags_of(&self, t: &Type) -> u16 {
        if t.dual() && !self.partner { t.flags & !flag::OLEAUTOMATION } else { t.flags }
    }

    fn func(&self, n: u32) -> Result<Described<FuncDesc>, u32> {
        let view = self.view()?;
        view.function(n, |at, l, f| desc::func(l, f, at, view.flat))
    }

    fn var(&self, n: u32) -> Result<Described<VarDesc>, u32> {
        self.read(|l, t| desc::var(l, t.vars.get(n as usize).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?))
    }

    /// Show `f` the names of a member; of a property, its get function's.
    fn each_name(&self, id: i32, mut f: impl FnMut(&[u16]) -> Result<(), u32>) -> Result<(), u32> {
        let view = self.view()?;
        let dispatch = self.kind()? == kind::DISPATCH;
        let get = view.find(|_, t| {
            func_of(t, id, INVOKE_PROPERTYGET).map(|i| names(&t.funcs[i], dispatch).try_for_each(&mut f)).transpose()
        })?;
        if get.is_some() {
            return Ok(());
        }
        let other = view.find(|_, t| {
            if let Some(i) = func_of(t, id, 0) {
                return names(&t.funcs[i], dispatch).try_for_each(&mut f).map(Some);
            }
            t.vars.iter().find(|v| v.id == id).map(|v| v.name.as_deref().map_or(Ok(()), &mut f)).transpose()
        })?;
        other.map(|_| ()).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)
    }

    /// Where a member's name is looked for. A dispinterface that is declared as such
    /// has `IDispatch`'s methods too, when that is its base (native run D29).
    fn searched(&self) -> Result<View, u32> {
        let mut view = self.view()?;
        let has_base =
            view.chain.len() == 1 && self.kind()? == kind::DISPATCH && self.read(|_, t| Ok(!t.bases.is_empty()))?;
        if has_base {
            let d = super::dispatch()?.view()?;
            view.chain.try_reserve(d.chain.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
            view.chain.extend(d.chain);
        }
        Ok(view)
    }

    /// `GetIDsOfNames`: the member's number and its parameters' places, in `ids`,
    /// which has as many places as there are `names`, all [`NIL`].
    fn ids(&self, names: &[Vector<u16>], ids: &mut [i32]) -> Answer {
        let dispatch = self.kind()? == kind::DISPATCH;
        let seen = |flags: u16| !dispatch || flags & (param::LCID | param::RETVAL) == 0;
        let ((name, params), (id, places)) = names.split_first().zip(ids.split_first_mut()).ok_or(hr::E_INVALIDARG)?;
        let found = self.searched()?.find(|l, t| {
            let called = |n: Option<&[u16]>| n.is_some_and(|n| same(l.lcid, n, name));
            let mut id = None;
            for f in t.funcs.iter().filter(|f| called(f.name.as_deref())) {
                if *id.get_or_insert(f.id) != f.id {
                    continue;
                }
                for (place, want) in places.iter_mut().zip(params) {
                    let mut all = f.params.iter().filter(|p| seen(p.flags));
                    if let Some(at) = all.position(|p| p.name.as_deref().is_some_and(|p| same(l.lcid, p, want))) {
                        *place = at as i32;
                    }
                }
            }
            let var = || t.vars.iter().find(|v| called(v.name.as_deref())).map(|v| v.id);
            Ok(id.or_else(var))
        })?;
        *id = found.ok_or(hr::DISP_E_UNKNOWNNAME)?.1;
        // The names after the first that nobody has are not looked for (native run D34).
        match places.iter().position(|&p| p == NIL) {
            Some(first) => {
                places[first..].fill(NIL);
                Err(hr::DISP_E_UNKNOWNNAME)
            }
            None => OK,
        }
    }

    /// What is said of a member or, for [`NIL`], of the type; and whose it is.
    fn said(&self, id: i32) -> Result<(Said, Shared<Lib>), u32> {
        if id == NIL {
            return Ok((self.read(|_, t| Said::of(Some(&t.name), &t.doc))?, self.lib.clone()));
        }
        let view = self.view()?;
        for i in &view.chain {
            let said = i.read(|_, t| {
                if let Some(f) = func_of(t, id, INVOKE_PROPERTYGET).or_else(|| func_of(t, id, 0)) {
                    return Said::of(t.funcs[f].name.as_deref(), &t.funcs[f].doc).map(Some);
                }
                t.vars.iter().find(|v| v.id == id).map(|v| Said::of(v.name.as_deref(), &v.doc)).transpose()
            })?;
            if let Some(s) = said {
                return Ok((s, i.lib.clone()));
            }
        }
        Err(hr::TYPE_E_ELEMENTNOTFOUND)
    }

    /// `GetRefTypeOfImplType`.
    fn impl_type(&self, i: u32) -> Result<u32, u32> {
        const OTHER: u32 = u32::MAX;
        self.read(|l, t| {
            let href = |i: usize, partner| {
                let b = t.bases.get(i).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
                Ok::<_, u32>(Href::to(l, b.target, partner, 0))
            };
            let special = |which| Href { which, partner: false, depth: 0 };
            let kind = self.kind_of(t);
            Ok(match i {
                OTHER if t.dual() => special(Which::Other),
                0 if kind == kind::DISPATCH && (t.dual() || !t.bases.is_empty()) => {
                    match t.bases.first().map(|b| b.target) {
                        Some(Target::Import(n))
                            if l.imports.get(n).is_some_and(|i| i.pick == Pick::Guid(standard::DISPATCH)) =>
                        {
                            href(0, false)?
                        }
                        Some(Target::Own(n)) if l.types.get(n).is_some_and(|t| t.guid == standard::DISPATCH) => {
                            href(0, false)?
                        }
                        _ => special(Which::Dispatch),
                    }
                }
                0 if t.dual() && t.bases.is_empty() => special(Which::Dispatch),
                i if i > 0 && (t.dual() || kind == kind::DISPATCH) => return Err(hr::TYPE_E_ELEMENTNOTFOUND),
                // A class has the side that `Invoke` has, an interface the other.
                i => href(i as usize, kind != kind::COCLASS)?,
            }
            .word())
        })
    }

    /// The value in one of the lists of custom data; `of` finds the list.
    fn custom_data(
        &self,
        guid: GuestPtr<Guid>,
        out: GuestPtr<Variant>,
        of: impl Fn(&Type) -> Option<&Vector<Custom<ProcessHeap>>>,
    ) -> Answer {
        let guid = custom::asked(guid, out)?;
        self.read(|_, t| custom::one(of(t).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?, &guid))?.give(out);
        OK
    }

    fn all_custom_data(
        &self,
        out: GuestPtr<CustData>,
        of: impl Fn(&Type) -> Option<&Vector<Custom<ProcessHeap>>>,
    ) -> Answer {
        touch(there(out)?);
        custom::give(self.read(|_, t| custom::all(of(t).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?))?, out)
    }

    /// The same of function `i`, whose list `of` finds; it is told whether not all
    /// of its parameters are shown.
    fn func_data<R>(
        &self,
        i: u32,
        of: impl Fn(&Func, bool) -> Option<&Vector<Custom<ProcessHeap>>>,
        f: impl FnOnce(&[Custom<ProcessHeap>]) -> Result<R, u32>,
    ) -> Result<R, u32> {
        let view = self.view()?;
        view.function(i, |_, _, func| f(of(func, view.flat).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?))
    }

    /// Where a module's function is in its DLL.
    fn entry(&self, id: i32, kinds: u32) -> Result<(Vector<u16>, Place), u32> {
        self.read(|_, t| {
            if t.kind != kind::MODULE {
                return Err(hr::TYPE_E_BADMODULEKIND);
            }
            let f = func_of(t, id, kinds as u8).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
            let place = match t.funcs[f].entry.as_ref().ok_or(hr::TYPE_E_ELEMENTNOTFOUND)? {
                Entry::Ordinal(n) => Place::Ordinal(*n),
                Entry::Name(n) => Place::Name(copied(n)?),
            };
            Ok((copied(t.dll.as_deref().unwrap_or(&[]))?, place))
        })
    }

    /// The interface that a class's default for programs is ([MS-OAUT]
    /// 2.2.49.8); the type itself when it is no class.
    pub fn default_interface(&self) -> Result<Option<Shared<Info>>, u32> {
        const DEFAULT: u32 = 1;
        const SOURCE: u32 = 2;
        if self.kind()? != kind::COCLASS {
            return self.again().map(Some);
        }
        let which = self.read(|l, t| {
            Ok(t.bases.iter().find(|b| b.flags & (DEFAULT | SOURCE) == DEFAULT).map(|b| l.which(b.target)))
        })?;
        which.map(|w| self.follow(w, false)).transpose()
    }

    /// `ITypeComp::Bind` ([MS-OAUT] 3.5.4.1).
    pub fn bind(&self, name: &[u16], flags: u16) -> Result<Bound, u32> {
        let Some(i) = self.default_interface()? else { return Ok(Bound::None) };
        let kind = i.kind()?;
        if kind == kind::COCLASS || kind == kind::ALIAS {
            return Ok(Bound::None);
        }
        let view = i.searched()?;
        let mut wrong = false;
        for (at, c) in view.chain.iter().enumerate() {
            // The functions of a flat view are all the type's own.
            let whose = if view.flat { &i } else { c };
            let here = c.read(|l, t| {
                let called = |n: &Option<Vector<u16>>| n.as_deref().is_some_and(|n| same(l.lcid, n, name));
                let mut all = t.funcs.iter().filter(|f| called(&f.name));
                let mut kinds = all.clone().filter(|f| flags == 0 || u16::from(f.invoke) & flags != 0);
                if let Some(f) = kinds.next() {
                    if flags != 0 && kinds.next().is_some() {
                        return Err(hr::TYPE_E_AMBIGUOUSNAME);
                    }
                    let (depth, dispatch) = if view.flat { (at, true) } else { (0, kind == kind::DISPATCH && at == 0) };
                    return desc::func(l, f, depth, dispatch).map(|d| Some(Bound::Func(d, whose.clone())));
                }
                wrong |= all.next().is_some();
                let get = flags == 0 || flags & u16::from(INVOKE_PROPERTYGET | INVOKE_PUT) != 0;
                let var = t.vars.iter().find(|v| called(&v.name));
                wrong |= var.is_some() && !get;
                var.filter(|_| get).map(|v| desc::var(l, v).map(|d| Bound::Var(d, c.clone()))).transpose()
            })?;
            if let Some(b) = here {
                return Ok(b);
            }
        }
        if wrong { Err(hr::TYPE_E_TYPEMISMATCH) } else { Ok(Bound::None) }
    }
}

enum Place {
    Ordinal(u16),
    Name(Vector<u16>),
}

/// What a name is bound to: the description, and the type it is relative to.
pub enum Bound {
    None,
    Func(Described<FuncDesc>, Shared<Info>),
    Var(Described<VarDesc>, Shared<Info>),
}

impl Bound {
    /// Give it to the program: the type, what it is, and the description. The
    /// places have been written before it was made.
    pub fn give(self, info: GuestPtr<GuestPtr<ITypeInfo>>, kind: GuestPtr<u32>, what: GuestPtr<GuestPtr<Member>>) {
        let (k, t) = match self {
            Bound::None => return,
            Bound::Func(d, t) => {
                d.give(what.cast());
                (DESCKIND_FUNCDESC, t)
            }
            Bound::Var(d, t) => {
                d.give(what.cast());
                (DESCKIND_VARDESC, t)
            }
        };
        kind.write(k);
        as_com(t).give(info);
    }
}

implement! {
    /// `ITypeInfo2`.
    ITypeInfo2 for Info {
        ITypeInfo {
            fn get_type_attr(s: Uncounted, out: GuestPtr<GuestPtr<TypeAttr>>) {
                wanted(out)?;
                s.attr()?.give(out);
                OK
            }
            fn get_type_comp(s: Uncounted, out: GuestPtr<GuestPtr<ITypeComp>>) {
                wanted(out)?;
                s.as_com::<ITypeComp>().give(out);
                OK
            }
            fn get_func_desc(s: Uncounted, i: u32, out: GuestPtr<GuestPtr<FuncDesc>>) {
                wanted(out)?;
                s.func(i)?.give(out);
                OK
            }
            fn get_var_desc(s: Uncounted, i: u32, out: GuestPtr<GuestPtr<VarDesc>>) {
                wanted(out)?;
                s.var(i)?.give(out);
                OK
            }
            fn get_names(
                s: Uncounted, id: i32, names: GuestPtr<GuestPtr<BStr>>, max: u32, count: GuestPtr<u32>,
            ) {
                there(names)?;
                there(count)?.write(0);
                let mut n = 0;
                s.each_name(id, |_| {
                    n += 1;
                    Ok(())
                })?;
                let n = n.min(max as usize);
                (0..n).for_each(|i| touch(names.add(i)));
                let mut all = Vector::new_in(HEAP);
                s.each_name(id, |t| if all.len() < n { push(&mut all, Bstr::new(t)?) } else { Ok(()) })?;
                count.write(all.len() as u32);
                all.into_iter().enumerate().for_each(|(i, name)| name.give(names.add(i)));
                OK
            }
            fn get_ref_type_of_impl_type(s: Uncounted, i: u32, out: GuestPtr<u32>) {
                let out = there(out)?;
                out.write(s.impl_type(i)?);
                OK
            }
            fn get_impl_type_flags(s: Uncounted, i: u32, out: GuestPtr<i32>) {
                let out = there(out)?;
                out.write(0);
                let flags = s.read(|_, t| match t.bases.get(i as usize) {
                    Some(_) if i > 0 && t.kind == kind::DISPATCH => Err(hr::TYPE_E_ELEMENTNOTFOUND),
                    Some(b) => Ok(b.flags),
                    None if i == 0 && t.dual() => Ok(0),
                    None => Err(hr::TYPE_E_ELEMENTNOTFOUND),
                })?;
                out.write(flags as i32);
                OK
            }
            fn get_ids_of_names(s: Uncounted, names: GuestPtr<GuestPtr<u16>>, n: u32, ids: GuestPtr<i32>) {
                there(names)?;
                there(ids)?;
                let last = n.checked_sub(1).ok_or(hr::E_INVALIDARG)?;
                touch(ids);
                touch(ids.add(last as usize));
                let names = program_names(names, n)?;
                let mut found = Vector::new_in(HEAP);
                found.try_reserve_exact(names.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
                found.resize(names.len(), NIL);
                let answer = s.ids(&names, &mut found);
                GuestSlice::new(ids, found.len()).copy_from(&found);
                answer
            }
            fn invoke(
                s: Uncounted, this: GuestPtr<IUnknown>, id: i32, flags: u16, params: GuestPtr<DispParams>,
                result: GuestPtr<Variant>, exception: GuestPtr<ExcepInfo>, wrong: GuestPtr<u32>,
            ) {
                super::invoke::invoke(s, this, id, flags, params, result, exception, wrong)
            }
            fn get_documentation(
                s: Uncounted, id: i32, name: GuestPtr<GuestPtr<BStr>>, doc: GuestPtr<GuestPtr<BStr>>,
                context: GuestPtr<u32>, file: GuestPtr<GuestPtr<BStr>>,
            ) {
                library::tell(name, doc, context, file, || s.said(id))
            }
            fn get_dll_entry(
                s: Uncounted, id: i32, kinds: u32, dll: GuestPtr<GuestPtr<BStr>>, name: GuestPtr<GuestPtr<BStr>>,
                ordinal: GuestPtr<u16>,
            ) {
                give(dll, None);
                give(name, None);
                put(ordinal, 0);
                let (d, place) = s.entry(id, kinds)?;
                let d = Bstr::new(&d)?;
                match place {
                    Place::Ordinal(n) => put(ordinal, n),
                    Place::Name(n) => give(name, Some(Bstr::new(&n)?)),
                }
                give(dll, Some(d));
                OK
            }
            fn get_ref_type_info(s: Uncounted, href: u32, out: GuestPtr<GuestPtr<ITypeInfo>>) {
                wanted(out)?;
                as_com(s.resolve(href)?).give(out);
                OK
            }
            fn address_of_member(s: Uncounted, id: i32, kinds: u32, out: GuestPtr<GuestPtr<Member>>) {
                wanted(out)?;
                // The code of the program's DLL runs now: `s` is not used after this.
                let (dll, place) = s.entry(id, kinds)?;
                let module = Loaded::new(&dll, 0)?.ok_or(hr::TYPE_E_CANTLOADLIBRARY)?;
                let f = match place {
                    Place::Ordinal(n) => k::GetProcAddress(module.get(), GuestPtr::new(n.into())),
                    Place::Name(n) => {
                        let mut name = Vector::new_in(HEAP);
                        n.iter().try_for_each(|&c| push(&mut name, u8::try_from(c).unwrap_or(b'?')))?;
                        push(&mut name, 0)?;
                        k::GetProcAddress(module.get(), start_of(&name))
                    }
                };
                if f.is_null() {
                    return Err(hr::TYPE_E_DLLFUNCTIONNOTFOUND);
                }
                // The DLL stays, as the address must while the type is there.
                module.keep();
                out.write(f.cast());
                OK
            }
            fn create_instance(
                s: Uncounted, outer: GuestPtr<IUnknown>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>,
            ) {
                const CLSCTX_SERVER: u32 = 0x15;
                wanted(out)?;
                let mut iid = there(iid)?.read();
                // The class's code runs after this: `s` is not used any more.
                let (kind, mut clsid, flags) = s.read(|_, t| Ok((t.kind, t.guid, t.flags)))?;
                if kind != kind::COCLASS {
                    return Err(hr::TYPE_E_BADMODULEKIND);
                }
                // The application that runs, before a new one.
                if flags & TYPEFLAG_FAPPOBJECT != 0
                    && outer.is_null()
                    && let Ok(p) = active::running(&clsid)
                {
                    p.ptr().query_as(&iid)?.give(out);
                    return OK;
                }
                check(k::CoCreateInstance(GuestPtr::of(&mut clsid), outer, CLSCTX_SERVER, GuestPtr::of(&mut iid), out))
            }
            fn get_mops(s: Uncounted, id: i32, out: GuestPtr<GuestPtr<BStr>>) {
                wanted(out)?;
                OK
            }
            fn get_containing_type_lib(s: Uncounted, lib: GuestPtr<GuestPtr<ITypeLib>>, index: GuestPtr<u32>) {
                if lib.is_null() && index.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                ready(lib);
                ready(index);
                let i = s.lib.read(|l| l.index(s.key)).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
                put(index, i as u32);
                if !lib.is_null() {
                    lib_com(s.lib.clone()).give(lib);
                }
                OK
            }
            // What is in the block may be the program's object by now, whose code runs:
            // `s` is not used.
            fn release_type_attr(s: Uncounted, p: GuestPtr<TypeAttr>) -> () { drop(Described::from_raw(p)) }
            fn release_func_desc(s: Uncounted, p: GuestPtr<FuncDesc>) -> () { drop(Described::from_raw(p)) }
            fn release_var_desc(s: Uncounted, p: GuestPtr<VarDesc>) -> () { drop(Described::from_raw(p)) }
        }
        ITypeInfo2 {
            fn get_type_kind(s: Uncounted, out: GuestPtr<u32>) {
                there(out)?.write(s.kind()?.into());
                OK
            }
            fn get_type_flags(s: Uncounted, out: GuestPtr<u32>) {
                there(out)?.write(s.read(|_, t| Ok(s.flags_of(t)))?.into());
                OK
            }
            fn get_func_index_of_mem_id(s: Uncounted, id: i32, kinds: u32, out: GuestPtr<u32>) {
                let out = there(out)?;
                let view = s.view()?;
                let (at, i) = view.find(|_, t| Ok(func_of(t, id, kinds as u8)))?.ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
                if !view.flat && at != 0 {
                    return Err(hr::TYPE_E_ELEMENTNOTFOUND);
                }
                out.write(before(&view, at)? + i as u32);
                OK
            }
            fn get_var_index_of_mem_id(s: Uncounted, id: i32, out: GuestPtr<u32>) {
                let out = there(out)?;
                let i = s.read(|_, t| t.vars.iter().position(|v| v.id == id).ok_or(hr::TYPE_E_ELEMENTNOTFOUND))?;
                out.write(i as u32);
                OK
            }
            fn get_cust_data(s: Uncounted, guid: GuestPtr<Guid>, out: GuestPtr<Variant>) {
                s.custom_data(guid, out, |t| Some(&t.custom))
            }
            fn get_func_cust_data(s: Uncounted, i: u32, guid: GuestPtr<Guid>, out: GuestPtr<Variant>) {
                let guid = custom::asked(guid, out)?;
                s.func_data(i, |f, _| Some(&f.custom), |all| custom::one(all, &guid))?.give(out);
                OK
            }
            fn get_param_cust_data(s: Uncounted, i: u32, p: u32, guid: GuestPtr<Guid>, out: GuestPtr<Variant>) {
                let guid = custom::asked(guid, out)?;
                s.func_data(i, |f, flat| param_data(f, flat, p), |all| custom::one(all, &guid))?.give(out);
                OK
            }
            fn get_var_cust_data(s: Uncounted, i: u32, guid: GuestPtr<Guid>, out: GuestPtr<Variant>) {
                s.custom_data(guid, out, |t| var_at(t, i).map(|v| &v.custom))
            }
            fn get_impl_type_cust_data(s: Uncounted, i: u32, guid: GuestPtr<Guid>, out: GuestPtr<Variant>) {
                s.custom_data(guid, out, |t| base_data(t, i))
            }
            fn get_documentation2(
                s: Uncounted, id: i32, lcid: u32, text: GuestPtr<GuestPtr<BStr>>, number: GuestPtr<u32>,
                dll: GuestPtr<GuestPtr<BStr>>,
            ) {
                library::tell_string(text, number, dll, || s.said(id))
            }
            fn get_all_cust_data(s: Uncounted, out: GuestPtr<CustData>) { s.all_custom_data(out, |t| Some(&t.custom)) }
            fn get_all_func_cust_data(s: Uncounted, i: u32, out: GuestPtr<CustData>) {
                touch(there(out)?);
                custom::give(s.func_data(i, |f, _| Some(&f.custom), custom::all)?, out)
            }
            fn get_all_param_cust_data(s: Uncounted, i: u32, p: u32, out: GuestPtr<CustData>) {
                touch(there(out)?);
                custom::give(s.func_data(i, |f, flat| param_data(f, flat, p), custom::all)?, out)
            }
            fn get_all_var_cust_data(s: Uncounted, i: u32, out: GuestPtr<CustData>) {
                s.all_custom_data(out, |t| var_at(t, i).map(|v| &v.custom))
            }
            fn get_all_impl_type_cust_data(s: Uncounted, i: u32, out: GuestPtr<CustData>) {
                s.all_custom_data(out, |t| base_data(t, i))
            }
        }
    }
}

fn var_at(t: &Type, i: u32) -> Option<&Var<ProcessHeap>> {
    t.vars.get(i as usize)
}

/// Only a class's interfaces have any: an interface's base is no element
/// (run 52106714478).
fn base_data(t: &Type, i: u32) -> Option<&Vector<Custom<ProcessHeap>>> {
    if t.kind != kind::COCLASS {
        return None;
    }
    t.bases.get(i as usize).map(|b| &b.custom)
}

/// How many functions a view shows before those of `at`.
fn before(view: &View, at: usize) -> Result<u32, u32> {
    let mut n = 0;
    if view.flat {
        for c in &view.chain[at + 1..] {
            n += c.read(|_, t| Ok(t.funcs.len()))?;
        }
    }
    Ok(n as u32)
}

/// The custom data of a function's parameter: a method of an `IDispatch`, one of a
/// `flat` view, does not show all.
fn param_data(f: &Func, flat: bool, p: u32) -> Option<&Vector<Custom<ProcessHeap>>> {
    let mut all = f.params.iter().filter(|p| !flat || p.flags & param::RETVAL == 0);
    all.nth(p as usize).map(|p| &p.custom)
}

/// The names in the program's array. All are measured before the first is copied.
pub fn program_names(names: GuestPtr<GuestPtr<u16>>, n: u32) -> Result<Vector<Vector<u16>>, u32> {
    let names = GuestSlice::new(names, n as usize);
    for p in names.iter() {
        text_len(there(p)?);
    }
    let mut v = Vector::new_in(HEAP);
    for p in names.iter() {
        push(&mut v, text(p)?)?;
    }
    Ok(v)
}

implement! {
    /// `ITypeComp` of a type.
    ITypeComp for Info {
        fn bind(
            s: Uncounted, name: GuestPtr<u16>, hash: u32, flags: u16, info: GuestPtr<GuestPtr<ITypeInfo>>,
            kind: GuestPtr<u32>, what: GuestPtr<GuestPtr<Member>>,
        ) {
            there(name)?;
            there(kind)?;
            wanted(info)?;
            wanted(what)?;
            kind.write(DESCKIND_NONE);
            s.bind(&text(name)?, flags)?.give(info, kind, what);
            OK
        }
        fn bind_type(
            s: Uncounted, name: GuestPtr<u16>, hash: u32, info: GuestPtr<GuestPtr<ITypeInfo>>,
            comp: GuestPtr<GuestPtr<ITypeComp>>,
        ) {
            library::type_named(&s.lib, name, info, comp)
        }
    }
}
