//! `ITypeLib2` and the `ITypeComp` of a library.

use automation::typelib::kind;
use com::hr;
use guest_common::interface;
use guest_common::object::{Answer, OK, Object, Shared, read_guid};
use guest_common::ptr::{GuestPtr, GuestSlice, write_ptr, write_u32};
use nt_types::Ptr;
use nt_types::abi::{ElemDesc, ITypeCompVtbl, ITypeLib2Vtbl, TlibAttr, TypeDesc, VarDesc};

use super::info::{Bound, DESCKIND_IMPLICITAPPOBJ, DESCKIND_NONE, DESCKIND_TYPECOMP, NIL, Said, TYPEFLAG_FAPPOBJECT};
use super::{Info, Lib, Type, as_com, bstr, custom, desc, give, info, load, same, there, wanted};
use crate::base::{HEAP, Vector, append, copied, push, text};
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
    let path = lib.path()?;
    let mut full = copied(load::folder(&path)?)?;
    if !full.is_empty() {
        push(&mut full, u16::from(b'\\'))?;
    }
    append(&mut full, &name)?;
    Bstr::new(&full).map(Some)
}

/// `GetDocumentation`'s answer; the help file is the library's.
pub fn tell(said: Said, lib: &Lib, name: u64, doc: u64, context: u64, file: u64) -> Answer {
    let help = if file == 0 { None } else { help_file(lib)? };
    give(name, said.name);
    give(doc, said.text);
    if context != 0 {
        write_u32(context, said.context);
    }
    give(file, help);
    OK
}

/// `GetDocumentation2`'s: the text that the library has itself. The function
/// of a help string DLL that would give another one is not called: its
/// parameters have no public description.
pub fn tell_string(said: Said, lib: &Lib, doc: u64, number: u64, dll: u64) -> Answer {
    let name = if dll == 0 { None } else { lib.read(|l| bstr(l.help_dll.as_deref()))? };
    give(doc, said.text);
    if number != 0 {
        write_u32(number, said.string);
    }
    give(dll, name);
    OK
}

