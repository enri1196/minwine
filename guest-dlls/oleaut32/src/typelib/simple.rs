//! `CreateDispTypeInfo`, a type from a table in the program, and
//! `CreateStdDispatch`, an `IDispatch` that an object aggregates (D1321).

use automation::typelib::{Doc, Func, Layer, Leaf, Param, Shape, Type, WIN64, kind, ty};
use com::hr;
use com::variant::vt;
use guest_common::interface;
use guest_common::object::{self, Class, Com, OK, code, create, read_guid};
use guest_common::ptr::{GuestPtr, GuestSlice, write_u32};
use nt_types::abi::{IDispatchVtbl, InterfaceData, MethodData, ParamData};
use nt_types::{Ptr, narrow, wide};

use super::invoke::{DispGetIDsOfNames, DispInvoke};
use super::{Lib, Library, as_com, info, real, there, wanted};
use crate::base::{HEAP, Vector, push, text};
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

fn method(m: &MethodData) -> Result<Func<ProcessHeap>, u32> {
    const DISPATCH_FLAGS: u16 = 0xF;
    let name = text(there(wide(m.name))?)?;
    if m.flags & DISPATCH_FLAGS == 0 || m.arg_count != 0 && m.params == 0 {
        return Err(hr::E_INVALIDARG);
    }
    let mut params = Vector::new_in(HEAP);
    for p in GuestSlice::<ParamData>::new(GuestPtr::new(wide(m.params)), m.arg_count as usize).iter() {
        let name = (p.name != 0).then(|| text(wide(p.name))).transpose()?;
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
pub extern "system" fn CreateDispTypeInfo(data: Ptr, lcid: u32, out: Ptr) -> u32 {
    const LCID_SUPPORTED: u32 = 2;
    const DEFAULTS: [u32; 3] = [0, 0x400, 0x800];
    code((|| {
        let out = wanted(wide(out))?;
        let d = GuestPtr::<InterfaceData>::new(there(wide(data))?).read();
        if d.count != 0 && d.methods == 0 || !DEFAULTS.contains(&lcid) && k::IsValidLocale(lcid, LCID_SUPPORTED) == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let system = if size_of::<Ptr>() == 8 { WIN64 } else { 1 };
        let mut lib = Library::new(&HEAP, system);
        lib.lcid = lcid;
        let mut t = Type::new(&HEAP, Vector::new_in(HEAP), kind::INTERFACE);
        for m in GuestSlice::<MethodData>::new(GuestPtr::new(wide(d.methods)), d.count as usize).iter() {
            let f = method(&m)?;
            t.slots = t.slots.max(f.slot.saturating_add(1));
            push(&mut t.funcs, f)?;
        }
        push(&mut lib.types, t)?;
        as_com(info(&Lib::fixed(lib, Vector::new_in(HEAP))?, 0)?).give(out);
        OK
    })())
}

/// The `IDispatch` of an object, over a description of it.
struct Std {
    outer: u64,
    /// The object that the description is of. The outer object keeps it.
    object: u64,
    info: Com,
}

impl Class for Std {
    type Heads = [Ptr; 2];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 2] {
        [object::inner_vtable::<Std>(), StdVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        (*iid == com::guid::ole(0x0002_0400)).then_some(1)
    }
    fn outer(&self) -> u64 {
        self.outer
    }
    /// `Invoke` takes no reference on Windows (native run D1, 52144094260).
    const HOLDS_OUTER: bool = false;
}

fn no_interface(iid: u64) -> Result<(), u32> {
    if iid != 0 && read_guid(iid) != [0; 16] { Err(hr::DISP_E_UNKNOWNINTERFACE) } else { Ok(()) }
}

interface! {
    /// Its `IDispatch`.
    StdVt: IDispatchVtbl for Std[1] {
        fn get_type_info_count(s, out: P) {
            write_u32(there(out)?, 1);
            OK
        }
        fn get_type_info(s, index: u32, lcid: u32, out: P) {
            let out = wanted(out)?;
            if index != 0 {
                return Err(hr::DISP_E_BADINDEX);
            }
            s.info.clone().give(out);
            OK
        }
        fn get_ids_of_names(s, iid: P, names: P, n: u32, lcid: u32, ids: P) {
            no_interface(iid)?;
            object::check(DispGetIDsOfNames(narrow(s.info.addr()), narrow(names), n, narrow(ids)))
        }
        fn invoke(s, id: i32, iid: P, lcid: u32, flags: u16, params: P, result: P, exception: P, wrong: P) {
            no_interface(iid)?;
            let (this, info, params) = (narrow(s.object), narrow(s.info.addr()), narrow(params));
            object::check(DispInvoke(this, info, id, flags, params, narrow(result), narrow(exception), narrow(wrong)))
        }
    }
}

/// `HRESULT CreateStdDispatch(IUnknown *punkOuter, void *pvThis, ITypeInfo
/// *ptinfo, IUnknown **ppunkStdDisp)`
pub extern "system" fn CreateStdDispatch(outer: Ptr, object: Ptr, info: Ptr, out: Ptr) -> u32 {
    code((|| {
        let out = wanted(wide(out))?;
        let (outer, object) = (there(wide(outer))?, there(wide(object))?);
        let info = Com::of(wide(info)).ok_or(hr::E_INVALIDARG)?;
        create(Std { outer, object, info })?.into_interface(0).give(out);
        OK
    })())
}
