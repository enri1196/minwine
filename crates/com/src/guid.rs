//! GUID text (D318, native run r2's guid family).
//!
//! A GUID is kept in Windows' memory layout: Data1 (u32), Data2 and Data3
//! (u16), all little-endian, then the eight Data4 bytes.

use nt_types::abi::Guid;

use crate::hr;

/// `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` with its NUL: 39 units.
pub const TEXT_UNITS: usize = 39;

const HEX: &[u8; 16] = b"0123456789ABCDEF";

/// `StringFromGUID2`'s text, upper case, with the NUL.
pub fn format(g: &[u8; 16]) -> [u16; TEXT_UNITS] {
    let g = Guid::from_bytes(*g);
    let mut d = [0u16; TEXT_UNITS];
    let mut n = 0;
    let mut put = |c: u8| {
        d[n] = u16::from(c);
        n += 1;
    };
    let hex = |v: u64, digits: u32, put: &mut dyn FnMut(u8)| {
        for k in (0..digits).rev() {
            put(HEX[((v >> (4 * k)) & 15) as usize]);
        }
    };
    put(b'{');
    hex(u64::from(g.data1), 8, &mut put);
    put(b'-');
    hex(u64::from(g.data2), 4, &mut put);
    put(b'-');
    hex(u64::from(g.data3), 4, &mut put);
    put(b'-');
    for (i, &b) in g.data4.iter().enumerate() {
        if i == 2 {
            put(b'-');
        }
        hex(u64::from(b), 2, &mut put);
    }
    put(b'}');
    d
}

fn hex(c: u16) -> Option<u8> {
    match c {
        0x30..=0x39 => Some((c - 0x30) as u8),
        0x41..=0x46 => Some((c - 0x41 + 10) as u8),
        0x61..=0x66 => Some((c - 0x61 + 10) as u8),
        _ => None,
    }
}

/// Parse `{...}` GUID text the way Windows' `CLSIDFromString` does, writing
/// into `g` as it goes: Data1 is zeroed and accumulated in place; Data2,
/// Data3 and each Data4 byte are stored when complete; the first bad
/// character stops the parse and leaves the rest of `g` as it was. `at(i)`
/// is the i-th unit, 0 past the end. True if the text is a whole GUID that
/// ends right after its closing brace.
pub fn parse_braced(at: impl Fn(usize) -> u16, g: &mut [u8; 16]) -> bool {
    if at(0) != u16::from(b'{') {
        return false;
    }
    let mut v = Guid::from_bytes(*g);
    let ok = parse_fields(at, &mut v);
    *g = v.to_bytes();
    ok
}

/// [`parse_braced`]'s fields, each stored in `g` as the text completes it.
fn parse_fields(at: impl Fn(usize) -> u16, g: &mut Guid) -> bool {
    // Data1, in place.
    g.data1 = 0;
    for i in 1..9 {
        let Some(v) = hex(at(i)) else { return false };
        g.data1 = g.data1 << 4 | u32::from(v);
    }
    let dash = |i: usize| at(i) == u16::from(b'-');
    if !dash(9) {
        return false;
    }
    // Data2 and Data3: four digits each, stored whole.
    for (start, field) in [(10usize, &mut g.data2), (15, &mut g.data3)] {
        let mut v: u16 = 0;
        for i in start..start + 4 {
            let Some(h) = hex(at(i)) else { return false };
            v = v << 4 | u16::from(h);
        }
        *field = v;
        if !dash(start + 4) {
            return false;
        }
    }
    // Data4: two bytes, a dash, six bytes.
    let mut pos = 20;
    for (k, byte) in g.data4.iter_mut().enumerate() {
        if k == 2 {
            if !dash(pos) {
                return false;
            }
            pos += 1;
        }
        let (Some(a), Some(b)) = (hex(at(pos)), hex(at(pos + 1))) else { return false };
        *byte = a << 4 | b;
        pos += 2;
    }
    at(37) == u16::from(b'}') && at(38) == 0
}

/// What `CLSIDFromString` does with its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clsid {
    /// The GUID was parsed (`S_OK`).
    Parsed,
    /// Braced text that is not a GUID: `CO_E_CLASSSTRING`, `g` partly
    /// written.
    Bad,
    /// Not braced: a ProgID to look up (on failure the GUID is zeroed).
    ProgId,
    /// The empty string: `CO_E_CLASSSTRING`, nothing written.
    Empty,
}

