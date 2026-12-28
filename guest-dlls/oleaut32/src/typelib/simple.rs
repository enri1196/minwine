//! `CreateDispTypeInfo`, a type from a table in the program, and
//! `CreateStdDispatch`, an `IDispatch` that an object aggregates (D1321).

use automation::typelib::{Doc, Func, Layer, Leaf, Param, Shape, Type, WIN64, kind, ty};
use com::hr;
use com::variant::vt;
use guest_common::com::{Com, Guid, IDispatch, ITypeInfo, IUnknown};
use guest_common::object::{OK, check, code, create};
use guest_common::ptr::{GuestPtr, GuestSlice};
use guest_common::{class, implement};
use nt_types::abi::{DispParams, ExcepInfo, InterfaceData, MethodData, ParamData, Variant};
use nt_types::{Ptr, wide};

use super::invoke::{DispGetIDsOfNames, DispInvoke};
use super::{Lib, Library, Sizes, as_com, info, real, text, there, wanted};
use crate::base::{HEAP, Vector, push, text_len};
use crate::imports::{self as k, ProcessHeap};

/// A `VARTYPE` of the table as a type.
fn shape(t: u16) -> Result<Shape<ProcessHeap>, u32> {
    let mut layers = Vector::new_in(HEAP);
    if t & vt::BYREF != 0 {
        push(&mut layers, Layer::Ptr)?;
    }
    if t & vt::ARRAY != 0 {
        push(&mut layers, Layer::SafeArray)?;
    }
    let t = t & !(vt::BYREF | vt::ARRAY);
    if !matches!(t, vt::INT | vt::UINT | ty::HRESULT) && real::size_of_value(t).is_none() {
        return Err(hr::E_INVALIDARG);
    }
    Ok(Shape { layers, leaf: Leaf::Simple(t) })
}

fn parameters(m: &MethodData) -> GuestSlice<ParamData> {
    GuestSlice::new(GuestPtr::new(wide(m.params)), m.arg_count as usize)
}

/// Find a bad address of a name before there is something that a crash would lose.
fn look_at_names(m: &MethodData) -> Result<(), u32> {
    text_len(there(GuestPtr::new(wide(m.name)))?);
    if !parameters(m).is_null() {
        parameters(m).iter().filter(|p| p.name != 0).for_each(|p| _ = text_len(GuestPtr::new(wide(p.name))));
    }
    Ok(())
}

fn method(m: &MethodData) -> Result<Func<ProcessHeap>, u32> {
    const DISPATCH_FLAGS: u16 = 0xF;
    let name = text(GuestPtr::new(wide(m.name)))?;
    if m.flags & DISPATCH_FLAGS == 0 || m.arg_count != 0 && parameters(m).is_null() {
        return Err(hr::E_INVALIDARG);
    }
    let mut params = Vector::new_in(HEAP);
    for p in parameters(m).iter() {
        let name = if p.name == 0 { None } else { Some(text(GuestPtr::new(wide(p.name)))?) };
        push(&mut params, Param { name, shape: shape(p.vt)?, flags: 0, default: None, custom: Vector::new_in(HEAP) })?;
    }
    let result = if m.return_type == vt::EMPTY { Shape::simple(&HEAP, ty::VOID) } else { shape(m.return_type)? };
    Ok(Func {
        name: Some(name),
        id: m.dispid,
        kind: 0,
        invoke: (m.flags & DISPATCH_FLAGS) as u8,
        conv: m.call_conv as u8,
        flags: 0,
        slot: u16::try_from(m.index).map_err(|_| hr::E_INVALIDARG)?,
        placed: true,
        optional: 0,
        result,
        params,
        doc: Doc::NONE,
        entry: None,
        custom: Vector::new_in(HEAP),
    })
}

