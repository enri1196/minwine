//! Where an object's inherited access entries come from (M11, D1281):
//! `GetInheritanceSource` reads the DACL of each container above it, the
//! nearest first, and `rtl::aclinfo::came_from` tells which holds the entry.

use guest_common::ptr::{self, GuestPtr, wcslen};
use nt_types::abi::InheritedFrom;
use nt_types::{Ptr, narrow, wide};
use rtl::aclinfo::{Heir, came_from};
use rtl::secdesc::{FILE_MAPPING, KEY_MAPPING, Mapping};

use crate::aclentries::acl_at;
use crate::ansi::to_ansi;
use crate::imports::{HeapBlock, LocalBlock};
use crate::secinfo::{self, DACL, GROUP, Kind, OWNER, Parent, Part, READ_CONTROL, SACL};

const SUCCESS: u32 = 0;
const NOT_ENOUGH_MEMORY: u32 = 8;
const INVALID_PARAMETER: u32 = 87;
const PRIVILEGE_NOT_HELD: u32 = 1314;
/// `INHERITED_ACE`.
const INHERITED: u8 = 0x10;

/// The name of the container of the object `name`: a file's full path up to
/// its last part, a key's name up to its last part.
fn parent_name(name: u64, kind: Kind) -> Option<HeapBlock> {
    if kind == Kind::Nt {
        return match secinfo::file_parent(name)? {
            Parent::File(path) => Some(path),
            Parent::Key(..) => None,
        };
    }
    const SLASH: u16 = b'\\' as u16;
    let units = ptr::units(name, wcslen(name));
    let end = units.iter().rposition(|&u| u != SLASH)? + 1;
    let cut = units[..end].iter().rposition(|&u| u == SLASH)?;
    HeapBlock::from_units(units[..cut].iter().copied())
}

/// `name` in a `LocalAlloc` block, in ANSI or UTF-16.
fn copy_name(name: u64, unicode: bool) -> Option<LocalBlock> {
    let size = if unicode { 2 * (wcslen(name) as u32 + 1) } else { to_ansi(name, 0, 0) };
    let block = LocalBlock::new(size.into())?;
    if unicode {
        ptr::copy(block.addr(), name, size.into());
    } else {
        to_ansi(name, block.addr(), size);
    }
    Some(block)
}

/// The DACL of `name` as it is, in its descriptor's block.
fn with_dacl<T>(name: u64, kind: Kind, ty: u32, f: impl FnOnce(&[u8]) -> T) -> Result<Option<T>, u32> {
    let object = secinfo::open_named(name, kind, ty, READ_CONTROL)?;
    let sd = secinfo::query(&object, DACL)?;
    let dacl = secinfo::part(sd.addr(), Part::Dacl);
    if dacl == 0 { Ok(None) } else { acl_at(dacl).map(|a| Some(f(a))) }
}

