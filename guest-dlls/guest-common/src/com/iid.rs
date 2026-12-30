//! The IIDs of the interfaces that say theirs ([`Identified`](super::Identified),
//! D1480): Microsoft's `windows` crate 0.62.2 has them.

use nt_types::abi::Guid as Fields;

use super::Guid;

/// `{data1-0000-0000-C000-000000000046}`: COM's own.
const fn ole(data1: u32) -> Guid {
    Fields { data1, data2: 0, data3: 0, data4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46] }.to_bytes()
}

pub const IID_IUNKNOWN: Guid = ole(0);
pub const IID_ICLASSFACTORY: Guid = ole(0x001);
pub const IID_IMALLOC: Guid = ole(0x002);
pub const IID_IMARSHAL: Guid = ole(0x003);
pub const IID_ILOCKBYTES: Guid = ole(0x00A);
pub const IID_ISTORAGE: Guid = ole(0x00B);
pub const IID_ISTREAM: Guid = ole(0x00C);
pub const IID_IENUMSTATSTG: Guid = ole(0x00D);
pub const IID_IBINDCTX: Guid = ole(0x00E);
pub const IID_IMONIKER: Guid = ole(0x00F);
pub const IID_IRUNNINGOBJECTTABLE: Guid = ole(0x010);
pub const IID_IROOTSTORAGE: Guid = ole(0x012);
pub const IID_IMESSAGEFILTER: Guid = ole(0x016);
pub const IID_IEXTERNALCONNECTION: Guid = ole(0x019);
pub const IID_ICANCELMETHODCALLS: Guid = ole(0x029);
pub const IID_IRECORDINFO: Guid = ole(0x02F);
pub const IID_IENUMUNKNOWN: Guid = ole(0x100);
pub const IID_IENUMSTRING: Guid = ole(0x101);
pub const IID_IENUMMONIKER: Guid = ole(0x102);
pub const IID_IENUMFORMATETC: Guid = ole(0x103);
pub const IID_IENUMOLEVERB: Guid = ole(0x104);
pub const IID_IENUMSTATDATA: Guid = ole(0x105);
pub const IID_IPERSISTSTREAM: Guid = ole(0x109);
pub const IID_IPERSISTSTORAGE: Guid = ole(0x10A);
pub const IID_IPERSISTFILE: Guid = ole(0x10B);
pub const IID_IPERSIST: Guid = ole(0x10C);
pub const IID_IVIEWOBJECT: Guid = ole(0x10D);
pub const IID_IDATAOBJECT: Guid = ole(0x10E);
pub const IID_IADVISESINK: Guid = ole(0x10F);
pub const IID_IDATAADVISEHOLDER: Guid = ole(0x110);
pub const IID_IOLEADVISEHOLDER: Guid = ole(0x111);
pub const IID_IOLEOBJECT: Guid = ole(0x112);
pub const IID_IOLEWINDOW: Guid = ole(0x114);
pub const IID_IOLEINPLACEUIWINDOW: Guid = ole(0x115);
pub const IID_IOLEINPLACEFRAME: Guid = ole(0x116);
pub const IID_IOLEINPLACEACTIVEOBJECT: Guid = ole(0x117);
pub const IID_IOLECLIENTSITE: Guid = ole(0x118);
pub const IID_IPARSEDISPLAYNAME: Guid = ole(0x11A);
pub const IID_IOLECONTAINER: Guid = ole(0x11B);
pub const IID_IOLEITEMCONTAINER: Guid = ole(0x11C);
pub const IID_IOLELINK: Guid = ole(0x11D);
pub const IID_IOLECACHE: Guid = ole(0x11E);
pub const IID_IDROPSOURCE: Guid = ole(0x121);
pub const IID_IDROPTARGET: Guid = ole(0x122);
pub const IID_IRUNNABLEOBJECT: Guid = ole(0x126);
pub const IID_IVIEWOBJECT2: Guid = ole(0x127);
pub const IID_IOLECACHE2: Guid = ole(0x128);
pub const IID_IOLECACHECONTROL: Guid = ole(0x129);
pub const IID_IPROPERTYSTORAGE: Guid = ole(0x138);
pub const IID_IENUMSTATPROPSTG: Guid = ole(0x139);
pub const IID_IPROPERTYSETSTORAGE: Guid = ole(0x13A);
pub const IID_IENUMSTATPROPSETSTG: Guid = ole(0x13B);
pub const IID_ICLIENTSECURITY: Guid = ole(0x13D);
pub const IID_ISERVERSECURITY: Guid = ole(0x13E);
pub const IID_ICLASSACTIVATOR: Guid = ole(0x140);
pub const IID_IFOREGROUNDTRANSFER: Guid = ole(0x145);
pub const IID_ICOMTHREADINGINFO: Guid = ole(0x1CE);
pub const IID_ICONTEXTCALLBACK: Guid = ole(0x1DA);
pub const IID_IDISPATCH: Guid = ole(0x2_0400);
pub const IID_ITYPEINFO: Guid = ole(0x2_0401);
pub const IID_ITYPELIB: Guid = ole(0x2_0402);
pub const IID_ITYPECOMP: Guid = ole(0x2_0403);
pub const IID_ICREATETYPEINFO: Guid = ole(0x2_0405);
pub const IID_ICREATETYPELIB: Guid = ole(0x2_0406);
pub const IID_ICREATETYPEINFO2: Guid = ole(0x2_040E);
pub const IID_ICREATETYPELIB2: Guid = ole(0x2_040F);
pub const IID_ITYPELIB2: Guid = ole(0x2_0411);
pub const IID_ITYPEINFO2: Guid = ole(0x2_0412);
/// `{bf94c121-5b05-4e6f-8000-ba598961414d}` (D1602)
pub const IID_IMFTRANSFORM: Guid = Fields {
    data1: 0xbf94_c121,
    data2: 0x5b05,
    data3: 0x4e6f,
    data4: [0x80, 0x00, 0xba, 0x59, 0x89, 0x61, 0x41, 0x4d],
}
.to_bytes();
/// `{0c733a30-2a1c-11ce-ade5-00aa0044773d}`
pub const IID_ISEQUENTIALSTREAM: Guid = Fields {
    data1: 0x0c73_3a30,
    data2: 0x2a1c,
    data3: 0x11ce,
    data4: [0xad, 0xe5, 0x00, 0xaa, 0x00, 0x44, 0x77, 0x3d],
}
.to_bytes();
/// `{f29f6bc0-5021-11ce-aa15-00006901293f}`
pub const IID_IROTDATA: Guid = Fields {
    data1: 0xf29f_6bc0,
    data2: 0x5021,
    data3: 0x11ce,
    data4: [0xaa, 0x15, 0x00, 0x00, 0x69, 0x01, 0x29, 0x3f],
}
.to_bytes();
pub const IID_ICONNECTIONPOINTCONTAINER: Guid = connection(0xb196_b284);
pub const IID_IENUMCONNECTIONPOINTS: Guid = connection(0xb196_b285);
pub const IID_ICONNECTIONPOINT: Guid = connection(0xb196_b286);
pub const IID_IENUMCONNECTIONS: Guid = connection(0xb196_b287);

