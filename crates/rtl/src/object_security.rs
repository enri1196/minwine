//! Security descriptors of a resource manager's objects (D1273): what
//! `RtlNewSecurityObjectEx`, `RtlSetSecurityObjectEx`,
//! `RtlConvertToAutoInheritSecurityObject` and `RtlQuerySecurityObject`
//! build, by Learn's `CreatePrivateObjectSecurityEx`,
//! `SetPrivateObjectSecurityEx` and
//! `ConvertToAutoInheritPrivateObjectSecurity` pages, "DACL for a New
//! Object" and "SACL for a New Object".
//!
//! Every result is a self-relative descriptor written through
//! `put(offset, bytes)`; a `put` that keeps nothing measures it.

use nt_types::NtStatus;
use nt_types::abi::{AccessAllowedAce, AceHeader, Acl, Plain, SecurityDescriptorRelative as Header};

use crate::acl::{self, Ace, Error, SE_DACL_DEFAULTED, SE_DACL_PRESENT, SE_GROUP_DEFAULTED, SE_OWNER_DEFAULTED};
use crate::acl::{SE_SACL_DEFAULTED, SE_SACL_PRESENT};
use crate::descriptor::{self, Parts, sacl_kind};
use crate::descriptor::{SE_DACL_AUTO_INHERIT_REQ, SE_DACL_AUTO_INHERITED, SE_DACL_PROTECTED};
use crate::descriptor::{SE_SACL_AUTO_INHERIT_REQ, SE_SACL_AUTO_INHERITED, SE_SACL_PROTECTED};
use crate::secdesc::{CONTAINER_INHERIT, Creator, INHERIT_ONLY, INHERITED_ACE, Mapping, OBJECT_INHERIT};
use crate::secdesc::{creator, map_generic, passes_down};
use crate::sid;

/// `SEF_*` (`winnt.h`).
pub const DACL_AUTO_INHERIT: u32 = 0x01;
pub const SACL_AUTO_INHERIT: u32 = 0x02;
pub const DEFAULT_DESCRIPTOR_FOR_OBJECT: u32 = 0x04;
pub const AVOID_PRIVILEGE_CHECK: u32 = 0x08;
pub const AVOID_OWNER_CHECK: u32 = 0x10;
pub const DEFAULT_OWNER_FROM_PARENT: u32 = 0x20;
pub const DEFAULT_GROUP_FROM_PARENT: u32 = 0x40;
pub const MACL_NO_WRITE_UP: u32 = 0x100;
pub const MACL_NO_READ_UP: u32 = 0x200;
pub const MACL_NO_EXECUTE_UP: u32 = 0x400;
pub const AVOID_OWNER_RESTRICTION: u32 = 0x1000;
/// The rights that are generic ones.
const GENERIC: u32 = 0xF000_0000;
/// The flags that say where an entry is inherited.
const PROPAGATION: u8 = 0x0F;

/// `Debug` for the types that hold functions.
macro_rules! opaque_debug {
    ($($t:ident),*) => { $(
        impl core::fmt::Debug for $t<'_> {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.debug_struct(stringify!($t)).finish_non_exhaustive()
            }
        }
    )* };
}

opaque_debug!(Writer, Child, New, Set);

/// An ACL being written: its entries after its header.
pub struct Writer<'p> {
    put: &'p mut dyn FnMut(usize, &[u8]),
    base: usize,
    /// The bytes so far, from `base`.
    at: usize,
    count: u16,
    revision: u8,
}

impl<'p> Writer<'p> {
    /// An ACL at `base` of what `put` writes.
    pub fn new(base: usize, put: &'p mut dyn FnMut(usize, &[u8])) -> Writer<'p> {
        Writer { put, base, at: Acl::SIZE, count: 0, revision: acl::MIN_ACL_REVISION as u8 }
    }

    pub fn count(&self) -> u16 {
        self.count
    }

    fn grown(&mut self, size: usize) -> Result<(), Error> {
        self.at += size;
        self.count = self.count.checked_add(1).ok_or(Error::InvalidAcl)?;
        if self.at > usize::from(u16::MAX) { Err(Error::InvalidAcl) } else { Ok(()) }
    }

    pub fn ace(&mut self, ace: &Ace) -> Result<(), Error> {
        let start = self.base + self.at;
        let size = ace.write(&mut |o, b| (self.put)(start + o, b))?;
        self.grown(size)
    }

    /// The entry `ace` with these flags, this mask and, if one is given,
    /// this SID in place of its own. One that `reached` the type of object it
    /// is inherited by no longer names it, and is a plain entry (run
    /// 52106714478, D1417) unless it names an object type besides (inferred).
    fn rewritten(&mut self, ace: &[u8], flags: u8, mask: u32, sid: Option<&[u8]>, reached: bool) -> Result<(), Error> {
        let (Some(at), Some(own)) = (acl::sid_offset(ace), acl::sid_of(ace)) else { return Err(Error::InvalidAcl) };
        let sid = sid.unwrap_or(own);
        let only_type = acl::OBJECT_TYPE_PRESENT.to_le_bytes();
        let (ace_type, object) = match inherited_type(ace).filter(|_| reached) {
            None => (ace[0], [&ace[AccessAllowedAce::SIZE..at], &[]]),
            Some(_) if at == 44 => (ace[0], [&only_type[..], &ace[12..28]]),
            Some(_) => (acl::plain_type(ace[0]), [&[][..]; 2]),
        };
        let tail = &ace[at + own.len()..];
        let size = AccessAllowedAce::SIZE + object[0].len() + object[1].len() + sid.len() + tail.len();
        let ace_size = u16::try_from(size).map_err(|_| Error::InvalidAcl)?;
        let mut head = [0u8; AceHeader::SIZE];
        AceHeader { ace_type, ace_flags: flags, ace_size }.write_to(&mut head);
        let mut to = self.base + self.at;
        for part in [&head[..], &mask.to_le_bytes(), object[0], object[1], sid, tail] {
            (self.put)(to, part);
            to += part.len();
        }
        self.grown(size)
    }

    /// The entry as it is, but for its flags.
    fn copied(&mut self, ace: &[u8], flags: u8) -> Result<(), Error> {
        let at = self.base + self.at;
        (self.put)(at, ace);
        (self.put)(at + 1, &[flags]);
        self.grown(ace.len())
    }

    /// The source `acl`'s revision, which its entries may need.
    fn revision_of(&mut self, acl: &[u8]) {
        self.revision = self.revision.max(acl.first().copied().unwrap_or(0));
    }

    /// Be no smaller than the list `acl`, whose room behind its entries Windows keeps
    /// (run A42).
    fn room_of(&mut self, acl: &[u8]) {
        let size = acl::header(acl).map_or(0, |h| h.acl_size.into());
        while self.at < size {
            let n = (size - self.at).min(64);
            (self.put)(self.base + self.at, &[0; 64][..n]);
            self.at += n;
        }
    }

    /// Write the header; the ACL's size.
    pub fn finish(self) -> Result<usize, Error> {
        let acl_size = u16::try_from(self.at).map_err(|_| Error::InvalidAcl)?;
        let mut h = [0u8; Acl::SIZE];
        Acl { acl_revision: self.revision, acl_size, ace_count: self.count, ..Acl::default() }.write_to(&mut h);
        (self.put)(self.base, &h);
        Ok(self.at)
    }
}

/// The object a list is made for.
#[derive(Clone, Copy)]
pub struct Child<'a> {
    pub container: bool,
    pub mapping: &'a Mapping,
    /// Is a GUID one of the object's types?
    pub is_type: &'a dyn Fn(&[u8]) -> bool,
    /// Whom the creator SIDs stand for.
    pub owner: Option<&'a [u8]>,
    pub group: Option<&'a [u8]>,
}

