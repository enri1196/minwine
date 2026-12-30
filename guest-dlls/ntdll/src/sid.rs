//! SIDs, LUIDs and access masks (M11, D1273). The rules are `rtl::sid`'s
//! and `rtl::sidstr`'s; this module reads and writes the program's memory, each
//! byte of a SID once (D1429).

use guest_common::field;
use nt_types::abi::UnicodeString;
use nt_types::{NtStatus, Ptr};
use rtl::acl::Error;
use rtl::secdesc::{Mapping, map_generic};
use rtl::sid::{self, MAX_SUB_AUTHORITIES};

use crate::copies::{Headed, move_to, touch};
use crate::heap::{self, HeapBlock};
use crate::ptr::{self, GuestPtr, GuestSlice, attempt};
use crate::secabi::{GenericMapping, HASH_WORDS, Luid, Privilege, Sid, SidEntry, SidHash};
use crate::text;

/// The most bytes that a valid SID has.
const MOST: usize = sid::length(MAX_SUB_AUTHORITIES);

/// A valid SID of the program's, read once: what becomes of the program's
/// changes neither its bytes here nor how many they are.
#[derive(Clone)]
pub(crate) struct SidCopy {
    bytes: [u8; MOST],
    length: usize,
}

impl SidCopy {
    /// The SID at `p`; `None` for one that is not valid by `RtlValidSid`: that is
    /// NULL, a bad header, and what cannot be read, without an exception (run A41).
    pub(crate) fn read(p: GuestPtr<Sid>) -> Option<SidCopy> {
        attempt(|| SidCopy::present(p)).flatten()
    }

    /// The same, but what cannot be read raises.
    pub(crate) fn present(p: GuestPtr<Sid>) -> Option<SidCopy> {
        let head = valid_head(p)?;
        touch(rest(p, &head));
        // The program can have another one there after the fault that the touch may
        // make.
        let head = valid_head(p)?;
        let mut copy = SidCopy { bytes: [0; MOST], length: head.length() };
        ptr::start_of_mut(&mut copy.bytes).cast().write(head);
        rest(p, &head).read_into(&mut copy.bytes[size_of::<Sid>()..copy.length]);
        Some(copy)
    }

    /// The same, but NULL raises too.
    pub(crate) fn there(p: GuestPtr<Sid>) -> Option<SidCopy> {
        touch(GuestSlice::new(p, 1));
        SidCopy::present(p)
    }

    /// [`read`](Self::read), with ntdll's error for a bad one.
    pub(crate) fn checked(p: GuestPtr<Sid>) -> Result<SidCopy, Error> {
        SidCopy::read(p).ok_or(Error::InvalidSid)
    }

