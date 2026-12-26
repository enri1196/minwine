//! The library every other one stands on: "stdole", with the interfaces and
//! structures of Automation itself and the standard font's and picture's
//! (D1321). Windows has it as `stdole2.tlb`; it is made here from the SDK's
//! declarations (`oaidl.h`, `olectl.h`), as no file of Windows' is ours to
//! give. What only that file says (the order of its types, its texts, its
//! aliases such as `OLE_COLOR`, whose GUIDs no public source has) is left out.

use alloc::vec::Vec;

use com::guid::{CLSID_STDFONT, CLSID_STDPICTURE, of, ole};
use com::variant::vt;

use super::layout::{NO_ID, lay_out};
use super::{
    Alloc, Base, Custom, Doc, FUNC_DISPATCH, Func, Guid, Layer, Leaf, Library, Param, Place, Result, Shape, Target,
    Text, Type, VAR_DISPATCH, Var, flag, kind, param, push, ty,
};

/// `LIBID_STDOLE2`.
pub const GUID: Guid = ole(0x0002_0430);
pub const VERSION: [u16; 2] = [2, 0];
/// What the file of it is called.
pub const FILE: &str = "stdole2.tlb";
/// `IID_IUnknown`, `IID_IDispatch` and `IID_IEnumVARIANT`.
pub const UNKNOWN: Guid = ole(0);
pub const DISPATCH: Guid = ole(0x0002_0400);
const ENUM_VARIANT: Guid = ole(0x0002_0404);
/// `DIID_Font` and `DIID_Picture` are the IIDs of `IFontDisp` and
/// `IPictureDisp`.
pub const FONT: Guid = of(0xBEF6_E003, 0xA874, 0x101A, [0x8B, 0xBA, 0x00, 0xAA, 0x00, 0x30, 0x0C, 0xAB]);
pub const PICTURE: Guid = of(0x7BF8_0981, 0xBF32, 0x101A, [0x8B, 0xBB, 0x00, 0xAA, 0x00, 0x30, 0x0C, 0xAB]);

const IN: u16 = 1;
const OUT: u16 = 2;
/// `FUNCFLAG_FRESTRICTED` and `VARFLAG_FREADONLY`.
const RESTRICTED: u16 = 1;
const READ_ONLY: u16 = 1;
/// `INVOKE_FUNC`, `FUNC_PUREVIRTUAL` and `CC_STDCALL`.
const METHOD: u8 = 1;
const VIRTUAL: u8 = 1;
const STDCALL: u8 = 4;
/// `TYPEFLAG_FHIDDEN`, `TYPEFLAG_FCANCREATE` and `IMPLTYPEFLAG_FDEFAULT`.
const HIDDEN: u16 = 0x10;
const CAN_CREATE: u16 = 2;
const DEFAULT: u32 = 1;

/// The types, in their order.
#[derive(Clone, Copy)]
enum At {
    Unknown,
    Guid,
    Params,
    Exception,
    Dispatch,
    Enum,
    Font,
    Picture,
}

/// A type: so many pointers to it.
#[derive(Clone, Copy)]
enum To {
    Vt(usize, u16),
    Own(usize, At),
}

struct Make<'a, A>(&'a A);

impl<A: Alloc> Make<'_, A> {
    fn text(&self, s: &str) -> Result<Text<A>> {
        let mut v = Vec::new_in(self.0.clone());
        s.encode_utf16().try_for_each(|c| push(&mut v, c))?;
        Ok(v)
    }

    fn none<T>(&self) -> Vec<T, A> {
        Vec::new_in(self.0.clone())
    }

    fn shape(&self, t: To) -> Result<Shape<A>> {
        let (n, leaf) = match t {
            To::Vt(n, t) => (n, Leaf::Simple(t)),
            To::Own(n, at) => (n, Leaf::Ref(Target::Own(at as usize))),
        };
        let mut layers = self.none();
        for _ in 0..n {
            push(&mut layers, Layer::Ptr)?;
        }
        Ok(Shape { layers, leaf })
    }

    fn named(&self, name: &str, k: u8, guid: Guid, flags: u16) -> Result<Type<A>> {
        let mut t = Type::new(self.0, self.text(name)?, k);
        (t.guid, t.flags) = (guid, flags);
        Ok(t)
    }

    fn base(&self, target: At, flags: u32) -> Base<A> {
        Base { target: Target::Own(target as usize), flags, custom: self.none::<Custom<A>>() }
    }

    fn field(&self, t: &mut Type<A>, name: &str, id: i32, shape: Shape<A>) -> Result<()> {
        let kind = if t.kind == kind::DISPATCH { VAR_DISPATCH } else { 0 };
        let name = Some(self.text(name)?);
        let custom = self.none();
        push(&mut t.vars, Var { name, id, kind, flags: 0, shape, place: Place::At(0), doc: Doc::NONE, custom })
    }

    fn function(&self, t: &mut Type<A>, name: &str, result: u16, params: &[(&str, To, u16)]) -> Result<()> {
        let mut all = self.none();
        for &(name, to, flags) in params {
            let name = Some(self.text(name)?);
            push(&mut all, Param { name, shape: self.shape(to)?, flags, default: None, custom: self.none() })?;
        }
        let f = Func {
            name: Some(self.text(name)?),
            id: NO_ID,
            kind: VIRTUAL,
            invoke: METHOD,
            conv: STDCALL,
            flags: if t.flags & flag::RESTRICTED != 0 { RESTRICTED } else { 0 },
            slot: 0,
            placed: false,
            optional: 0,
            result: Shape::simple(self.0, result),
            params: all,
            doc: Doc::NONE,
            entry: None,
            custom: self.none(),
        };
        push(&mut t.funcs, f)
    }
}

