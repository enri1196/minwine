//! Access control lists (M11, D1273). The rules are `rtl::acl`'s; this
//! module reads and writes the program's memory. What needs a list's entries whole
//! has a copy of it, and what only finds their places reads each header once
//! (D1429).

use nt_types::NtStatus;
use nt_types::abi::{AceHeader, Acl, Plain};
use rtl::acl::{self, Ace, Error};
use rtl::claims::{self, Value};

use crate::copies::{self, Bytes, Things, copied, move_to, none, push};
use crate::ptr::{self, GuestPtr, GuestSlice, attempt};
use crate::secabi::{AclSizeInformation, Claim, ClaimValues, Claims, Guid, OctetString, Sid};
use crate::secdesc::code;
use crate::sid::{SidCopy, failure, status};
use crate::text;

/// What [`Copying::of`] copies of a list.
#[derive(Clone, Copy)]
struct Copying {
    /// What cannot be read raises; else the list is one that is not valid.
    raises: bool,
    /// The entries whole, not only what `acl::valid` looks at.
    whole: bool,
}

impl Copying {
    /// A list as `RtlValidAcl` sees it.
    const CHECKED: Copying = Copying { raises: false, whole: false };

    /// Read what is at `offset` of the list at `p`. Can it be read?
    fn read(self, p: GuestPtr<Acl>, offset: usize, to: &mut [u8]) -> bool {
        let mut read = || GuestSlice::new(p.cast::<u8>().add(offset), to.len()).read_into(to);
        if self.raises {
            read();
            return true;
        }
        attempt(read).is_some()
    }

    /// The entry at `offset`, whose header is `ace`, into its bytes in the copy.
    fn entry(self, p: GuestPtr<Acl>, offset: usize, ace: AceHeader, to: &mut [u8]) -> bool {
        /// Up to the flags of an object entry.
        const FIRST: usize = 12;
        ptr::start_of_mut(to).cast().write(ace);
        let first = if self.whole { to.len() } else { to.len().min(FIRST) };
        if !self.read(p, offset + AceHeader::SIZE, &mut to[AceHeader::SIZE..first]) {
            return false;
        }
        // The revision and the count of its SIDs.
        let sids = if self.whole { 0 } else { 1 + usize::from(ace.ace_type == acl::ALLOWED_COMPOUND) };
        let mut at = acl::sid_offset(to);
        for _ in 0..sids {
            let Some(start) = at.and_then(|at| to.get_mut(at..at + 2)) else { break };
            let sid = offset + at.unwrap_or_default();
            if !self.read(p, sid, start) {
                return false;
            }
            at = at.map(|at| at + rtl::sid::length(to[at + 1]));
        }
        true
    }

    /// A copy of the list at `p`, with zeroes for what is not copied, that behind its
    /// entries too: the program need not have it (run A40). Nothing for NULL, a size
    /// less than a header's, and what cannot be read, which are no valid lists.
    fn of(self, p: GuestPtr<Acl>) -> Result<Bytes, NtStatus> {
        let mut head = [0; Acl::SIZE];
        if p.is_null() || !self.read(p, 0, &mut head) {
            return Ok(none());
        }
        let Some(head) = Acl::read_from(&head).filter(|h| usize::from(h.acl_size) >= Acl::SIZE) else {
            return Ok(none());
        };
        let (all, there) = ptr::keeping(copies::zeroed(head.acl_size.into())?, |all| {
            ptr::start_of_mut(all).cast().write(head);
            let mut there = true;
            let header = |offset| {
                let mut ace = [0; AceHeader::SIZE];
                there &= self.read(p, offset, &mut ace);
                AceHeader::read_from(&ace).unwrap_or_default()
            };
            let copied = acl::places(head, header)
                .map_while(Result::ok)
                .all(|(at, ace)| self.entry(p, at, ace, &mut all[at..at + usize::from(ace.ace_size)]));
            there && copied
        });
        Ok(if there { all } else { none() })
    }
}