    /// The bytes at `p`, as many as this SID has, with nothing of them checked.
    pub(crate) fn of_this_length(&self, p: GuestPtr<Sid>) -> SidCopy {
        let mut copy = self.clone();
        GuestSlice::new(p.cast(), copy.length).read_into(&mut copy.bytes[..copy.length]);
        copy
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

/// The header of the SID at `p`; `None` for NULL or one that is not valid.
fn valid_head(p: GuestPtr<Sid>) -> Option<Sid> {
    if p.is_null() {
        return None;
    }
    Some(p.read_once()).filter(|h| sid::well_formed(h.revision, h.sub_authority_count))
}

/// The bytes that follow the header of the SID at `p`, as many as `head` says.
fn rest(p: GuestPtr<Sid>, head: &Sid) -> GuestSlice<u8> {
    GuestSlice::new(p.add(1).cast(), head.length() - size_of::<Sid>())
}

/// An `rtl` result as an NTSTATUS.
pub(crate) fn status(r: Result<(), Error>) -> NtStatus {
    r.map_or_else(failure, |()| NtStatus::SUCCESS)
}

/// An `rtl` error as an NTSTATUS.
pub(crate) fn failure(e: Error) -> NtStatus {
    NtStatus(e.status())
}

/// The sub-authorities of the SID at `p`.
fn sub_authorities(p: GuestPtr<Sid>) -> GuestPtr<u32> {
    p.add(1).cast()
}

/// Copy the SID at `from`, whose header is `head`, to `to`.
fn copy(to: GuestPtr<Sid>, from: GuestPtr<Sid>, head: Sid) {
    move_to(to.add(1).cast(), rest(from, &head));
    to.write(head);
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlLengthSid(p: GuestPtr<Sid>) -> u32 {
    sid::length(field!(p, Sid.sub_authority_count).read_once()) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlLengthRequiredSid(count: u32) -> u32 {
    sid::length_required(count)
}

/// phnt's shallow check: any revision with a low nibble of 1. NULL is not
/// valid, nor is one that cannot be read, which raises no exception (D1429).
#[unsafe(no_mangle)]
pub extern "system" fn RtlValidSid(p: GuestPtr<Sid>) -> u8 {
    SidCopy::read(p).is_some().into()
}

/// Whether two SIDs have the same bytes: the revision and count first, then the
/// rest of as many; the headers are not checked (Learn's `EqualSid`).
fn equal(a: GuestPtr<Sid>, b: GuestPtr<Sid>) -> bool {
    let start = a.cast::<[u8; 2]>().read_once();
    // Every SID's length is a number of words.
    let words = |p: GuestPtr<Sid>| GuestSlice::<u32>::new(p.cast(), sid::length(start[1]) / 4).iter();
    start == b.cast::<[u8; 2]>().read_once() && words(a).eq(words(b))
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlEqualSid(a: GuestPtr<Sid>, b: GuestPtr<Sid>) -> u8 {
    equal(a, b).into()
}

fn bytes_of(head: Sid) -> [u8; size_of::<Sid>()] {
    let mut bytes = [0; size_of::<Sid>()];
    ptr::start_of_mut(&mut bytes).cast().write(head);
    bytes
}

/// Whether two valid SIDs are the same but for the last sub-authority, which is not read
/// (run A40).
#[unsafe(no_mangle)]
pub extern "system" fn RtlEqualPrefixSid(a: GuestPtr<Sid>, b: GuestPtr<Sid>) -> u8 {
    let (Some(head), Some(other)) = (valid_head(a), valid_head(b)) else { return 0 };
    let first = |p| GuestSlice::new(sub_authorities(p), usize::from(head.sub_authority_count).saturating_sub(1)).iter();
    let (all, others) = (bytes_of(head), bytes_of(other));
    (all == others && first(a).eq(first(b))).into()
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlCopySid(len: u32, dst: GuestPtr<Sid>, src: GuestPtr<Sid>) -> NtStatus {
    let head = src.read_once();
    if head.length() > len as usize {
        return NtStatus::BUFFER_TOO_SMALL;
    }
    copy(dst, src, head);
    NtStatus::SUCCESS
}

/// The entries' SIDs go one after another into the area. Entries copied
/// before the area runs out stay, and the remainder is published only when
/// all were copied (phnt's note).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopySidAndAttributesArray(
    count: u32,
    src: GuestPtr<SidEntry>,
    area_size: u32,
    dst: GuestPtr<SidEntry>,
    area: GuestPtr<Sid>,
    remaining: GuestPtr<GuestPtr<Sid>>,
    remaining_size: GuestPtr<u32>,
) -> NtStatus {
    let (mut area, mut left) = (area, area_size);
    for i in 0..count as usize {
        let from = src.add(i).read();
        let head = from.sid.read_once();
        let len = head.length();
        if len > left as usize {
            return NtStatus::BUFFER_TOO_SMALL;
        }
        dst.add(i).write(SidEntry { sid: area, ..from });
        copy(area, from.sid, head);
        area = area.cast::<u8>().add(len).cast();
        left -= len as u32;
    }
    remaining.write(area);
    remaining_size.write(left);
    NtStatus::SUCCESS
}

/// The header of a new SID.
const fn new_head(identifier_authority: [u8; 6], count: u8) -> Sid {
    Sid { revision: 1, sub_authority_count: count, identifier_authority }
}

/// The header only: the caller stores the sub-authorities.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeSid(p: GuestPtr<Sid>, authority: GuestPtr<[u8; 6]>, count: u8) -> NtStatus {
    if count > MAX_SUB_AUTHORITIES {
        return NtStatus::INVALID_PARAMETER;
    }
    p.write(new_head(authority.read(), count));
    NtStatus::SUCCESS
}

/// `RtlInitializeSidEx`, which is C-variadic: `ptr.rs`'s thunk passes the
/// address of its first variadic argument, one per pointer-sized slot.
#[cfg_attr(not(windows), allow(dead_code))] // named by ptr.rs's assembly, which is Windows-only
pub(crate) extern "C" fn initialize_sid_va(
    p: GuestPtr<Sid>,
    authority: GuestPtr<[u8; 6]>,
    count: u8,
    args: GuestPtr<Ptr>, // raw-address: variadic arguments, as wide as a pointer
) -> NtStatus {
    let s = RtlInitializeSid(p, authority, count);
    if s == NtStatus::SUCCESS {
        for i in 0..count.into() {
            // A slot's lower half.
            sub_authorities(p).add(i).write(args.cast::<[u32; size_of::<Ptr>() / 4]>().add(i).read()[0]); // raw-address: variadic arguments, as wide as a pointer
        }
    }
    s
}

/// Give the program S-1-`authority`-`subs` at `out`, in a process heap block.
fn allocate(authority: GuestPtr<[u8; 6]>, subs: &[u32], out: GuestPtr<GuestPtr<Sid>>) -> NtStatus {
    let head = new_head(authority.read(), subs.len() as u8);
    let Some(block) = HeapBlock::new(head.length() as u64) else { return NtStatus::NO_MEMORY };
    block.start().write(head);
    GuestSlice::new(sub_authorities(block.start()), subs.len()).copy_from(subs);
    heap::give(out, block);
    NtStatus::SUCCESS
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAllocateAndInitializeSid(
    authority: GuestPtr<[u8; 6]>,
    count: u8,
    s0: u32,
    s1: u32,
    s2: u32,
    s3: u32,
    s4: u32,
    s5: u32,
    s6: u32,
    s7: u32,
    out: GuestPtr<GuestPtr<Sid>>,
) -> NtStatus {
    if count > sid::MAX_ALLOCATE_SUB_AUTHORITIES {
        return NtStatus::INVALID_SID;
    }
    allocate(authority, &[s0, s1, s2, s3, s4, s5, s6, s7][..count.into()], out)
}

/// The same from an array, of up to 15; more is `STATUS_INVALID_PARAMETER`,
/// unlike the fixed form's error (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAllocateAndInitializeSidEx(
    authority: GuestPtr<[u8; 6]>,
    count: u8,
    subs: GuestPtr<u32>,
    out: GuestPtr<GuestPtr<Sid>>,
) -> NtStatus {
    if count > MAX_SUB_AUTHORITIES {
        return NtStatus::INVALID_PARAMETER;
    }
    let mut all = [0u32; MAX_SUB_AUTHORITIES as usize];
    let all = &mut all[..count.into()];
    GuestSlice::new(subs, all.len()).read_into(all);
    allocate(authority, all, out)
}

/// NULL, as documented.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeSid(p: GuestPtr<Sid>) -> GuestPtr<Sid> {
    drop(HeapBlock::from_ptr(p));
    GuestPtr::null()
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlIdentifierAuthoritySid(p: GuestPtr<Sid>) -> GuestPtr<[u8; 6]> {
    field!(p, Sid.identifier_authority)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSubAuthoritySid(p: GuestPtr<Sid>, i: u32) -> GuestPtr<u32> {
    sub_authorities(p).add(i as usize)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSubAuthorityCountSid(p: GuestPtr<Sid>) -> GuestPtr<u8> {
    field!(p, Sid.sub_authority_count)
}

/// More units than a SID's text has: 183 with 15 sub-authorities.
const TEXT_UNITS: usize = 256;

/// The string and its terminator into the caller's buffer, or into one
/// `RtlFreeUnicodeString` frees.
#[unsafe(no_mangle)]
pub extern "system" fn RtlConvertSidToUnicodeString(
    s: GuestPtr<UnicodeString>,
    p: GuestPtr<Sid>,
    allocate: u8,
) -> NtStatus {
    let Some(sid) = SidCopy::read(p) else { return NtStatus::INVALID_SID };
    let (mut units, mut n) = ([0u16; TEXT_UNITS], 0);
    let format = rtl::sidstr::format(sid.bytes(), &mut |u| {
        units[n] = u;
        n += 1;
    });
    if format.is_err() {
        return NtStatus::INVALID_SID;
    }
    text::answer(s, &units[..n], allocate != 0, NtStatus::BUFFER_OVERFLOW).err().unwrap_or(NtStatus::SUCCESS)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlLengthSidAsUnicodeString(p: GuestPtr<Sid>, out: GuestPtr<u32>) -> NtStatus {
    let Some(sid) = SidCopy::read(p) else { return NtStatus::INVALID_SID };
    let head = sid.bytes().first_chunk().expect("a SID has a header");
    out.write(sid::string_capacity(head));
    NtStatus::SUCCESS
}

/// A SID of a name: the size is published whether or not it fits.
fn derived(name: GuestPtr<UnicodeString>, base: u32, out: GuestPtr<Sid>, len: GuestPtr<u32>) -> NtStatus {
    let need = sid::SERVICE_SID_LENGTH as u32;
    let room = len.read_once();
    len.write(need);
    if room < need {
        return NtStatus::BUFFER_TOO_SMALL;
    }
    let (bytes, n) = sid::service(text::counted(name.read()).iter(), base);
    ptr::write_bytes(out.cast(), &bytes[..n]);
    NtStatus::SUCCESS
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateServiceSid(
    name: GuestPtr<UnicodeString>,
    out: GuestPtr<Sid>,
    len: GuestPtr<u32>,
) -> NtStatus {
    derived(name, sid::SERVICE_BASE, out, len)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateVirtualAccountSid(
    name: GuestPtr<UnicodeString>,
    base: u32,
    out: GuestPtr<Sid>,
    len: GuestPtr<u32>,
) -> NtStatus {
    if !(sid::SERVICE_BASE..=sid::MAX_BASE).contains(&base) {
        return NtStatus::INVALID_PARAMETER;
    }
    derived(name, base, out, len)
}

/// Compare two mandatory labels' levels; the answer is FALSE with
/// `STATUS_INVALID_PARAMETER` for a SID that is none.
fn compare_levels(a: GuestPtr<Sid>, b: GuestPtr<Sid>, out: GuestPtr<u8>, holds: fn(u32, u32) -> bool) -> NtStatus {
    let level = |p| SidCopy::read(p).and_then(|s| sid::label_level(s.bytes()));
    answer(level(a).zip(level(b)).map(|(a, b)| holds(a, b)), out)
}

/// Store a BOOLEAN answer; none is FALSE and `STATUS_INVALID_PARAMETER`.
fn answer(v: Option<bool>, out: GuestPtr<u8>) -> NtStatus {
    out.write(v.unwrap_or(false).into());
    if v.is_some() { NtStatus::SUCCESS } else { NtStatus::INVALID_PARAMETER }
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSidDominates(a: GuestPtr<Sid>, b: GuestPtr<Sid>, out: GuestPtr<u8>) -> NtStatus {
    compare_levels(a, b, out, |a, b| a >= b)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSidEqualLevel(a: GuestPtr<Sid>, b: GuestPtr<Sid>, out: GuestPtr<u8>) -> NtStatus {
    compare_levels(a, b, out, |a, b| a == b)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSidIsHigherLevel(a: GuestPtr<Sid>, b: GuestPtr<Sid>, out: GuestPtr<u8>) -> NtStatus {
    compare_levels(a, b, out, |a, b| a > b)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSidDominatesForTrust(a: GuestPtr<Sid>, b: GuestPtr<Sid>, out: GuestPtr<u8>) -> NtStatus {
    // NULL is "no label"; a bad SID is not.
    let label = |p: GuestPtr<Sid>| if p.is_null() { Some(None) } else { SidCopy::read(p).map(Some) };
    let yes = label(a)
        .zip(label(b))
        .and_then(|(a, b)| sid::trust_dominates(a.as_ref().map(SidCopy::bytes), b.as_ref().map(SidCopy::bytes)));
    answer(yes, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlIsElevatedRid(p: GuestPtr<SidEntry>) -> u8 {
    if p.is_null() {
        return 0;
    }
    let e = p.read();
    SidCopy::read(e.sid).is_some_and(|s| sid::is_elevated(s.bytes(), e.attributes)).into()
}

/// The entries a word of a `SID_AND_ATTRIBUTES_HASH` has bits for; later
/// ones are searched in turn.
const HASHED: usize = Ptr::BITS as usize; // raw-address: words of bits
const _: () = assert!(HASH_WORDS == sid::HASH_SIZE);

/// The two words of the hash for the SID at `p`, whose header is not checked: they
/// go by its last sub-authority.
fn hash_slots(p: GuestPtr<Sid>) -> [usize; 2] {
    const HEAD: usize = size_of::<Sid>();
    let mut end = [0; HEAD + size_of::<u32>()];
    let count = usize::from(p.read_once().sub_authority_count);
    if count == 0 {
        return sid::hash_slots(&end[..HEAD]);
    }
    end[HEAD..].copy_from_slice(&sub_authorities(p).add(count - 1).read().to_le_bytes());
    sid::hash_slots(&end)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSidHashInitialize(
    entries: GuestPtr<SidEntry>,
    count: u32,
    hash: GuestPtr<SidHash>,
) -> NtStatus {
    if hash.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    let mut h = SidHash { sid_count: 0, _pad: Default::default(), sid_attr: GuestPtr::null(), hash: [0; HASH_WORDS] };
    if count != 0 && !entries.is_null() {
        (h.sid_count, h.sid_attr) = (count, entries);
        for i in 0..HASHED.min(count as usize) {
            for slot in hash_slots(entries.add(i).read().sid) {
                h.hash[slot] |= 1 << i;
            }
        }
    }
    hash.write(h);
    NtStatus::SUCCESS
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSidHashLookup(hash: GuestPtr<SidHash>, p: GuestPtr<Sid>) -> GuestPtr<SidEntry> {
    if hash.is_null() || p.is_null() {
        return GuestPtr::null();
    }
    let h = hash.read();
    let candidates = hash_slots(p).into_iter().fold(Ptr::MAX, |c, slot| c & h.hash[slot]); // raw-address: words of bits
    (0..h.sid_count as usize)
        .filter(|&i| i >= HASHED || candidates >> i & 1 != 0)
        .map(|i| h.sid_attr.add(i))
        .find(|e| equal(e.read().sid, p))
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// LUIDs and access masks.

#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyLuid(dst: GuestPtr<Luid>, src: GuestPtr<Luid>) {
    dst.write(src.read());
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlEqualLuid(a: GuestPtr<Luid>, b: GuestPtr<Luid>) -> u8 {
    (a.read() == b.read()).into()
}

/// `LUID_AND_ATTRIBUTES` is 12 bytes in both widths.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyLuidAndAttributesArray(count: u32, src: GuestPtr<Privilege>, dst: GuestPtr<Privilege>) {
    move_to(dst, GuestSlice::new(src, count as usize));
}

/// The `GENERIC_MAPPING` at `p`.
pub(crate) fn mapping(p: GuestPtr<GenericMapping>) -> Mapping {
    let m = p.read();
    Mapping { read: m.generic_read, write: m.generic_write, execute: m.generic_execute, all: m.generic_all }
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlMapGenericMask(mask: GuestPtr<u32>, m: GuestPtr<GenericMapping>) {
    mask.write(map_generic(mask.read(), &mapping(m)));
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAreAllAccessesGranted(granted: u32, desired: u32) -> u8 {
    (!granted & desired == 0).into()
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAreAnyAccessesGranted(granted: u32, desired: u32) -> u8 {
    (granted & desired != 0).into()
}
