//! Where an object's inherited access entries come from (M11, D1281):
//! `GetInheritanceSource` reads the DACL of each container above it, the
//! nearest first, and `rtl::aclinfo::came_from` tells which holds the entry.

use alloc::vec::Vec;

use nt_types::Ptr;
use nt_types::abi::{Guid, InheritedFrom};
use rtl::aclinfo::{Heir, came_from};
use rtl::descriptor::{DACL, GROUP, OWNER, SACL};
use rtl::secdesc::Mapping;

use crate::descriptor::{AclCopy, sid_bytes};
use crate::error::{self, Win32};
use crate::imports::{LocalBlock, ProcessHeap};
use crate::object::{self, Kind, ObjectType, READ_CONTROL, open_named, readable};
use crate::ptr::{self, Acl, GenericMapping, GuestPtr, GuestSlice};
use crate::store;

/// The container's `name` (with its NUL) in a `LocalAlloc` block. A
/// directory's ends with a backslash, as Windows' dialogs show it: run
/// 52106714478 had another end than the directory's name (D1417), run
/// 52150693778 this one (D1421).
fn copy_name(name: &[u16], kind: Kind) -> Result<LocalBlock, Win32> {
    const SLASH: u16 = b'\\' as u16;
    let mut v = store::copy_units(name)?;
    if kind == Kind::Nt && !v.ends_with(&[SLASH, 0]) {
        v.pop();
        v.try_reserve(2).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        v.extend([SLASH, 0]);
    }
    store::local(&v)
}

/// What is known of an entry: `GenerationGap`, and the ancestor's name once it
/// is found.
struct Source {
    gap: i32,
    name: Option<LocalBlock>,
}

impl Source {
    /// Learn's value for an ancestor that cannot be determined.
    const UNKNOWN: i32 = -1;
}

struct Question {
    name: store::Units,
    ty: ObjectType,
    kind: Kind,
    container: bool,
    acl: AclCopy,
    mapping: Mapping,
}

impl Question {
    /// The DACL of the object `name` as it is, `None` for one that has none.
    fn dacl(&self, name: &[u16]) -> Result<Option<AclCopy>, Win32> {
        let sd = open_named(name, self.ty, READ_CONTROL)?.query(DACL)?;
        let dacl = sd.dacl();
        if dacl.is_null() { Ok(None) } else { AclCopy::sized(dacl).map(Some) }
    }

    /// How many entries the ACL has.
    fn aces(&self) -> usize {
        rtl::acl::entries(self.acl.bytes()).filter(Result::is_ok).count()
    }

