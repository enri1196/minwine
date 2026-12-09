//! What GetOpenFileName and GetSaveFileName write back (doc,
//! `OPENFILENAME`; D753 §3): `lpstrFile`, `nFileOffset` and
//! `nFileExtension`, and the size `FNERR_BUFFERTOOSMALL` reports.

use crate::name;

/// `nFileOffset` and `nFileExtension` for the single path `path`:
/// - the offset is the index of the file name;
/// - the extension index is the index after the name's last dot, the
///   index of the terminating NUL when the name ends with the dot, and 0
///   when the name has no dot (doc).
///
/// Both are WORDs; a path past 65535 units gives 0 (inferred).
pub fn offsets(path: &[u16]) -> (u16, u16) {
    let start = name::name_start(path);
    let ext = match path[start..].iter().rposition(|&c| c == u16::from(b'.')) {
        Some(d) => start + d + 1,
        None => 0,
    };
    (u16::try_from(start).unwrap_or(0), u16::try_from(ext).unwrap_or(0))
}

/// The units a multiple selection takes in `lpstrFile`: the folder, NUL,
/// each name and its NUL, and the final NUL (doc, under `OFN_EXPLORER`).
pub fn multi_len<'a>(dir: &[u16], names: impl Iterator<Item = &'a [u16]>) -> usize {
    dir.len() + 1 + names.map(|n| n.len() + 1).sum::<usize>() + 1
}

/// `nFileOffset` of a multiple selection: the index of the first name,
/// after the folder and its NUL (doc).
pub fn multi_offset(dir: &[u16]) -> u16 {
    u16::try_from(dir.len() + 1).unwrap_or(0)
}

/// Whether `needed` units (the terminating NUL included) fit a buffer of
/// `max`; when they do not, the size to report in the buffer's first two
/// bytes (doc: "the required size, in bytes or characters": characters
/// for the W functions, bytes for the A ones, which pass their byte count
/// here). A size past 65535 reports 65535 (inferred).
pub fn too_small(needed: usize, max: usize) -> Option<u16> {
    (needed > max).then(|| u16::try_from(needed).unwrap_or(u16::MAX))
}