/// `ITypeComp::BindType`: the type of the library with a name.
pub fn bind_type(lib: &Shared<Lib>, name: u64, out: u64, comp: u64) -> Answer {
    let (name, out) = (text(there(name)?)?, wanted(out)?);
    if comp != 0 {
        write_ptr(comp, 0);
    }
    if let Some(i) = lib.read(|l| l.types.iter().position(|t| same(l.lcid, &t.name, &name))) {
        as_com(info(lib, i)?).give(out);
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
    /// The name in the program's buffer as the library writes it.
    fn spell(&self, buffer: u64, name: &[u16]) -> Result<bool, u32> {
        let found = self.read(|l| {
            for t in &l.types {
                let params = t.funcs.iter().flat_map(|f| f.params.iter().map(|p| p.name.as_deref()));
                let own = t.funcs.iter().map(|f| f.name.as_deref()).chain(t.vars.iter().map(|v| v.name.as_deref()));
                let mut all = core::iter::once(Some(&t.name[..])).chain(own).chain(params).flatten();
                if let Some(n) = all.find(|n| same(l.lcid, n, name)) {
                    return crate::base::copied(n).map(Some);
                }
            }
            Ok(None)
        })?;
        let Some(found) = found else { return Ok(false) };
        // No longer than what is there.
        if found.len() == name.len() {
            GuestSlice::<u16>::new(GuestPtr::new(buffer), name.len()).copy_from(&found);
        }
        Ok(true)
    }
}

fn said(s: &Object<Lib>, i: u32) -> Result<Said, u32> {
    s.read(|l| {
        if i == u32::MAX {
            return Said::of(l.name.as_deref(), &l.doc);
        }
        let t = l.types.get(i as usize).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
        Said::of(Some(&t.name), &t.doc)
    })
}

interface! {
    /// `ITypeLib2`.
    pub LibVt: ITypeLib2Vtbl for Lib[0] {
        fn get_type_info_count(s) {
            // A number, not an HRESULT.
            Ok(s.read(|l| l.types.len() as u32))
        }
        fn get_type_info(s, i: u32, out: P) {
            let out = wanted(out)?;
            as_com(info(&s.shared(), i as usize)?).give(out);
            OK
        }
        fn get_type_info_type(s, i: u32, out: P) {
            let out = there(out)?;
            let kind = s.read(|l| l.types.get(i as usize).map(|t| t.kind)).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
            write_u32(out, kind.into());
            OK
        }
        fn get_type_info_of_guid(s, guid: P, out: P) {
            let (guid, out) = (read_guid(there(guid)?), wanted(out)?);
            let i = s.read(|l| l.types.iter().position(|t| t.guid == guid)).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
            as_com(info(&s.shared(), i)?).give(out);
            OK
        }
        fn get_lib_attr(s, out: P) {
            let out = wanted(out)?;
            let a = s.read(|l| TlibAttr {
                guid: desc::guid(&l.guid),
                lcid: l.lcid,
                syskind: l.system.into(),
                major: l.version[0],
                minor: l.version[1],
                flags: l.flags,
                ..Default::default()
            });
            write_ptr(out, desc::block(a)?);
            OK
        }
        fn get_type_comp(s, out: P) {
            s.interface(1).give(wanted(out)?);
            OK
        }
        fn get_documentation(s, i: u32, name: P, doc: P, context: P, file: P) {
            tell(said(s, i)?, s, name, doc, context, file)
        }
        fn is_name(s, name: P, hash: u32, out: P) {
            let (name, out) = (there(name)?, there(out)?);
            write_u32(out, s.spell(name, &text(name)?)?.into());
            OK
        }
        fn find_name(s, name: P, hash: u32, infos: P, ids: P, count: P) {
            if name == 0 || infos == 0 || ids == 0 || count == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let count = GuestPtr::<u16>::new(count);
            let most = usize::from(count.read());
            count.write(0);
            let buffer = name;
            let name = text(name)?;
            let found = s.read(|l| {
                let mut v = Vector::new_in(HEAP);
                for (i, t) in l.types.iter().enumerate() {
                    if same(l.lcid, &t.name, &name) {
                        push(&mut v, (i, NIL))?;
                    }
                    members(t, l.lcid, &name, |id| push(&mut v, (i, id)))?;
                    if v.len() >= most {
                        break;
                    }
                }
                Ok::<_, u32>(v)
            })?;
            let mut all = Vector::new_in(HEAP);
            for &(i, id) in found.iter().take(most) {
                push(&mut all, (info(&s.shared(), i)?, id))?;
            }
            if !all.is_empty() {
                s.spell(buffer, &name)?;
            }
            count.write(all.len() as u16);
            for (n, (t, id)) in all.into_iter().enumerate() {
                as_com(t).give(GuestPtr::<Ptr>::new(infos).add(n).addr());
                GuestPtr::<i32>::new(ids).add(n).write(id);
            }
            OK
        }
        fn release_t_lib_attr(s, p: P) {
            desc::free(p);
            OK
        }
        fn get_cust_data(s, guid: P, out: P) {
            let guid = custom::asked(guid, out)?;
            s.read(|l| custom::one(&l.custom, &guid))?.give_to(out);
            OK
        }
        fn get_lib_statistics(s, names: P, letters: P) {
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
            write_u32(names, n as u32);
            if letters != 0 {
                write_u32(letters, len as u32);
            }
            OK
        }
        fn get_documentation2(s, i: u32, lcid: u32, text: P, number: P, dll: P) {
            tell_string(said(s, i)?, s, text, number, dll)
        }
        fn get_all_cust_data(s, out: P) {
            let out = there(out)?;
            custom::give(s.read(|l| custom::all(&l.custom))?, out)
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

fn bind(lib: &Shared<Lib>, name: &[u16], flags: u16) -> Result<Found, u32> {
    let mut last = Found::Bound(Bound::None);
    let count = lib.read(|l| l.types.len());
    for i in 0..count {
        let what = lib.read(|l| {
            l.types.get(i).map(|t| (t.kind, t.flags & TYPEFLAG_FAPPOBJECT != 0, same(l.lcid, &t.name, name)))
        });
        let Some((k, application, named)) = what else { break };
        match k {
            kind::ENUM | kind::MODULE => {
                let t = info(lib, i)?;
                if named {
                    return Ok(Found::Type(t));
                }
                match t.bind(name, flags)? {
                    Bound::None => {}
                    b => return Ok(Found::Bound(b)),
                }
            }
            kind::COCLASS if application => {
                let t = info(lib, i)?;
                let has = match t.default_interface()? {
                    _ if named => true,
                    None => false,
                    Some(d) => match d.bind(name, flags)? {
                        Bound::None => false,
                        // It is only looked for.
                        Bound::Func(p, _) => {
                            desc::free_func(p);
                            true
                        }
                        Bound::Var(p, _) => {
                            desc::free_var(p);
                            true
                        }
                    },
                };
                if has {
                    last = Found::Object(t);
                }
            }
            _ => {}
        }
    }
    Ok(last)
}

interface! {
    /// `ITypeComp` of a library.
    pub CompVt: ITypeCompVtbl for Lib[1] {
        fn bind(s, name: P, hash: u32, flags: u16, out: P, kind: P, what: P) {
            let (name, out, kind, what) = (there(name)?, wanted(out)?, there(kind)?, wanted(what)?);
            write_u32(kind, DESCKIND_NONE);
            match bind(&s.shared(), &text(name)?, flags)? {
                Found::Bound(b) => b.give(out, kind, what),
                Found::Type(t) => {
                    write_u32(kind, DESCKIND_TYPECOMP);
                    t.into_interface(1).give(what);
                }
                Found::Object(t) => {
                    // A variable of the class's type, which the program has
                    // without a declaration.
                    let d = VarDesc { memid: DEFAULT_INSTANCE, kind: VAR_STATIC, elem: ElemDesc {
                        tdesc: TypeDesc { value: t.itself() as Ptr, vt: automation::typelib::ty::USERDEFINED, ..Default::default() },
                        ..Default::default()
                    }, ..Default::default() };
                    write_ptr(what, desc::block(d)?);
                    write_u32(kind, DESCKIND_IMPLICITAPPOBJ);
                    as_com(t).give(out);
                }
            }
            OK
        }
        fn bind_type(s, name: P, hash: u32, out: P, comp: P) { bind_type(&s.shared(), name, out, comp) }
    }
}