impl<'a> Child<'a> {
    fn stands_for(&self, ace: &[u8]) -> Option<&'a [u8]> {
        match creator(acl::sid_of(ace)?)? {
            Creator::Owner => self.owner,
            Creator::Group => self.group,
        }
    }
}

fn mask_of(ace: &[u8]) -> u32 {
    ace.get(4..).and_then(|b| b.first_chunk()).map_or(0, |b| u32::from_le_bytes(*b))
}

/// The GUID of the type of object an entry is inherited by, if it names one.
fn inherited_type(ace: &[u8]) -> Option<&[u8]> {
    let flags = u32::from(*ace.get(8).filter(|_| acl::is_object(ace[0]))?);
    let at = if flags & acl::OBJECT_TYPE_PRESENT != 0 { 28 } else { 12 };
    ace.get(at..at + 16).filter(|_| flags & acl::INHERITED_OBJECT_TYPE_PRESENT != 0)
}

/// Add what `parent` passes down to `child`, each entry with `mark`
/// (`INHERITED_ACE`, or 0 without automatic inheritance), as
/// `secdesc::inherit` does for the plain types. An object entry inherited
/// by another type of object goes to a container for its own children only.
/// Returns whether an entry was one for the child's own type.
fn pass_down(w: &mut Writer, parent: &[u8], child: &Child, mark: u8) -> Result<bool, Error> {
    let mut specific = false;
    for e in acl::entries(parent) {
        let (_, ace) = e?;
        let Some((mut effective, mut onward)) = passes_down(ace[1], child.container) else { continue };
        if let Some(t) = inherited_type(ace) {
            if (child.is_type)(t) {
                specific |= effective;
            } else {
                effective = false;
                if !child.container || onward == 0 {
                    continue;
                }
            }
        }
        w.revision_of(parent);
        let mask = mask_of(ace);
        let own = ace[1] & !(PROPAGATION | INHERITED_ACE) | mark;
        let sid = child.stands_for(ace);
        if effective && (mask & GENERIC != 0 || sid.is_some() || onward == 0) {
            w.rewritten(ace, own, map_generic(mask, child.mapping), sid, true)?;
            if onward == 0 {
                continue;
            }
            effective = false;
        }
        onward |= if effective { 0 } else { INHERIT_ONLY };
        w.rewritten(ace, own | onward, mask, None, false)?;
    }
    Ok(specific)
}

/// Add the entries of `list` that `keep(type, flags)` takes, as they are
/// set on the object `child` itself: generic rights are mapped and creator
/// SIDs replaced, an entry with either that is also inheritable staying as
/// an inherit-only one besides. `clear` are flags to turn off.
fn assign(
    w: &mut Writer,
    list: Option<&[u8]>,
    child: &Child,
    clear: u8,
    keep: &dyn Fn(u8, u8) -> bool,
) -> Result<(), Error> {
    let Some(list) = list else { return Ok(()) };
    w.revision_of(list);
    for e in acl::entries(list) {
        let (_, ace) = e?;
        if !keep(ace[0], ace[1]) {
            continue;
        }
        let flags = ace[1] & !clear;
        let mask = mask_of(ace);
        let sid = child.stands_for(ace);
        if flags & INHERIT_ONLY != 0 || (mask & GENERIC == 0 && sid.is_none()) {
            w.copied(ace, flags)?;
            continue;
        }
        w.rewritten(ace, flags & !PROPAGATION, map_generic(mask, child.mapping), sid, false)?;
        if child.container && flags & (OBJECT_INHERIT | CONTAINER_INHERIT) != 0 {
            w.copied(ace, flags | INHERIT_ONLY)?;
        }
    }
    Ok(())
}

/// What a token gives a new object.
#[derive(Clone, Copy, Debug, Default)]
pub struct Token<'a> {
    pub owner: Option<&'a [u8]>,
    pub group: Option<&'a [u8]>,
    pub dacl: Option<&'a [u8]>,
    /// The integrity level's SID.
    pub label: Option<&'a [u8]>,
}

/// `RtlNewSecurityObjectEx`'s arguments.
#[derive(Clone, Copy)]
pub struct New<'a> {
    pub parent: Option<Parts<'a>>,
    pub creator: Option<Parts<'a>>,
    pub container: bool,
    pub mapping: &'a Mapping,
    pub is_type: &'a dyn Fn(&[u8]) -> bool,
    /// `SEF_*`; one that is none is ignored (run 52106714478, D1417).
    pub flags: u32,
    pub token: Option<Token<'a>>,
    /// May the token's client own an object as this SID?
    pub may_own: &'a dyn Fn(&[u8]) -> bool,
    /// Has the token `SeSecurityPrivilege` enabled?
    /// The error when that cannot be told is the call's.
    pub may_audit: &'a dyn Fn() -> Result<bool, NtStatus>,
}

fn status(e: Error) -> NtStatus {
    NtStatus(e.status())
}

/// The owner check of both functions: `may_own` asks the token.
fn check_owner(token: bool, may_own: &dyn Fn(&[u8]) -> bool, owner: &[u8]) -> Result<(), NtStatus> {
    if !token {
        Err(NtStatus::NO_TOKEN)
    } else if may_own(owner) {
        Ok(())
    } else {
        Err(NtStatus::INVALID_OWNER)
    }
}

