//! The marshal data of the standard marshaling subset (D320).
//!
//! Windows' OBJREF shape, as native run r3 printed its first 32 bytes and
//! its size (68 in-process):
//!
//! ```text
//! 0   signature "MEOW"   4  flags OBJREF_STANDARD (1)   8  IID
//! 24  STDOBJREF: flags, public references, OXID (8), OID (8), IPID (16)
//! 64  DUALSTRINGARRAY: entries 0, security offset 0
//! ```
//!
//! The OXID names combase's apartment, the OID its stub, the IPID the
//! interface; they are meaningful in the marshaling process only.

use core::mem::size_of;

use nt_types::abi::Plain;

pub const SIGNATURE: u32 = u32::from_le_bytes(*b"MEOW");
pub const OBJREF_STANDARD: u32 = 1;
/// The free-threaded marshaler's form (MS-DCOM 2.2.18.6).
pub const OBJREF_CUSTOM: u32 = 4;
pub const SIZE: usize = size_of::<ObjRefStandard>();

nt_types::abi_struct! {
    #[layout(size = 40, no_padding, plain)]
    /// `STDOBJREF` (MS-DCOM 2.2.18.2).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct StdObjRef {
        pub flags: u32 = 0,
        pub public_refs: u32 = 4,
        pub oxid: u64 = 8,
        pub oid: u64 = 16,
        pub ipid: [u8; 16] = 24,
    }
}

nt_types::abi_struct! {
    #[layout(size = 4, no_padding, plain)]
    /// `DUALSTRINGARRAY`'s two counts (MS-DCOM 2.2.19.1), without strings.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DualStringArrayHead {
        pub num_entries: u16 = 0,
        pub security_offset: u16 = 2,
    }
}

nt_types::abi_struct! {
    #[layout(size = 68, no_padding, plain)]
    /// `OBJREF` with `OBJREF_STANDARD` (MS-DCOM 2.2.18.1 and 2.2.18.4),
    /// as run r3 shows it, 4-aligned in the stream (so packed to 4: the
    /// array's 4 bytes follow STDOBJREF's 8-aligned 40). Before: `encode`
    /// and `decode` at 0, 4, 8, 24, 28, 32, 40, 48 and 64.
    #[repr(C, packed(4))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ObjRefStandard {
        pub signature: u32 = 0,
        pub flags: u32 = 4,
        pub iid: [u8; 16] = 8,
        pub std: StdObjRef = 24,
        pub resolver: DualStringArrayHead = 64,
    }
}

nt_types::abi_struct! {
    #[layout(size = 56, no_padding, plain)]
    /// `OBJREF` with `OBJREF_CUSTOM` (MS-DCOM 2.2.18.6) as minwine's
    /// free-threaded marshaler writes it into the 68 bytes, the rest zero:
    /// the class, `cbExtension` 0, `reserved` (8, the data's size) and the
    /// object's address as the data. Before: combase `marshal.rs`
    /// `custom_objref` at 0, 4, 8, 24, 44 and 48, and its readers at 4,
    /// 24 and 48.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ObjRefCustom {
        pub signature: u32 = 0,
        pub flags: u32 = 4,
        pub iid: [u8; 16] = 8,
        pub clsid: [u8; 16] = 24,
        pub extension: u32 = 40,
        pub reserved: u32 = 44,
        pub data: u64 = 48,
    }
}

/// STDOBJREF flags.
pub const SORF_TABLEWEAK: u32 = 1;
pub const SORF_NOPING: u32 = 0x1000;

/// Public references of a normal marshal (run r3: 5); table forms carry 0.
pub const NORMAL_REFS: u32 = 5;

/// `MSHLFLAGS_*`.
pub const MSHLFLAGS_NORMAL: u32 = 0;
pub const MSHLFLAGS_TABLESTRONG: u32 = 1;
pub const MSHLFLAGS_TABLEWEAK: u32 = 2;
pub const MSHLFLAGS_NOPING: u32 = 4;

