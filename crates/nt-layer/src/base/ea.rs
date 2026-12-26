//! The extended attributes of a file (D1301): `NtQueryEaFile`, `NtSetEaFile`
//! and `NtCreateFile`'s list.
//!
//! A file's list is kept in the user xattr `user.minwine.ea`, each entry its
//! flags, the two lengths, the name with its NUL and the value, as MS-FSCC
//! 2.4.16 lays `FILE_FULL_EA_INFORMATION` out without `NextEntryOffset`. The
//! host's file system bounds what fits (ext4: about 4 KiB): more is
//! `STATUS_EA_TOO_LARGE` (`limit ea-size`).

use std::fs::File;
use std::os::fd::AsFd;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use guest_mem::GuestPtr;
use nt_abi::base::QueryEa;
use nt_abi::{IoStatusBlock, NtReply};
use nt_types::file::access::{FILE_READ_EA, FILE_WRITE_EA};
use nt_types::file::created::FILE_SUPERSEDED;
use nt_types::{Handle, NtStatus};

use crate::handles::FileObject;
use crate::{NtLayer, Object};

/// `FILE_NEED_EA`: a program that does not know extended attributes must not
/// open the file.
const NEED_EA: u8 = 0x80;
/// The characters no name has (MS-FSCC 2.4.16), besides those below the space.
const NOT_IN_NAMES: &[u8] = b"\\/:*?\"<>|,+=[];";
/// The most a file's entries take together (`EaSize` is told in 16 bits).
const MAX_SIZE: usize = 0xFFFF;
/// An entry's fixed part: `NextEntryOffset`, `Flags`, `EaNameLength` and
/// `EaValueLength`; and that of a `FILE_GET_EA_INFORMATION`.
const HEAD: usize = 8;
const NAME_HEAD: usize = 5;

/// One extended attribute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ea {
    flags: u8,
    /// In upper case, as names are kept (inferred: they compare without
    /// case).
    name: Vec<u8>,
    value: Vec<u8>,
}

impl Ea {
    /// What it takes in a list of `FILE_FULL_EA_INFORMATION` entries, whose
    /// next one is at a multiple of four.
    fn listed(&self) -> usize {
        (HEAD + self.name.len() + 1 + self.value.len()).next_multiple_of(4)
    }
}

/// What is wrong with a list, and the offset of the entry it is wrong in.
type Wrong = (NtStatus, u32);

fn name_of(bytes: &[u8]) -> Option<Vec<u8>> {
    let good = !bytes.is_empty() && bytes.iter().all(|c| *c >= 0x20 && !NOT_IN_NAMES.contains(c));
    good.then(|| bytes.to_ascii_uppercase())
}

/// The entries of a chain, whose first member is `NextEntryOffset`: `entry`
/// makes one of an entry's bytes (as far as the list goes) and says how long
/// it was. The next one begins behind it, at a multiple of four (Learn,
/// `IoCheckEaBufferValidity`).
fn chain<T>(list: &[u8], entry: impl Fn(&[u8]) -> Result<(T, usize), NtStatus>) -> Result<Vec<T>, Wrong> {
    let (mut all, mut at) = (Vec::new(), 0);
    loop {
        let bad = |s| (s, at as u32);
        let rest = list.get(at..).filter(|r| r.len() >= 4).ok_or(bad(NtStatus::EA_LIST_INCONSISTENT))?;
        let (one, size) = entry(rest).map_err(bad)?;
        all.push(one);
        let next = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        if next == 0 {
            return Ok(all);
        }
        if !next.is_multiple_of(4) || next < size {
            return Err(bad(NtStatus::EA_LIST_INCONSISTENT));
        }
        at += next;
    }
}

/// The entries of a `FILE_FULL_EA_INFORMATION` list.
pub(crate) fn list(bytes: &[u8]) -> Result<Vec<Ea>, Wrong> {
    chain(bytes, |b| {
        let wrong = NtStatus::EA_LIST_INCONSISTENT;
        let [_, _, _, _, flags, name, low, high, ..] = *b else { return Err(wrong) };
        let (name, value) = (usize::from(name), usize::from(u16::from_le_bytes([low, high])));
        let size = HEAD + name + 1 + value;
        if b.len() < size || b[HEAD + name] != 0 {
            return Err(wrong);
        }
        let name = name_of(&b[HEAD..HEAD + name]).filter(|_| flags & !NEED_EA == 0);
        let name = name.ok_or(NtStatus::INVALID_EA_NAME)?;
        Ok((Ea { flags, name, value: b[size - value..size].to_vec() }, size))
    })
}