/// The new object's owner or group: the creator's, else the parent's when
/// `inherit` says so, else the token's. None, or one that is not valid, is
/// `missing`.
fn pick<'a>(
    own: Option<&'a [u8]>,
    inherit: bool,
    parent: Option<&'a [u8]>,
    token: Option<Option<&'a [u8]>>,
    missing: NtStatus,
) -> Result<&'a [u8], NtStatus> {
    let s = match own {
        Some(s) => Some(s),
        None if inherit => parent,
        None => token.ok_or(NtStatus::NO_TOKEN)?,
    };
    s.and_then(sid::first).ok_or(missing)
}

/// One of a new object's two ACLs.
struct List<'a> {
    parent: Option<&'a [u8]>,
    /// The creator's ACL, if its descriptor has one: `Some(None)` is a NULL
    /// one.
    creator: Option<Option<&'a [u8]>>,
    /// The creator's is only a default.
    default: bool,
    protected: bool,
    /// Under automatic inheritance.
    auto: bool,
    /// The token's default.
    fallback: Option<&'a [u8]>,
}

/// What became of a [`List`].
enum Made {
    /// There is no ACL.
    None,
    /// A NULL one.
    Null,
    /// One was written (`true`: a default).
    List(bool),
}

impl List<'_> {
    fn make(&self, w: &mut Writer, child: &Child, keep: &dyn Fn(u8, u8) -> bool) -> Result<Made, Error> {
        let mark = if self.auto { INHERITED_ACE } else { 0 };
        let inherits = match self.parent {
            Some(p) if !self.protected => {
                let nothing = &mut |_: usize, _: &[u8]| {};
                let mut trial = Writer::new(0, nothing);
                pass_down(&mut trial, p, child, mark)?;
                trial.count() != 0
            }
            _ => false,
        };
        let clear = if self.auto { INHERITED_ACE } else { 0 };
        match self.creator {
            Some(None) if !(self.default && inherits) => return Ok(Made::Null),
            Some(own) if !(self.default && inherits) => {
                assign(w, own, child, clear, keep)?;
                if let (true, true, Some(p)) = (self.auto, inherits, self.parent) {
                    pass_down(w, p, child, mark)?;
                }
                return Ok(Made::List(self.default));
            }
            _ => {}
        }
        if let (true, Some(p)) = (inherits, self.parent) {
            pass_down(w, p, child, mark)?;
            return Ok(Made::List(false));
        }
        match self.fallback {
            Some(d) => assign(w, Some(d), child, 0, keep).map(|()| Made::List(false)),
            None => Ok(Made::None),
        }
    }
}

/// `RtlNewSecurityObjectEx`'s descriptor. The DACL is the creator's, with
/// what the parent passes down after it under `SEF_DACL_AUTO_INHERIT`
/// (unless the creator's is protected or NULL); without one, or when it is
/// only a default (its control bit, or `SEF_DEFAULT_DESCRIPTOR_FOR_OBJECT`
/// and the parent has entries for the object's type), what the parent
/// passes down; then the token's default DACL, not marked as a default (run
/// 52106714478, D1417), then none. The SACL is made the same way, without a
/// token's default.
pub fn new_object(n: &New, put: &mut dyn FnMut(usize, &[u8])) -> Result<usize, NtStatus> {
    let has = |f: u32| n.flags & f != 0;
    let (c, p) = (n.creator.unwrap_or_default(), n.parent.unwrap_or_default());
    let token = n.token.unwrap_or_default();
    let owner =
        pick(c.owner, has(DEFAULT_OWNER_FROM_PARENT), p.owner, n.token.map(|t| t.owner), NtStatus::INVALID_OWNER)?;
    let group = pick(
        c.group,
        has(DEFAULT_GROUP_FROM_PARENT),
        p.group,
        n.token.map(|t| t.group),
        NtStatus::INVALID_PRIMARY_GROUP,
    )?;
    if !has(AVOID_OWNER_CHECK) {
        check_owner(n.token.is_some(), n.may_own, owner)?;
    }
    let bit = |b: u16| c.control & b != 0;
    // A label is not what SeSecurityPrivilege guards (WRITE_OWNER is).
    let audits = |s: &[u8]| {
        let mut e = acl::entries(s).peekable();
        e.peek().is_none() || e.any(|e| e.is_ok_and(|(_, a)| sacl_kind(a[0]) != descriptor::LABEL))
    };
    if bit(SE_SACL_PRESENT) && c.sacl.is_none_or(audits) && !has(AVOID_PRIVILEGE_CHECK) {
        if n.token.is_none() {
            return Err(NtStatus::NO_TOKEN);
        }
        if !(n.may_audit)()? {
            return Err(NtStatus::PRIVILEGE_NOT_HELD);
        }
    }
    let child = Child {
        container: n.container,
        mapping: n.mapping,
        is_type: n.is_type,
        owner: Some(owner),
        group: Some(group),
    };
    let default = |parent: Option<&[u8]>| -> Result<bool, NtStatus> {
        let Some(parent) = parent.filter(|_| has(DEFAULT_DESCRIPTOR_FOR_OBJECT)) else { return Ok(false) };
        pass_down(&mut Writer::new(0, &mut |_, _| {}), parent, &child, 0).map_err(status)
    };
    let mut control = 0;
    let mut at = Header::SIZE;
    // The label of SEF_MACL_*, in place of the creator's.
    let label = [(MACL_NO_WRITE_UP, 1), (MACL_NO_READ_UP, 2), (MACL_NO_EXECUTE_UP, 4)]
        .iter()
        .fold(0, |m, &(f, b)| if has(f) { m | b } else { m });
    let sacl = List {
        parent: p.sacl,
        creator: bit(SE_SACL_PRESENT).then_some(c.sacl),
        default: bit(SE_SACL_DEFAULTED) || default(p.sacl)?,
        protected: bit(SE_SACL_PROTECTED),
        auto: has(SACL_AUTO_INHERIT),
        fallback: None,
    };
    let mut w = Writer::new(at, put);
    let mut made =
        sacl.make(&mut w, &child, &|ty, _| label == 0 || sacl_kind(ty) != descriptor::LABEL).map_err(status)?;
    if label != 0 {
        let level = n.token.ok_or(NtStatus::NO_TOKEN)?.label.ok_or(NtStatus::INVALID_SID)?;
        w.ace(&Ace::plain(acl::MANDATORY_LABEL, 0, label, level)).map_err(status)?;
        made = Made::List(false);
    }
    let sacl_at = place(made, w, &mut at, (SE_SACL_PRESENT, SE_SACL_DEFAULTED), &mut control)?;
    let dacl = List {
        parent: p.dacl,
        creator: bit(SE_DACL_PRESENT).then_some(c.dacl),
        default: bit(SE_DACL_DEFAULTED) || default(p.dacl)?,
        protected: bit(SE_DACL_PROTECTED),
        auto: has(DACL_AUTO_INHERIT),
        fallback: token.dacl,
    };
    let mut w = Writer::new(at, put);
    let made = dacl.make(&mut w, &child, &|_, _| true).map_err(status)?;
    let dacl_at = place(made, w, &mut at, (SE_DACL_PRESENT, SE_DACL_DEFAULTED), &mut control)?;
    control |= c.control & (SE_DACL_PROTECTED | SE_SACL_PROTECTED);
    for (f, b) in [(DACL_AUTO_INHERIT, SE_DACL_AUTO_INHERITED), (SACL_AUTO_INHERIT, SE_SACL_AUTO_INHERITED)] {
        control |= if has(f) { b } else { 0 };
    }
    Ok(finish(put, at, control, c.rm, (Some(owner), Some(group)), [sacl_at, dacl_at]))
}