/// `{data1-bab4-101a-b69c-00aa00341d07}`: `ocidl.h`'s connection points.
const fn connection(data1: u32) -> Guid {
    let data4 = [0xb6, 0x9c, 0x00, 0xaa, 0x00, 0x34, 0x1d, 0x07];
    Fields { data1, data2: 0xbab4, data3: 0x101a, data4 }.to_bytes()
}

/// `{data1-bab4-101a-b69c-00aa00341d07}` too: `ocidl.h`'s property pages.
pub const IID_IPROPERTYPAGESITE: Guid = connection(0xb196_b28c);
pub const IID_IPROPERTYPAGE: Guid = connection(0xb196_b28d);
/// `{01e44665-24ac-101b-84ed-08002b2ec713}`
pub const IID_IPROPERTYPAGE2: Guid = page(0x01e4_4665, 0x24ac);
/// `{376bd3aa-3845-101b-84ed-08002b2ec713}`
pub const IID_IPERPROPERTYBROWSING: Guid = page(0x376b_d3aa, 0x3845);

/// `{data1-data2-101b-84ed-08002b2ec713}`.
const fn page(data1: u32, data2: u16) -> Guid {
    let data4 = [0x84, 0xed, 0x08, 0x00, 0x2b, 0x2e, 0xc7, 0x13];
    Fields { data1, data2, data3: 0x101b, data4 }.to_bytes()
}

/// `{9bfbbc02-eff1-101a-84ed-00aa00341d07}`
pub const IID_IPROPERTYNOTIFYSINK: Guid = Fields {
    data1: 0x9bfb_bc02,
    data2: 0xeff1,
    data3: 0x101a,
    data4: [0x84, 0xed, 0x00, 0xaa, 0x00, 0x34, 0x1d, 0x07],
}
.to_bytes();
pub const IID_IFONT: Guid = font(0xbef6_e002);
pub const IID_IFONTDISP: Guid = font(0xbef6_e003);
/// `{4ef6100a-af88-11d0-9846-00c04fc29993}`
pub const IID_IFONTEVENTSDISP: Guid = Fields {
    data1: 0x4ef6_100a,
    data2: 0xaf88,
    data3: 0x11d0,
    data4: [0x98, 0x46, 0x00, 0xc0, 0x4f, 0xc2, 0x99, 0x93],
}
.to_bytes();
pub const IID_IPICTURE: Guid = picture(0x7bf8_0980);
pub const IID_IPICTUREDISP: Guid = picture(0x7bf8_0981);