/// The entries of the list at `p` with their headers, up to a malformed one.
pub(crate) fn places(p: GuestPtr<Acl>) -> impl Iterator<Item = (GuestPtr<AceHeader>, AceHeader)> {
    let entries = List::at(p).map(|list| (list, list.entries()));
    entries
        .into_iter()
        .flat_map(|(list, entries)| entries.map_while(Result::ok).map(move |(offset, ace)| (list.place(offset), ace)))
}

/// A list of the program's by the header that it had once.
#[derive(Clone, Copy)]
struct List {
    at: GuestPtr<Acl>,
    head: Acl,
}

impl List {
    /// `None` for NULL and a size that is less than a header's.
    fn at(at: GuestPtr<Acl>) -> Option<List> {
        if at.is_null() {
            return None;
        }
        Some(List { at, head: at.read_once() }).filter(|list| usize::from(list.head.acl_size) >= Acl::SIZE)
    }

    fn has_revision(&self) -> bool {
        (acl::MIN_ACL_REVISION..=acl::MAX_ACL_REVISION).contains(&self.head.acl_revision.into())
    }

    fn place(self, offset: usize) -> GuestPtr<AceHeader> {
        self.at.cast::<u8>().add(offset).cast()
    }

    /// The offset and the header of each entry; an `Err` ends a malformed list.
    fn entries(self) -> impl Iterator<Item = Result<(usize, AceHeader), Error>> {
        acl::places(self.head, move |offset| self.place(offset).read_once())
    }

    /// Can the entries' headers be read? A list of which they cannot is one that is not
    /// valid where an entry is added (run A42).
    fn are_there(self) -> bool {
        let mut there = true;
        let header = |offset| {
            let ace = attempt(|| self.place(offset).read_once());
            there &= ace.is_some();
            ace.unwrap_or_default()
        };
        acl::places(self.head, header).all(|e| e.is_ok());
        there
    }

    /// `AceSize` of the entry at `offset`, whatever it is.
    fn size_at(&self, offset: usize) -> u16 {
        self.place(offset).read_once().ace_size
    }

    /// The bytes the header and the entries take; `None` for a malformed list.
    fn used(self) -> Option<usize> {
        self.entries().try_fold(Acl::SIZE, |_, e| e.ok().map(|(at, ace)| at + usize::from(ace.ace_size)))
    }

    /// Where the entry `ace` goes at the end of the list, and the header that the
    /// list has then.
    fn room(self, revision: u32, ace: &Ace) -> Result<(usize, Acl), Error> {
        let mut head = [0; Acl::SIZE];
        self.head.write_to(&mut head);
        let bytes = self.at.cast::<u8>();
        acl::append(&|i| head.get(i).copied().unwrap_or_else(|| bytes.add(i).read_once()), revision, ace.size())
    }

    /// Write `ace` where [`room`](Self::room) is for it.
    fn put(self, (offset, head): (usize, Acl), ace: &Ace) -> Result<(), Error> {
        let to = self.at.cast::<u8>().add(offset);
        ace.write(&mut |at, bytes| ptr::write_bytes(to.add(at), bytes))?;
        self.at.write(head);
        Ok(())
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateAcl(p: GuestPtr<Acl>, len: u32, revision: u32) -> NtStatus {
    status(acl::init_acl(len, revision).map(|head| p.write(head)))
}

/// FALSE for a list that cannot be read, which raises no exception (D1429).
#[unsafe(no_mangle)]
pub extern "system" fn RtlValidAcl(p: GuestPtr<Acl>) -> u8 {
    Copying::CHECKED.of(p).is_ok_and(|list| acl::valid(&list)).into()
}

/// `BOOLEAN RtlOwnerAcesPresent(PACL pAcl)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlOwnerAcesPresent(p: GuestPtr<Acl>) -> u8 {
    Copying { raises: true, whole: true }.of(p).is_ok_and(|list| acl::has_owner_rights(&list)).into()
}

/// The end of a list of the program's, where an entry goes.
#[derive(Clone, Copy)]
struct End {
    list: GuestPtr<Acl>,
    /// `AceRevision`: the list's becomes the larger of the two.
    revision: u32,
}

impl End {
    fn append(self, ace: &Ace) -> Result<(), Error> {
        // A list that is too short for a header is malformed, or of no revision.
        let list = List { at: self.list, head: self.list.read_once() };
        if !list.are_there() {
            return Err(Error::InvalidAcl);
        }
        list.put(list.room(self.revision, ace)?, ace)
    }