/// Keep what a [`List`] or [`replace`] made: its offset, and its bits in
/// `control`.
fn place(
    made: Made,
    w: Writer,
    at: &mut usize,
    (present, defaulted): (u16, u16),
    control: &mut u16,
) -> Result<u32, NtStatus> {
    let default = match made {
        Made::None => return Ok(0),
        Made::Null => {
            *control |= present;
            return Ok(0);
        }
        Made::List(d) => d,
    };
    *control |= present | if default { defaulted } else { 0 };
    let start = *at;
    *at = (start + w.finish().map_err(status)?).next_multiple_of(4);
    Ok(start as u32)
}

/// Write the SIDs after the ACLs, and the header; the whole size.
fn finish(
    put: &mut dyn FnMut(usize, &[u8]),
    mut at: usize,
    control: u16,
    rm: u8,
    (owner, group): (Option<&[u8]>, Option<&[u8]>),
    [sacl, dacl]: [u32; 2],
) -> usize {
    let mut part = |s: Option<&[u8]>| {
        let Some(s) = s else { return 0 };
        put(at, s);
        at += s.len();
        (at - s.len()) as u32
    };
    let (owner, group) = (part(owner), part(group));
    put(0, &descriptor::header(control, rm, [owner, group, sacl, dacl]));
    at
}

/// `RtlSetSecurityObjectEx`'s arguments.
#[derive(Clone, Copy)]
pub struct Set<'a> {
    /// `SECURITY_INFORMATION`: the parts of `change` that replace
    /// `current`'s.
    pub info: u32,
    pub change: Parts<'a>,
    pub current: Parts<'a>,
    /// `SEF_*`.
    pub flags: u32,
    pub mapping: &'a Mapping,
    pub has_token: bool,
    /// May the token's client own an object as this SID?
    pub may_own: &'a dyn Fn(&[u8]) -> bool,
}

/// One ACL of `RtlSetSecurityObjectEx`, of the entries whose type `wanted`
/// takes (Learn): under automatic inheritance, with neither descriptor
/// protected, `change`'s own entries and `current`'s inherited ones;
/// `change`'s with `INHERITED_ACE` off when it is protected; otherwise
/// `change`'s as they are. The entries of other types stay.
fn replace(
    w: &mut Writer,
    (current, change): (Option<&[u8]>, Option<&[u8]>),
    (auto, was_protected, protected): (bool, bool, bool),
    wanted: &dyn Fn(u8) -> bool,
    child: &Child,
) -> Result<(), Error> {
    let keeps = auto && !was_protected && !protected;
    let clear = if auto && protected { INHERITED_ACE } else { 0 };
    let inherited = |flags: u8| flags & INHERITED_ACE != 0;
    assign(w, change, child, clear, &|ty, f| wanted(ty) && !(keeps && inherited(f)))?;
    for e in current.into_iter().flat_map(acl::entries) {
        let (_, ace) = e?;
        if !wanted(ace[0]) || (keeps && inherited(ace[1])) {
            w.copied(ace, ace[1])?;
        }
    }
    if let Some(c) = current.filter(|_| w.count() != 0) {
        w.revision_of(c);
    }
    Ok(())
}

/// `RtlSetSecurityObjectEx`'s new descriptor: `current` with the parts
/// `info` names taken from `change`. An owner or group that is not there is
/// `STATUS_INVALID_OWNER` or `STATUS_INVALID_PRIMARY_GROUP`; the owner is
/// checked unless `SEF_AVOID_OWNER_CHECK` or `SEF_AVOID_PRIVILEGE_CHECK` is
/// given. The kinds of system ACL entries are replaced one by one
/// (inferred). The object may have children (nothing says), so an
/// inheritable entry is split as a container's.
pub fn set_object(s: &Set, put: &mut dyn FnMut(usize, &[u8])) -> Result<usize, NtStatus> {
    let has = |f: u32| s.flags & f != 0;
    let info = |i: u32| s.info & i != 0;
    let (new, old) = (&s.change, &s.current);
    let mut control = old.control;
    let mut swap = |bits: u16, from: u16| control = control & !bits | from & bits;
    let mut owner = old.owner;
    if info(descriptor::OWNER) {
        let o = new.owner.and_then(sid::first).ok_or(NtStatus::INVALID_OWNER)?;
        if !has(AVOID_OWNER_CHECK | AVOID_PRIVILEGE_CHECK) {
            // Without a token the owner is not checked against one: Windows'
            // status is not STATUS_NO_TOKEN (run 52106714478, D1417; that it
            // is the check's own is inferred).
            check_owner(true, &|o| s.has_token && (s.may_own)(o), o)?;
        }
        owner = Some(o);
        swap(SE_OWNER_DEFAULTED, new.control);
    }
    let mut group = old.group;
    if info(descriptor::GROUP) {
        group = Some(new.group.and_then(sid::first).ok_or(NtStatus::INVALID_PRIMARY_GROUP)?);
        swap(SE_GROUP_DEFAULTED, new.control);
    }
    let child = Child { container: true, mapping: s.mapping, is_type: &|_| false, owner, group };
    let mut at = Header::SIZE;
    // Each ACL: its bits, whether it is under automatic inheritance, the
    // types of entries taken.
    let sacl_wanted = |ty: u8| info(sacl_kind(ty));
    let lists = [
        (
            info(descriptor::ANY_SACL),
            (old.sacl, new.sacl),
            [SE_SACL_PRESENT, SE_SACL_DEFAULTED, SE_SACL_PROTECTED, SE_SACL_AUTO_INHERITED, SE_SACL_AUTO_INHERIT_REQ],
            has(SACL_AUTO_INHERIT),
            &sacl_wanted as &dyn Fn(u8) -> bool,
            info(descriptor::SACL),
        ),
        (
            info(descriptor::DACL),
            (old.dacl, new.dacl),
            [SE_DACL_PRESENT, SE_DACL_DEFAULTED, SE_DACL_PROTECTED, SE_DACL_AUTO_INHERITED, SE_DACL_AUTO_INHERIT_REQ],
            has(DACL_AUTO_INHERIT),
            &|_| true,
            true,
        ),
    ];
    let mut offsets = [0u32; 2];
    for (offset, (set, acls, [present, defaulted, protected, inherited, request], auto, wanted, whole)) in
        offsets.iter_mut().zip(lists)
    {
        let mut w = Writer::new(at, put);
        if !set {
            let Some(a) = acls.0 else { continue };
            assign_copy(&mut w, a).map_err(status)?;
            *offset = place(Made::List(false), w, &mut at, (0, 0), &mut 0)?;
            continue;
        }
        let bit = |c: u16, b: u16| c & b != 0;
        let modes = (auto, bit(old.control, protected), bit(new.control, protected));
        let there = whole && bit(new.control, present);
        if there && acls.1.is_none() {
            // A NULL ACL, whatever was inherited.
            swap(present | defaulted | protected, new.control);
            continue;
        }
        replace(&mut w, acls, modes, wanted, &child).map_err(status)?;
        if let Some(list) = acls.1.filter(|_| there && whole && !auto) {
            // Without automatic inheritance the list is the caller's (run A42).
            w.room_of(list);
        }
        if there || w.count() != 0 {
            *offset = place(Made::List(false), w, &mut at, (0, 0), &mut 0)?;
            swap(present, present);
        } else {
            swap(present, 0);
        }
        if whole {
            let kept = if auto || (bit(new.control, request) && bit(new.control, inherited)) { inherited } else { 0 };
            swap(defaulted | protected | inherited, new.control & (defaulted | protected) | kept);
        }
    }
    let rm = old.rm;
    Ok(finish(put, at, control, rm, (owner, group), offsets))
}

