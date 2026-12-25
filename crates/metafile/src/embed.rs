//! One format's metafile inside the other's: MS-EMF 2.3.3.4.4
//! (EMR_COMMENT_WINDOWS_METAFILE) and MS-WMF 2.3.6.25
//! (META_ESCAPE_ENHANCED_METAFILE).

use crate::emf::{self, emr};
use crate::op::Op;
use crate::{Fields, Writer, wmf};
use alloc::vec::Vec;
use core::alloc::Allocator;

/// "GDIC", the identifier of a public comment, and the type of this one.
const PUBLIC: u32 = 0x4349_4447;
const WINDOWS_METAFILE: u32 = 0x8000_0001;
/// The comment before the WMF: its identifier, type, version, checksum, flags
/// and size.
const HEAD: usize = 24;
/// Where the comment's checksum is in its record.
const CHECKSUM: usize = 12 + 12;

/// MFCOMMENT, the escape a WMF's comments are.
pub const MFCOMMENT: u32 = 15;
const ESCAPE_ID: u32 = 0x4346_4D57;
const ESCAPE_HEAD: usize = 34;
/// The most bytes of the EMF in one escape.
const PIECE: usize = 8192;

/// Whether the data of an [`MFCOMMENT`] escape is a piece of an EMF, which
/// stands for the whole of the WMF it is in.
pub fn is_piece(escape: &[u8]) -> bool {
    Fields(escape).u32(0) == Some(ESCAPE_ID)
}

/// The WMF in a comment's data.
pub fn wmf_of(comment: &[u8]) -> Option<&[u8]> {
    let f = Fields(comment);
    if f.u32(0)? != PUBLIC || f.u32(4)? != WINDOWS_METAFILE || f.u32(16)? != 0 {
        return None;
    }
    f.slice(HEAD, f.u32(20)? as usize)
}

/// The sum of the DWORDs of an EMF; one with a WMF in it that still belongs to
/// it has the sum 0 (Learn, GdiComment).
fn sum(b: &[u8]) -> u32 {
    b.as_chunks::<4>().0.iter().fold(0u32, |s, d| s.wrapping_add(u32::from_le_bytes(*d)))
}

/// The WMF that stands for all of the checked EMF `b`: in the record after the
/// header, with nothing changed since.
pub fn wmf_in(b: &[u8]) -> Option<&[u8]> {
    let rec = emf::records(b).nth(1)?;
    match emf::decode(rec)? {
        Op::Comment(c) if emf::kind(rec) == emr::GDICOMMENT && sum(b) == 0 => {
            wmf_of(c).filter(|w| wmf::check(w).is_some())
        }
        _ => None,
    }
}

impl<A: Allocator> Writer<A> {
    /// Embed a WMF in the EMF being written, right after its header.
    pub fn embed_wmf(&mut self, wmf: &[u8]) {
        let version = wmf::Header::read(wmf).map_or(0x300, |h| h.version);
        self.emf(emr::GDICOMMENT).u32((HEAD + wmf.len()) as u32);
        for v in [PUBLIC, WINDOWS_METAFILE, version.into(), 0, 0, wmf.len() as u32] {
            self.u32(v);
        }
        self.put(wmf).end_emf();
    }

    /// The EMF is finished: the checksum of the WMF embedded in it, whose
    /// record begins at `at`.
    pub fn seal(&mut self, at: usize) {
        let v = sum(self.bytes()).wrapping_neg();
        self.patch_file(at + CHECKSUM, &v.to_le_bytes());
    }

    /// Embed an EMF in the WMF being written.
    pub fn embed_emf(&mut self, emf: &[u8]) {
        let count = emf.len().div_ceil(PIECE) as u32;
        let mut left = emf.len();
        for piece in emf.chunks(PIECE) {
            left -= piece.len();
            let mut b = [0u8; ESCAPE_HEAD + PIECE];
            b[12..14].copy_from_slice(&check_word(emf).to_le_bytes());
            let fields = [
                (0, ESCAPE_ID),
                (4, 1),
                (8, 0x1_0000),
                (18, count),
                (22, piece.len() as u32),
                (26, left as u32),
                (30, emf.len() as u32),
            ];
            for (at, v) in fields {
                b[at..at + 4].copy_from_slice(&v.to_le_bytes());
            }
            b[ESCAPE_HEAD..][..piece.len()].copy_from_slice(piece);
            crate::wmf_record(self, &Op::Escape(MFCOMMENT, &b[..ESCAPE_HEAD + piece.len()]));
        }
    }
}

/// The one's complement of all words' XOR (MS-WMF).
fn check_word(b: &[u8]) -> u16 {
    !b.as_chunks::<2>().0.iter().fold(0, |x, w| x ^ u16::from_le_bytes(*w))
}

/// The EMF in pieces in the checked WMF `b`, when they are all there and their
/// checksum is right; it is still to be [checked](emf::check).
pub fn emf_in<A: Allocator>(b: &[u8], alloc: A) -> Option<Vec<u8, A>> {
    let mut whole = Vec::new_in(alloc);
    let (mut pieces, mut head) = (0u32, None);
    for rec in wmf::records(b) {
        let Some(Op::Escape(MFCOMMENT, e)) = wmf::decode(rec) else {
            if pieces == 0 {
                continue;
            } else {
                return None;
            };
        };
        let f = Fields(e);
        if f.u32(0) != Some(ESCAPE_ID) || f.u32(4) != Some(1) {
            if pieces == 0 {
                continue;
            } else {
                return None;
            };
        }
        let (size, left) = (f.u32(22)?, f.u32(26)?);
        // The checksum, how many pieces there are, and the size of the whole:
        // the same in each.
        let (check, count, all) = *head.get_or_insert((f.u16(12)?, f.u32(18)?, f.u32(30)?));
        if (check, count, all) != (f.u16(12)?, f.u32(18)?, f.u32(30)?) {
            return None;
        }
        let piece = f.slice(ESCAPE_HEAD, size as usize)?;
        whole.try_reserve(piece.len()).ok()?;
        whole.extend_from_slice(piece);
        pieces += 1;
        if (whole.len() as u64) + u64::from(left) != u64::from(all) || pieces > count {
            return None;
        }
        if left == 0 {
            return (pieces == count && check == check_word(&whole)).then_some(whole);
        }
    }
    None
}