pub fn clsid_from_string(at: impl Fn(usize) -> u16, g: &mut [u8; 16]) -> Clsid {
    match at(0) {
        0 => Clsid::Empty,
        0x7B => {
            if parse_braced(at, g) {
                Clsid::Parsed
            } else {
                Clsid::Bad
            }
        }
        _ => Clsid::ProgId,
    }
}

/// `IIDFromString` on a non-NULL string of `len` units: the HRESULT, `g`
/// written as [`parse_braced`] writes it (untouched for a wrong length or
/// a missing brace).
pub fn iid_from_string(at: impl Fn(usize) -> u16, len: usize, g: &mut [u8; 16]) -> u32 {
    if len != 38 {
        return hr::E_INVALIDARG;
    }
    if at(0) != u16::from(b'{') {
        return hr::CO_E_IIDSTRING;
    }
    if parse_braced(at, g) { hr::S_OK } else { hr::CO_E_IIDSTRING }
}

/// Bytes of a GUID given as fields.
pub const fn of(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> [u8; 16] {
    Guid { data1: d1, data2: d2, data3: d3, data4: d4 }.to_bytes()
}

/// `{xxxxxxxx-0000-0000-C000-000000000046}`: the OLE base GUIDs.
pub const fn ole(d1: u32) -> [u8; 16] {
    of(d1, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46])
}

pub const IID_IUNKNOWN: [u8; 16] = ole(0x0000_0000);
pub const IID_ICLASSFACTORY: [u8; 16] = ole(0x0000_0001);
pub const IID_IMALLOC: [u8; 16] = ole(0x0000_0002);
pub const IID_IMARSHAL: [u8; 16] = ole(0x0000_0003);
pub const IID_ISEQUENTIALSTREAM: [u8; 16] =
    of(0x0c73_3a30, 0x2a1c, 0x11ce, [0xad, 0xe5, 0x00, 0xaa, 0x00, 0x44, 0x77, 0x3d]);
pub const IID_ISTREAM: [u8; 16] = ole(0x0000_000c);
pub const IID_IRUNNABLEOBJECT: [u8; 16] = ole(0x0000_0126);
pub const IID_ICLIENTSECURITY: [u8; 16] = ole(0x0000_013D);
pub const IID_ISTDMARSHALINFO: [u8; 16] = ole(0x0000_0018);
pub const IID_INOMARSHAL: [u8; 16] = of(0xecc8_691b, 0xc1db, 0x4dc0, [0x85, 0x5e, 0x65, 0xf6, 0xc5, 0x51, 0xaf, 0x49]);
pub const IID_IAGILEOBJECT: [u8; 16] =
    of(0x94ea_2b94, 0xe9cc, 0x49e0, [0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90]);
pub const IID_ICANCELMETHODCALLS: [u8; 16] = ole(0x0000_0029);
pub const IID_IERRORINFO: [u8; 16] = of(0x1cf2_b120, 0x547d, 0x101b, [0x8e, 0x65, 0x08, 0x00, 0x2b, 0x2b, 0xd1, 0x19]);
pub const IID_ICREATEERRORINFO: [u8; 16] =
    of(0x22f0_3340, 0x547d, 0x101b, [0x8e, 0x65, 0x08, 0x00, 0x2b, 0x2b, 0xd1, 0x19]);
pub const IID_IDROPTARGET: [u8; 16] = ole(0x0000_0122);
/// `CLSID_StdMarshal`, the class of standard marshaling.
pub const CLSID_STDMARSHAL: [u8; 16] = ole(0x0000_0017);
/// `CLSID_InProcFreeMarshaler`, the free-threaded marshaler's class.
pub const CLSID_FREEMARSHALER: [u8; 16] = of(0x0000_033a, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);