/// `list` whole, as it is, with the room that it has.
fn assign_copy(w: &mut Writer, list: &[u8]) -> Result<(), Error> {
    w.revision_of(list);
    acl::entries(list).try_for_each(|e| e.and_then(|(_, ace)| w.copied(ace, ace[1])))?;
    w.room_of(list);
    Ok(())
}

/// `RtlQuerySecurityObject`: the parts `info` names. A system ACL has the
/// entries of the kinds named; one left with none is absent unless
/// `SACL_SECURITY_INFORMATION` is asked (inferred).
pub fn query(object: &Parts, info: u32, put: &mut dyn FnMut(usize, &[u8])) -> Result<usize, NtStatus> {
    let info = if info & descriptor::BACKUP != 0 { info | 0x1FF } else { info };
    let p = object.select(info);
    let mut at = Header::SIZE;
    let mut control = p.control;
    let mut offsets = [0u32; 2];
    if let Some(list) = p.sacl {
        let mut w = Writer::new(at, put);
        w.revision_of(list);
        for e in acl::entries(list) {
            let (_, ace) = e.map_err(status)?;
            if info & sacl_kind(ace[0]) != 0 {
                w.copied(ace, ace[1]).map_err(status)?;
            }
        }
        if w.count() == 0 && info & descriptor::SACL == 0 {
            control &= !(SE_SACL_PRESENT | SE_SACL_DEFAULTED);
        } else {
            offsets[0] = place(Made::List(false), w, &mut at, (0, 0), &mut 0)?;
        }
    }
    if let Some(list) = p.dacl {
        let mut w = Writer::new(at, put);
        assign_copy(&mut w, list).map_err(status)?;
        offsets[1] = place(Made::List(false), w, &mut at, (0, 0), &mut 0)?;
    }
    Ok(finish(put, at, control, p.rm, (p.owner, p.group), offsets))
}

/// The ACL a child gets of `parent` alone, marked inherited: what
/// [`convert`] compares an object's with.
pub fn inherited(parent: &[u8], child: &Child, put: &mut dyn FnMut(usize, &[u8])) -> Result<usize, NtStatus> {
    let mut w = Writer::new(0, put);
    pass_down(&mut w, parent, child, INHERITED_ACE).and_then(|_| w.finish()).map_err(status)
}

/// Do the entries of `list` together give all `ace` does: the same type,
/// flags, SID and conditions, and between them all its rights?
fn covered(ace: &[u8], list: &[u8], only: &dyn Fn(usize) -> bool) -> bool {
    let same = |o: &[u8]| o[0] == ace[0] && (o[1] ^ ace[1]) & !INHERITED_ACE == 0 && o.get(8..) == ace.get(8..);
    let mut found = false;
    let rights = acl::entries(list).filter_map(Result::ok).enumerate().filter(|&(i, (_, o))| same(o) && only(i)).fold(
        0,
        |m, (_, (_, o))| {
            found = true;
            m | mask_of(o)
        },
    );
    found && mask_of(ace) & !rights == 0
}

