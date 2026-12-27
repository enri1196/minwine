//! SIDs, LUIDs and access masks (M11, D1273). The rules are `rtl::sid`'s
//! and `rtl::sidstr`'s; this module reads and writes the program's memory.

use guest_common::field;
use nt_types::abi::UnicodeString;
use nt_types::{NtStatus, Ptr, wide};
use rtl::acl::Error;
use rtl::secdesc::{Mapping, map_generic};
use rtl::sid;

use crate::heap::HeapBlock;
use crate::ptr::{self, GuestPtr, read_u32, write_u8, write_u32};
use crate::secabi::{GenericMapping, HASH_WORDS, SidEntry, SidHash, SidHead};

/// The bytes of the SID at `p`; `None` for NULL or a header that is not
/// valid. The caller must not write them while the slice is alive.
pub(crate) fn at<'a>(p: u64) -> Option<&'a [u8]> {
    if p == 0 {
        return None;
    }
    let h = GuestPtr::<SidHead>::new(p).read();
    sid::well_formed(h.revision, h.sub_authority_count).then(|| whole(p))
}

/// The bytes of the SID at `p` as its count says, its header not checked.
/// The same condition holds.
pub(crate) fn whole<'a>(p: u64) -> &'a [u8] {
    ptr::bytes(p, sid::length(GuestPtr::<SidHead>::new(p).read().sub_authority_count))
}

/// [`at`], with ntdll's error for a bad one.
pub(crate) fn checked<'a>(p: u64) -> Result<&'a [u8], Error> {
    at(p).ok_or(Error::InvalidSid)
}

/// An `rtl` result as an NTSTATUS.
pub(crate) fn status(r: Result<(), Error>) -> u32 {
    r.map_or_else(Error::status, |()| NtStatus::SUCCESS.0)
}

/// Entry `i` of the `SID_AND_ATTRIBUTES` array at `p`.
fn entry(p: Ptr, i: usize) -> GuestPtr<SidEntry> {
    GuestPtr::new(wide(p)).add(i)
}

