//! `ITypeLib2` and the `ITypeComp` of a library.
//!
//! No method here or in [`info`](super::info) keeps a reference to its object:
//! they reach none of the program's code. Bad addresses are found before there is a
//! text or a reference that a crash would lose, and never while a library is
//! locked.

use automation::typelib::{kind, ty};
use com::hr;
use guest_common::com::{BStr, Guid, ITypeComp, ITypeInfo, ITypeLib, ITypeLib2, Member};
use guest_common::implement;
use guest_common::object::{Answer, OK, Object, Shared};
use guest_common::ptr::{GuestPtr, GuestSlice};
use nt_types::Ptr;
use nt_types::abi::{self, CustData, ElemDesc, TlibAttr, TypeDesc, VarDesc, Variant};

use super::desc::Described;
use super::info::{Bound, DESCKIND_IMPLICITAPPOBJ, DESCKIND_NONE, DESCKIND_TYPECOMP, NIL, Said, TYPEFLAG_FAPPOBJECT};
use super::{
    Info, Lib, Type, as_com, bstr, custom, find_type, give, info, load, put, ready, same, text, there, wanted,
};
use crate::base::{HEAP, Vector, append, copied, push, touch};
use crate::bstr::Bstr;

/// `VARKIND`.
const VAR_STATIC: u32 = 1;
/// `MEMBERID_DEFAULTINST`.
const DEFAULT_INSTANCE: i32 = -2;

/// The library's help file: in the folder of the library that was read (run
/// 52106714478). A name that has a path of its own, and that of a library that
/// is being made, are given as they are (inferred).
fn help_file(lib: &Lib) -> Result<Option<Bstr>, u32> {
    let Some(name) = lib.read(|l| l.help_file.as_deref().map(copied).transpose())? else { return Ok(None) };
    if lib.is_made() || load::has_path(&name) {
        return Bstr::new(&name).map(Some);
    }
    let mut full = copied(load::folder(lib.path())?)?;
    if !full.is_empty() {
        push(&mut full, u16::from(b'\\'))?;
    }
    append(&mut full, &name)?;
    Bstr::new(&full).map(Some)
}

/// `GetDocumentation`'s answer to what `said` finds; the help file is the
/// library's.
pub fn tell(
    name: GuestPtr<GuestPtr<BStr>>,
    doc: GuestPtr<GuestPtr<BStr>>,
    context: GuestPtr<u32>,
    file: GuestPtr<GuestPtr<BStr>>,
    said: impl FnOnce() -> Result<(Said, Shared<Lib>), u32>,
) -> Answer {
    [name, doc, file].into_iter().for_each(ready);
    ready(context);
    let (said, lib) = said()?;
    let help = if file.is_null() { None } else { help_file(&lib)? };
    give(name, said.name);
    give(doc, said.text);
    put(context, said.context);
    give(file, help);
    OK
}

/// `GetDocumentation2`'s: the text that the library has itself. The function
/// of a help string DLL that would give another one is not called: its
/// parameters have no public description.
pub fn tell_string(
    doc: GuestPtr<GuestPtr<BStr>>,
    number: GuestPtr<u32>,
    dll: GuestPtr<GuestPtr<BStr>>,
    said: impl FnOnce() -> Result<(Said, Shared<Lib>), u32>,
) -> Answer {
    [doc, dll].into_iter().for_each(ready);
    ready(number);
    let (said, lib) = said()?;
    let name = if dll.is_null() { None } else { lib.read(|l| bstr(l.help_dll.as_deref()))? };
    give(doc, said.text);
    put(number, said.string);
    give(dll, name);
    OK
}