/// `HRESULT CreateDispTypeInfo(INTERFACEDATA *pidata, LCID lcid, ITypeInfo
/// **pptinfo)`
pub extern "system" fn CreateDispTypeInfo(
    data: GuestPtr<InterfaceData>,
    lcid: u32,
    out: GuestPtr<GuestPtr<ITypeInfo>>,
) -> u32 {
    const LCID_SUPPORTED: u32 = 2;
    const DEFAULTS: [u32; 3] = [0, 0x400, 0x800];
    code((|| {
        wanted(out)?;
        let d = there(data)?.read();
        let methods = GuestSlice::<MethodData>::new(GuestPtr::new(wide(d.methods)), d.count as usize);
        if !methods.is_empty() && methods.is_null()
            || !DEFAULTS.contains(&lcid) && k::IsValidLocale(lcid, LCID_SUPPORTED) == 0
        {
            return Err(hr::E_INVALIDARG);
        }
        methods.iter().try_for_each(|m| look_at_names(&m))?;
        let system = if size_of::<Ptr>() == 8 { WIN64 } else { 1 };
        let mut lib = Library::new(&HEAP, system);
        lib.lcid = lcid;
        let mut t = Type::new(&HEAP, Vector::new_in(HEAP), kind::INTERFACE);
        for m in methods.iter() {
            let f = method(&m)?;
            t.slots = t.slots.max(f.slot.saturating_add(1));
            push(&mut t.funcs, f)?;
        }
        push(&mut lib.types, t)?;
        as_com(info(&Lib::fixed(lib, Vector::new_in(HEAP), Sizes::HERE)?, 0)?).give(out);
        OK
    })())
}

/// The `IDispatch` of an object, over a description of it.
struct Std {
    outer: GuestPtr<IUnknown>,
    /// The object that the description is of. The outer object keeps it.
    object: GuestPtr<IUnknown>,
    info: Com<ITypeInfo>,
}

class! { Std in ProcessHeap { IUnknown, IDispatch }
    fn outer(&self) -> u64 {
        self.outer.addr()
    }
    /// `Invoke` takes no reference on Windows (native run D1, 52144094260).
    const HOLDS_OUTER: bool = false;
}

fn no_interface(iid: GuestPtr<Guid>) -> Result<(), u32> {
    if !iid.is_null() && iid.read() != [0; 16] { Err(hr::DISP_E_UNKNOWNINTERFACE) } else { Ok(()) }
}

implement! {
    /// Its `IDispatch`.
    IDispatch for Std {
        fn get_type_info_count(s: Uncounted, out: GuestPtr<u32>) {
            there(out)?.write(1);
            OK
        }
        fn get_type_info(s: Uncounted, index: u32, lcid: u32, out: GuestPtr<GuestPtr<ITypeInfo>>) {
            wanted(out)?;
            if index != 0 {
                return Err(hr::DISP_E_BADINDEX);
            }
            // The description may be the program's.
            let s = s.shared();
            s.info.clone().give(out);
            OK
        }
        fn get_ids_of_names(
            s, iid: GuestPtr<Guid>, names: GuestPtr<GuestPtr<u16>>, n: u32, lcid: u32, ids: GuestPtr<i32>,
        ) {
            no_interface(iid)?;
            check(DispGetIDsOfNames(s.info.ptr(), names, n, ids))
        }
        fn invoke(
            s, id: i32, iid: GuestPtr<Guid>, lcid: u32, flags: u16, params: GuestPtr<DispParams>,
            result: GuestPtr<Variant>, exception: GuestPtr<ExcepInfo>, wrong: GuestPtr<u32>,
        ) {
            no_interface(iid)?;
            check(DispInvoke(s.object, s.info.ptr(), id, flags, params, result, exception, wrong))
        }
    }
}

/// `HRESULT CreateStdDispatch(IUnknown *punkOuter, void *pvThis, ITypeInfo
/// *ptinfo, IUnknown **ppunkStdDisp)`
pub extern "system" fn CreateStdDispatch(
    outer: GuestPtr<IUnknown>,
    object: GuestPtr<IUnknown>,
    info: GuestPtr<ITypeInfo>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    code((|| {
        wanted(out)?;
        let (outer, object) = (there(outer)?, there(object)?);
        let info = Com::of(info).ok_or(hr::E_INVALIDARG)?;
        create(Std { outer, object, info })?.into_com::<IUnknown>().give(out);
        OK
    })())
}
