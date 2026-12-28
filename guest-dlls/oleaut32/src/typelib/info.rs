//! `ITypeInfo2` and the `ITypeComp` of a type.

use automation::typelib::{Custom, Doc, Entry, Pick, Target, Var, flag, kind, param, standard};
use com::hr;
use guest_common::interface;
use guest_common::object::{Answer, OK, Object, Shared};
use guest_common::ptr::{GuestPtr, GuestSlice, start_of, write_ptr, write_u16, write_u32};
use nt_types::abi::{ITypeCompVtbl, ITypeInfo2Vtbl, TypeAttr};
use nt_types::{Ptr, wide};

use super::{Func, Href, Info, Lib, Type, View, Which, as_com, bstr, custom, desc, give, library, same, there, wanted};
use crate::active;
use crate::base::{HEAP, Vector, copied, push, text, with_nul};
use crate::bstr::Bstr;
use crate::handle::Handle;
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
    fn attr(&self) -> Result<u64, u32> {
        let view = self.view()?;
        let funcs = u16::try_from(view.count()?).map_err(|_| hr::TYPE_E_SIZETOOBIG)?;
        self.read(|l, t| {
            let kind = self.kind_of(t);
            let word = size_of::<Ptr>() as u16;
            let slots = match kind {
                // Its own table is `IDispatch`'s.
                kind::DISPATCH => 7,
                kind::INTERFACE => t.slots,
                _ => 0,
            };
            let bases = match kind {
                kind::DISPATCH => 1 + usize::from(!t.dual() && t.bases.len() > 1),
                kind::INTERFACE if t.dual() => 1,
                _ => t.bases.len(),
            };
            let head = TypeAttr {
                guid: desc::guid(&t.guid),
                lcid: l.lcid,
                constructor: NIL,
                destructor: NIL,
                instance_size: match kind {
                    // A pointer of this process.
                    kind::INTERFACE | kind::DISPATCH | kind::COCLASS => word.into(),
                    _ => t.size,
                },
                kind: kind.into(),
                funcs,
                vars: t.vars.len() as u16,
                impl_types: bases as u16,
                vtable_size: slots.saturating_mul(word),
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

    fn func(&self, n: u32) -> Result<u64, u32> {
        let view = self.view()?;
        let (at, i) = view.at(n)?;
        view.chain[at].read(|l, t| desc::func(l, &t.funcs[i], at, view.flat))
    }

    fn var(&self, n: u32) -> Result<u64, u32> {
        self.read(|l, t| desc::var(l, t.vars.get(n as usize).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?))
    }

    /// The names of a member; of a property, its get function's.
    fn names(&self, id: i32) -> Result<Vector<Bstr>, u32> {
        let view = self.view()?;
        let dispatch = self.kind()? == kind::DISPATCH;
        let mut found = view.find(|t| func_of(t, id, INVOKE_PROPERTYGET).map(|i| (true, i)))?;
        if found.is_none() {
            found = view.find(|t| {
                let v = || t.vars.iter().position(|v| v.id == id).map(|i| (false, i));
                func_of(t, id, 0).map(|i| (true, i)).or_else(v)
            })?;
        }
        let (at, (func, i)) = found.ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
        view.chain[at].read(|_, t| {
            let mut v = Vector::new_in(HEAP);
            if func {
                names(&t.funcs[i], dispatch).try_for_each(|n| push(&mut v, Bstr::new(n)?))?;
            } else if let Some(n) = &t.vars[i].name {
                push(&mut v, Bstr::new(n)?)?;
            }
            Ok(v)
        })
    }

    /// `GetIDsOfNames`: the member's number and its parameters' places.
    pub fn ids(&self, names: &[Vector<u16>], ids: GuestPtr<i32>) -> Answer {
        let dispatch = self.kind()? == kind::DISPATCH;
        let seen = |flags: u16| !dispatch || flags & (param::LCID | param::RETVAL) == 0;
        names.iter().enumerate().for_each(|(i, _)| ids.add(i).write(NIL));
        let (name, params) = names.split_first().ok_or(hr::E_INVALIDARG)?;
        for i in &self.view()?.chain {
            let found = i.read(|l, t| {
                let called = |n: Option<&[u16]>| n.is_some_and(|n| same(l.lcid, n, name));
                let mut id = None;
                for f in t.funcs.iter().filter(|f| called(f.name.as_deref())) {
                    if *id.get_or_insert(f.id) != f.id {
                        continue;
                    }
                    for (n, want) in params.iter().enumerate() {
                        let mut all = f.params.iter().filter(|p| seen(p.flags));
                        if let Some(at) = all.position(|p| p.name.as_deref().is_some_and(|p| same(l.lcid, p, want))) {
                            ids.add(1 + n).write(at as i32);
                        }
                    }
                }
                let var = || t.vars.iter().find(|v| called(v.name.as_deref())).map(|v| v.id);
                Ok(id.or_else(var))
            })?;
            if let Some(id) = found {
                ids.write(id);
                let all = (0..params.len()).all(|n| ids.add(1 + n).read() != NIL);
                return if all { OK } else { Err(hr::DISP_E_UNKNOWNNAME) };
            }
        }
        Err(hr::DISP_E_UNKNOWNNAME)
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
                0 if kind == kind::DISPATCH => match t.bases.first().map(|b| b.target) {
                    Some(Target::Import(n))
                        if l.imports.get(n).is_some_and(|i| i.pick == Pick::Guid(standard::DISPATCH)) =>
                    {
                        href(0, false)?
                    }
                    Some(Target::Own(n)) if l.types.get(n).is_some_and(|t| t.guid == standard::DISPATCH) => {
                        href(0, false)?
                    }
                    _ => special(Which::Dispatch),
                },
                0 if t.dual() && t.bases.is_empty() => special(Which::Dispatch),
                i if t.dual() && i > 0 => return Err(hr::TYPE_E_ELEMENTNOTFOUND),
                // A class has the side that `Invoke` has, an interface the other.
                i => href(i as usize, kind != kind::COCLASS)?,
            }
            .word())
        })
    }

    /// The value in one of the lists of custom data; `of` finds the list.
    fn custom_data(&self, guid: u64, out: u64, of: impl Fn(&Type) -> Option<&Vector<Custom<ProcessHeap>>>) -> Answer {
        let guid = custom::asked(guid, out)?;
        self.read(|_, t| custom::one(of(t).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?, &guid))?.give_to(out);
        OK
    }

    fn all_custom_data(&self, out: u64, of: impl Fn(&Type) -> Option<&Vector<Custom<ProcessHeap>>>) -> Answer {
        let out = there(out)?;
        custom::give(self.read(|_, t| custom::all(of(t).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?))?, out)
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
        let target =
            self.read(|_, t| Ok(t.bases.iter().find(|b| b.flags & (DEFAULT | SOURCE) == DEFAULT).map(|b| b.target)))?;
        target.map(|t| self.follow(t, false)).transpose()
    }

    /// `ITypeComp::Bind` ([MS-OAUT] 3.5.4.1).
    pub fn bind(&self, name: &[u16], flags: u16) -> Result<Bound, u32> {
        let Some(i) = self.default_interface()? else { return Ok(Bound::None) };
        let kind = i.kind()?;
        if kind == kind::COCLASS || kind == kind::ALIAS {
            return Ok(Bound::None);
        }
        let mut view = i.view()?;
        // One that is declared as such also has `IDispatch`'s methods.
        let declared = view.chain.len() == 1 && kind == kind::DISPATCH;
        if declared {
            let d = super::dispatch()?.view()?;
            view.chain.try_reserve(d.chain.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
            view.chain.extend(d.chain);
        }
        let mut wrong = false;
        for (at, c) in view.chain.iter().enumerate() {
            let here = c.read(|l, t| {
                let called = |n: &Option<Vector<u16>>| n.as_deref().is_some_and(|n| same(l.lcid, n, name));
                let mut all = t.funcs.iter().enumerate().filter(|(_, f)| called(&f.name));
                let mut kinds = all.clone().filter(|(_, f)| flags == 0 || u16::from(f.invoke) & flags != 0);
                if let Some((n, _)) = kinds.next() {
                    return if flags != 0 && kinds.next().is_some() {
                        Err(hr::TYPE_E_AMBIGUOUSNAME)
                    } else {
                        Ok(Some((true, n)))
                    };
                }
                wrong |= all.next().is_some();
                let get = flags == 0 || flags & u16::from(INVOKE_PROPERTYGET | INVOKE_PUT) != 0;
                let var = t.vars.iter().position(|v| called(&v.name));
                wrong |= var.is_some() && !get;
                Ok(var.filter(|_| get).map(|n| (false, n)))
            })?;
            let Some((func, n)) = here else { continue };
            return if !func {
                Ok(Bound::Var(c.read(|l, t| desc::var(l, &t.vars[n]))?, c.clone()))
            } else if view.flat {
                Ok(Bound::Func(c.read(|l, t| desc::func(l, &t.funcs[n], at, true))?, i.clone()))
            } else {
                let dispatch = kind == kind::DISPATCH && at == 0;
                Ok(Bound::Func(c.read(|l, t| desc::func(l, &t.funcs[n], 0, dispatch))?, c.clone()))
            };
        }
        if wrong { Err(hr::TYPE_E_TYPEMISMATCH) } else { Ok(Bound::None) }
    }
}