/// `{c46ca590-3c3f-11d2-bee6-0000f805ca57}`: `shlwapi.h`'s, from the SDK.
pub const IID_IQUERYASSOCIATIONS: Guid = Fields {
    data1: 0xc46c_a590,
    data2: 0x3c3f,
    data3: 0x11d2,
    data4: [0xbe, 0xe6, 0x00, 0x00, 0xf8, 0x05, 0xca, 0x57],
}
.to_bytes();

/// `{data1-a874-101a-8bba-00aa00300cab}`: `ocidl.h`'s fonts.
const fn font(data1: u32) -> Guid {
    let data4 = [0x8b, 0xba, 0x00, 0xaa, 0x00, 0x30, 0x0c, 0xab];
    Fields { data1, data2: 0xa874, data3: 0x101a, data4 }.to_bytes()
}

/// `{data1-bf32-101a-8bbb-00aa00300cab}`: its pictures.
const fn picture(data1: u32) -> Guid {
    let data4 = [0x8b, 0xbb, 0x00, 0xaa, 0x00, 0x30, 0x0c, 0xab];
    Fields { data1, data2: 0xbf32, data3: 0x101a, data4 }.to_bytes()
}

/// `{1cf2b120-547d-101b-8e65-08002b2bd119}`
pub const IID_IERRORINFO: Guid = automation(0x1cf2_b120);
/// `{22f03340-547d-101b-8e65-08002b2bd119}`
pub const IID_ICREATEERRORINFO: Guid = automation(0x22f0_3340);

/// `{data1-547d-101b-8e65-08002b2bd119}`: Automation's error objects.
const fn automation(data1: u32) -> Guid {
    let data4 = [0x8e, 0x65, 0x08, 0x00, 0x2b, 0x2b, 0xd1, 0x19];
    Fields { data1, data2: 0x547d, data3: 0x101b, data4 }.to_bytes()
}

/// `{8d536ca1-0cca-4956-a837-786963755584}` (`d3d11shader.h`, d3dcompiler_47's;
/// D1506).
pub const IID_ID3D11SHADERREFLECTION: Guid = Fields {
    data1: 0x8d53_6ca1,
    data2: 0x0cca,
    data3: 0x4956,
    data4: [0xa8, 0x37, 0x78, 0x69, 0x63, 0x75, 0x55, 0x84],
}
.to_bytes();
/// `{a410b984-9839-4819-a0be-2856ae6b3adb}`, XAudio2 2.8 and later (D1603)
pub const IID_IXAPO: Guid = Fields {
    data1: 0xa410_b984,
    data2: 0x9839,
    data3: 0x4819,
    data4: [0xA0, 0xBE, 0x28, 0x56, 0xAE, 0x6B, 0x3A, 0xDB],
}
.to_bytes();
/// `{26d95c66-80f2-499a-ad54-5ae7f01c6d98}` (D1603)
pub const IID_IXAPO_PARAMETERS: Guid = Fields {
    data1: 0x26d9_5c66,
    data2: 0x80f2,
    data3: 0x499a,
    data4: [0xAD, 0x54, 0x5A, 0xE7, 0xF0, 0x1C, 0x6D, 0x98],
}
.to_bytes();
/// `{e707dcde-d1cd-11d2-bab9-00c04f8eceae}` (`fusion.h`, D1634).
pub const IID_IASSEMBLYCACHE: Guid = Fields {
    data1: 0xe707_dcde,
    data2: 0xd1cd,
    data3: 0x11d2,
    data4: [0xba, 0xb9, 0x00, 0xc0, 0x4f, 0x8e, 0xce, 0xae],
}
.to_bytes();
/// `{cd193bc0-b4bc-11d2-9833-00c04fc31d2e}` (D1634).
pub const IID_IASSEMBLYNAME: Guid = Fields {
    data1: 0xcd19_3bc0,
    data2: 0xb4bc,
    data3: 0x11d2,
    data4: [0x98, 0x33, 0x00, 0xc0, 0x4f, 0xc3, 0x1d, 0x2e],
}
.to_bytes();
/// `{21b8916c-f28e-11d2-a473-00c04f8ef448}` (D1634).
pub const IID_IASSEMBLYENUM: Guid = Fields {
    data1: 0x21b8_916c,
    data2: 0xf28e,
    data3: 0x11d2,
    data4: [0xa4, 0x73, 0x00, 0xc0, 0x4f, 0x8e, 0xf4, 0x48],
}
.to_bytes();
