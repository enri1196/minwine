//! The library every other one stands on: "stdole", with the interfaces and
//! structures of Automation itself and the standard font's and picture's
//! (D1321). Windows has it as `stdole2.tlb`; it is made here from the SDK's
//! declarations (`oaidl.h`, `ocidl.h`, `olectl.h`) and Learn's reference of the
//! `stdole` namespace, as no file of Windows' is ours to give.
//!
//! The number, the GUID, the flags and the sizes of each type, and how many
//! members it has, are what Windows told `m11_waves_tlb_probe` of them (native
//! run r2, section `stdole`). Inferred: the order of `IFont`'s and
//! `IPicture`'s functions, which is that of the SDK, and that of a class's
//! interfaces after the first.

use alloc::vec::Vec;

use com::guid::{CLSID_STDFONT, CLSID_STDPICTURE, of, ole};
use com::variant::{Val, vt};

use super::layout::{NO_ID, adapt, lay_out_all};
use super::{
    Alloc, Base, Const, Custom, Doc, FUNC_DISPATCH, Func, Guid, Layer, Leaf, Library, Param, Pick, Place, Result,
    Shape, Target, Text, Type, VAR_CONST, VAR_DISPATCH, Var, flag, kind, param, push, ty,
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

const I_FONT: Guid = of(0xBEF6_E002, 0xA874, 0x101A, [0x8B, 0xBA, 0x00, 0xAA, 0x00, 0x30, 0x0C, 0xAB]);
const I_PICTURE: Guid = of(0x7BF8_0980, 0xBF32, 0x101A, [0x8B, 0xBB, 0x00, 0xAA, 0x00, 0x30, 0x0C, 0xAB]);
/// `IID_IFontEventsDisp` of `olectl.h`.
const FONT_EVENTS: Guid = of(0x4EF6_100A, 0xAF88, 0x11D0, [0x98, 0x46, 0x00, 0xC0, 0x4F, 0xC2, 0x99, 0x93]);
/// The GUIDs of the aliases are those of `olectl.h`, `GUID_COLOR` the first.
const fn pixels(n: u32) -> Guid {
    of(0x6650_4300 + n, 0xBE0F, 0x101A, [0x8B, 0xBB, 0x00, 0xAA, 0x00, 0x30, 0x0C, 0xAB])
}
const fn container(n: u32) -> Guid {
    of(0xBF03_0640 + n, 0x9069, 0x101B, [0xAE, 0x2D, 0x08, 0x00, 0x2B, 0x2E, 0xC7, 0x13])
}

/// The numbers by which another library names a type without a GUID, for each
/// type in [`library`]'s order. Windows' library has 42 types. What 24 to 29 and
/// 38 to 41 are, the run did not ask, and nothing here has their numbers.
fn number(i: usize) -> Option<u32> {
    match i {
        0..=23 => Some(i as u32),
        24..=31 => Some(i as u32 + 6),
        _ => None,
    }
}

/// Where the type is that an import from this library names.
pub fn find<A: Alloc>(l: &Library<A>, pick: Pick) -> Option<usize> {
    match pick {
        Pick::Guid(g) if g != [0; 16] => l.types.iter().position(|t| t.guid == g),
        Pick::Guid(_) => None,
        Pick::Index(n) => (0..l.types.len()).find(|&i| number(i) == Some(n)),
    }
}

/// How an import names the type at `i`: by its GUID, else by its number.
pub fn pick<A: Alloc>(l: &Library<A>, i: usize) -> Option<Pick> {
    match l.types.get(i)?.guid {
        g if g != [0; 16] => Some(Pick::Guid(g)),
        _ => number(i).map(Pick::Index),
    }
}

const IN: u16 = 1;
const OUT: u16 = 2;
/// `FUNCFLAG_FRESTRICTED` and `VARFLAG_FREADONLY`.
const RESTRICTED: u16 = 1;
const READ_ONLY: u16 = 1;
const RETVAL: u16 = OUT | param::RETVAL;
/// `INVOKE_FUNC`, `INVOKE_PROPERTYGET`, `INVOKE_PROPERTYPUT`,
/// `FUNC_PUREVIRTUAL` and `CC_STDCALL`.
const METHOD: u8 = 1;
const GET: u8 = 2;
const PUT: u8 = 4;
const VIRTUAL: u8 = 1;
const STDCALL: u8 = 4;
/// `TYPEFLAG_FHIDDEN`, `TYPEFLAG_FCANCREATE`, `IMPLTYPEFLAG_FDEFAULT` and
/// `IMPLTYPEFLAG_FSOURCE`.
const HIDDEN: u16 = 0x10;
const CAN_CREATE: u16 = 2;
const DEFAULT: u32 = 1;
const SOURCE: u32 = 2;
/// `LIBFLAG_FHASDISKIMAGE`.
const HAS_DISK_IMAGE: u16 = 8;

const FONT_PROPERTIES: [(&str, u16); 8] = [
    ("Name", vt::BSTR),
    ("Size", vt::CY),
    ("Bold", vt::BOOL),
    ("Italic", vt::BOOL),
    ("Underline", vt::BOOL),
    ("Strikethrough", vt::BOOL),
    ("Weight", vt::I2),
    ("Charset", vt::I2),
];

/// Where a type is in the library.
#[derive(Clone, Copy)]
enum At {
    Guid = 0,
    Params = 1,
    Exception = 2,
    Unknown = 3,
    Dispatch = 4,
    Enum = 5,
    XPos = 11,
    YPos = 12,
    XSize = 13,
    YSize = 14,
    Handle = 19,
    IFont = 24,
    Font = 25,
    IPicture = 28,
    Picture = 29,
    FontEvents = 32,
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

    fn alias(&self, name: &str, guid: Guid, flags: u16, of: To) -> Result<Type<A>> {
        let mut t = self.named(name, kind::ALIAS, guid, flags)?;
        t.alias = Some(self.shape(of)?);
        Ok(t)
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

    fn property(&self, t: &mut Type<A>, name: &str, invoke: u8, of: (&str, To)) -> Result<()> {
        self.function(t, name, ty::HRESULT, &[(of.0, of.1, if invoke == GET { RETVAL } else { IN })])?;
        if let Some(f) = t.funcs.last_mut() {
            f.invoke = invoke;
        }
        Ok(())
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
            flags: if matches!(t.guid, UNKNOWN | DISPATCH) { RESTRICTED } else { 0 },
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

/// The library, with the sizes that its types have for `system`. It is one
/// for 32-bit systems, whatever the process.
pub fn library<A: Alloc>(a: &A, system: u8) -> Result<Library<A>> {
    use To::{Own, Vt};
    const WIN32: u8 = 1;
    let m = Make(a);
    let hr = ty::HRESULT;
    let mut l = Library::new(a, WIN32);
    (l.name, l.guid, l.version, l.flags) = (Some(m.text("stdole")?), GUID, VERSION, HAS_DISK_IMAGE);
    l.doc.text = Some(m.text("OLE Automation")?);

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

    let mut t = m.named("DISPPARAMS", kind::RECORD, [0; 16], flag::RESTRICTED)?;
    for (name, of) in [
        ("rgvarg", Vt(1, vt::VARIANT)),
        ("rgdispidNamedArgs", Vt(1, vt::I4)),
        ("cArgs", Vt(0, vt::UINT)),
        ("cNamedArgs", Vt(0, vt::UINT)),
    ] {
        m.field(&mut t, name, NO_ID, m.shape(of)?)?;
    }
    push(&mut l.types, t)?;

    let mut t = m.named("EXCEPINFO", kind::RECORD, [0; 16], flag::RESTRICTED)?;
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

    let mut t = m.named("IUnknown", kind::INTERFACE, UNKNOWN, HIDDEN)?;
    m.function(&mut t, "QueryInterface", hr, &[("riid", Own(1, At::Guid), IN), ("ppvObj", Vt(2, ty::VOID), OUT)])?;
    m.function(&mut t, "AddRef", vt::UI4, &[])?;
    m.function(&mut t, "Release", vt::UI4, &[])?;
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

    let (long, single) = (Vt(0, vt::I4), Vt(0, vt::R4));
    for (name, guid, flags, of) in [
        ("OLE_COLOR", pixels(1), 0, Vt(0, vt::UI4)),
        ("OLE_XPOS_PIXELS", pixels(2), HIDDEN, long),
        ("OLE_YPOS_PIXELS", pixels(3), HIDDEN, long),
        ("OLE_XSIZE_PIXELS", pixels(4), HIDDEN, long),
        ("OLE_YSIZE_PIXELS", pixels(5), HIDDEN, long),
        ("OLE_XPOS_HIMETRIC", pixels(6), HIDDEN, long),
        ("OLE_YPOS_HIMETRIC", pixels(7), HIDDEN, long),
        ("OLE_XSIZE_HIMETRIC", pixels(8), HIDDEN, long),
        ("OLE_YSIZE_HIMETRIC", pixels(9), HIDDEN, long),
        ("OLE_XPOS_CONTAINER", container(0), HIDDEN, single),
        ("OLE_YPOS_CONTAINER", container(1), HIDDEN, single),
        ("OLE_XSIZE_CONTAINER", container(2), HIDDEN, single),
        ("OLE_YSIZE_CONTAINER", container(3), HIDDEN, single),
        ("OLE_HANDLE", pixels(0x13), 0, Vt(0, vt::INT)),
        ("OLE_OPTEXCLUSIVE", pixels(0x0B), 0, Vt(0, vt::BOOL)),
        ("OLE_CANCELBOOL", container(4), 0, Vt(0, vt::BOOL)),
        ("OLE_ENABLEDEFAULTBOOL", container(5), HIDDEN, Vt(0, vt::BOOL)),
    ] {
        push(&mut l.types, m.alias(name, guid, flags, of)?)?;
    }

    let mut t = m.named("OLE_TRISTATE", kind::ENUM, pixels(0x0A), 0)?;
    for (n, name) in ["Unchecked", "Checked", "Gray"].into_iter().enumerate() {
        m.field(&mut t, name, NO_ID, Shape::simple(a, vt::I4))?;
        if let Some(v) = t.vars.last_mut() {
            (v.kind, v.place) = (VAR_CONST, Place::Is(Const::Val(Val::Int(n as i128, vt::I4))));
        }
    }
    push(&mut l.types, t)?;

    // `ocidl.h`. `QueryTextMetrics` and `SetHdc` are not in the library, which
    // has 22 functions.
    let mut t = m.named("IFont", kind::INTERFACE, I_FONT, HIDDEN)?;
    push(&mut t.bases, m.base(At::Unknown, 0))?;
    for (name, of) in FONT_PROPERTIES {
        m.property(&mut t, name, GET, ("pvalue", Vt(1, of)))?;
        m.property(&mut t, name, PUT, ("value", Vt(0, of)))?;
    }
    m.property(&mut t, "hFont", GET, ("phfont", Own(1, At::Handle)))?;
    m.function(&mut t, "Clone", hr, &[("ppfont", Own(2, At::IFont), OUT)])?;
    m.function(&mut t, "IsEqual", hr, &[("pfontOther", Own(1, At::IFont), IN)])?;
    m.function(&mut t, "SetRatio", hr, &[("cyLogical", long, IN), ("cyHimetric", long, IN)])?;
    m.function(&mut t, "AddRefHfont", hr, &[("hfont", Own(0, At::Handle), IN)])?;
    m.function(&mut t, "ReleaseHfont", hr, &[("hfont", Own(0, At::Handle), IN)])?;
    push(&mut l.types, t)?;

    // The DISPIDs are `olectl.h`'s.
    let mut t = m.named("Font", kind::DISPATCH, FONT, 0)?;
    push(&mut t.bases, m.base(At::Dispatch, 0))?;
    for (id, (name, of)) in [0, 2, 3, 4, 5, 6, 7, 8].into_iter().zip(FONT_PROPERTIES) {
        m.field(&mut t, name, id, Shape::simple(a, of))?;
    }
    push(&mut l.types, t)?;

    push(&mut l.types, m.alias("IFontDisp", [0; 16], 0, Own(0, At::Font))?)?;

    let mut t = m.named("StdFont", kind::COCLASS, CLSID_STDFONT, CAN_CREATE)?;
    for (of, flags) in [(At::Font, DEFAULT), (At::FontEvents, DEFAULT | SOURCE), (At::IFont, 0)] {
        push(&mut t.bases, m.base(of, flags))?;
    }
    push(&mut l.types, t)?;

    let mut t = m.named("IPicture", kind::INTERFACE, I_PICTURE, HIDDEN)?;
    push(&mut t.bases, m.base(At::Unknown, 0))?;
    let handle = Own(0, At::Handle);
    m.property(&mut t, "Handle", GET, ("phandle", Own(1, At::Handle)))?;
    m.property(&mut t, "hPal", GET, ("phpal", Own(1, At::Handle)))?;
    m.property(&mut t, "Type", GET, ("ptype", Vt(1, vt::I2)))?;
    m.property(&mut t, "Width", GET, ("pwidth", Own(1, At::XSize)))?;
    m.property(&mut t, "Height", GET, ("pheight", Own(1, At::YSize)))?;
    let render = [
        ("hdc", handle, IN),
        ("x", long, IN),
        ("y", long, IN),
        ("cx", long, IN),
        ("cy", long, IN),
        ("xSrc", Own(0, At::XPos), IN),
        ("ySrc", Own(0, At::YPos), IN),
        ("cxSrc", Own(0, At::XSize), IN),
        ("cySrc", Own(0, At::YSize), IN),
        ("prcWBounds", Vt(1, ty::VOID), IN),
    ];
    m.function(&mut t, "Render", hr, &render)?;
    m.property(&mut t, "hPal", PUT, ("hpal", handle))?;
    m.property(&mut t, "CurDC", GET, ("phdcOut", Own(1, At::Handle)))?;
    let select = [("hdcIn", handle, IN), ("phdcOut", Own(1, At::Handle), OUT), ("phbmpOut", Own(1, At::Handle), OUT)];
    m.function(&mut t, "SelectPicture", hr, &select)?;
    m.property(&mut t, "KeepOriginalFormat", GET, ("pfkeep", Vt(1, vt::BOOL)))?;
    m.property(&mut t, "KeepOriginalFormat", PUT, ("fkeep", Vt(0, vt::BOOL)))?;
    m.function(&mut t, "PictureChanged", hr, &[])?;
    let save = [("pstm", Vt(1, ty::VOID), IN), ("fSaveMemCopy", Vt(0, vt::BOOL), IN), ("pcbSize", Vt(1, vt::I4), OUT)];
    m.function(&mut t, "SaveAsFile", hr, &save)?;
    m.property(&mut t, "Attributes", GET, ("pdwAttr", Vt(1, vt::I4)))?;
    m.function(&mut t, "SetHdc", hr, &[("hdc", handle, IN)])?;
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

    push(&mut l.types, m.alias("IPictureDisp", [0; 16], 0, Own(0, At::Picture))?)?;

    let mut t = m.named("StdPicture", kind::COCLASS, CLSID_STDPICTURE, CAN_CREATE)?;
    for (of, flags) in [(At::Picture, DEFAULT), (At::IPicture, 0)] {
        push(&mut t.bases, m.base(of, flags))?;
    }
    push(&mut l.types, t)?;

    // `olectl.h`: `DISPID_FONT_CHANGED`.
    let mut t = m.named("FontEvents", kind::DISPATCH, FONT_EVENTS, HIDDEN)?;
    push(&mut t.bases, m.base(At::Dispatch, 0))?;
    m.function(&mut t, "FontChanged", ty::VOID, &[("PropertyName", Vt(0, vt::BSTR), IN)])?;
    if let Some(f) = t.funcs.last_mut() {
        (f.id, f.kind) = (9, FUNC_DISPATCH);
    }
    push(&mut l.types, t)?;

    lay_out_all(a, &mut l, &[])?;
    adapt(a, &mut l, system, &[])?;
    debug_assert!(l.types.iter().flat_map(|t| &t.funcs).all(|f| f.params.iter().all(|p| p.flags & !param::OPT != 0)));
    Ok(l)
}