/// `RtlConvertToAutoInheritSecurityObject` (Learn): `current` with the
/// entries that are equivalent to its parent's (`[sacl, dacl]` of
/// [`inherited`]) replaced by those of the parent, marked, after its own (run
/// 52106714478, D1417). An ACL that has none of
/// them, lacks some the parent gives (inferred), or would mean something
/// else in the new order stays as it is and is protected. A malformed ACL is
/// `STATUS_INVALID_ACL` (inferred).
pub fn convert(
    current: &Parts,
    parent: [Option<&[u8]>; 2],
    put: &mut dyn FnMut(usize, &[u8]),
) -> Result<usize, NtStatus> {
    let mut at = Header::SIZE;
    let mut control = current.control | SE_DACL_AUTO_INHERITED | SE_SACL_AUTO_INHERITED;
    control &= !(SE_DACL_PROTECTED | SE_SACL_PROTECTED);
    let mut offsets = [0u32; 2];
    // An entry that cannot be read would be left out below.
    if [current.sacl, current.dacl].into_iter().chain(parent).flatten().any(|l| acl::used(l).is_none()) {
        return Err(NtStatus::INVALID_ACL);
    }
    let lists = [(current.sacl, SE_SACL_PROTECTED), (current.dacl, SE_DACL_PROTECTED)];
    for ((offset, (list, protected)), parent) in offsets.iter_mut().zip(lists).zip(parent) {
        let Some(list) = list else {
            control |= protected;
            continue;
        };
        let theirs = |ace: &[u8]| parent.is_some_and(|p| covered(ace, p, &|_| true));
        let is_theirs = |i: usize| acl::entries(list).nth(i).and_then(Result::ok).is_some_and(|(_, a)| theirs(a));
        let all = || acl::entries(list).filter_map(Result::ok).map(|(_, a)| a);
        let some = all().any(theirs);
        let whole =
            parent.is_some_and(|p| acl::entries(p).filter_map(Result::ok).all(|(_, a)| covered(a, list, &is_theirs)));
        // Of the entries in effect: does one of the parent's come before one
        // of the object's own of the other sense?
        let denies = |a: &[u8]| matches!(a[0], 0x01 | 0x06 | 0x0A | 0x0C);
        let crosses = all()
            .enumerate()
            .any(|(i, a)| theirs(a) && all().skip(i + 1).any(|b| !theirs(b) && denies(a) != denies(b)));
        let mut w = Writer::new(at, put);
        w.revision_of(list);
        if some && whole && !crosses {
            for a in all().filter(|a| !theirs(a)) {
                w.copied(a, a[1] & !INHERITED_ACE).map_err(status)?;
            }
            for (_, a) in parent.into_iter().flat_map(acl::entries).filter_map(Result::ok) {
                w.copied(a, a[1] | INHERITED_ACE).map_err(status)?;
            }
        } else {
            control |= protected;
            for a in all() {
                w.copied(a, a[1] & !INHERITED_ACE).map_err(status)?;
            }
        }
        *offset = place(Made::List(false), w, &mut at, (0, 0), &mut 0)?;
    }
    Ok(finish(put, at, control, current.rm, (current.owner, current.group), offsets))
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::secdesc::FILE_MAPPING;
    use std::string::String;
    use std::vec::Vec;

    fn sd(text: &str) -> Vec<u8> {
        let w: Vec<u16> = text.encode_utf16().collect();
        let mut b = Vec::new();
        for _ in 0..2 {
            let n = crate::sddl::convert(&|i| w[i], w.len(), &mut |o, x| {
                if o + x.len() <= b.len() {
                    b[o..o + x.len()].copy_from_slice(x);
                }
            })
            .unwrap();
            b.resize(n, 0);
        }
        b
    }

    type Build<'a> = dyn Fn(&mut dyn FnMut(usize, &[u8])) -> Result<usize, NtStatus> + 'a;

    fn collect(f: &Build) -> Result<Vec<u8>, NtStatus> {
        let mut b = std::vec![0xCCu8; f(&mut |_, _| {})?];
        assert_eq!(f(&mut |o, x| b[o..o + x.len()].copy_from_slice(x))?, b.len());
        assert!(descriptor::valid_relative(&b, 0));
        Ok(b)
    }

    /// `type:flags:mask:sid` of each entry.
    fn list(acl: Option<&[u8]>) -> Vec<String> {
        let sid = |a: &[u8]| {
            let mut t = String::new();
            crate::sidstr::format(acl::sid_of(a).unwrap(), &mut |u| t.push(char::from(u as u8))).unwrap();
            t
        };
        acl::entries(acl.unwrap())
            .map(|e| e.unwrap().1)
            .map(|a| std::format!("{:x}:{:x}:{:x}:{}", a[0], a[1], mask_of(a), sid(a)))
            .collect()
    }

    const TOKEN_DACL: &str = "D:(A;;GA;;;SY)";

    fn new(parent: &str, creator: &str, container: bool, flags: u32) -> Result<Vec<u8>, NtStatus> {
        let (p, c, t) = (sd(parent), sd(creator), sd(TOKEN_DACL));
        let token = Token {
            owner: Some(&sid::LOCAL_SYSTEM),
            group: Some(&sid::BUILTIN_ADMINISTRATORS),
            dacl: Parts::of_relative(&t).unwrap().dacl,
            label: Some(&[1, 1, 0, 0, 0, 0, 0, 16, 0, 0x20, 0, 0]),
        };
        let n = New {
            parent: Parts::of_relative(&p),
            creator: Parts::of_relative(&c),
            container,
            mapping: &FILE_MAPPING,
            is_type: &|g| g == [0x11; 16],
            flags,
            token: Some(token),
            may_own: &|s| s != sid::EVERYONE,
            may_audit: &|| Ok(false),
        };
        collect(&|put| new_object(&n, put))
    }

    #[test]
    fn a_new_object_takes_the_creators_the_parents_or_the_tokens_dacl() {
        const FA: &str = "0:0:1f01ff:S-1-5-18";
        // The token's default, its rights mapped.
        let b = new("D:(A;;GA;;;WD)", "D:NO_ACCESS_CONTROL", false, 0);
        assert_eq!(list_or_null(&b), None, "a NULL DACL of the creator stays");
        let b = new("D:(A;;GA;;;WD)", "O:SY", false, 0).unwrap();
        let p = Parts::of_relative(&b).unwrap();
        assert_eq!((list(p.dacl), p.owner), (std::vec![String::from(FA)], Some(&sid::LOCAL_SYSTEM[..])));
        assert_eq!(p.control & (SE_DACL_PRESENT | SE_DACL_DEFAULTED), SE_DACL_PRESENT);
        // The parent's, unmarked without automatic inheritance.
        let b = new("D:(A;OI;GR;;;CO)(D;CI;GW;;;WD)", "O:BA", false, 0).unwrap();
        assert_eq!(list(Parts::of_relative(&b).unwrap().dacl), ["0:0:120089:S-1-5-32-544"]);
        // The creator's alone, then both.
        let (parent, creator) = ("D:(A;OICI;GR;;;WD)", "D:(D;;GW;;;SY)");
        let b = new(parent, creator, true, 0).unwrap();
        assert_eq!(list(Parts::of_relative(&b).unwrap().dacl), ["1:0:120116:S-1-5-18"]);
        let b = new(parent, creator, true, DACL_AUTO_INHERIT).unwrap();
        let p = Parts::of_relative(&b).unwrap();
        let both = ["1:0:120116:S-1-5-18", "0:10:120089:S-1-1-0", "0:1b:80000000:S-1-1-0"];
        assert_eq!((list(p.dacl), p.control & SE_DACL_AUTO_INHERITED), (both.map(String::from).into(), 0x400));
        // Protected: nothing of the parent.
        let b = new(parent, "D:P(D;;GW;;;SY)", true, DACL_AUTO_INHERIT).unwrap();
        let p = Parts::of_relative(&b).unwrap();
        assert_eq!((list(p.dacl).len(), p.control & SE_DACL_PROTECTED), (1, SE_DACL_PROTECTED));
    }

    fn list_or_null(b: &Result<Vec<u8>, NtStatus>) -> Option<usize> {
        let p = Parts::of_relative(b.as_ref().unwrap()).unwrap();
        assert_ne!(p.control & SE_DACL_PRESENT, 0);
        p.dacl.map(<[u8]>::len)
    }

    #[test]
    fn object_entries_reach_their_type() {
        let parent = |ty: &str| std::format!("D:(OA;OICI;0x1;;{ty};WD)");
        let ours = parent("11111111-1111-1111-1111-111111111111");
        let other = parent("22222222-2222-2222-2222-222222222222");
        let b = new(&ours, "O:SY", false, DACL_AUTO_INHERIT).unwrap();
        assert_eq!(list(Parts::of_relative(&b).unwrap().dacl), ["0:10:1:S-1-1-0"]);
        let b = new(&other, "O:SY", false, DACL_AUTO_INHERIT).unwrap();
        assert_eq!(list(Parts::of_relative(&b).unwrap().dacl), ["0:0:1f01ff:S-1-5-18"], "the token's");
        let b = new(&other, "O:SY", true, DACL_AUTO_INHERIT).unwrap();
        assert_eq!(list(Parts::of_relative(&b).unwrap().dacl), ["5:1b:1:S-1-1-0"]);
        // The type's default descriptor gives way to the parent's entries.
        let b = new(&ours, "D:(A;;0x2;;;SY)", false, DEFAULT_DESCRIPTOR_FOR_OBJECT).unwrap();
        assert_eq!(list(Parts::of_relative(&b).unwrap().dacl), ["0:0:1:S-1-1-0"]);
        // One that names an object type too stays an object entry.
        let both =
            parent("11111111-1111-1111-1111-111111111111").replace(";;1", ";33333333-3333-3333-3333-333333333333;1");
        let b = new(&both, "O:SY", false, DACL_AUTO_INHERIT).unwrap();
        let dacl = Parts::of_relative(&b).unwrap().dacl.unwrap();
        let (_, ace) = acl::entries(dacl).next().unwrap().unwrap();
        assert_eq!((ace.len(), ace[0], &ace[8..28]), (40, 5, &[&[1, 0, 0, 0][..], &[0x33; 16]].concat()[..]));
        let b = new(&other, "D:(A;;0x2;;;SY)", false, DEFAULT_DESCRIPTOR_FOR_OBJECT).unwrap();
        assert_eq!(list(Parts::of_relative(&b).unwrap().dacl), ["0:0:2:S-1-5-18"]);
    }

    #[test]
    fn owners_privileges_and_flags_are_checked() {
        assert_eq!(new("D:", "O:WD", false, 0), Err(NtStatus::INVALID_OWNER));
        assert!(new("D:", "O:WD", false, AVOID_OWNER_CHECK).is_ok());
        assert_eq!(new("D:", "D:", false, DEFAULT_OWNER_FROM_PARENT), Err(NtStatus::INVALID_OWNER));
        assert_eq!(new("D:", "D:", false, DEFAULT_GROUP_FROM_PARENT), Err(NtStatus::INVALID_PRIMARY_GROUP));
        let b = new("O:BAG:SY", "D:", false, DEFAULT_OWNER_FROM_PARENT | DEFAULT_GROUP_FROM_PARENT).unwrap();
        assert_eq!(Parts::of_relative(&b).unwrap().owner, Some(&sid::BUILTIN_ADMINISTRATORS[..]));
        let audit = "S:(AU;SA;GA;;;WD)";
        assert_eq!(new("D:", audit, false, 0), Err(NtStatus::PRIVILEGE_NOT_HELD));
        let b = new("D:", audit, false, AVOID_PRIVILEGE_CHECK).unwrap();
        assert_eq!(list(Parts::of_relative(&b).unwrap().sacl), ["2:40:1f01ff:S-1-1-0"]);
        assert!(new("D:", "D:", false, 0x80).is_ok(), "a flag that is none");
        // A label needs no privilege; SEF_MACL_* replace it by the token's.
        let label = "S:(ML;;NW;;;LW)";
        let b = new("D:", label, false, 0).unwrap();
        assert_eq!(list(Parts::of_relative(&b).unwrap().sacl), ["11:0:1:S-1-16-4096"]);
        let b = new("D:", label, false, MACL_NO_READ_UP | MACL_NO_EXECUTE_UP).unwrap();
        assert_eq!(list(Parts::of_relative(&b).unwrap().sacl), ["11:0:6:S-1-16-8192"]);
    }

    #[test]
    fn a_descriptor_without_a_token_needs_its_checks_off() {
        let c = sd("O:SYG:SYD:(A;;GR;;;WD)");
        let mut n = New {
            parent: None,
            creator: Parts::of_relative(&c),
            container: false,
            mapping: &FILE_MAPPING,
            is_type: &|_| false,
            flags: 0,
            token: None,
            may_own: &|_| true,
            may_audit: &|| Ok(true),
        };
        assert_eq!(collect(&|put| new_object(&n, put)), Err(NtStatus::NO_TOKEN));
        n.flags = AVOID_OWNER_CHECK | AVOID_PRIVILEGE_CHECK;
        assert!(collect(&|put| new_object(&n, put)).is_ok());
        n.creator = None;
        assert_eq!(collect(&|put| new_object(&n, put)), Err(NtStatus::NO_TOKEN));
    }

    fn set(info: u32, change: &str, current: &str, flags: u32) -> Result<Vec<u8>, NtStatus> {
        let (new, old) = (sd(change), sd(current));
        let s = Set {
            info,
            change: Parts::of_relative(&new).unwrap(),
            current: Parts::of_relative(&old).unwrap(),
            flags,
            mapping: &FILE_MAPPING,
            has_token: true,
            may_own: &|s| s != sid::EVERYONE,
        };
        collect(&|put| set_object(&s, put))
    }

    #[test]
    fn a_set_replaces_what_it_names() {
        let current = "O:SYG:SYD:AI(A;;0x1;;;SY)(A;ID;0x2;;;WD)S:(AU;SA;0x4;;;WD)";
        let b = set(descriptor::OWNER, "O:BAD:", current, 0).unwrap();
        let p = Parts::of_relative(&b).unwrap();
        assert_eq!((p.owner, p.group), (Some(&sid::BUILTIN_ADMINISTRATORS[..]), Some(&sid::LOCAL_SYSTEM[..])));
        assert_eq!((list(p.dacl).len(), list(p.sacl).len()), (2, 1));
        assert_eq!(set(descriptor::OWNER, "O:WD", current, 0), Err(NtStatus::INVALID_OWNER));
        assert!(set(descriptor::OWNER, "O:WD", current, AVOID_PRIVILEGE_CHECK).is_ok());
        assert_eq!(set(descriptor::OWNER, "D:", current, 0), Err(NtStatus::INVALID_OWNER));
        assert_eq!(set(descriptor::GROUP, "D:", current, 0), Err(NtStatus::INVALID_PRIMARY_GROUP));
        // The DACL alone, its rights mapped.
        let new = "D:(A;;GR;;;BA)(A;ID;0x8;;;BA)";
        let b = set(descriptor::DACL, new, current, 0).unwrap();
        let p = Parts::of_relative(&b).unwrap();
        assert_eq!(list(p.dacl), ["0:0:120089:S-1-5-32-544", "0:10:8:S-1-5-32-544"]);
        assert_eq!(p.control & SE_DACL_AUTO_INHERITED, 0);
        // Automatic inheritance keeps the inherited entry of the object.
        let b = set(descriptor::DACL, new, current, DACL_AUTO_INHERIT).unwrap();
        let p = Parts::of_relative(&b).unwrap();
        assert_eq!(list(p.dacl), ["0:0:120089:S-1-5-32-544", "0:10:2:S-1-1-0"]);
        assert_ne!(p.control & SE_DACL_AUTO_INHERITED, 0);
        // A protected change stands alone, unmarked.
        let b = set(descriptor::DACL, "D:P(A;ID;0x8;;;BA)", current, DACL_AUTO_INHERIT).unwrap();
        assert_eq!(list(Parts::of_relative(&b).unwrap().dacl), ["0:0:8:S-1-5-32-544"]);
        let b = set(descriptor::DACL, "O:SY", current, 0).unwrap();
        assert_eq!(Parts::of_relative(&b).unwrap().control & SE_DACL_PRESENT, 0);
        // The label beside the audit entries.
        let b = set(descriptor::LABEL, "S:(ML;;NW;;;LW)", current, 0).unwrap();
        assert_eq!(list(Parts::of_relative(&b).unwrap().sacl), ["11:0:1:S-1-16-4096", "2:40:4:S-1-1-0"]);
    }

    #[test]
    fn a_query_selects_kinds_of_system_entries() {
        let b = sd("O:SYG:SYD:(A;;0x1;;;SY)S:(AU;SA;0x4;;;WD)(ML;;NW;;;LW)");
        let p = Parts::of_relative(&b).unwrap();
        let ask = |info| collect(&|put| query(&p, info, put)).unwrap();
        let l = ask(descriptor::LABEL);
        let q = Parts::of_relative(&l).unwrap();
        assert_eq!((list(q.sacl), q.owner, q.dacl), (std::vec!["11:0:1:S-1-16-4096".into()], None, None));
        assert_eq!(list(Parts::of_relative(&ask(descriptor::SACL)).unwrap().sacl), ["2:40:4:S-1-1-0"]);
        let none = ask(descriptor::ATTRIBUTE);
        assert_eq!(none.len(), 20);
        assert_eq!(Parts::of_relative(&none).unwrap().control & SE_SACL_PRESENT, 0);
        assert_eq!(ask(descriptor::BACKUP).len(), b.len());
    }

    #[test]
    fn a_malformed_acl_is_not_converted() {
        let good = sd("O:SYD:(A;;0x1;;;WD)(A;;0x4;;;SY)");
        let good = Parts::of_relative(&good).unwrap();
        let list = good.dacl.unwrap();
        // The second entry's size: none, less than a header, past the end.
        for size in [0u8, 3, 200] {
            let mut bad = list.to_vec();
            bad[8 + 20 + 2] = size;
            let error = Err(NtStatus::INVALID_ACL);
            assert_eq!(convert(&Parts { dacl: Some(&bad), ..good }, [None, None], &mut |_, _| {}), error);
            assert_eq!(convert(&Parts { sacl: Some(&bad), ..good }, [None, None], &mut |_, _| {}), error);
            assert_eq!(convert(&good, [None, Some(&bad)], &mut |_, _| {}), error);
        }
        assert!(convert(&good, [None, Some(list)], &mut |_, _| {}).is_ok());
    }

    #[test]
    fn a_check_that_cannot_be_made_is_the_calls_error() {
        let creator = sd("O:SYG:SYD:S:(AU;SA;0x1;;;WD)");
        let run = |answer: Result<bool, NtStatus>| {
            let n = New {
                parent: None,
                creator: Parts::of_relative(&creator),
                container: false,
                mapping: &FILE_MAPPING,
                is_type: &|_| false,
                flags: 0,
                token: Some(Token {
                    owner: Some(&sid::LOCAL_SYSTEM),
                    group: Some(&sid::LOCAL_SYSTEM),
                    dacl: None,
                    label: None,
                }),
                may_own: &|_| true,
                may_audit: &|| answer,
            };
            new_object(&n, &mut |_, _| {}).map(|_| ())
        };
        assert_eq!(run(Ok(false)), Err(NtStatus::PRIVILEGE_NOT_HELD));
        assert_eq!(run(Err(NtStatus::NOT_IMPLEMENTED)), Err(NtStatus::NOT_IMPLEMENTED));
        assert_eq!(run(Ok(true)), Ok(()));
    }

    #[test]
    fn conversion_marks_what_the_parent_gives() {
        let run = |parent: &str, current: &str| {
            let (p, c) = (sd(parent), sd(current));
            let (p, c) = (Parts::of_relative(&p).unwrap(), Parts::of_relative(&c).unwrap());
            let child =
                Child { container: false, mapping: &FILE_MAPPING, is_type: &|_| false, owner: c.owner, group: c.group };
            let mut theirs = std::vec![0u8; 512];
            let n = inherited(p.dacl.unwrap(), &child, &mut |o, x| theirs[o..o + x.len()].copy_from_slice(x)).unwrap();
            let b = collect(&|put| convert(&c, [None, Some(&theirs[..n])], put)).unwrap();
            let p = Parts::of_relative(&b).unwrap();
            assert_ne!(p.control & SE_DACL_AUTO_INHERITED, 0);
            (list(p.dacl), p.control & SE_DACL_PROTECTED != 0)
        };
        let parent = "D:(A;OI;0x3;;;WD)";
        // Two entries stand for one, and go after the object's own.
        let (l, protected) = run(parent, "O:SYD:(A;;0x1;;;WD)(A;;0x4;;;SY)(A;;0x2;;;WD)");
        assert_eq!((l, protected), (["0:0:4:S-1-5-18", "0:10:3:S-1-1-0"].map(String::from).into(), false));
        // Less than the parent gives; nothing of it; and an order that matters.
        assert!(run(parent, "O:SYD:(A;;0x1;;;WD)").1);
        assert!(run(parent, "O:SYD:(A;;0x4;;;SY)").1);
        let (l, protected) = run(parent, "O:SYD:(A;;0x3;;;WD)(D;;0x4;;;SY)");
        assert_eq!((l[0].as_str(), protected), ("0:0:3:S-1-1-0", true));
    }
}