/// The sub-authorities of the SID at `p`.
fn sub_authorities(p: u64) -> GuestPtr<u32> {
    GuestPtr::<SidHead>::new(p).add(1).cast()
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlLengthSid(p: Ptr) -> u32 {
    whole(wide(p)).len() as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlLengthRequiredSid(count: u32) -> u32 {
    sid::length_required(count)
}

/// phnt's shallow check: any revision with a low nibble of 1. NULL is not
/// valid; an unreadable address raises (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlValidSid(p: Ptr) -> u8 {
    at(wide(p)).is_some().into()
}

/// The revision and count first, then the rest of as many bytes; the
/// headers are not checked (Learn's `EqualSid`).
#[unsafe(no_mangle)]
pub extern "system" fn RtlEqualSid(a: Ptr, b: Ptr) -> u8 {
    let (a, b) = (wide(a), wide(b));
    let same = ptr::bytes(a, 2) == ptr::bytes(b, 2);
    let a = whole(a);
    (same && a == ptr::bytes(b, a.len())).into()
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlEqualPrefixSid(a: Ptr, b: Ptr) -> u8 {
    match (at(wide(a)), at(wide(b))) {
        (Some(a), Some(b)) => sid::equal_prefix(a, b).into(),
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlCopySid(len: u32, dst: Ptr, src: Ptr) -> u32 {
    let need = RtlLengthSid(src);
    if need > len {
        return NtStatus::BUFFER_TOO_SMALL.0;
    }
    ptr::copy(wide(dst), wide(src), need.into());
    NtStatus::SUCCESS.0
}

/// The entries' SIDs go one after another into the area. Entries copied
/// before the area runs out stay, and the remainder is published only when
/// all were copied (phnt's note).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopySidAndAttributesArray(
    count: u32,
    src: Ptr,
    area_size: u32,
    dst: Ptr,
    area: Ptr,
    remaining: Ptr,
    remaining_size: Ptr,
) -> u32 {
    let (mut area, mut left) = (wide(area), area_size);
    for i in 0..count as usize {
        let from = entry(src, i).read();
        let len = RtlLengthSid(from.sid);
        if len > left {
            return NtStatus::BUFFER_TOO_SMALL.0;
        }
        entry(dst, i).write(SidEntry { sid: nt_types::narrow(area), ..from });
        ptr::copy(area, wide(from.sid), len.into());
        area += u64::from(len);
        left -= len;
    }
    ptr::write_ptr(wide(remaining), area);
    write_u32(wide(remaining_size), left);
    NtStatus::SUCCESS.0
}

/// Write a SID's 8-byte header.
fn write_header(p: u64, authority: u64, count: u8) {
    let identifier_authority = GuestPtr::new(authority).read();
    GuestPtr::new(p).write(SidHead { revision: 1, sub_authority_count: count, identifier_authority });
}

/// The header only: the caller stores the sub-authorities.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeSid(p: Ptr, authority: Ptr, count: u8) -> u32 {
    if count > sid::MAX_SUB_AUTHORITIES {
        return NtStatus::INVALID_PARAMETER.0;
    }
    write_header(wide(p), wide(authority), count);
    NtStatus::SUCCESS.0
}

/// `RtlInitializeSidEx`, which is C-variadic: `ptr.rs`'s thunk passes the
/// address of its first variadic argument, one per pointer-sized slot.
#[cfg_attr(not(windows), allow(dead_code))] // named by ptr.rs's assembly, which is Windows-only
pub(crate) extern "C" fn initialize_sid_va(p: Ptr, authority: Ptr, count: u8, args: Ptr) -> u32 {
    let s = RtlInitializeSid(p, authority, count);
    if s == 0 {
        for i in 0..count.into() {
            sub_authorities(wide(p)).add(i).write(GuestPtr::<Ptr>::new(wide(args)).add(i).read() as u32);
        }
    }
    s
}

/// A process heap block holding S-1-`authority`-`subs`, its address stored
/// at `out`.
fn allocate(authority: u64, subs: &[u32], out: u64) -> u32 {
    let Some(b) = HeapBlock::new(sid::length(subs.len() as u8) as u64) else { return NtStatus::NO_MEMORY.0 };
    write_header(b.addr(), authority, subs.len() as u8);
    for (i, &v) in subs.iter().enumerate() {
        sub_authorities(b.addr()).add(i).write(v);
    }
    ptr::write_ptr(out, b.into_raw());
    NtStatus::SUCCESS.0
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAllocateAndInitializeSid(
    authority: Ptr,
    count: u8,
    s0: u32,
    s1: u32,
    s2: u32,
    s3: u32,
    s4: u32,
    s5: u32,
    s6: u32,
    s7: u32,
    out: Ptr,
) -> u32 {
    if count > sid::MAX_ALLOCATE_SUB_AUTHORITIES {
        return NtStatus::INVALID_SID.0;
    }
    allocate(wide(authority), &[s0, s1, s2, s3, s4, s5, s6, s7][..count.into()], wide(out))
}

/// The same from an array, of up to 15; more is `STATUS_INVALID_PARAMETER`,
/// unlike the fixed form's error (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAllocateAndInitializeSidEx(authority: Ptr, count: u8, subs: Ptr, out: Ptr) -> u32 {
    if count > sid::MAX_SUB_AUTHORITIES {
        return NtStatus::INVALID_PARAMETER.0;
    }
    let mut v = [0u32; sid::MAX_SUB_AUTHORITIES as usize];
    for (i, s) in v[..count.into()].iter_mut().enumerate() {
        *s = GuestPtr::new(wide(subs)).add(i).read();
    }
    allocate(wide(authority), &v[..count.into()], wide(out))
}

/// NULL, as documented.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeSid(p: Ptr) -> u64 {
    drop(HeapBlock::from_raw(wide(p)));
    0
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlIdentifierAuthoritySid(p: Ptr) -> u64 {
    field!(GuestPtr::<SidHead>::new(wide(p)), SidHead.identifier_authority).addr()
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSubAuthoritySid(p: Ptr, i: u32) -> u64 {
    sub_authorities(wide(p)).add(i as usize).addr()
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSubAuthorityCountSid(p: Ptr) -> u64 {
    field!(GuestPtr::<SidHead>::new(wide(p)), SidHead.sub_authority_count).addr()
}

/// The string and its terminator into the caller's buffer, or into one
/// `RtlFreeUnicodeString` frees.
#[unsafe(no_mangle)]
pub extern "system" fn RtlConvertSidToUnicodeString(s: Ptr, p: Ptr, allocate: u8) -> u32 {
    let Some(sid) = at(wide(p)) else { return NtStatus::INVALID_SID.0 };
    let mut n = 0u16;
    if rtl::sidstr::format(sid, &mut |_| n += 2).is_err() {
        return NtStatus::INVALID_SID.0;
    }
    let s = GuestPtr::<UnicodeString>::new(wide(s));
    let maximum = if allocate != 0 { n + 2 } else { field!(s, UnicodeString.maximum_length).read() };
    if maximum < n + 2 {
        return NtStatus::BUFFER_OVERFLOW.0;
    }
    let buffer = if allocate != 0 {
        let Some(b) = crate::strings::caller_buffer(maximum.into()) else { return NtStatus::NO_MEMORY.0 };
        b
    } else {
        s.read().buffer.addr()
    };
    let mut to = buffer;
    let _ = rtl::sidstr::format(sid, &mut |u| {
        ptr::write_u16(to, u);
        to += 2;
    });
    ptr::write_u16(to, 0);
    let buffer = nt_types::abi::BuffPtr::new(buffer);
    crate::strings::set(s, UnicodeString { length: n, maximum_length: maximum, buffer });
    NtStatus::SUCCESS.0
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlLengthSidAsUnicodeString(p: Ptr, out: Ptr) -> u32 {
    let Some(sid) = at(wide(p)) else { return NtStatus::INVALID_SID.0 };
    write_u32(wide(out), sid.first_chunk().map_or(0, sid::string_capacity));
    NtStatus::SUCCESS.0
}

/// A SID of a name: the size is published whether or not it fits.
fn derived(name: u64, base: u32, out: u64, len: u64) -> u32 {
    let need = sid::SERVICE_SID_LENGTH as u32;
    let room = read_u32(len);
    write_u32(len, need);
    if room < need {
        return NtStatus::BUFFER_TOO_SMALL.0;
    }
    let name = GuestPtr::<UnicodeString>::new(name).read();
    let (b, n) = sid::service(crate::strings::us_units(name), base);
    ptr::write_bytes(GuestPtr::new(out), &b[..n]);
    NtStatus::SUCCESS.0
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateServiceSid(name: Ptr, out: Ptr, len: Ptr) -> u32 {
    derived(wide(name), sid::SERVICE_BASE, wide(out), wide(len))
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateVirtualAccountSid(name: Ptr, base: u32, out: Ptr, len: Ptr) -> u32 {
    if !(sid::SERVICE_BASE..=sid::MAX_BASE).contains(&base) {
        return NtStatus::INVALID_PARAMETER.0;
    }
    derived(wide(name), base, wide(out), wide(len))
}

/// Compare two mandatory labels' levels; the answer is FALSE with
/// `STATUS_INVALID_PARAMETER` for a SID that is none.
fn compare_levels(a: Ptr, b: Ptr, out: Ptr, holds: fn(u32, u32) -> bool) -> u32 {
    let level = |p: Ptr| at(wide(p)).and_then(sid::label_level);
    answer(level(a).zip(level(b)).map(|(a, b)| holds(a, b)), wide(out))
}

/// Store a BOOLEAN answer; none is FALSE and `STATUS_INVALID_PARAMETER`.
fn answer(v: Option<bool>, out: u64) -> u32 {
    write_u8(out, v.unwrap_or(false).into());
    if v.is_some() { NtStatus::SUCCESS.0 } else { NtStatus::INVALID_PARAMETER.0 }
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSidDominates(a: Ptr, b: Ptr, out: Ptr) -> u32 {
    compare_levels(a, b, out, |a, b| a >= b)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSidEqualLevel(a: Ptr, b: Ptr, out: Ptr) -> u32 {
    compare_levels(a, b, out, |a, b| a == b)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSidIsHigherLevel(a: Ptr, b: Ptr, out: Ptr) -> u32 {
    compare_levels(a, b, out, |a, b| a > b)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSidDominatesForTrust(a: Ptr, b: Ptr, out: Ptr) -> u32 {
    // NULL is "no label"; a bad SID is not.
    let label = |p: Ptr| if p == 0 { Some(None) } else { at(wide(p)).map(Some) };
    let v = label(a).zip(label(b)).and_then(|(a, b)| sid::trust_dominates(a, b));
    answer(v, wide(out))
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlIsElevatedRid(p: Ptr) -> u8 {
    if p == 0 {
        return 0;
    }
    let e = entry(p, 0).read();
    at(wide(e.sid)).is_some_and(|s| sid::is_elevated(s, e.attributes)).into()
}

/// The entries a word of a `SID_AND_ATTRIBUTES_HASH` has bits for; later
/// ones are searched in turn.
const HASHED: usize = Ptr::BITS as usize;
const _: () = assert!(HASH_WORDS == sid::HASH_SIZE);

#[unsafe(no_mangle)]
pub extern "system" fn RtlSidHashInitialize(entries: Ptr, count: u32, hash: Ptr) -> u32 {
    if hash == 0 {
        return NtStatus::INVALID_PARAMETER.0;
    }
    let mut h = SidHash { sid_count: 0, _pad: Default::default(), sid_attr: 0, hash: [0; HASH_WORDS] };
    if count != 0 && entries != 0 {
        (h.sid_count, h.sid_attr) = (count, entries);
        for i in 0..HASHED.min(count as usize) {
            for slot in sid::hash_slots(whole(wide(entry(entries, i).read().sid))) {
                h.hash[slot] |= 1 << i;
            }
        }
    }
    GuestPtr::new(wide(hash)).write(h);
    NtStatus::SUCCESS.0
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSidHashLookup(hash: Ptr, p: Ptr) -> u64 {
    if hash == 0 || p == 0 {
        return 0;
    }
    let h = GuestPtr::<SidHash>::new(wide(hash)).read();
    let candidates = sid::hash_slots(whole(wide(p))).into_iter().fold(Ptr::MAX, |c, slot| c & h.hash[slot]);
    (0..h.sid_count as usize)
        .filter(|&i| i >= HASHED || candidates >> i & 1 != 0)
        .map(|i| entry(h.sid_attr, i))
        .find(|e| RtlEqualSid(e.read().sid, p) != 0)
        .map_or(0, GuestPtr::addr)
}

// ---------------------------------------------------------------------------
// LUIDs and access masks.

#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyLuid(dst: Ptr, src: Ptr) {
    ptr::copy(wide(dst), wide(src), 8);
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlEqualLuid(a: Ptr, b: Ptr) -> u8 {
    (ptr::read_u64(wide(a)) == ptr::read_u64(wide(b))).into()
}

/// `LUID_AND_ATTRIBUTES` is 12 bytes in both widths.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyLuidAndAttributesArray(count: u32, src: Ptr, dst: Ptr) {
    ptr::copy(wide(dst), wide(src), 12 * u64::from(count));
}

/// The `GENERIC_MAPPING` at `p`.
pub(crate) fn mapping(p: u64) -> Mapping {
    let m = GuestPtr::<GenericMapping>::new(p).read();
    Mapping { read: m.generic_read, write: m.generic_write, execute: m.generic_execute, all: m.generic_all }
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlMapGenericMask(mask: Ptr, m: Ptr) {
    write_u32(wide(mask), map_generic(read_u32(wide(mask)), &mapping(wide(m))));
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAreAllAccessesGranted(granted: u32, desired: u32) -> u8 {
    (!granted & desired == 0).into()
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAreAnyAccessesGranted(granted: u32, desired: u32) -> u8 {
    (granted & desired != 0).into()
}
