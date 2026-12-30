//! Security descriptors (M11, D1273). The rules are `rtl::descriptor`'s and
//! `rtl::acl`'s; this module reads and writes the program's memory, where an
//! absolute descriptor holds addresses and a self-relative one offsets. What a call
//! reads of a descriptor's parts it reads from a copy (D1429).

use core::ops::Range;

use guest_common::field;
use nt_types::abi::{AceHeader, Acl, Plain, SecurityDescriptor, SecurityDescriptorRelative};
use nt_types::{NtStatus, Ptr, wide};
use rtl::acl::{self as rules, Error, Part};
use rtl::descriptor::{self, Parts, SE_RM_CONTROL_VALID, SE_SELF_RELATIVE};

use crate::copies::{self, Bytes, Headed, built, copied, put};
use crate::heap::HeapBlock;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::secabi::Sid;
use crate::sid::{SidCopy, failure, status};
use crate::{acl, sid};

/// `PSECURITY_DESCRIPTOR`: of either form.
type Sd = GuestPtr<SecurityDescriptor>;

/// The sizes of the two headers: 40 (20 on x86) and 20 bytes.
const ABSOLUTE: usize = size_of::<SecurityDescriptor>();
const RELATIVE: usize = SecurityDescriptorRelative::SIZE;

/// The descriptor at `p` as a self-relative one. The revision, the
/// resource manager's byte and the control word are the same in both forms
/// and widths, and an absolute descriptor is no shorter.
fn head(p: Sd) -> GuestPtr<SecurityDescriptorRelative> {
    p.cast()
}

/// The first four bytes, which both forms have, read at once: what they say is of
/// one moment.
#[derive(Clone, Copy, Default)]
struct Start {
    revision: u8,
    rm: u8,
    control: u16,
}

impl Start {
    /// Of the descriptor at `p`, whatever its revision is.
    fn of(p: Sd) -> Start {
        let [revision, rm, low, high] = p.cast::<u32>().read_once().to_le_bytes();
        Start { revision, rm, control: u16::from_le_bytes([low, high]) }
    }

    /// The same, `STATUS_UNKNOWN_REVISION` for another than 1.
    fn known(p: Sd) -> Result<Start, NtStatus> {
        Some(Start::of(p)).filter(|s| s.revision == 1).ok_or(failure(Error::UnknownRevision))
    }

    fn is_relative(self) -> bool {
        self.control & SE_SELF_RELATIVE != 0
    }
}

/// Where the parts of a descriptor are, NULL for one it lacks.
struct Places {
    start: Start,
    owner: GuestPtr<Sid>,
    group: GuestPtr<Sid>,
    sacl: GuestPtr<Acl>,
    dacl: GuestPtr<Acl>,
}

impl Places {
    /// Those of the descriptor at `p`, of the form that `start` says.
    fn of(p: Sd, start: Start) -> Places {
        fn at<T>(p: Sd, offset: u32) -> GuestPtr<T> {
            if offset == 0 { GuestPtr::null() } else { p.cast::<u8>().add(offset as usize).cast() }
        }
        if start.is_relative() {
            let h = head(p).read_once();
            let (sacl, dacl) = (at(p, h.sacl), at(p, h.dacl));
            return Places { start, owner: at(p, h.owner), group: at(p, h.group), sacl, dacl };
        }
        let a = p.read_once();
        let (sacl, dacl) = (field_at(a.sacl), field_at(a.dacl));
        Places { start, owner: field_at(a.owner), group: field_at(a.group), sacl, dacl }
    }

    /// The same, `STATUS_INVALID_SECURITY_DESCR` for NULL and
    /// `STATUS_UNKNOWN_REVISION` for one that is not of revision 1.
    fn known(p: Sd) -> Result<Places, NtStatus> {
        if p.is_null() {
            return Err(NtStatus::INVALID_SECURITY_DESCR);
        }
        Ok(Places::of(p, Start::known(p)?))
    }

    /// The owner and the group that are there.
    fn sids(&self) -> impl Iterator<Item = GuestPtr<Sid>> {
        [self.owner, self.group].into_iter().filter(|p| !p.is_null())
    }

    /// The list at `at`, if the control word says that it is there.
    fn list(&self, at: GuestPtr<Acl>, present: u16) -> Option<GuestPtr<Acl>> {
        (!at.is_null() && self.start.control & present != 0).then_some(at)
    }

