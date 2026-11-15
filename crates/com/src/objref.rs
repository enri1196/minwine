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

pub const SIGNATURE: u32 = u32::from_le_bytes(*b"MEOW");
pub const OBJREF_STANDARD: u32 = 1;
pub const SIZE: usize = 68;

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
        let mut b = [0u8; SIZE];
        b[0..4].copy_from_slice(&SIGNATURE.to_le_bytes());
        b[4..8].copy_from_slice(&OBJREF_STANDARD.to_le_bytes());
        b[8..24].copy_from_slice(&self.iid);
        b[24..28].copy_from_slice(&self.flags.to_le_bytes());
        b[28..32].copy_from_slice(&self.refs.to_le_bytes());
        b[32..40].copy_from_slice(&self.oxid.to_le_bytes());
        b[40..48].copy_from_slice(&self.oid.to_le_bytes());
        b[48..64].copy_from_slice(&self.ipid);
        b
    }

    /// The marshal data in `b` (at least [`SIZE`] bytes read); `None` if it
    /// is not one of ours.
    pub fn decode(b: &[u8; SIZE]) -> Option<ObjRef> {
        let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let u64_at = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap_or([0; 8]));
        if u32_at(0) != SIGNATURE || u32_at(4) != OBJREF_STANDARD || b[64..68] != [0; 4] {
            return None;
        }
        let mut iid = [0u8; 16];
        iid.copy_from_slice(&b[8..24]);
        let mut ipid = [0u8; 16];
        ipid.copy_from_slice(&b[48..64]);
        Some(ObjRef { iid, flags: u32_at(24), refs: u32_at(28), oxid: u64_at(32), oid: u64_at(40), ipid })
    }
}