    /// Append an entry of the plain shape.
    fn plain(self, ty: u8, flags: Flags, mask: u32, sid: GuestPtr<Sid>) -> NtStatus {
        status((|| {
            let sid = SidCopy::checked(sid)?;
            self.append(&Ace::plain(ty, flags.checked()?, mask, sid.bytes()))
        })())
    }

    /// Append an object entry, or with neither GUID the plain one (phnt's
    /// note). An object entry needs revision 4 (`ACL_REVISION_DS`, Learn).
    fn object(self, types: Types, flags: Flags, mask: u32, guids: Guids, sid: GuestPtr<Sid>) -> NtStatus {
        if guids.object.is_null() && guids.inherited.is_null() {
            return self.plain(types.plain, flags, mask, sid);
        }
        let guid = |g: GuestPtr<Guid>| (!g.is_null()).then(|| g.read());
        status((|| {
            let sid = SidCopy::checked(sid)?;
            if self.revision != acl::MAX_ACL_REVISION {
                return Err(Error::RevisionMismatch);
            }
            let flags = flags.checked()?;
            let (object, inherited) = (guid(guids.object), guid(guids.inherited));
            self.append(&Ace::object(types.object, flags, mask, object.as_ref(), inherited.as_ref(), sid.bytes()))
        })())
    }
}

/// `AceFlags`, and those that the entry may have besides the inheritance ones.
#[derive(Clone, Copy)]
struct Flags {
    given: u32,
    extra: u32,
}

impl Flags {
    fn checked(self) -> Result<u8, Error> {
        acl::check_flags(self.given, self.extra)
    }