/// The library, for a system whose pointers are those of `system`.
pub fn library<A: Alloc>(a: &A, system: u8) -> Result<Library<A>> {
    use To::{Own, Vt};
    let m = Make(a);
    let mut l = Library::new(a, system);
    (l.name, l.guid, l.version) = (Some(m.text("stdole")?), GUID, VERSION);
    l.doc.text = Some(m.text("OLE Automation")?);

    let mut t = m.named("IUnknown", kind::INTERFACE, UNKNOWN, flag::RESTRICTED | HIDDEN)?;
    let hr = ty::HRESULT;
    m.function(&mut t, "QueryInterface", hr, &[("riid", Own(1, At::Guid), IN), ("ppvObj", Vt(2, ty::VOID), OUT)])?;
    m.function(&mut t, "AddRef", vt::UI4, &[])?;
    m.function(&mut t, "Release", vt::UI4, &[])?;
    push(&mut l.types, t)?;

    let mut t = m.named("GUID", kind::RECORD, [0; 16], HIDDEN)?;
    for (name, of) in [("Data1", vt::UI4), ("Data2", vt::UI2), ("Data3", vt::UI2)] {
        m.field(&mut t, name, NO_ID, Shape::simple(a, of))?;
    }
    let mut eight = Shape::simple(a, vt::UI1);
    let mut bounds = m.none();
    push(&mut bounds, (8, 0))?;
    push(&mut eight.layers, Layer::Array(bounds))?;
    m.field(&mut t, "Data4", NO_ID, eight)?;
    push(&mut l.types, t)?;

    let mut t = m.named("DISPPARAMS", kind::RECORD, [0; 16], HIDDEN)?;
    for (name, of) in [
        ("rgvarg", Vt(1, vt::VARIANT)),
        ("rgdispidNamedArgs", Vt(1, vt::I4)),
        ("cArgs", Vt(0, vt::UINT)),
        ("cNamedArgs", Vt(0, vt::UINT)),
    ] {
        m.field(&mut t, name, NO_ID, m.shape(of)?)?;
    }
    push(&mut l.types, t)?;

    let mut t = m.named("EXCEPINFO", kind::RECORD, [0; 16], HIDDEN)?;
    for (name, of) in [
        ("wCode", Vt(0, vt::UI2)),
        ("wReserved", Vt(0, vt::UI2)),
        ("bstrSource", Vt(0, vt::BSTR)),
        ("bstrDescription", Vt(0, vt::BSTR)),
        ("bstrHelpFile", Vt(0, vt::BSTR)),
        ("dwHelpContext", Vt(0, vt::UI4)),
        ("pvReserved", Vt(1, ty::VOID)),
        ("pfnDeferredFillIn", Vt(1, ty::VOID)),
        ("scode", Vt(0, vt::ERROR)),
    ] {
        m.field(&mut t, name, NO_ID, m.shape(of)?)?;
    }
    push(&mut l.types, t)?;

    let mut t = m.named("IDispatch", kind::INTERFACE, DISPATCH, flag::RESTRICTED)?;
    push(&mut t.bases, m.base(At::Unknown, 0))?;
    m.function(&mut t, "GetTypeInfoCount", hr, &[("pctinfo", Vt(1, vt::UINT), OUT)])?;
    let which = [("itinfo", Vt(0, vt::UINT), IN), ("lcid", Vt(0, vt::UI4), IN), ("pptinfo", Vt(2, ty::VOID), OUT)];
    m.function(&mut t, "GetTypeInfo", hr, &which)?;
    let names = [
        ("riid", Own(1, At::Guid), IN),
        ("rgszNames", Vt(2, vt::I1), IN),
        ("cNames", Vt(0, vt::UINT), IN),
        ("lcid", Vt(0, vt::UI4), IN),
        ("rgdispid", Vt(1, vt::I4), OUT),
    ];
    m.function(&mut t, "GetIDsOfNames", hr, &names)?;
    let invoke = [
        ("dispidMember", Vt(0, vt::I4), IN),
        ("riid", Own(1, At::Guid), IN),
        ("lcid", Vt(0, vt::UI4), IN),
        ("wFlags", Vt(0, vt::UI2), IN),
        ("pdispparams", Own(1, At::Params), IN),
        ("pvarResult", Vt(1, vt::VARIANT), OUT),
        ("pexcepinfo", Own(1, At::Exception), OUT),
        ("puArgErr", Vt(1, vt::UINT), OUT),
    ];
    m.function(&mut t, "Invoke", hr, &invoke)?;
    push(&mut l.types, t)?;

    let mut t = m.named("IEnumVARIANT", kind::INTERFACE, ENUM_VARIANT, HIDDEN)?;
    push(&mut t.bases, m.base(At::Unknown, 0))?;
    let next = [("celt", Vt(0, vt::UI4), IN), ("rgvar", Vt(1, vt::VARIANT), IN), ("pceltFetched", Vt(1, vt::UI4), OUT)];
    m.function(&mut t, "Next", hr, &next)?;
    m.function(&mut t, "Skip", hr, &[("celt", Vt(0, vt::UI4), IN)])?;
    m.function(&mut t, "Reset", hr, &[])?;
    m.function(&mut t, "Clone", hr, &[("ppenum", Own(2, At::Enum), OUT)])?;
    push(&mut l.types, t)?;

    // The DISPIDs are `olectl.h`'s.
    let mut t = m.named("Font", kind::DISPATCH, FONT, 0)?;
    push(&mut t.bases, m.base(At::Dispatch, 0))?;
    for (name, id, of) in [
        ("Name", 0, vt::BSTR),
        ("Size", 2, vt::CY),
        ("Bold", 3, vt::BOOL),
        ("Italic", 4, vt::BOOL),
        ("Underline", 5, vt::BOOL),
        ("Strikethrough", 6, vt::BOOL),
        ("Weight", 7, vt::I2),
        ("Charset", 8, vt::I2),
    ] {
        m.field(&mut t, name, id, Shape::simple(a, of))?;
    }
    push(&mut l.types, t)?;

    let mut t = m.named("Picture", kind::DISPATCH, PICTURE, 0)?;
    push(&mut t.bases, m.base(At::Dispatch, 0))?;
    for (name, id, of, flags) in [
        ("Handle", 0, vt::I4, READ_ONLY),
        ("hPal", 2, vt::I4, 0),
        ("Type", 3, vt::I2, READ_ONLY),
        ("Width", 4, vt::I4, READ_ONLY),
        ("Height", 5, vt::I4, READ_ONLY),
    ] {
        m.field(&mut t, name, id, Shape::simple(a, of))?;
        if let Some(v) = t.vars.last_mut() {
            v.flags = flags;
        }
    }
    let i4 = |name| (name, Vt(0, vt::I4), IN);
    let place = ["hdc", "x", "y", "cx", "cy", "xSrc", "ySrc", "cxSrc", "cySrc"].map(i4);
    let [dc, x, y, cx, cy, from_x, from_y, from_cx, from_cy] = place;
    let render = [dc, x, y, cx, cy, from_x, from_y, from_cx, from_cy, ("prcWBounds", Vt(1, ty::VOID), IN)];
    m.function(&mut t, "Render", ty::VOID, &render)?;
    if let Some(f) = t.funcs.last_mut() {
        (f.id, f.kind) = (6, FUNC_DISPATCH);
    }
    push(&mut l.types, t)?;

    for (name, clsid, of) in [("StdFont", CLSID_STDFONT, At::Font), ("StdPicture", CLSID_STDPICTURE, At::Picture)] {
        let mut t = m.named(name, kind::COCLASS, clsid, CAN_CREATE)?;
        push(&mut t.bases, m.base(of, DEFAULT))?;
        push(&mut l.types, t)?;
    }
    for i in 0..l.types.len() {
        lay_out(a, &mut l, i, &[])?;
    }
    debug_assert!(l.types.iter().flat_map(|t| &t.funcs).all(|f| f.params.iter().all(|p| p.flags & !param::OPT != 0)));
    Ok(l)
}