/// The interfaces of structured storage, monikers and OLE documents
/// (`objidl.h`, `oleidl.h`, `propidlbase.h`; D1318).
macro_rules! ole_iids {
    ($($name:ident = $d1:literal;)*) => { $(pub const $name: [u8; 16] = ole($d1);)* };
}
ole_iids! {
    IID_ILOCKBYTES = 0x0A;
    IID_ISTORAGE = 0x0B;
    IID_IENUMSTATSTG = 0x0D;
    IID_IBINDCTX = 0x0E;
    IID_IMONIKER = 0x0F;
    IID_IRUNNINGOBJECTTABLE = 0x10;
    IID_IROOTSTORAGE = 0x12;
    IID_IMESSAGEFILTER = 0x16;
    IID_ISERVERSECURITY = 0x13E;
    IID_IFOREGROUNDTRANSFER = 0x145;
    IID_ICOMTHREADINGINFO = 0x1CE;
    IID_ICONTEXTCALLBACK = 0x1DA;
    IID_IEXTERNALCONNECTION = 0x19;
    IID_IENUMUNKNOWN = 0x100;
    IID_IENUMSTRING = 0x101;
    IID_IENUMMONIKER = 0x102;
    IID_IENUMFORMATETC = 0x103;
    IID_IENUMOLEVERB = 0x104;
    IID_IENUMSTATDATA = 0x105;
    IID_IPERSISTSTREAM = 0x109;
    IID_IPERSISTSTORAGE = 0x10A;
    IID_IPERSISTFILE = 0x10B;
    IID_IPERSIST = 0x10C;
    IID_IVIEWOBJECT = 0x10D;
    IID_IDATAOBJECT = 0x10E;
    IID_IADVISESINK = 0x10F;
    IID_IDATAADVISEHOLDER = 0x110;
    IID_IOLEADVISEHOLDER = 0x111;
    IID_IOLEOBJECT = 0x112;
    IID_IOLECLIENTSITE = 0x118;
    IID_IPARSEDISPLAYNAME = 0x11A;
    IID_IOLECONTAINER = 0x11B;
    IID_IOLEITEMCONTAINER = 0x11C;
    IID_IOLELINK = 0x11D;
    IID_IOLECACHE = 0x11E;
    IID_IVIEWOBJECT2 = 0x127;
    IID_IOLECACHE2 = 0x128;
    IID_IOLECACHECONTROL = 0x129;
    IID_IPROPERTYSTORAGE = 0x138;
    IID_IENUMSTATPROPSTG = 0x139;
    IID_IPROPERTYSETSTORAGE = 0x13A;
    IID_IENUMSTATPROPSETSTG = 0x13B;
    IID_ICLASSACTIVATOR = 0x140;
    // The classes a saved OLE object names.
    CLSID_STDOLELINK = 0x300;
    CLSID_FILEMONIKER = 0x303;
    CLSID_ITEMMONIKER = 0x304;
    CLSID_ANTIMONIKER = 0x305;
    CLSID_POINTERMONIKER = 0x306;
    CLSID_COMPOSITEMONIKER = 0x309;
    CLSID_STATICMETAFILE = 0x315;
    CLSID_STATICDIB = 0x316;
    CLSID_PICTURE_ENHMETAFILE = 0x319;
    CLSID_CLASSMONIKER = 0x31A;
    CLSID_OBJREFMONIKER = 0x327;
}
pub const IID_IROTDATA: [u8; 16] = of(0xf29f_6bc0, 0x5021, 0x11ce, [0xaa, 0x15, 0x00, 0x00, 0x69, 0x01, 0x29, 0x3f]);
/// The classes ole32 has itself, without an entry in the registry (D1319).
pub const OLE32_CLASSES: [[u8; 16]; 11] = [
    CLSID_STDOLELINK,
    CLSID_STATICMETAFILE,
    CLSID_STATICDIB,
    CLSID_PICTURE_ENHMETAFILE,
    CLSID_FILEMONIKER,
    CLSID_ITEMMONIKER,
    CLSID_ANTIMONIKER,
    CLSID_POINTERMONIKER,
    CLSID_COMPOSITEMONIKER,
    CLSID_CLASSMONIKER,
    CLSID_OBJREFMONIKER,
];
pub const CLSID_STDFONT: [u8; 16] = of(0x0BE3_5203, 0x8F91, 0x11CE, [0x9D, 0xE3, 0x00, 0xAA, 0x00, 0x4B, 0xB8, 0x51]);
pub const CLSID_STDPICTURE: [u8; 16] =
    of(0x0BE3_5204, 0x8F91, 0x11CE, [0x9D, 0xE3, 0x00, 0xAA, 0x00, 0x4B, 0xB8, 0x51]);
/// The classes oleaut32 has itself (D1320).
pub const OLEAUT32_CLASSES: [[u8; 16]; 2] = [CLSID_STDFONT, CLSID_STDPICTURE];