/// `ITypeComp::BindType`: the type of the library with a name.
pub fn type_named(
    lib: &Shared<Lib>,
    name: GuestPtr<u16>,
    out: GuestPtr<GuestPtr<ITypeInfo>>,
    comp: GuestPtr<GuestPtr<ITypeComp>>,
) -> Answer {
    there(name)?;
    wanted(out)?;
    put(comp, GuestPtr::null());
    let name = text(name)?;
    if let Some(i) = find_type(lib, |l| l.types.iter().position(|t| same(l.lcid, &t.name, &name)))? {
        as_com(i).give(out);
    }
    OK
}

/// The members of a type with a name: `f` gets each one's number.
fn members(t: &Type, lcid: u32, name: &[u16], mut f: impl FnMut(i32) -> Result<(), u32>) -> Result<(), u32> {
    let funcs = t.funcs.iter().map(|f| (f.name.as_deref(), f.id));
    let vars = t.vars.iter().map(|v| (v.name.as_deref(), v.id));
    let mut last = None;
    for (n, id) in funcs.chain(vars) {
        // The functions of a property are one member.
        if last != Some(id) && n.is_some_and(|n| same(lcid, n, name)) {
            last = Some(id);
            f(id)?;
        }
    }
    Ok(())
}

impl Lib {
    /// The name in the program's buffer, which is `name`, as the library writes it.
    fn spell(&self, buffer: GuestPtr<u16>, name: &[u16]) -> Result<bool, u32> {
        let found = self.read(|l| {
            for t in &l.types {
                let params = t.funcs.iter().flat_map(|f| f.params.iter().map(|p| p.name.as_deref()));
                let own = t.funcs.iter().map(|f| f.name.as_deref()).chain(t.vars.iter().map(|v| v.name.as_deref()));
                let mut all = core::iter::once(Some(&t.name[..])).chain(own).chain(params).flatten();
                if let Some(n) = all.find(|n| same(l.lcid, n, name)) {
                    return copied(n).map(Some);
                }
            }
            Ok(None)
        })?;
        let Some(found) = found else { return Ok(false) };
        // No longer than what is there.
        if found.len() == name.len() && found != name {
            GuestSlice::new(buffer, name.len()).copy_from(&found);
        }
        Ok(true)
    }
}

/// What is said of the `i`th type, or of the library for -1.
fn said(s: &Object<Lib>, i: i32) -> Result<(Said, Shared<Lib>), u32> {
    let said = s.read(|l| {
        if i == -1 {
            return Said::of(l.name.as_deref(), &l.doc);
        }
        let t = usize::try_from(i).ok().and_then(|i| l.types.get(i)).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
        Said::of(Some(&t.name), &t.doc)
    })?;
    Ok((said, s.shared()))
}