/// An entry of the object's owner or group may come from a CREATOR one; the
/// object must be readable for that (inferred). An ancestor that cannot be
/// read ends the search there (inferred): the entries not yet found keep
/// `GenerationGap` -1, Learn's value for an ancestor that cannot be
/// determined. Only the DACL can be asked for: a SACL needs
/// `SeSecurityPrivilege`, as in `GetNamedSecurityInfo`.
#[allow(clippy::too_many_arguments)]
fn source(name: u64, ty: u32, info: u32, container: bool, acl: Ptr, mapping: Ptr, out: Ptr, unicode: bool) -> u32 {
    if name == 0 || acl == 0 || out == 0 {
        return INVALID_PARAMETER;
    }
    let kind = match secinfo::kind_of(ty, true) {
        Ok(kind) => kind,
        Err(e) => return e,
    };
    match info {
        DACL => {}
        SACL => return PRIVILEGE_NOT_HELD,
        _ => return INVALID_PARAMETER,
    }
    let acl = match acl_at(wide(acl)) {
        Ok(a) if rtl::acl::valid(a) => a,
        Ok(_) => return rtl::acl::Error::InvalidAcl.win32(),
        Err(e) => return e,
    };
    let mapping = if mapping == 0 {
        if kind == Kind::Key { KEY_MAPPING } else { FILE_MAPPING }
    } else {
        let word = |i: usize| GuestPtr::<u32>::new(wide(mapping)).add(i).read();
        Mapping { read: word(0), write: word(1), execute: word(2), all: word(3) }
    };
    let aces = || rtl::acl::entries(acl).filter_map(Result::ok).map(|(_, ace)| ace).enumerate();
    let slot = |i: usize| GuestPtr::<InheritedFrom>::new(wide(out)).add(i);
    let mut left = 0;
    for (i, ace) in aces() {
        let inherited = ace[1] & INHERITED != 0;
        left += usize::from(inherited);
        slot(i).write(InheritedFrom { generation_gap: if inherited { -1 } else { 0 }, ..Default::default() });
    }
    let sd = secinfo::open_named(name, kind, ty, READ_CONTROL).and_then(|o| secinfo::query(&o, OWNER | GROUP)).ok();
    let part = |p: Part| sd.as_ref().and_then(|b| secinfo::read_sid_part(b.addr(), p));
    let (owner, group) = (part(Part::Owner), part(Part::Group));
    let heir = Heir {
        container,
        mapping: &mapping,
        owner: owner.as_ref().map(|s| &s.0[..s.1]),
        group: group.as_ref().map(|s| &s.0[..s.1]),
    };
    let mut above = parent_name(name, kind);
    let mut gap = 1;
    while let Some(at) = above.filter(|_| left != 0) {
        let found = with_dacl(at.addr(), kind, ty, |dacl| {
            for (i, ace) in aces() {
                let open = slot(i).read().generation_gap == -1;
                if !open || !came_from(ace, dacl, gap, &heir) {
                    continue;
                }
                let Some(name) = copy_name(at.addr(), unicode) else { return Err(NOT_ENOUGH_MEMORY) };
                let ancestor_name = narrow(name.into_raw());
                slot(i).write(InheritedFrom { generation_gap: gap as i32, ancestor_name, ..Default::default() });
                left -= 1;
            }
            Ok(())
        });
        match found {
            Ok(Some(Err(e))) => {
                free(out, aces().count());
                return e;
            }
            Ok(_) => {}
            Err(_) => break,
        }
        above = parent_name(at.addr(), kind);
        gap += 1;
    }
    SUCCESS
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn GetInheritanceSourceW(
    name: Ptr,
    ty: u32,
    info: u32,
    container: u32,
    _guids: Ptr,
    _guid_count: u32,
    acl: Ptr,
    _functions: Ptr,
    mapping: Ptr,
    out: Ptr,
) -> u32 {
    source(wide(name), ty, info, container != 0, acl, mapping, out, true)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn GetInheritanceSourceA(
    name: Ptr,
    ty: u32,
    info: u32,
    container: u32,
    _guids: Ptr,
    _guid_count: u32,
    acl: Ptr,
    _functions: Ptr,
    mapping: Ptr,
    out: Ptr,
) -> u32 {
    let Some(name) = crate::Wide::from_ansi(wide(name)) else { return NOT_ENOUGH_MEMORY };
    source(name.ptr(), ty, info, container != 0, acl, mapping, out, false)
}

fn free(array: Ptr, count: usize) {
    for i in 0..count {
        let slot = GuestPtr::<InheritedFrom>::new(wide(array)).add(i);
        let from = slot.read();
        if from.ancestor_name != 0 {
            drop(LocalBlock::from_raw(wide(from.ancestor_name)));
            slot.write(InheritedFrom { ancestor_name: 0, ..from });
        }
    }
}

/// The names only: the array is the caller's (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn FreeInheritedFromArray(array: Ptr, count: u16, _functions: Ptr) -> u32 {
    if array == 0 && count != 0 {
        return INVALID_PARAMETER;
    }
    free(array, count.into());
    SUCCESS
}
