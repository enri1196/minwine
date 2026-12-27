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
//!
//! The free-threaded marshaler's data has the custom form (D1481):
//! [`ObjRefCustom`], then [`FreeData`].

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
    #[layout(size = 48, no_padding, plain)]
    /// `OBJREF` with `OBJREF_CUSTOM` up to its data (MS-DCOM 2.2.18.6): the
    /// class that reads the data, and how many bytes it has.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ObjRefCustom {
        pub signature: u32 = 0,
        pub flags: u32 = 4,
        pub iid: [u8; 16] = 8,
        pub clsid: [u8; 16] = 24,
        /// `cbExtension`: 0 (native run D2, 52150303458).
        pub extension: u32 = 40,
        /// `size` (`reserved` in older headers).
        pub size: u32 = 44,
    }
}

nt_types::abi_struct! {
    #[layout(size = 28, no_padding, plain)]
    /// What the free-threaded marshaler writes, as native run D2 (52150303458)
    /// shows it in both widths: the kind of marshaling, the interface pointer in
    /// 8 bytes, and a GUID that is the same in all of a process.
    #[repr(C, packed(4))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FreeData {
        /// `MSHLFLAGS_*`.
        pub flags: u32 = 0,
        pub object: u64 = 4,
        /// Whoever does not have it did not make the data in this process.
        pub secret: [u8; 16] = 12,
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

/// The bytes that every form begins with: the signature, the form, the IID.
pub const HEAD: usize = 24;
/// The size of [`ObjRefCustom`], and of [`FreeData`] and both.
pub const CUSTOM_SIZE: usize = size_of::<ObjRefCustom>();
pub const FREE_SIZE: usize = size_of::<FreeData>();
pub const CUSTOM_FREE_SIZE: usize = CUSTOM_SIZE + FREE_SIZE;

/// How marshal data that begins with `head` goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// [`SIZE`] bytes in all.
    Standard,
    /// [`CUSTOM_SIZE`] bytes, then the data of a class.
    Custom,
}

pub fn form(head: &[u8; HEAD]) -> Option<Form> {
    let signature = SIGNATURE.to_le_bytes();
    match head.strip_prefix(&signature)?.first_chunk().map(|f| u32::from_le_bytes(*f))? {
        OBJREF_STANDARD => Some(Form::Standard),
        OBJREF_CUSTOM => Some(Form::Custom),
        _ => None,
    }
}

/// The class whose data follows the custom head `b`, with its size.
pub fn custom_class(b: &[u8; CUSTOM_SIZE]) -> Option<([u8; 16], u32)> {
    let o = ObjRefCustom::read_from(b)?;
    (o.signature == SIGNATURE && o.flags == OBJREF_CUSTOM).then_some((o.clsid, o.size))
}

impl FreeData {
    pub fn encode(&self) -> [u8; FREE_SIZE] {
        let mut b = [0u8; FREE_SIZE];
        self.write_to(&mut b);
        b
    }

    pub fn decode(b: &[u8; FREE_SIZE]) -> Option<FreeData> {
        FreeData::read_from(b)
    }

    /// Whether it can be unmarshaled more than once.
    pub fn is_table(&self) -> bool {
        self.flags & (MSHLFLAGS_TABLESTRONG | MSHLFLAGS_TABLEWEAK) != 0
    }

    /// The data has a reference to the object, which whoever takes it out
    /// takes over (native run D1, 52144094260: weak data has none).
    pub fn has_reference(&self) -> bool {
        self.flags & MSHLFLAGS_TABLEWEAK == 0
    }

    /// What `CoMarshalInterface` writes for interface `iid`.
    pub fn encode_custom(&self, iid: &[u8; 16]) -> [u8; CUSTOM_FREE_SIZE] {
        let head = ObjRefCustom {
            signature: SIGNATURE,
            flags: OBJREF_CUSTOM,
            iid: *iid,
            clsid: crate::guid::CLSID_FREEMARSHALER,
            extension: 0,
            size: FREE_SIZE as u32,
        };
        let mut b = [0u8; CUSTOM_FREE_SIZE];
        let (to_head, to_data) = b.split_at_mut(CUSTOM_SIZE);
        head.write_to(to_head);
        self.write_to(to_data);
        b
    }
}
