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
pub const IID_ISTREAM: Guid = ole(0x00C);
pub const IID_IMESSAGEFILTER: Guid = ole(0x016);
pub const IID_IEXTERNALCONNECTION: Guid = ole(0x019);
pub const IID_ICANCELMETHODCALLS: Guid = ole(0x029);
pub const IID_ICLIENTSECURITY: Guid = ole(0x13D);
pub const IID_ISERVERSECURITY: Guid = ole(0x13E);
pub const IID_ICOMTHREADINGINFO: Guid = ole(0x1CE);
pub const IID_ICONTEXTCALLBACK: Guid = ole(0x1DA);
/// `{0c733a30-2a1c-11ce-ade5-00aa0044773d}`
pub const IID_ISEQUENTIALSTREAM: Guid = Fields {
    data1: 0x0c73_3a30,
    data2: 0x2a1c,
    data3: 0x11ce,
    data4: [0xad, 0xe5, 0x00, 0xaa, 0x00, 0x44, 0x77, 0x3d],
}
.to_bytes();
/// `{1cf2b120-547d-101b-8e65-08002b2bd119}`
pub const IID_IERRORINFO: Guid = automation(0x1cf2_b120);
/// `{22f03340-547d-101b-8e65-08002b2bd119}`
pub const IID_ICREATEERRORINFO: Guid = automation(0x22f0_3340);

/// `{data1-547d-101b-8e65-08002b2bd119}`: Automation's error objects.
const fn automation(data1: u32) -> Guid {
    let data4 = [0x8e, 0x65, 0x08, 0x00, 0x2b, 0x2b, 0xd1, 0x19];
    Fields { data1, data2: 0x547d, data3: 0x101b, data4 }.to_bytes()
}