    /// The audit flags of the two BOOLEANs and those given with the entry's.
    fn audit(given: u32, success: u8, failure: u8) -> Flags {
        let bit = |on: u8, f: u32| if on != 0 { f } else { 0 };
        Flags {
            given: given | bit(success, acl::AUDIT_SUCCESS) | bit(failure, acl::AUDIT_FAILURE),
            extra: acl::AUDIT_SUCCESS | acl::AUDIT_FAILURE,
        }
    }
}

/// The type of an entry without object types and of the one with them.
struct Types {
    plain: u8,
    object: u8,
}

/// The two types of an object entry, NULL for one it lacks.
struct Guids {
    object: GuestPtr<Guid>,
    inherited: GuestPtr<Guid>,
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAccessAllowedAce(
    list: GuestPtr<Acl>,
    revision: u32,
    mask: u32,
    sid: GuestPtr<Sid>,
) -> NtStatus {
    RtlAddAccessAllowedAceEx(list, revision, 0, mask, sid)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAccessAllowedAceEx(
    list: GuestPtr<Acl>,
    revision: u32,
    flags: u32,
    mask: u32,
    sid: GuestPtr<Sid>,
) -> NtStatus {
    let flags = Flags { given: flags, extra: acl::CRITICAL };
    End { list, revision }.plain(acl::ACCESS_ALLOWED_ACE_TYPE, flags, mask, sid)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAccessDeniedAce(
    list: GuestPtr<Acl>,
    revision: u32,
    mask: u32,
    sid: GuestPtr<Sid>,
) -> NtStatus {
    RtlAddAccessDeniedAceEx(list, revision, 0, mask, sid)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAccessDeniedAceEx(
    list: GuestPtr<Acl>,
    revision: u32,
    flags: u32,
    mask: u32,
    sid: GuestPtr<Sid>,
) -> NtStatus {
    End { list, revision }.plain(acl::ACCESS_DENIED, Flags { given: flags, extra: 0 }, mask, sid)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAuditAccessAce(
    list: GuestPtr<Acl>,
    revision: u32,
    mask: u32,
    sid: GuestPtr<Sid>,
    success: u8,
    failure: u8,
) -> NtStatus {
    RtlAddAuditAccessAceEx(list, revision, 0, mask, sid, success, failure)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAuditAccessAceEx(
    list: GuestPtr<Acl>,
    revision: u32,
    flags: u32,
    mask: u32,
    sid: GuestPtr<Sid>,
    success: u8,
    failure: u8,
) -> NtStatus {
    End { list, revision }.plain(acl::SYSTEM_AUDIT, Flags::audit(flags, success, failure), mask, sid)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAccessAllowedObjectAce(
    list: GuestPtr<Acl>,
    revision: u32,
    flags: u32,
    mask: u32,
    object: GuestPtr<Guid>,
    inherited: GuestPtr<Guid>,
    sid: GuestPtr<Sid>,
) -> NtStatus {
    let types = Types { plain: acl::ACCESS_ALLOWED_ACE_TYPE, object: acl::ALLOWED_OBJECT };
    let flags = Flags { given: flags, extra: acl::CRITICAL };
    End { list, revision }.object(types, flags, mask, Guids { object, inherited }, sid)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAccessDeniedObjectAce(
    list: GuestPtr<Acl>,
    revision: u32,
    flags: u32,
    mask: u32,
    object: GuestPtr<Guid>,
    inherited: GuestPtr<Guid>,
    sid: GuestPtr<Sid>,
) -> NtStatus {
    let types = Types { plain: acl::ACCESS_DENIED, object: acl::DENIED_OBJECT };
    End { list, revision }.object(types, Flags { given: flags, extra: 0 }, mask, Guids { object, inherited }, sid)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAuditAccessObjectAce(
    list: GuestPtr<Acl>,
    revision: u32,
    flags: u32,
    mask: u32,
    object: GuestPtr<Guid>,
    inherited: GuestPtr<Guid>,
    sid: GuestPtr<Sid>,
    success: u8,
    failure: u8,
) -> NtStatus {
    let types = Types { plain: acl::SYSTEM_AUDIT, object: acl::AUDIT_OBJECT };
    let flags = Flags::audit(flags, success, failure);
    End { list, revision }.object(types, flags, mask, Guids { object, inherited }, sid)
}

/// A compound entry (type 4): the server's SID, then the client's. The
/// ACL's revision must be 3 or more (inferred from `ACL_REVISION3`).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddCompoundAce(
    list: GuestPtr<Acl>,
    revision: u32,
    kind: u8,
    mask: u32,
    server: GuestPtr<Sid>,
    client: GuestPtr<Sid>,
) -> NtStatus {
    status((|| {
        let (server, client) = (SidCopy::checked(server)?, SidCopy::checked(client)?);
        if kind != acl::COMPOUND_IMPERSONATION {
            return Err(Error::InvalidParameter);
        }
        if revision < acl::ACL_REVISION3 {
            return Err(Error::RevisionMismatch);
        }
        End { list, revision }.append(&Ace::compound(kind, mask, server.bytes(), client.bytes()))
    })())
}

/// The mandatory label's entry: the argument order is phnt's. The type must
/// be the label's, the SID one of authority 16, the mask of the three
/// `SYSTEM_MANDATORY_LABEL_NO_*_UP` bits. The SID is read last: a wrong type
/// or mask with a SID that is none is refused, not a fault (D1401).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddMandatoryAce(
    list: GuestPtr<Acl>,
    revision: u32,
    flags: u32,
    sid: GuestPtr<Sid>,
    ty: u8,
    mask: u32,
) -> NtStatus {
    if ty != acl::MANDATORY_LABEL || mask & !acl::LABEL_MASK != 0 {
        return NtStatus::INVALID_PARAMETER;
    }
    status((|| {
        let sid = SidCopy::checked(sid)?;
        rtl::sid::label_level(sid.bytes()).ok_or(Error::InvalidParameter)?;
        End { list, revision }.append(&Ace::plain(ty, acl::check_flags(flags, 0)?, mask, sid.bytes()))
    })())
}

/// The access filter's entry (type 0x15): `buffer`, the condition, follows
/// the SID. It is required, but not looked at, and the flag
/// `TRUST_PROTECTED_FILTER_ACE_FLAG` is refused (run 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAccessFilterAce(
    list: GuestPtr<Acl>,
    revision: u32,
    flags: u32,
    sid: GuestPtr<Sid>,
    ty: u8,
    mask: u32,
    buffer: GuestPtr<u8>,
    len: u16,
) -> NtStatus {
    let sid = match SidCopy::checked(sid) {
        Ok(sid) => sid,
        Err(e) => return failure(e),
    };
    if ty != acl::ACCESS_FILTER || mask & !acl::FILTER_MASK != 0 || buffer.is_null() || len == 0 {
        return NtStatus::INVALID_PARAMETER;
    }
    let flags = match acl::check_flags(flags, 0) {
        Ok(flags) => flags,
        Err(e) => return failure(e),
    };
    let condition = match copied(GuestSlice::new(buffer, len.into())) {
        Ok(condition) => condition,
        Err(s) => return s,
    };
    let (_, done) = ptr::keeping(condition, |condition| {
        End { list, revision }.append(&Ace::plain(ty, flags, mask, sid.bytes()).with_tail(condition))
    });
    status(done)
}

/// A claim's value, copied.
enum Own {
    Number(u64),
    Text(Bytes),
    Counted(Bytes),
}

impl Own {
    fn value(&self) -> Value<'_> {
        match self {
            Own::Number(v) => Value::Number(*v),
            Own::Text(text) => Value::Text(text),
            Own::Counted(bytes) => Value::Counted(bytes),
        }
    }

    /// The bytes it takes at least.
    fn size(&self) -> usize {
        match self {
            Own::Number(v) => size_of_val(v),
            Own::Text(bytes) | Own::Counted(bytes) => bytes.len(),
        }
    }
}

/// `CLAIM_SECURITY_ATTRIBUTE_V1`, copied.
struct OwnClaim {
    head: Claim,
    name: Bytes,
    values: Things<Own>,
}

/// More bytes than an entry can have, in one part of a claim.
const TOO_MUCH: usize = u16::MAX as usize;

/// `bytes`, copied; what no entry has room for is refused.
fn part(bytes: GuestSlice<u8>) -> Result<Bytes, NtStatus> {
    if bytes.len() > TOO_MUCH { Err(NtStatus::INVALID_PARAMETER) } else { copied(bytes) }
}

/// The bytes of the UTF-16 text at `p`, without the terminator.
fn text_part(p: GuestPtr<u16>) -> Result<Bytes, NtStatus> {
    let units = text::terminated(p);
    part(GuestSlice::new(units.ptr().cast(), units.byte_len()))
}

impl OwnClaim {
    /// Value `i` of the ones at `values`.
    fn value(&self, values: GuestPtr<ClaimValues>, i: usize) -> Result<Own, NtStatus> {
        Ok(match self.head.value_type {
            claims::STRING => Own::Text(text_part(values.cast::<GuestPtr<u16>>().add(i).read())?),
            claims::SID | claims::OCTETS => {
                let e = values.cast::<OctetString>().add(i).read();
                Own::Counted(part(GuestSlice::new(e.value, e.length as usize))?)
            }
            _ => Own::Number(values.cast::<u64>().add(i).read()),
        })
    }

    /// Copy the name and the values.
    fn fill(&mut self) -> Result<(), NtStatus> {
        self.name = text_part(self.head.name)?;
        // No entry has room for more offsets.
        if self.head.value_count == 0 || self.head.value_count as usize > TOO_MUCH / 4 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let mut size = 0;
        for i in 0..self.head.value_count as usize {
            let value = self.value(self.head.values, i)?;
            size += value.size();
            if size > TOO_MUCH {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            push(&mut self.values, value)?;
        }
        Ok(())
    }

    /// The claim `info` describes: one attribute of version 1 (Learn's
    /// `AddResourceAttributeAce`).
    fn read(info: GuestPtr<Claims>) -> Result<OwnClaim, NtStatus> {
        const BAD: NtStatus = NtStatus::INVALID_PARAMETER;
        if info.is_null() {
            return Err(BAD);
        }
        let all = info.read();
        if all.attribute.is_null() || all.version != 1 || all.attribute_count != 1 {
            return Err(BAD);
        }
        let head = all.attribute.read();
        // Learn gives a fully qualified binary name's relative form as the offset
        // of its structure, whose name is an address, and not how the name is
        // stored; [MS-DTYP] 2.4.10.1 lacks the type. Windows refuses the probe's
        // with this status, and so is every one here (D1274, D1417).
        let known = [claims::INT64, claims::UINT64, claims::STRING, claims::SID, claims::BOOLEAN, claims::OCTETS];
        if !known.contains(&head.value_type) || head.values.is_null() {
            return Err(BAD);
        }
        let (claim, done) = ptr::keeping(OwnClaim { head, name: none(), values: none() }, OwnClaim::fill);
        done.map(|()| claim)
    }

    /// Its relative form, which an entry has.
    fn relative(&self) -> Result<Bytes, NtStatus> {
        let Claim { value_type, flags, value_count, .. } = self.head;
        let value = |i: u32| self.values[i as usize].value();
        copies::built(|put| claims::relative(&self.name, value_type, flags, value_count, &value, put).map_err(failure))
    }
}

/// The resource attribute's entry (type 0x12): the mask is 0 and the SID
/// Everyone's (Learn). `ReturnLength` is what the ACL uses, or needs when
/// there is no room, which is `STATUS_ALLOTTED_SPACE_EXCEEDED` (run
/// 52106714478, D1417; Learn's `ERROR_INSUFFICIENT_BUFFER` for the Win32 form
/// is not what that status gives). It is 0 for another refusal, and needs a place
/// (run A41).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddResourceAttributeAce(
    list: GuestPtr<Acl>,
    revision: u32,
    flags: u32,
    mask: u32,
    sid: GuestPtr<Sid>,
    info: GuestPtr<Claims>,
    out: GuestPtr<u32>,
) -> NtStatus {
    if out.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    out.write(0);
    let sid = match SidCopy::checked(sid) {
        Err(e) => return failure(e),
        Ok(sid) => sid,
    };
    let flags = acl::check_flags(flags, 0);
    let (Ok(flags), 0, true) = (flags, mask, sid.bytes() == rtl::sid::EVERYONE) else {
        return NtStatus::INVALID_PARAMETER;
    };
    let claim = match OwnClaim::read(info).and_then(|claim| claim.relative()) {
        Err(s) => return s,
        Ok(claim) => claim,
    };
    let (_, done) = ptr::keeping(claim, |claim| {
        let ace = Ace::plain(acl::RESOURCE_ATTRIBUTE, flags, 0, sid.bytes()).with_tail(claim);
        let list = List::at(list).ok_or(Error::InvalidAcl)?;
        let used = list.used().ok_or(Error::InvalidAcl)?;
        let room = list.room(revision, &ace);
        if matches!(room, Ok(_) | Err(Error::AllottedSpaceExceeded)) {
            out.write((used + ace.size()) as u32);
        }
        list.put(room?, &ace)
    });
    status(done)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAce(
    list: GuestPtr<Acl>,
    revision: u32,
    index: u32,
    entries: GuestPtr<AceHeader>,
    len: u32,
) -> NtStatus {
    let added = match copied(GuestSlice::new(entries.cast(), len as usize)) {
        Err(s) => return s,
        Ok(added) => added,
    };
    let (_, done) = ptr::keeping(added, |added| {
        let place = acl::insert(&Copying::CHECKED.of(list)?, revision, index, added).map_err(failure)?;
        let (from, n) = place.tail;
        let to = list.cast::<u8>().add(from);
        move_to(to.add(added.len()), GuestSlice::new(to, n));
        ptr::write_bytes(to, added);
        list.write(place.header);
        Ok(())
    });
    code(done)
}

/// The bytes the entry took at the end of the list become zero.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteAce(list: GuestPtr<Acl>, index: u32) -> NtStatus {
    let copy = match Copying::CHECKED.of(list) {
        Err(s) => return s,
        Ok(copy) => copy,
    };
    let (Ok(((from, len), end)), Some(head)) = (acl::delete(&copy, index), acl::header(&copy)) else {
        return NtStatus::INVALID_PARAMETER;
    };
    drop(copy);
    let (to, after) = (list.cast::<u8>().add(from), end - from - len);
    move_to(to, GuestSlice::new(to.add(len), after));
    GuestSlice::new(to.add(after), len).fill(0);
    list.write(Acl { ace_count: head.ace_count - 1, ..head });
    NtStatus::SUCCESS
}

/// The place is stored for an entry behind the list's end too, which is refused, and
/// so is a list of an unknown revision (runs A41 and A42).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetAce(p: GuestPtr<Acl>, index: u32, out: GuestPtr<GuestPtr<AceHeader>>) -> NtStatus {
    let Some(list) = List::at(p).filter(List::has_revision) else { return NtStatus::INVALID_PARAMETER };
    let Some((offset, there)) = acl::nth(list.head, index, |at| list.size_at(at)) else {
        return NtStatus::INVALID_PARAMETER;
    };
    out.write(list.place(offset));
    if there { NtStatus::SUCCESS } else { NtStatus::INVALID_PARAMETER }
}

/// The first entry of type `ty` from `*index` on, whose index is stored;
/// NULL without one.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindAceByType(p: GuestPtr<Acl>, ty: u8, index: GuestPtr<u32>) -> GuestPtr<AceHeader> {
    let from = if index.is_null() { 0 } else { index.read_once() as usize };
    let Some(list) = List::at(p) else { return GuestPtr::null() };
    let found = list.entries().map_while(Result::ok).enumerate().skip(from).find(|(_, (_, ace))| ace.ace_type == ty);
    let Some((i, (offset, _))) = found else { return GuestPtr::null() };
    if !index.is_null() {
        index.write(i as u32);
    }
    list.place(offset)
}

/// Behind the last entry: the address after the ACL for a full one (Learn's
/// `FindFirstFreeAce`), NULL when that entry ends behind the ACL. FALSE, and NULL, for
/// one that starts there (runs A41 and A42).
#[unsafe(no_mangle)]
pub extern "system" fn RtlFirstFreeAce(p: GuestPtr<Acl>, out: GuestPtr<GuestPtr<AceHeader>>) -> u8 {
    let list = List::at(p);
    let free = list.and_then(|list| acl::free(list.head, |at| list.size_at(at)));
    let place = |list: List| Some(list.place(free.filter(|end| *end <= list.head.acl_size.into())?));
    out.write(list.and_then(place).unwrap_or_default());
    free.is_some().into()
}

/// `ACL_INFORMATION_CLASS`: `AclRevisionInformation`,
/// `AclSizeInformation`.
const REVISION: u32 = 1;
const SIZE: u32 = 2;

/// `info` is what `class` says: a revision or an `ACL_SIZE_INFORMATION`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryInformationAcl(p: GuestPtr<Acl>, info: GuestPtr<u8>, len: u32, class: u32) -> NtStatus {
    let (head, used) = match (Copying { raises: true, whole: false }).of(p) {
        Err(s) => return s,
        Ok(list) if !acl::valid(&list) => return NtStatus::INVALID_PARAMETER,
        Ok(list) => (acl::header(&list).unwrap_or_default(), acl::used(&list).unwrap_or_default() as u32),
    };
    let need = match class {
        REVISION => size_of::<u32>(),
        SIZE => size_of::<AclSizeInformation>(),
        _ => return NtStatus::INVALID_INFO_CLASS,
    };
    if (len as usize) < need {
        return NtStatus::BUFFER_TOO_SMALL;
    }
    if class == REVISION {
        info.cast::<u32>().write(head.acl_revision.into());
    } else {
        info.cast::<AclSizeInformation>().write(AclSizeInformation {
            ace_count: head.ace_count.into(),
            acl_bytes_in_use: used,
            acl_bytes_free: u32::from(head.acl_size) - used,
        });
    }
    NtStatus::SUCCESS
}

/// Only the revision can be set, to any (run 52106714478, D1417), and of the list only
/// its header is looked at (run A42).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetInformationAcl(p: GuestPtr<Acl>, info: GuestPtr<u32>, len: u32, class: u32) -> NtStatus {
    if List::at(p).filter(List::has_revision).is_none() {
        return NtStatus::INVALID_PARAMETER;
    }
    if class != REVISION {
        return NtStatus::INVALID_INFO_CLASS;
    }
    if (len as usize) < size_of::<u32>() {
        return NtStatus::BUFFER_TOO_SMALL;
    }
    guest_common::field!(p, Acl.acl_revision).write(info.read() as u8);
    NtStatus::SUCCESS
}