implement! {
    /// `ITypeLib2`.
    ITypeLib2 for Lib {
        ITypeLib {
            fn get_type_info_count(s: Uncounted) -> u32 { s.read(|l| l.types.len() as u32) }
            fn get_type_info(s: Uncounted, i: u32, out: GuestPtr<GuestPtr<ITypeInfo>>) {
                wanted(out)?;
                as_com(info(&s.shared(), i as usize)?).give(out);
                OK
            }
            fn get_type_info_type(s: Uncounted, i: u32, out: GuestPtr<u32>) {
                let out = there(out)?;
                let kind = s.read(|l| l.types.get(i as usize).map(|t| t.kind)).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
                out.write(kind.into());
                OK
            }
            fn get_type_info_of_guid(s: Uncounted, guid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<ITypeInfo>>) {
                let guid = there(guid)?.read();
                wanted(out)?;
                let i = find_type(&s.shared(), |l| l.types.iter().position(|t| t.guid == guid))?;
                as_com(i.ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?).give(out);
                OK
            }
            fn get_lib_attr(s: Uncounted, out: GuestPtr<GuestPtr<TlibAttr>>) {
                wanted(out)?;
                let a = s.read(|l| TlibAttr {
                    guid: abi::Guid::from_bytes(l.guid),
                    lcid: l.lcid,
                    syskind: l.system.into(),
                    major: l.version[0],
                    minor: l.version[1],
                    flags: l.flags,
                    ..Default::default()
                });
                Described::of(a)?.give(out);
                OK
            }
            fn get_type_comp(s: Uncounted, out: GuestPtr<GuestPtr<ITypeComp>>) {
                wanted(out)?;
                s.as_com::<ITypeComp>().give(out);
                OK
            }
            fn get_documentation(
                s: Uncounted, i: i32, name: GuestPtr<GuestPtr<BStr>>, doc: GuestPtr<GuestPtr<BStr>>,
                context: GuestPtr<u32>, file: GuestPtr<GuestPtr<BStr>>,
            ) {
                tell(name, doc, context, file, || said(s, i))
            }
            fn is_name(s: Uncounted, name: GuestPtr<u16>, hash: u32, out: GuestPtr<u32>) {
                there(name)?;
                touch(there(out)?);
                out.write(s.spell(name, &text(name)?)?.into());
                OK
            }
            fn find_name(
                s: Uncounted, buffer: GuestPtr<u16>, hash: u32, infos: GuestPtr<GuestPtr<ITypeInfo>>,
                ids: GuestPtr<i32>, count: GuestPtr<u16>,
            ) {
                there(buffer)?;
                there(infos)?;
                there(ids)?;
                let most = usize::from(there(count)?.read());
                count.write(0);
                if most != 0 {
                    touch(infos);
                    touch(ids);
                }
                let name = text(buffer)?;
                let found = s.read(|l| {
                    let mut v = Vector::new_in(HEAP);
                    for (i, t) in l.types.iter().enumerate() {
                        if same(l.lcid, &t.name, &name) {
                            push(&mut v, (l.key(i), NIL))?;
                        }
                        members(t, l.lcid, &name, |id| push(&mut v, (l.key(i), id)))?;
                        if v.len() >= most {
                            break;
                        }
                    }
                    v.truncate(most);
                    Ok::<_, u32>(v)
                })?;
                for n in 0..found.len() {
                    touch(infos.add(n));
                    touch(ids.add(n));
                }
                if !found.is_empty() {
                    s.spell(buffer, &name)?;
                }
                let (lib, mut all) = (s.shared(), Vector::new_in(HEAP));
                for &(key, id) in &found {
                    push(&mut all, (Info::new(&lib, key)?, id))?;
                }
                count.write(all.len() as u16);
                for (n, (t, id)) in all.into_iter().enumerate() {
                    as_com(t).give(infos.add(n));
                    ids.add(n).write(id);
                }
                OK
            }
            fn release_t_lib_attr(s: Uncounted, p: GuestPtr<TlibAttr>) -> () { drop(Described::from_raw(p)) }
        }
        ITypeLib2 {
            fn get_cust_data(s: Uncounted, guid: GuestPtr<Guid>, out: GuestPtr<Variant>) {
                let guid = custom::asked(guid, out)?;
                s.read(|l| custom::one(&l.custom, &guid))?.give(out);
                OK
            }
            fn get_lib_statistics(s: Uncounted, names: GuestPtr<u32>, letters: GuestPtr<u32>) {
                let names = there(names)?;
                let (n, len) = s.read(|l| {
                    let mut all = Vector::new_in(HEAP);
                    l.name.iter().try_for_each(|n| push(&mut all, &n[..]))?;
                    for t in &l.types {
                        push(&mut all, &t.name)?;
                        for f in &t.funcs {
                            let params = f.params.iter().map(|p| p.name.as_deref());
                            params.chain([f.name.as_deref()]).flatten().try_for_each(|n| push(&mut all, n))?;
                        }
                        t.vars.iter().filter_map(|v| v.name.as_deref()).try_for_each(|n| push(&mut all, n))?;
                    }
                    all.sort_unstable();
                    all.dedup();
                    Ok::<_, u32>((all.len(), all.iter().map(|n| n.len()).sum::<usize>()))
                })?;
                names.write(n as u32);
                put(letters, len as u32);
                OK
            }
            fn get_documentation2(
                s: Uncounted, i: i32, lcid: u32, text: GuestPtr<GuestPtr<BStr>>, number: GuestPtr<u32>,
                dll: GuestPtr<GuestPtr<BStr>>,
            ) {
                tell_string(text, number, dll, || said(s, i))
            }
            fn get_all_cust_data(s: Uncounted, out: GuestPtr<CustData>) {
                touch(there(out)?);
                custom::give(s.read(|l| custom::all(&l.custom))?, out)
            }
        }
    }
}

