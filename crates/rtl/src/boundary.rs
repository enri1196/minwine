//! Boundary descriptors (D1273): what a private namespace is known by, the
//! `OBJECT_BOUNDARY_DESCRIPTOR` of phnt's `ntobapi.h`. The header is
//! `{ ULONG Version; ULONG Items; ULONG TotalSize; ULONG Flags; }` in both
//! widths; each entry `{ ULONG EntryType; ULONG EntrySize; }` and its data,
//! the next one at a multiple of 8. `EntrySize` counts a SID's padding too,
//! but not a name's (run 52106714478, D1417).

use nt_types::NtStatus;

use crate::sid;

/// `OBJECT_BOUNDARY_DESCRIPTOR_VERSION`.
pub const VERSION: u32 = 1;
/// The header's and an entry header's sizes.
pub const HEADER: usize = 16;
const ENTRY: usize = 8;
/// `OBJECT_BOUNDARY_ENTRY_TYPE`.
pub const NAME: u32 = 1;
pub const SID: u32 = 2;
pub const INTEGRITY_LABEL: u32 = 3;
/// The one flag, `CREATE_BOUNDARY_DESCRIPTOR_ADD_APPCONTAINER_SID`.
pub const VALID_FLAGS: u32 = 1;
/// The largest descriptor (inferred).
pub const MAXIMUM: usize = 0x7FFF;

/// An entry's bytes with its padding.
const fn entry_size(data: usize) -> usize {
    (ENTRY + data).next_multiple_of(8)
}

fn word(b: &[u8], at: usize) -> u32 {
    b.get(at..).and_then(|b| b.first_chunk()).map_or(0, |b| u32::from_le_bytes(*b))
}

fn write_entry(at: usize, ty: u32, data: &[u8], put: &mut dyn FnMut(usize, &[u8])) {
    let size = ENTRY + data.len();
    let counted = if ty == NAME { size } else { entry_size(data.len()) };
    put(at, &ty.to_le_bytes());
    put(at + 4, &(counted as u32).to_le_bytes());
    put(at + ENTRY, data);
    put(at + size, &[0u8; 7][..entry_size(data.len()) - size]);
}

fn write_header(items: u32, total: usize, flags: u32, put: &mut dyn FnMut(usize, &[u8])) {
    for (i, v) in [VERSION, items, total as u32, flags].into_iter().enumerate() {
        put(4 * i, &v.to_le_bytes());
    }
}