/// The names of a `FILE_GET_EA_INFORMATION` list.
fn names(bytes: &[u8]) -> Result<Vec<Vec<u8>>, Wrong> {
    chain(bytes, |b| {
        let wrong = NtStatus::EA_LIST_INCONSISTENT;
        let name = usize::from(*b.get(4).ok_or(wrong)?);
        let size = NAME_HEAD + name + 1;
        if b.len() < size || b[size - 1] != 0 {
            return Err(wrong);
        }
        Ok((name_of(&b[NAME_HEAD..size - 1]).ok_or(NtStatus::INVALID_EA_NAME)?, size))
    })
}

/// The entries kept for `file`. What another program left there that is none
/// ends the list.
fn load(file: &File) -> Vec<Ea> {
    let kept = sys::fs::ea_xattr(file.as_fd()).unwrap_or_default();
    let mut rest = kept.as_slice();
    let mut all = Vec::new();
    while let [flags, name, low, high, tail @ ..] = rest {
        let (name, value) = (usize::from(*name), usize::from(u16::from_le_bytes([*low, *high])));
        let Some((entry, tail)) = tail.split_at_checked(name + 1 + value) else { break };
        all.push(Ea { flags: *flags, name: entry[..name].to_vec(), value: entry[name + 1..].to_vec() });
        rest = tail;
    }
    all
}

/// Keep `all` for `file`.
fn store(file: &File, all: &[Ea]) -> Result<(), NtStatus> {
    const E2BIG: i32 = 7;
    const ENOSPC: i32 = 28;
    const ERANGE: i32 = 34;
    const ENOTSUP: i32 = 95;
    if size_of(all) as usize > MAX_SIZE {
        return Err(NtStatus::EA_TOO_LARGE);
    }
    let mut kept = Vec::new();
    for e in all {
        kept.extend([e.flags, e.name.len() as u8]);
        kept.extend((e.value.len() as u16).to_le_bytes());
        kept.extend_from_slice(&e.name);
        kept.push(0);
        kept.extend_from_slice(&e.value);
    }
    sys::fs::set_ea_xattr(file.as_fd(), &kept).map_err(|e| match e.raw_os_error() {
        Some(E2BIG | ENOSPC | ERANGE) => NtStatus::EA_TOO_LARGE,
        Some(ENOTSUP) => NtStatus::EAS_NOT_SUPPORTED,
        _ => crate::files::io_status(&e),
    })
}

/// `EaSize` of `all`: 0x28 for two entries of 0x11 and 0x13 bytes in run
/// 51923981536 (D1331). That it is the length of their whole list, and not the
/// bytes behind a length of four, is inferred.
fn size_of(all: &[Ea]) -> u32 {
    all.iter().map(Ea::listed).sum::<usize>() as u32
}

/// `EaSize` of the file `f`.
pub(crate) fn size(f: &FileObject) -> u32 {
    size_of(&load(&f.file))
}

/// Does an entry of `file` need a program that knows extended attributes?
pub(crate) fn needs_knowledge(file: &File) -> bool {
    load(file).iter().any(|e| e.flags & NEED_EA != 0)
}

/// Put `new` into `all` by name: an entry without a value takes the one of its
/// name away (MS-FSCC 2.4.16).
fn merge(all: &mut Vec<Ea>, new: Vec<Ea>) {
    for e in new {
        let old = all.iter().position(|o| o.name == e.name);
        match (old, e.value.is_empty()) {
            (Some(i), true) => drop(all.remove(i)),
            (Some(i), false) => all[i] = e,
            (None, true) => {}
            (None, false) => all.push(e),
        }
    }
}

/// `file` was made, or its contents were replaced (`information`), with
/// `list`: a file superseded or overwritten has only the attributes given
/// with it (Learn, `NtCreateFile`).
pub(crate) fn made(file: &File, information: u64, list: Option<&[Ea]>) -> Result<(), NtStatus> {
    let mut all = Vec::new();
    merge(&mut all, list.unwrap_or_default().to_vec());
    let replaced = information == FILE_SUPERSEDED || information == nt_types::file::created::FILE_OVERWRITTEN;
    if all.is_empty() && !(replaced && !load(file).is_empty()) {
        return Ok(());
    }
    store(file, &all)
}