    fn sacl(&self) -> Option<GuestPtr<Acl>> {
        self.list(self.sacl, rules::SE_SACL_PRESENT)
    }

    fn dacl(&self) -> Option<GuestPtr<Acl>> {
        self.list(self.dacl, rules::SE_DACL_PRESENT)
    }

    fn lists(&self) -> impl Iterator<Item = GuestPtr<Acl>> {
        self.sacl().into_iter().chain(self.dacl())
    }

    /// The bytes that the parts take, each rounded up to 4.
    fn length(&self) -> usize {
        let sids = self.sids().map(|p| p.read_once().length());
        sids.chain(self.lists().map(|p| p.read_once().length())).map(|n| n.next_multiple_of(4)).sum()
    }
}

/// A field of `SECURITY_DESCRIPTOR`.
type Field = Ptr; // raw-address: nt-types' structure has numbers

/// Where a field of `SECURITY_DESCRIPTOR`, which the host has too, points.
fn field_at<T>(p: Field) -> GuestPtr<T> {
    GuestPtr::new(wide(p)) // raw-address: nt-types' structure has numbers
}

/// A copy of a descriptor's parts, all in one block. The SIDs' and ACLs' lengths are
/// what their headers say, which are not checked.
pub(crate) struct SdCopy {
    start: Start,
    all: Bytes,
    /// Where in `all`: the owner and the group, and the system and the other list.
    sids: [Option<Range<usize>>; 2],
    lists: [Option<Range<usize>>; 2],
}

/// Of a descriptor that has nothing.
impl Default for SdCopy {
    fn default() -> SdCopy {
        SdCopy { start: Start::default(), all: copies::none(), sids: [None, None], lists: [None, None] }
    }
}

/// A part at the program's and its head.
type Found<T> = Option<(GuestPtr<T>, T)>;

/// Room behind `all` for `part`.
fn room<T: Headed>(all: &mut usize, part: &Found<T>) -> Option<Range<usize>> {
    let at = *all;
    *all += part.as_ref()?.1.length();
    Some(at..*all)
}

/// Copy `part` to its room.
fn fill<T: Headed>(all: &mut [u8], at: &Option<Range<usize>>, part: Found<T>) {
    if let (Some(at), Some((p, head))) = (at, part) {
        copies::copy_to(&mut all[at.clone()], p, head);
    }
}

impl SdCopy {
    /// Of the descriptor at `p`, of revision 1, in either form.
    pub(crate) fn read(p: Sd) -> Result<SdCopy, NtStatus> {
        SdCopy::of(&Places::known(p)?)
    }

    /// The same, whatever the revision is. NULL raises (runs A41 and A42).
    pub(crate) fn of_any_revision(p: Sd) -> Result<SdCopy, NtStatus> {
        SdCopy::of(&Places::of(p, Start::of(p)))
    }

    fn of(from: &Places) -> Result<SdCopy, NtStatus> {
        let sids = [from.owner, from.group].map(|p| (!p.is_null()).then(|| (p, copies::settled(p))));
        let lists = [from.sacl(), from.dacl()].map(|p| p.map(|p| (p, copies::settled(p))));
        let mut len = 0;
        let sids_at = sids.each_ref().map(|s| room(&mut len, s));
        let lists_at = lists.each_ref().map(|l| room(&mut len, l));
        let (all, ()) = ptr::keeping(copies::zeroed(len)?, |all| {
            sids_at.iter().zip(sids).for_each(|(at, part)| fill(all, at, part));
            lists_at.iter().zip(lists).for_each(|(at, part)| fill(all, at, part));
        });
        Ok(SdCopy { start: from.start, all, sids: sids_at, lists: lists_at })
    }

    /// The same, NULL being no descriptor.
    pub(crate) fn optional(p: Sd) -> Result<Option<SdCopy>, NtStatus> {
        if p.is_null() { Ok(None) } else { SdCopy::of_any_revision(p).map(Some) }
    }

    /// The same of a self-relative descriptor, `STATUS_BAD_DESCRIPTOR_FORMAT` for
    /// another.
    pub(crate) fn relative(p: Sd) -> Result<SdCopy, NtStatus> {
        let from = Places::of(p, Start::of(p));
        if from.start.is_relative() { SdCopy::of(&from) } else { Err(NtStatus::BAD_DESCRIPTOR_FORMAT) }
    }