    /// The source of each entry of the ACL. An entry of the object's owner or
    /// group may come from a CREATOR one; the object must be readable for that
    /// (inferred), and it must be there (native run 52146788941, D1421). An ancestor that cannot be read ends the search there
    /// (inferred): the entries not yet found stay [`Source::UNKNOWN`].
    fn answer(&self) -> Result<Vec<Source, ProcessHeap>, Win32> {
        /// `INHERITED_ACE`.
        const INHERITED: u8 = 0x10;
        let aces = || rtl::acl::entries(self.acl.bytes()).filter_map(Result::ok).map(|(_, ace)| ace);
        let mut found: Vec<Source, ProcessHeap> = Vec::new_in(ProcessHeap::new());
        found.try_reserve_exact(self.aces()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        found.extend(
            aces().map(|ace| Source { gap: if ace[1] & INHERITED != 0 { Source::UNKNOWN } else { 0 }, name: None }),
        );
        let object = match open_named(&self.name, self.ty, READ_CONTROL) {
            Err(Win32::ACCESS_DENIED) => None,
            object => readable(object?.query(OWNER | GROUP))?,
        };
        let owner = object.as_ref().and_then(|d| d.owner());
        let group = object.as_ref().and_then(|d| d.group());
        let heir = Heir {
            container: self.container,
            mapping: &self.mapping,
            owner: owner.as_ref().map(sid_bytes),
            group: group.as_ref().map(sid_bytes),
        };
        let mut above = object::parent(&self.name, self.kind)?;
        for gap in 1.. {
            let Some(name) = above.filter(|_| found.iter().any(|s| s.gap == Source::UNKNOWN)) else { break };
            let Some(dacl) = readable(self.dacl(&name))? else { break };
            if let Some(dacl) = dacl {
                for (ace, source) in aces().zip(&mut found) {
                    if source.gap == Source::UNKNOWN && came_from(ace, dacl.bytes(), gap, &heir) {
                        *source = Source { gap: gap as i32, name: Some(copy_name(&name, self.kind)?) };
                    }
                }
            }
            above = object::parent(&name, self.kind)?;
        }
        Ok(found)
    }
}

/// Only the DACL can be asked for: a SACL needs `SeSecurityPrivilege`, as in
/// `GetNamedSecurityInfo`. The program's array has every entry as unknown until
/// all of them are found, and after an error (native run 52146788941, D1421).
fn source(
    name: GuestPtr<u16>,
    ty: ObjectType,
    info: u32,
    container: bool,
    acl: GuestPtr<Acl>,
    mapping: GuestPtr<GenericMapping>,
    out: GuestPtr<InheritedFrom>,
) -> Result<(), Win32> {
    if name.is_null() || acl.is_null() || out.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let kind = ty.kind(true)?;
    match info {
        DACL => {}
        SACL => return Err(error::PRIVILEGE_NOT_HELD),
        _ => return Err(Win32::INVALID_PARAMETER),
    }
    let acl = AclCopy::sized(acl)?;
    if !rtl::acl::valid(acl.bytes()) {
        return Err(Win32(rtl::acl::Error::InvalidAcl.win32()));
    }
    let mapping = if mapping.is_null() {
        *kind.mapping()
    } else {
        let GenericMapping { read, write, execute, all } = mapping.read();
        Mapping { read, write, execute, all }
    };
    let question = Question { name: object::name(name.into())?, ty, kind, container, acl, mapping };
    for i in 0..question.aces() {
        out.add(i).write(InheritedFrom { generation_gap: Source::UNKNOWN, ..Default::default() });
    }
    for (i, s) in question.answer()?.into_iter().enumerate() {
        let ancestor_name = s.name.map_or(GuestPtr::null(), ptr::block_given::<_, u16>).arg();
        out.add(i).write(InheritedFrom { generation_gap: s.gap, ancestor_name, ..Default::default() });
    }
    Ok(())
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn GetInheritanceSourceW(
    name: GuestPtr<u16>,
    ty: ObjectType,
    info: u32,
    container: u32,
    _guids: GuestPtr<GuestPtr<Guid>>,
    _guid_count: u32,
    acl: GuestPtr<Acl>,
    _functions: Ptr, // raw-address: reserved (Learn), not read
    mapping: GuestPtr<GenericMapping>,
    out: GuestPtr<InheritedFrom>,
) -> Win32 {
    source(name, ty, info, container != 0, acl, mapping, out).into()
}

/// Windows has only the UTF-16 form (run 52106714478, D1417).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn GetInheritanceSourceA(
    _name: GuestPtr<u8>,
    _ty: ObjectType,
    _info: u32,
    _container: u32,
    _guids: GuestPtr<GuestPtr<Guid>>,
    _guid_count: u32,
    _acl: GuestPtr<Acl>,
    _functions: Ptr, // raw-address: reserved (Learn), not read
    _mapping: GuestPtr<GenericMapping>,
    _out: GuestPtr<InheritedFrom>,
) -> Win32 {
    Win32::CALL_NOT_IMPLEMENTED
}

/// The names only: the array is the caller's (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn FreeInheritedFromArray(array: GuestPtr<InheritedFrom>, count: u16, _functions: Ptr) -> Win32 {
    if array.is_null() && count != 0 {
        return Win32::INVALID_PARAMETER;
    }
    for slot in GuestSlice::new(array, count.into()).chunks(1) {
        let from = slot.get(0);
        if from.ancestor_name != 0 {
            slot.set(0, InheritedFrom { ancestor_name: 0, ..from });
            drop(LocalBlock::from_raw(nt_types::wide(from.ancestor_name))); // raw-address: nt_types' structures hold addresses
        }
    }
    Win32::SUCCESS
}