/// The file of the drives behind `h`, whose handle needs `needed`.
fn file_of(b: &NtLayer, h: Handle, needed: u32) -> Result<Arc<FileObject>, NtStatus> {
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let e = b.handles.get(h)?;
    let f = match &e.object {
        Object::File(f) => f.clone(),
        Object::NullDevice(_) | Object::NamedPipeRoot(_) | Object::CngDevice(_) | Object::Console(_) => {
            return Err(NtStatus::INVALID_DEVICE_REQUEST);
        }
        _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
    };
    if e.access.0 & needed != needed {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let of_drives = matches!(f.nt_path(), crate::vfs::NtPath::File { .. }) && f.pipe.is_none();
    if of_drives { Ok(f) } else { Err(NtStatus::INVALID_DEVICE_REQUEST) }
}

/// `NtSetEaFile`. For a list that is wrong, `Information` is the offset of the
/// entry at fault (Learn).
pub(super) fn set(
    b: &NtLayer,
    h: Handle,
    io_status: GuestPtr<IoStatusBlock>,
    bytes: &[u8],
) -> Result<NtReply, NtStatus> {
    let f = file_of(b, h, FILE_WRITE_EA)?;
    let new = match list(bytes) {
        Ok(new) => new,
        Err((s, at)) => return Ok(NtReply::io(s, at.into(), io_status)),
    };
    if f.overlay {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let _io = f.io.lock().unwrap_or_else(|p| p.into_inner());
    let mut all = load(&f.file);
    merge(&mut all, new);
    store(&f.file, &all)?;
    Ok(NtReply::io(NtStatus::SUCCESS, 0, io_status))
}

/// `NtQueryEaFile`: the entries of the names asked for, else those from
/// `index`, else those behind the last ones this file object gave. Whole
/// entries only.
pub(super) fn query(b: &NtLayer, q: &QueryEa) -> Result<NtReply, NtStatus> {
    let f = file_of(b, q.file, FILE_READ_EA)?;
    let fail = |s: NtStatus, at: u32| Ok(NtReply::io(s, at.into(), q.io_status));
    let all = load(&f.file);
    let asked = if q.names.is_empty() {
        None
    } else {
        match names(&q.names) {
            Ok(names) => Some(names),
            Err((s, at)) => return fail(s, at),
        }
    };
    if all.is_empty() {
        return fail(NtStatus::NO_EAS_ON_FILE, 0);
    }
    let by_scan = asked.is_none();
    let (from, wanted) = match asked {
        // A name the file has not is given back without a value (inferred).
        Some(names) => {
            let find = |name: Vec<u8>| {
                let has = all.iter().find(|e| e.name == name).cloned();
                has.unwrap_or(Ea { flags: 0, name, value: Vec::new() })
            };
            (0, names.into_iter().map(find).collect())
        }
        None => {
            let from = match q.index {
                Some(i) if i == 0 || i as usize > all.len() + 1 => return fail(NtStatus::NONEXISTENT_EA_ENTRY, 0),
                Some(i) => i as usize - 1,
                None if q.restart => 0,
                None => f.ea_scan.load(Ordering::Relaxed) as usize,
            };
            if from >= all.len() {
                return fail(NtStatus::NO_MORE_EAS, 0);
            }
            (from, all[from..].to_vec())
        }
    };
    let take = if q.single { 1 } else { wanted.len() };
    let mut out: Vec<u8> = Vec::new();
    let (mut last, mut given) = (0, 0);
    for e in &wanted[..take] {
        let at = out.len().next_multiple_of(4);
        let size = HEAD + e.name.len() + 1 + e.value.len();
        if at + size > q.length as usize {
            break;
        }
        if given != 0 {
            out.splice(last..last + 4, ((at - last) as u32).to_le_bytes());
        }
        out.resize(at, 0);
        out.extend([0, 0, 0, 0, e.flags, e.name.len() as u8]);
        out.extend((e.value.len() as u16).to_le_bytes());
        out.extend_from_slice(&e.name);
        out.push(0);
        out.extend_from_slice(&e.value);
        (last, given) = (at, given + 1);
    }
    if by_scan {
        f.ea_scan.store((from + given) as u32, Ordering::Relaxed);
    }
    let status = match given {
        0 => return fail(NtStatus::BUFFER_TOO_SMALL, 0),
        n if n < take => NtStatus::BUFFER_OVERFLOW,
        _ => NtStatus::SUCCESS,
    };
    Ok(NtReply::io_data(status, q.buffer, out, q.io_status))
}