/// `RtlCreateBoundaryDescriptor`: a descriptor of the name `name` (its
/// UTF-16 bytes) alone, written through `put(offset, bytes)`; its size. An
/// empty or odd-length name or another flag is `STATUS_INVALID_PARAMETER`.
pub fn create(name: &[u8], flags: u32, put: &mut dyn FnMut(usize, &[u8])) -> Result<usize, NtStatus> {
    let total = HEADER + entry_size(name.len());
    if name.is_empty() || !name.len().is_multiple_of(2) || flags & !VALID_FLAGS != 0 || total > MAXIMUM {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    write_entry(HEADER, NAME, name, put);
    write_header(1, total, flags, put);
    Ok(total)
}

/// The (type, data) of a descriptor's entries, up to a malformed one:
/// a SID's without its padding.
pub fn entries(b: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    let end = (word(b, 8) as usize).min(b.len());
    let (mut at, mut left) = (HEADER, word(b, 4));
    core::iter::from_fn(move || {
        left = left.checked_sub(1)?;
        let size = word(b.get(..end)?, at + 4) as usize;
        let data = b.get(at + ENTRY..at.checked_add(size)?).filter(|_| at + size <= end)?;
        let ty = word(b, at);
        at += entry_size(data.len());
        Some((ty, if ty == NAME { data } else { sid::first(data).unwrap_or(data) }))
    })
}

/// `RtlAddSIDToBoundaryDescriptor` and
/// `RtlAddIntegrityLabelToBoundaryDescriptor`: the descriptor `b` with an
/// entry of the type `ty` after the others, written whole through `put`;
/// its size. There is at most one label: a second is
/// `STATUS_DUPLICATE_OBJECTID`, before its SID is looked at (run 51923981536,
/// D1401). A label may be any SID, and a SID that is not valid is
/// `STATUS_INVALID_PARAMETER` (run 52106714478, D1417). A SID already there is
/// not added again (inferred).
pub fn add(b: &[u8], ty: u32, sid: &[u8], put: &mut dyn FnMut(usize, &[u8])) -> Result<usize, NtStatus> {
    let sid = sid::first(sid).ok_or(NtStatus::INVALID_PARAMETER)?;
    let (items, total) = (word(b, 4), word(b, 8) as usize);
    let whole = word(b, 0) == VERSION && total == b.len() && entries(b).count() == items as usize;
    if whole && ty == INTEGRITY_LABEL && entries(b).any(|(t, _)| t == ty) {
        return Err(NtStatus::DUPLICATE_OBJECTID);
    }
    if !whole {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    put(0, b);
    if entries(b).any(|e| e == (ty, sid)) {
        return Ok(total);
    }
    let new = total + entry_size(sid.len());
    if new > MAXIMUM {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    write_entry(total, ty, sid, put);
    write_header(items + 1, new, word(b, 12), put);
    Ok(new)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    fn written(f: impl Fn(&mut dyn FnMut(usize, &[u8])) -> Result<usize, NtStatus>) -> Result<Vec<u8>, NtStatus> {
        let mut b = std::vec![0xCCu8; f(&mut |_, _| {})?];
        f(&mut |o, x| b[o..o + x.len()].copy_from_slice(x))?;
        Ok(b)
    }

    const LOW: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 16, 0, 0x10, 0, 0];

    #[test]
    fn entries_are_kept_in_order() {
        let b = written(|p| create(b"a\0b\0c\0", 1, p)).unwrap();
        assert_eq!(b[..16], [1, 0, 0, 0, 1, 0, 0, 0, 32, 0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(b[16..], [1, 0, 0, 0, 14, 0, 0, 0, b'a', 0, b'b', 0, b'c', 0, 0, 0]);
        let b = written(|p| add(&b, SID, &sid::EVERYONE, p)).unwrap();
        assert_eq!((b.len(), word(&b, 4), word(&b, 36)), (56, 2, 24));
        let b = written(|p| add(&b, INTEGRITY_LABEL, &LOW, p)).unwrap();
        let all: Vec<_> = entries(&b).collect();
        assert_eq!(all, [(NAME, &b"a\0b\0c\0"[..]), (SID, &sid::EVERYONE[..]), (INTEGRITY_LABEL, &LOW[..])]);
        assert_eq!(written(|p| add(&b, SID, &sid::EVERYONE, p)).unwrap(), b, "there already");
        for sid in [LOW, sid::EVERYONE] {
            assert_eq!(written(|p| add(&b, INTEGRITY_LABEL, &sid, p)), Err(NtStatus::DUPLICATE_OBJECTID));
        }
    }

    #[test]
    fn bad_arguments_are_refused() {
        let bad = Err(NtStatus::INVALID_PARAMETER);
        assert_eq!(written(|p| create(b"", 0, p)), bad);
        assert_eq!(written(|p| create(b"abc", 0, p)), bad);
        assert_eq!(written(|p| create(b"a\0", 2, p)), bad);
        assert_eq!(written(|p| create(&[0; 0x8000], 0, p)), bad);
        let b = written(|p| create(b"a\0", 0, p)).unwrap();
        assert_eq!(written(|p| add(&b, SID, &[2; 12], p)), bad);
        assert!(written(|p| add(&b, INTEGRITY_LABEL, &sid::EVERYONE, p)).is_ok());
        assert_eq!(written(|p| add(&b[..20], SID, &sid::EVERYONE, p)), bad);
        let mut c = b.clone();
        c[20] = 0xFF;
        assert_eq!(written(|p| add(&c, SID, &sid::EVERYONE, p)), bad, "an entry past the end");
        assert_eq!(written(|p| add(&[], SID, &sid::EVERYONE, p)), bad);
    }
}