    pub(crate) fn parts(&self) -> Parts<'_> {
        let part = |at: &Option<Range<usize>>| at.clone().map(|at| &self.all[at]);
        let ([owner, group], [sacl, dacl]) = (self.sids.each_ref().map(part), self.lists.each_ref().map(part));
        Parts { control: self.start.control, rm: self.start.rm, owner, group, sacl, dacl }
    }

    /// The self-relative form, of the same revision.
    fn to_relative(&self) -> Result<Bytes, NtStatus> {
        built(|put| {
            let size = self.parts().write(put);
            put(0, &[self.start.revision]);
            Ok(size)
        })
    }
}

/// An NTSTATUS result as an export returns it.
pub(crate) fn code(r: Result<(), NtStatus>) -> NtStatus {
    r.err().unwrap_or(NtStatus::SUCCESS)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateSecurityDescriptor(p: Sd, revision: u32) -> NtStatus {
    status(rules::init_security_descriptor(revision).map(|sd| p.write(sd)))
}

/// Set one part of the absolute descriptor at `p`.
fn set<T>(p: Sd, part: Part, value: GuestPtr<T>, defaulted: u8) -> NtStatus {
    let new = rules::set_part(p.read(), part, value.addr(), defaulted != 0); // raw-address: `rtl` has numbers
    status(new.map(|sd| p.write(sd)))
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSetOwnerSecurityDescriptor(p: Sd, owner: GuestPtr<Sid>, defaulted: u8) -> NtStatus {
    set(p, Part::Owner, owner, defaulted)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSetGroupSecurityDescriptor(p: Sd, group: GuestPtr<Sid>, defaulted: u8) -> NtStatus {
    set(p, Part::Group, group, defaulted)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSetDaclSecurityDescriptor(
    p: Sd,
    present: u8,
    dacl: GuestPtr<Acl>,
    defaulted: u8,
) -> NtStatus {
    set(p, if present != 0 { Part::Dacl } else { Part::NoDacl }, dacl, defaulted)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSetSaclSecurityDescriptor(
    p: Sd,
    present: u8,
    sacl: GuestPtr<Acl>,
    defaulted: u8,
) -> NtStatus {
    set(p, if present != 0 { Part::Sacl } else { Part::NoSacl }, sacl, defaulted)
}

/// Where a call answers a part of a descriptor and whether it is a default.
struct Answer<T> {
    part: GuestPtr<GuestPtr<T>>,
    defaulted: GuestPtr<u8>,
}

impl<T> Answer<T> {
    fn write(self, part: GuestPtr<T>, defaulted: bool) {
        self.part.write(part);
        self.defaulted.write(defaulted.into());
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlGetOwnerSecurityDescriptor(
    p: Sd,
    owner: GuestPtr<GuestPtr<Sid>>,
    defaulted: GuestPtr<u8>,
) -> NtStatus {
    code(Start::known(p).map(|start| {
        let bit = start.control & rules::SE_OWNER_DEFAULTED;
        Answer { part: owner, defaulted }.write(Places::of(p, start).owner, bit != 0);
    }))
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlGetGroupSecurityDescriptor(
    p: Sd,
    group: GuestPtr<GuestPtr<Sid>>,
    defaulted: GuestPtr<u8>,
) -> NtStatus {
    code(Start::known(p).map(|start| {
        let bit = start.control & rules::SE_GROUP_DEFAULTED;
        Answer { part: group, defaulted }.write(Places::of(p, start).group, bit != 0);
    }))
}

/// One of the two ACLs of a descriptor.
struct Which {
    at: fn(&Places) -> GuestPtr<Acl>,
    present: u16,
    defaulted: u16,
}

/// Without the ACL only `present` is written (Learn).
fn get_acl(p: Sd, which: Which, present: GuestPtr<u8>, out: Answer<Acl>) -> NtStatus {
    code(Start::known(p).map(|start| {
        let there = start.control & which.present != 0;
        present.write(there.into());
        if there {
            out.write((which.at)(&Places::of(p, start)), start.control & which.defaulted != 0);
        }
    }))
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlGetDaclSecurityDescriptor(
    p: Sd,
    present: GuestPtr<u8>,
    dacl: GuestPtr<GuestPtr<Acl>>,
    defaulted: GuestPtr<u8>,
) -> NtStatus {
    let which = Which { at: |from| from.dacl, present: rules::SE_DACL_PRESENT, defaulted: rules::SE_DACL_DEFAULTED };
    get_acl(p, which, present, Answer { part: dacl, defaulted })
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlGetSaclSecurityDescriptor(
    p: Sd,
    present: GuestPtr<u8>,
    sacl: GuestPtr<GuestPtr<Acl>>,
    defaulted: GuestPtr<u8>,
) -> NtStatus {
    let which = Which { at: |from| from.sacl, present: rules::SE_SACL_PRESENT, defaulted: rules::SE_SACL_DEFAULTED };
    get_acl(p, which, present, Answer { part: sacl, defaulted })
}

/// The revision is stored even when it is not one this knows (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetControlSecurityDescriptor(
    p: Sd,
    control: GuestPtr<u16>,
    revision: GuestPtr<u32>,
) -> NtStatus {
    let start = Start::of(p);
    revision.write(start.revision.into());
    if start.revision != 1 {
        return failure(Error::UnknownRevision);
    }
    control.write(start.control);
    NtStatus::SUCCESS
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSetControlSecurityDescriptor(p: Sd, of_interest: u16, bits: u16) -> NtStatus {
    // Of any revision (run A42).
    let new = descriptor::set_control(Start::of(p).control, of_interest, bits);
    status(new.map(|control| field!(head(p), SecurityDescriptorRelative.control).write(control)))
}

/// The settable bits of `bits` are turned on, the others ignored (phnt's
/// note).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetAttributesSecurityDescriptor(p: Sd, bits: u16, revision: GuestPtr<u32>) -> NtStatus {
    let start = Start::of(p);
    revision.write(start.revision.into());
    if start.revision != 1 {
        return failure(Error::UnknownRevision);
    }
    field!(head(p), SecurityDescriptorRelative.control).write(start.control | bits & descriptor::SETTABLE);
    NtStatus::SUCCESS
}

/// The byte, or 0 and FALSE when the descriptor has none.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetSecurityDescriptorRMControl(p: Sd, out: GuestPtr<u8>) -> u8 {
    let start = Start::of(p);
    let valid = start.control & SE_RM_CONTROL_VALID != 0;
    out.write(if valid { start.rm } else { 0 });
    valid.into()
}

/// NULL takes the byte away.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetSecurityDescriptorRMControl(p: Sd, byte: GuestPtr<u8>) {
    let (rm, control) =
        (field!(head(p), SecurityDescriptorRelative.sbz1), field!(head(p), SecurityDescriptorRelative.control));
    let (old, new) = (control.read(), if byte.is_null() { None } else { Some(byte.read()) });
    rm.write(new.unwrap_or(0));
    control.write(if new.is_none() { old & !SE_RM_CONTROL_VALID } else { old | SE_RM_CONTROL_VALID });
}

/// FALSE for a descriptor that cannot be read, which raises no exception (D1429).
#[unsafe(no_mangle)]
pub extern "system" fn RtlValidSecurityDescriptor(p: Sd) -> u8 {
    let places = || {
        let start = Start::of(p);
        (start.revision == 1).then(|| Places::of(p, start))
    };
    let Some(Some(from)) = ptr::attempt(places) else { return 0 };
    (from.sids().all(|p| sid::RtlValidSid(p) != 0) && from.lists().all(|p| acl::RtlValidAcl(p) != 0)).into()
}

/// How far the self-relative descriptor at `p`, of `len` bytes, goes by what it says:
/// the bytes behind that are not read.
fn extent(p: Sd, len: usize) -> usize {
    fn end<T: Headed>(p: Sd, len: usize, offset: u32) -> usize {
        let at = offset as usize;
        if at == 0 || at.saturating_add(size_of::<T>()) > len {
            return 0;
        }
        at + p.cast::<u8>().add(at).cast::<T>().read_once().length()
    }
    if len < RELATIVE {
        return len;
    }
    let (start, h) = (Start::of(p), head(p).read_once());
    let list = |present: u16, offset| if start.control & present != 0 { end::<Acl>(p, len, offset) } else { 0 };
    let ends = [
        end::<Sid>(p, len, h.owner),
        end::<Sid>(p, len, h.group),
        list(rules::SE_SACL_PRESENT, h.sacl),
        list(rules::SE_DACL_PRESENT, h.dacl),
    ];
    ends.into_iter().fold(RELATIVE, usize::max).min(len)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlValidRelativeSecurityDescriptor(p: Sd, len: u32, required: u32) -> u8 {
    if p.is_null() {
        return 0;
    }
    copied(GuestSlice::new(p.cast::<u8>(), extent(p, len as usize)))
        .is_ok_and(|copy| descriptor::valid_relative(&copy, required))
        .into()
}

/// The header of the descriptor's own form and its components, each rounded
/// up to 4 bytes, whatever the revision is (run A41).
#[unsafe(no_mangle)]
pub extern "system" fn RtlLengthSecurityDescriptor(p: Sd) -> u32 {
    let start = Start::of(p);
    let header = if start.is_relative() { RELATIVE } else { ABSOLUTE };
    (header + Places::of(p, start).length()) as u32
}

/// The self-relative form of the descriptor `from` into the caller's buffer. The
/// length is stored only when the buffer is short (run A41); nothing is copied then.
fn make_relative(from: &Places, out: Sd, len: GuestPtr<u32>) -> Result<(), NtStatus> {
    let fits = |parts: usize| {
        let need = (RELATIVE + parts) as u32;
        if len.read_once() < need || out.is_null() {
            len.write(need);
            return Err(NtStatus::BUFFER_TOO_SMALL);
        }
        Ok(())
    };
    fits(from.length())?;
    let answer = |copy: &mut SdCopy| {
        // The parts may be longer than they were.
        fits(copy.parts().length())?;
        put(out.cast(), copy.to_relative()?);
        Ok(())
    };
    ptr::keeping(SdCopy::of(from)?, answer).1
}

/// Either form is converted (phnt's note), of any revision (run A41).
#[unsafe(no_mangle)]
pub extern "system" fn RtlMakeSelfRelativeSD(p: Sd, out: Sd, len: GuestPtr<u32>) -> NtStatus {
    code(make_relative(&Places::of(p, Start::of(p)), out, len))
}

/// A self-relative descriptor is `STATUS_BAD_DESCRIPTOR_FORMAT`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAbsoluteToSelfRelativeSD(p: Sd, out: Sd, len: GuestPtr<u32>) -> NtStatus {
    let start = Start::of(p);
    if start.is_relative() {
        return NtStatus::BAD_DESCRIPTOR_FORMAT;
    }
    code(make_relative(&Places::of(p, start), out, len))
}

/// The places of a new absolute descriptor's parts.
#[derive(Clone, Copy, Default)]
struct New {
    owner: GuestPtr<Sid>,
    group: GuestPtr<Sid>,
    sacl: GuestPtr<Acl>,
    dacl: GuestPtr<Acl>,
}

impl New {
    /// Of the parts of the self-relative descriptor `from` when they begin at `to`.
    fn moved(to: GuestPtr<u8>, from: &[u8]) -> New {
        fn at<T>(to: GuestPtr<u8>, offset: u32) -> GuestPtr<T> {
            (offset as usize).checked_sub(RELATIVE).map_or(GuestPtr::null(), |n| to.add(n).cast())
        }
        let h = SecurityDescriptorRelative::read_from(from).unwrap_or_default();
        New { owner: at(to, h.owner), group: at(to, h.group), sacl: at(to, h.sacl), dacl: at(to, h.dacl) }
    }

    /// Write the header at `out` of an absolute descriptor that starts like `start`.
    fn write(self, out: Sd, start: Start) {
        out.write(SecurityDescriptor {
            revision: start.revision,
            sbz1: start.rm,
            control: start.control & !SE_SELF_RELATIVE,
            owner: self.owner.arg(),
            group: self.group.arg(),
            sacl: self.sacl.arg(),
            dacl: self.dacl.arg(),
            ..Default::default()
        });
    }
}

/// A buffer of the program's for a part of a descriptor, and where its size is.
struct Room<T> {
    at: GuestPtr<T>,
    size: GuestPtr<u32>,
}

impl<T> Room<T> {
    /// Is there room for `part`?
    fn fits(&self, part: Option<&[u8]>) -> bool {
        self.size.read_once() as usize >= part.map_or(0, <[u8]>::len)
    }

    /// Store what `part` needs.
    fn need(&self, part: Option<&[u8]>) {
        self.size.write(part.map_or(0, <[u8]>::len) as u32);
    }

    /// Copy `part` here; where it is then.
    fn take(&self, part: Option<&[u8]>) -> GuestPtr<T> {
        part.map_or(GuestPtr::null(), |bytes| {
            ptr::write_bytes(self.at.cast(), bytes);
            self.at
        })
    }
}

/// The header and each component into a buffer of its own. When one is short, every
/// size is stored and nothing else (Learn's `MakeAbsoluteSD`); else none is (run A42).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSelfRelativeToAbsoluteSD(
    p: Sd,
    out: Sd,
    out_size: GuestPtr<u32>,
    dacl: GuestPtr<Acl>,
    dacl_size: GuestPtr<u32>,
    sacl: GuestPtr<Acl>,
    sacl_size: GuestPtr<u32>,
    owner: GuestPtr<Sid>,
    owner_size: GuestPtr<u32>,
    group: GuestPtr<Sid>,
    group_size: GuestPtr<u32>,
) -> NtStatus {
    let from = match SdCopy::relative(p) {
        Err(s) => return s,
        Ok(from) => from,
    };
    let (owner, group) = (Room { at: owner, size: owner_size }, Room { at: group, size: group_size });
    let (sacl, dacl) = (Room { at: sacl, size: sacl_size }, Room { at: dacl, size: dacl_size });
    let (_, done) = ptr::keeping(from, |from| {
        let parts = from.parts();
        let fits = out_size.read_once() as usize >= ABSOLUTE
            && owner.fits(parts.owner)
            && group.fits(parts.group)
            && sacl.fits(parts.sacl)
            && dacl.fits(parts.dacl);
        if !fits {
            out_size.write(ABSOLUTE as u32);
            owner.need(parts.owner);
            group.need(parts.group);
            sacl.need(parts.sacl);
            dacl.need(parts.dacl);
            return Err(NtStatus::BUFFER_TOO_SMALL);
        }
        let new = New {
            owner: owner.take(parts.owner),
            group: group.take(parts.group),
            sacl: sacl.take(parts.sacl),
            dacl: dacl.take(parts.dacl),
        };
        new.write(out, from.start);
        Ok(())
    });
    code(done)
}

/// In place: the absolute header, then the components, which on x64 the
/// larger header moves (phnt's note). `BufferSize` is the whole buffer's,
/// and what is needed when that is too small, a multiple of an address's
/// size (run 52106714478, D1417). NULL is a wrong parameter, any revision is taken
/// (run A41).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSelfRelativeToAbsoluteSD2(p: Sd, size: GuestPtr<u32>) -> NtStatus {
    fn convert(from: &SdCopy, p: Sd, size: GuestPtr<u32>) -> Result<(), NtStatus> {
        let need = (ABSOLUTE + from.parts().length()).next_multiple_of(size_of::<usize>()) as u32;
        let room = size.read_once();
        size.write(need);
        if room < need {
            return Err(NtStatus::BUFFER_TOO_SMALL);
        }
        // The components keep the places that they have after the relative header.
        let write = |relative: &mut Bytes| {
            let to = p.add(1).cast();
            ptr::write_bytes(to, &relative[RELATIVE..]);
            New::moved(to, relative).write(p, from.start);
        };
        ptr::keeping(from.to_relative()?, write);
        Ok(())
    }
    if p.is_null() {
        return NtStatus::INVALID_PARAMETER_1;
    }
    if size.is_null() {
        return NtStatus::INVALID_PARAMETER_2;
    }
    let from = match SdCopy::relative(p) {
        Err(s) => return s,
        Ok(from) => from,
    };
    code(ptr::keeping(from, |from| convert(from, p, size)).1)
}

/// A new absolute descriptor on the process heap, in one block, with the lists of the
/// self-relative one `from`. The owner and the group are the program's own.
pub(crate) fn with_lists(from: &[u8], owner: GuestPtr<Sid>, group: GuestPtr<Sid>) -> Result<HeapBlock, NtStatus> {
    let parts = &from[RELATIVE..];
    let block = HeapBlock::new((ABSOLUTE + parts.len()) as u64).ok_or(NtStatus::NO_MEMORY)?;
    let new: Sd = block.start();
    let to = new.add(1).cast();
    ptr::write_bytes(to, parts);
    New { owner, group, ..New::moved(to, from) }.write(new, Start::of(ptr::start_of(from).cast()));
    Ok(block)
}

/// A copy on the process heap, of the form that the descriptor has: an absolute one's
/// has the same owner, group and lists, which are not looked at but for their lengths.
/// Its block has the size that a self-relative copy would have (run A42).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopySecurityDescriptor(p: Sd, out: GuestPtr<Sd>) -> NtStatus {
    let start = Start::of(p);
    if start.is_relative() {
        let copy = SdCopy::of_any_revision(p).and_then(|copy| copy.to_relative());
        return code(copy.and_then(|copy| copies::give(out, copy)));
    }
    let head = p.read();
    let size = RELATIVE + Places::of(p, start).length();
    code(copies::zeroed(size.max(ABSOLUTE)).and_then(|mut copy| {
        ptr::start_of_mut(&mut copy).cast().write(head);
        copies::give(out, copy)
    }))
}

/// What `RtlReplaceSidInSd` does to each SID.
struct Replace {
    old: SidCopy,
    new: GuestPtr<Sid>,
    /// Its sub-authorities, as many as `old` has: read when a SID is found, for a
    /// shorter `new` may have no more behind it.
    subs: Option<SidCopy>,
    changes: u32,
}

impl Replace {
    /// The SID at `p`, of which there are no more than `room` bytes.
    fn one(&mut self, p: GuestPtr<Sid>, room: usize) {
        const HEAD: usize = size_of::<Sid>();
        let (old, new) = (&self.old, self.new);
        let found = SidCopy::read(p).filter(|s| s.bytes().len() <= room);
        if found.is_some_and(|s| descriptor::has_prefix(s.bytes(), old.bytes())) {
            let subs = self.subs.get_or_insert_with(|| old.of_this_length(new));
            ptr::write_bytes(p.add(1).cast(), &subs.bytes()[HEAD..]);
            self.changes += 1;
        }
    }

    /// Those of the list at `p`.
    fn list(&mut self, p: GuestPtr<Acl>) {
        for (at, ace) in acl::places(p) {
            /// Up to the flags of an object entry.
            const FIRST: usize = 12;
            let size = usize::from(ace.ace_size);
            let mut first = [0; FIRST];
            let first = &mut first[..size.min(FIRST)];
            ptr::read_bytes_into(at.cast(), first);
            ptr::start_of_mut(first).cast::<AceHeader>().write(ace);
            if let Some(offset) = rules::sid_offset(first)
                && offset <= size
            {
                self.one(at.cast::<u8>().add(offset).cast(), size - offset);
            }
        }
    }
}

/// Every SID that starts with `old`'s authority and sub-authorities gets as
/// many of `new`'s sub-authorities in their place: the owner's, the group's
/// and the entries'. The SID there keeps its header, the authority too
/// (phnt), so `new`'s is not used. A `new` with fewer sub-authorities than
/// `old` is taken too: as many are read from it (run 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn RtlReplaceSidInSd(
    p: Sd,
    old: GuestPtr<Sid>,
    new: GuestPtr<Sid>,
    changes: GuestPtr<u32>,
) -> NtStatus {
    changes.write(0);
    let (Some(old), Some(_)) = (SidCopy::present(old), SidCopy::present(new)) else {
        return NtStatus::INVALID_SID;
    };
    let from = match Places::known(p) {
        Err(s) => return s,
        Ok(from) => from,
    };
    match SdCopy::of(&from) {
        Err(s) => return s,
        Ok(copy) if !copy.parts().valid() => return NtStatus::INVALID_SECURITY_DESCR,
        Ok(_) => {}
    }
    let mut replace = Replace { old, new, subs: None, changes: 0 };
    from.sids().for_each(|p| replace.one(p, usize::MAX));
    from.lists().for_each(|p| replace.list(p));
    changes.write(replace.changes);
    NtStatus::SUCCESS
}