/// What a name means anywhere in a library ([MS-OAUT] 3.5.4.1.1.1): one of
/// its enumerations or modules, their members, and what an application object
/// has.
enum Found {
    Bound(Bound),
    Type(Shared<Info>),
    Object(Shared<Info>),
}

fn meaning(lib: &Shared<Lib>, name: &[u16], flags: u16) -> Result<Found, u32> {
    // The types to look in, whether each is a class, and whether it has the name.
    let types = lib.read(|l| {
        let mut v = Vector::new_in(HEAP);
        for (i, t) in l.types.iter().enumerate() {
            let class = match t.kind {
                kind::ENUM | kind::MODULE => false,
                kind::COCLASS if t.flags & TYPEFLAG_FAPPOBJECT != 0 => true,
                _ => continue,
            };
            push(&mut v, (l.key(i), class, same(l.lcid, &t.name, name)))?;
        }
        Ok::<_, u32>(v)
    })?;
    let mut last = Found::Bound(Bound::None);
    for (key, class, named) in types {
        let t = Info::new(lib, key)?;
        if class {
            // What it has is only looked for.
            let has = match t.default_interface()? {
                _ if named => true,
                None => false,
                Some(d) => !matches!(d.bind(name, flags)?, Bound::None),
            };
            if has {
                last = Found::Object(t);
            }
        } else if named {
            return Ok(Found::Type(t));
        } else {
            match t.bind(name, flags)? {
                Bound::None => {}
                b => return Ok(Found::Bound(b)),
            }
        }
    }
    Ok(last)
}

implement! {
    /// `ITypeComp` of a library.
    ITypeComp for Lib {
        fn bind(
            s: Uncounted, name: GuestPtr<u16>, hash: u32, flags: u16, out: GuestPtr<GuestPtr<ITypeInfo>>,
            kind: GuestPtr<u32>, what: GuestPtr<GuestPtr<Member>>,
        ) {
            there(name)?;
            there(kind)?;
            wanted(out)?;
            wanted(what)?;
            kind.write(DESCKIND_NONE);
            match meaning(&s.shared(), &text(name)?, flags)? {
                Found::Bound(b) => b.give(out, kind, what),
                Found::Type(t) => {
                    kind.write(DESCKIND_TYPECOMP);
                    t.into_com::<ITypeComp>().give(what.cast());
                }
                Found::Object(t) => {
                    // A variable of the class's type, which the program has
                    // without a declaration.
                    let tdesc = TypeDesc { value: t.itself() as Ptr, vt: ty::USERDEFINED, ..Default::default() };
                    let d = VarDesc {
                        memid: DEFAULT_INSTANCE,
                        kind: VAR_STATIC,
                        elem: ElemDesc { tdesc, ..Default::default() },
                        ..Default::default()
                    };
                    Described::of(d)?.give(what.cast());
                    kind.write(DESCKIND_IMPLICITAPPOBJ);
                    as_com(t).give(out);
                }
            }
            OK
        }
        fn bind_type(
            s: Uncounted, name: GuestPtr<u16>, hash: u32, out: GuestPtr<GuestPtr<ITypeInfo>>,
            comp: GuestPtr<GuestPtr<ITypeComp>>,
        ) {
            type_named(&s.shared(), name, out, comp)
        }
    }
}