/// `MSHCTX_*` the function accepts: INPROC 3, LOCAL 0, NOSHAREDMEM 1,
/// DIFFERENTMACHINE 2, CROSSCTX 4, CONTAINER 5.
pub fn context_known(ctx: u32) -> bool {
    ctx <= 5
}

/// The defined flag bits.
pub fn flags_known(f: u32) -> bool {
    f & !(MSHLFLAGS_TABLESTRONG | MSHLFLAGS_TABLEWEAK | MSHLFLAGS_NOPING) == 0
        && f & (MSHLFLAGS_TABLESTRONG | MSHLFLAGS_TABLEWEAK) != (MSHLFLAGS_TABLESTRONG | MSHLFLAGS_TABLEWEAK)
}

/// One marshaled interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjRef {
    pub iid: [u8; 16],
    pub flags: u32,
    pub refs: u32,
    pub oxid: u64,
    pub oid: u64,
    pub ipid: [u8; 16],
}

impl ObjRef {
    /// The STDOBJREF flags and references for `MSHLFLAGS` `mshl`.
    pub fn for_flags(mshl: u32) -> (u32, u32) {
        let mut f = 0;
        if mshl & MSHLFLAGS_TABLEWEAK != 0 {
            f |= SORF_TABLEWEAK;
        }
        if mshl & MSHLFLAGS_NOPING != 0 {
            f |= SORF_NOPING;
        }
        let refs = if mshl & (MSHLFLAGS_TABLESTRONG | MSHLFLAGS_TABLEWEAK) != 0 { 0 } else { NORMAL_REFS };
        (f, refs)
    }

    pub fn is_table(&self) -> bool {
        self.refs == 0
    }

    pub fn encode(&self) -> [u8; SIZE] {
        let o = ObjRefStandard {
            signature: SIGNATURE,
            flags: OBJREF_STANDARD,
            iid: self.iid,
            std: StdObjRef {
                flags: self.flags,
                public_refs: self.refs,
                oxid: self.oxid,
                oid: self.oid,
                ipid: self.ipid,
            },
            resolver: DualStringArrayHead::default(),
        };
        let mut b = [0u8; SIZE];
        o.write_to(&mut b);
        b
    }

    /// The marshal data in `b` (at least [`SIZE`] bytes read); `None` if it
    /// is not one of ours.
    pub fn decode(b: &[u8; SIZE]) -> Option<ObjRef> {
        let o = ObjRefStandard::read_from(b)?;
        if o.signature != SIGNATURE || o.flags != OBJREF_STANDARD || o.resolver != DualStringArrayHead::default() {
            return None;
        }
        let StdObjRef { flags, public_refs: refs, oxid, oid, ipid } = o.std;
        Some(ObjRef { iid: o.iid, flags, refs, oxid, oid, ipid })
    }
}

/// The `OBJREF` flags word (its form) of marshal data `b`.
pub fn form(b: &[u8; SIZE]) -> u32 {
    ObjRefStandard::read_from(b).map_or(0, |o| o.flags)
}

/// Custom marshal data for `iid` of class `clsid` carrying the address
/// `data` ([`ObjRefCustom`]), in the 68 bytes, the rest zero.
pub fn encode_custom(iid: &[u8; 16], clsid: &[u8; 16], data: u64) -> [u8; SIZE] {
    let o = ObjRefCustom {
        signature: SIGNATURE,
        flags: OBJREF_CUSTOM,
        iid: *iid,
        clsid: *clsid,
        extension: 0,
        reserved: 8,
        data,
    };
    let mut b = [0u8; SIZE];
    o.write_to(&mut b);
    b
}

/// The class and data of custom marshal data `b`; `None` if its form is
/// not `OBJREF_CUSTOM` (the signature is not checked).
pub fn decode_custom(b: &[u8; SIZE]) -> Option<([u8; 16], u64)> {
    let o = ObjRefCustom::read_from(b)?;
    (o.flags == OBJREF_CUSTOM).then_some((o.clsid, o.data))
}