enum Place {
    Ordinal(u16),
    Name(Vector<u16>),
}

/// What a name is bound to: the description, which the caller owns, and the
/// type it is relative to.
pub enum Bound {
    None,
    Func(u64, Shared<Info>),
    Var(u64, Shared<Info>),
}

impl Bound {
    /// Give it to the program: the type, what it is, and the pointer.
    pub fn give(self, info: u64, kind: u64, what: u64) {
        let (k, p, t) = match self {
            Bound::None => (DESCKIND_NONE, 0, None),
            Bound::Func(p, t) => (DESCKIND_FUNCDESC, p, Some(t)),
            Bound::Var(p, t) => (DESCKIND_VARDESC, p, Some(t)),
        };
        write_u32(kind, k);
        write_ptr(what, p);
        write_ptr(info, t.map_or(0, |t| as_com(t).into_raw()));
    }
}

interface! {
    /// `ITypeInfo2`.
    pub InfoVt: ITypeInfo2Vtbl for Info[0] {
        fn get_type_attr(s, out: P) {
            let out = wanted(out)?;
            write_ptr(out, s.attr()?);
            OK
        }
        fn get_type_comp(s, out: P) {
            s.interface(1).give(wanted(out)?);
            OK
        }
        fn get_func_desc(s, i: u32, out: P) {
            let out = wanted(out)?;
            write_ptr(out, s.func(i)?);
            OK
        }
        fn get_var_desc(s, i: u32, out: P) {
            let out = wanted(out)?;
            write_ptr(out, s.var(i)?);
            OK
        }
        fn get_names(s, id: i32, names: P, max: u32, count: P) {
            let (names, count) = (there(names)?, there(count)?);
            write_u32(count, 0);
            let mut n = 0;
            for (i, name) in s.names(id)?.into_iter().take(max as usize).enumerate() {
                write_ptr(GuestPtr::<Ptr>::new(names).add(i).addr(), name.into_addr());
                n += 1;
            }
            write_u32(count, n);
            OK
        }
        fn get_ref_type_of_impl_type(s, i: u32, out: P) {
            let out = there(out)?;
            write_u32(out, s.impl_type(i)?);
            OK
        }
        fn get_impl_type_flags(s, i: u32, out: P) {
            let out = there(out)?;
            let flags = s.read(|_, t| match t.bases.get(i as usize) {
                Some(b) => Ok(b.flags),
                None if i == 0 && t.kind == kind::DISPATCH => Ok(0),
                None => Err(hr::TYPE_E_ELEMENTNOTFOUND),
            })?;
            write_u32(out, flags);
            OK
        }
        fn get_ids_of_names(s, names: P, n: u32, ids: P) {
            if names == 0 || ids == 0 || n == 0 {
                return Err(hr::E_INVALIDARG);
            }
            s.ids(&program_names(names, n)?, GuestPtr::new(ids))
        }
        fn invoke(s, this: P, id: i32, flags: u16, params: P, result: P, exception: P, wrong: P) {
            super::invoke::invoke(s, this, id, flags, params, result, exception, wrong)
        }
        fn get_documentation(s, id: i32, name: P, doc: P, context: P, file: P) {
            let (said, lib) = s.said(id)?;
            library::tell(said, &lib, name, doc, context, file)
        }
        fn get_dll_entry(s, id: i32, kinds: u32, dll: P, name: P, ordinal: P) {
            give(dll, None);
            give(name, None);
            if ordinal != 0 {
                write_u16(ordinal, 0);
            }
            let (d, place) = s.entry(id, kinds)?;
            let d = Bstr::new(&d)?;
            match place {
                Place::Ordinal(n) if ordinal != 0 => write_u16(ordinal, n),
                Place::Ordinal(_) => {}
                Place::Name(n) => give(name, Some(Bstr::new(&n)?)),
            }
            give(dll, Some(d));
            OK
        }
        fn get_ref_type_info(s, href: u32, out: P) {
            let out = wanted(out)?;
            as_com(s.resolve(href)?).give(out);
            OK
        }
        fn address_of_member(s, id: i32, kinds: u32, out: P) {
            let out = wanted(out)?;
            let (dll, place) = s.entry(id, kinds)?;
            let dll = with_nul(&dll)?;
            // The DLL stays, as the address must while the type is there.
            let module = k::LoadLibraryExW(start_of(&dll), Handle::NULL, 0);
            if module.is_null() {
                return Err(hr::TYPE_E_CANTLOADLIBRARY);
            }
            let f = match place {
                Place::Ordinal(n) => k::GetProcAddress(module, GuestPtr::new(n.into())),
                Place::Name(n) => {
                    let mut name = Vector::new_in(HEAP);
                    n.iter().try_for_each(|&c| push(&mut name, u8::try_from(c).unwrap_or(b'?')))?;
                    push(&mut name, 0)?;
                    k::GetProcAddress(module, start_of(&name))
                }
            };
            if f == 0 {
                k::FreeLibrary(module);
                return Err(hr::TYPE_E_DLLFUNCTIONNOTFOUND);
            }
            write_ptr(out, f);
            OK
        }
        fn create_instance(s, outer: P, iid: P, out: P) {
            const CLSCTX_SERVER: u32 = 0x15;
            let (out, iid) = (wanted(out)?, there(iid)?);
            let (kind, mut clsid, flags) = s.read(|_, t| Ok((t.kind, t.guid, t.flags)))?;
            if kind != kind::COCLASS {
                return Err(hr::TYPE_E_BADMODULEKIND);
            }
            // The application that runs, before a new one.
            if flags & TYPEFLAG_FAPPOBJECT != 0
                && outer == 0
                && let Ok(p) = active::running(&clsid)
            {
                p.ptr().query_as(&guest_common::object::read_guid(iid))?.give(GuestPtr::new(out));
                return OK;
            }
            let (clsid, outer) = (GuestPtr::of(&mut clsid), GuestPtr::new(outer));
            let (iid, out) = (GuestPtr::new(iid), GuestPtr::new(out));
            guest_common::object::check(k::CoCreateInstance(clsid, outer, CLSCTX_SERVER, iid, out))
        }
        fn get_mops(s, id: i32, out: P) {
            wanted(out)?;
            OK
        }
        fn get_containing_type_lib(s, lib: P, index: P) {
            if lib == 0 && index == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let i = s.lib.read(|l| l.index(s.key)).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
            if index != 0 {
                write_u32(index, i as u32);
            }
            if lib != 0 {
                s.lib.interface(0).give(lib);
            }
            OK
        }
        fn release_type_attr(s, p: P) {
            desc::free(p);
            OK
        }
        fn release_func_desc(s, p: P) {
            desc::free_func(p);
            OK
        }
        fn release_var_desc(s, p: P) {
            desc::free_var(p);
            OK
        }
        fn get_type_kind(s, out: P) {
            write_u32(there(out)?, s.kind()?.into());
            OK
        }
        fn get_type_flags(s, out: P) {
            let out = there(out)?;
            write_u32(out, s.read(|_, t| Ok(s.flags_of(t)))?.into());
            OK
        }
        fn get_func_index_of_mem_id(s, id: i32, kinds: u32, out: P) {
            let out = there(out)?;
            let view = s.view()?;
            let (at, i) = view.find(|t| func_of(t, id, kinds as u8))?.ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
            if !view.flat && at != 0 {
                return Err(hr::TYPE_E_ELEMENTNOTFOUND);
            }
            write_u32(out, before(&view, at)? + i as u32);
            OK
        }
        fn get_var_index_of_mem_id(s, id: i32, out: P) {
            let out = there(out)?;
            let i = s.read(|_, t| t.vars.iter().position(|v| v.id == id).ok_or(hr::TYPE_E_ELEMENTNOTFOUND))?;
            write_u32(out, i as u32);
            OK
        }
        fn get_cust_data(s, guid: P, out: P) { s.custom_data(guid, out, |t| Some(&t.custom)) }
        fn get_func_cust_data(s, i: u32, guid: P, out: P) {
            let (f, i) = shown(s, i)?;
            f.custom_data(guid, out, |t| t.funcs.get(i).map(|f| &f.custom))
        }
        fn get_param_cust_data(s, i: u32, p: u32, guid: P, out: P) {
            let (f, i, p) = shown_param(s, i, p)?;
            f.custom_data(guid, out, |t| t.funcs.get(i).and_then(|f| f.params.get(p)).map(|p| &p.custom))
        }
        fn get_var_cust_data(s, i: u32, guid: P, out: P) {
            s.custom_data(guid, out, |t| var_at(t, i).map(|v| &v.custom))
        }
        fn get_impl_type_cust_data(s, i: u32, guid: P, out: P) {
            s.custom_data(guid, out, |t| base_data(t, i))
        }
        fn get_documentation2(s, id: i32, lcid: u32, text: P, number: P, dll: P) {
            let (said, lib) = s.said(id)?;
            library::tell_string(said, &lib, text, number, dll)
        }
        fn get_all_cust_data(s, out: P) { s.all_custom_data(out, |t| Some(&t.custom)) }
        fn get_all_func_cust_data(s, i: u32, out: P) {
            let (f, i) = shown(s, i)?;
            f.all_custom_data(out, |t| t.funcs.get(i).map(|f| &f.custom))
        }
        fn get_all_param_cust_data(s, i: u32, p: u32, out: P) {
            let (f, i, p) = shown_param(s, i, p)?;
            f.all_custom_data(out, |t| t.funcs.get(i).and_then(|f| f.params.get(p)).map(|p| &p.custom))
        }
        fn get_all_var_cust_data(s, i: u32, out: P) { s.all_custom_data(out, |t| var_at(t, i).map(|v| &v.custom)) }
        fn get_all_impl_type_cust_data(s, i: u32, out: P) { s.all_custom_data(out, |t| base_data(t, i)) }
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

/// Whose function `i` of `s` is, and which there.
fn shown(s: &Object<Info>, i: u32) -> Result<(Shared<Info>, usize), u32> {
    let view = s.view()?;
    let (at, i) = view.at(i)?;
    Ok((view.chain[at].clone(), i))
}

/// The same of a parameter: a method of an `IDispatch` does not show all.
fn shown_param(s: &Object<Info>, i: u32, p: u32) -> Result<(Shared<Info>, usize, usize), u32> {
    let flat = s.view()?.flat;
    let (f, i) = shown(s, i)?;
    let p = f.read(|_, t| {
        let seen = |flags: u16| !flat || flags & param::RETVAL == 0;
        let mut all = t.funcs[i].params.iter().enumerate().filter(|(_, p)| seen(p.flags));
        all.nth(p as usize).map(|(n, _)| n).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)
    })?;
    Ok((f, i, p))
}

/// The names in the program's array.
pub fn program_names(names: u64, n: u32) -> Result<Vector<Vector<u16>>, u32> {
    let mut v = Vector::new_in(HEAP);
    for p in GuestSlice::<Ptr>::new(GuestPtr::new(names), n as usize).iter() {
        push(&mut v, text(there(wide(p))?)?)?;
    }
    Ok(v)
}

interface! {
    /// `ITypeComp` of a type.
    pub CompVt: ITypeCompVtbl for Info[1] {
        fn bind(s, name: P, hash: u32, flags: u16, info: P, kind: P, what: P) {
            let (name, info, kind, what) = (there(name)?, wanted(info)?, there(kind)?, wanted(what)?);
            write_u32(kind, DESCKIND_NONE);
            s.bind(&text(name)?, flags)?.give(info, kind, what);
            OK
        }
        fn bind_type(s, name: P, hash: u32, info: P, comp: P) {
            library::bind_type(&s.lib, name, info, comp)
        }
    }
}
