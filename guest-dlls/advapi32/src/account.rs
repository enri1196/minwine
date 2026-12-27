//! Account names and SID strings (M11, D951): `LookupAccountSidW`,
//! `LookupAccountNameW`, `ConvertSidToStringSidW` and
//! `ConvertStringSidToSidW`, which minwine's icacls.exe and the PlayStation
//! PC SDK's custom actions call. On Windows they are advapi32's (the
//! lookups through the LSA, the strings sechost's).
//!
//! The well-known accounts are `rtl::account`'s table, the names and uses
//! native run 50122810967 gave. The machine's own accounts are minwine's
//! user, the machine's domain (the user's SID without its last
//! sub-authority) and its `None` group (RID 513), each in the domain named
//! after the computer, as that run showed them on a machine in no domain.
//! Other accounts of the machine are not known (`limit account-names`).

use guest_common::ptr::{GuestPtr, read_u32, wcslen, write_ptr, write_u32};
use nt_types::Ptr;
use rtl::secdesc::Sid;
use rtl::sid;

use crate::imports::{self as k, LocalBlock};
use crate::security::{current_user, read_sid};

const TRUE: u32 = 1;
const FALSE: u32 = 0;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const ERROR_NONE_MAPPED: u32 = 1332;
const ERROR_INVALID_SID: u32 = 1337;
/// `DOMAIN_GROUP_RID_USERS`: the machine's `None` group.
const RID_NONE: u32 = 513;
/// The longest name read or written (`UNLEN`, and a computer name with
/// room to spare).
const MAX_NAME: usize = 256;

fn fail(e: u32) -> u32 {
    k::SetLastError(e);
    FALSE
}

/// A name in UTF-16 units.
pub(crate) struct Name {
    units: [u16; MAX_NAME],
    len: usize,
}

impl Name {
    fn from_str(s: &str) -> Name {
        let mut n = Name { units: [0; MAX_NAME], len: 0 };
        for u in s.encode_utf16().take(MAX_NAME) {
            n.units[n.len] = u;
            n.len += 1;
        }
        n
    }

    pub(crate) fn as_slice(&self) -> &[u16] {
        &self.units[..self.len]
    }
}

/// The computer's name (`GetComputerNameW`).
fn computer() -> Option<Name> {
    let mut n = Name { units: [0; MAX_NAME], len: 0 };
    let mut size = MAX_NAME as u32;
    if k::GetComputerNameW(n.units.as_mut_ptr() as u64, guest_common::ptr::addr_of(&mut size)) == 0 {
        return None;
    }
    n.len = (size as usize).min(MAX_NAME);
    Some(n)
}

/// The user's name (`USERNAME`, as `GetUserNameW` gives it).
fn user_name() -> Option<Name> {
    let mut buf = [0u16; crate::user::UNLEN + 1];
    let len = crate::user::name(&mut buf)?;
    let mut n = Name { units: [0; MAX_NAME], len: len.min(MAX_NAME) };
    n.units[..n.len].copy_from_slice(&buf[..n.len]);
    Some(n)
}

/// The machine's domain SID: the user's `S-1-5-21-a-b-c` without its RID.
pub(crate) fn machine_domain() -> Option<Sid> {
    let user = current_user()?;
    let (authority, subs, n) = sid::decode(&user.0[..user.1])?;
    (authority == [0, 0, 0, 0, 0, 5] && n >= 2 && subs[0] == 21).then(|| sid::encode(authority, &subs[..n - 1]))
}

/// An account found: its domain, name, use and SID.
pub(crate) struct Found {
    pub(crate) domain: Name,
    pub(crate) name: Name,
    pub(crate) use_: u8,
    pub(crate) sid: Sid,
}

/// The account of SID `s`: a well-known one, or one of the machine's.
pub(crate) fn account_of_sid(s: &Sid) -> Option<Found> {
    let bytes = &s.0[..s.1];
    if let Some(a) = rtl::account::by_sid(bytes) {
        return Some(Found { domain: Name::from_str(a.domain), name: Name::from_str(a.name), use_: a.use_, sid: *s });
    }
    let domain = machine_domain()?;
    if current_user().is_some_and(|u| u.0[..u.1] == *bytes) {
        return Some(Found { domain: computer()?, name: user_name()?, use_: rtl::account::USE_USER, sid: *s });
    }
    if domain.0[..domain.1] == *bytes {
        return Some(Found { domain: computer()?, name: computer()?, use_: rtl::account::USE_DOMAIN, sid: *s });
    }
    if rtl::sidstr::with_rid(&domain.0[..domain.1], RID_NONE).is_some_and(|g| g.0[..g.1] == *bytes) {
        return Some(Found {
            domain: computer()?,
            name: Name::from_str("None"),
            use_: rtl::account::USE_GROUP,
            sid: *s,
        });
    }
    None
}

/// Room for `DOMAIN\name` and its NUL.
pub(crate) const FULL_NAME: usize = 2 * MAX_NAME + 2;

/// The name of SID `s` as a trustee's: `DOMAIN\name`, or the name alone of
/// an account without a domain (`Everyone`), and its length (D1281).
pub(crate) fn full_name(s: &Sid) -> Option<([u16; FULL_NAME], usize)> {
    let a = account_of_sid(s)?;
    let mut out = [0; FULL_NAME];
    let slash = (a.domain.len != 0).then_some(u16::from(b'\\'));
    let units = a.domain.as_slice().iter().copied().chain(slash).chain(a.name.as_slice().iter().copied());
    let mut n = 0;
    for (o, u) in out.iter_mut().zip(units) {
        *o = u;
        n += 1;
    }
    Some((out, n))
}

/// ASCII case ignored.
fn same(a: &[u16], b: &[u16]) -> bool {
    let fold = |c: u16| if (u16::from(b'a')..=u16::from(b'z')).contains(&c) { c - 32 } else { c };
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| fold(x) == fold(y))
}

/// The account named `name`: a well-known one, the user (alone or after
/// the computer's name) or the computer (the machine's domain). Observed:
/// `.\user` finds nothing.
pub(crate) fn account_of_name(name: &[u16]) -> Option<Found> {
    if let Some((s, a)) = rtl::account::by_name(name) {
        return Some(Found { domain: Name::from_str(a.domain), name: Name::from_str(a.name), use_: a.use_, sid: s });
    }
    let comp = computer()?;
    let (domain, account) = match name.iter().position(|&c| c == u16::from(b'\\')) {
        Some(i) => (Some(&name[..i]), &name[i + 1..]),
        None => (None, name),
    };
    if domain.is_some_and(|d| !same(d, comp.as_slice())) {
        return None;
    }
    let user = user_name()?;
    if same(account, user.as_slice()) {
        return Some(Found { domain: computer()?, name: user, use_: rtl::account::USE_USER, sid: current_user()? });
    }
    if domain.is_none() && same(account, comp.as_slice()) {
        return Some(Found {
            domain: computer()?,
            name: computer()?,
            use_: rtl::account::USE_DOMAIN,
            sid: machine_domain()?,
        });
    }
    None
}

/// Copy `n` and a NUL to `out`.
fn put_name(out: u64, n: &Name) {
    let dst = GuestPtr::<u16>::new(out);
    for (i, &u) in n.as_slice().iter().enumerate() {
        dst.add(i).write(u);
    }
    dst.add(n.len).write(0);
}

/// `BOOL LookupAccountSidW(LPCWSTR lpSystemName, PSID Sid, LPWSTR Name,
/// LPDWORD cchName, LPWSTR ReferencedDomainName, LPDWORD
/// cchReferencedDomainName, PSID_NAME_USE peUse)` (Learn). Observed (run
/// 50122810967): buffers too small (or absent) fail with
/// `ERROR_INSUFFICIENT_BUFFER` and both counts set to the lengths with
/// their NULs; a success sets them to the lengths without; a SID with no
/// name is `ERROR_NONE_MAPPED`. Inferred: a NULL SID or count pointer is
/// `ERROR_INVALID_PARAMETER`, an invalid SID `ERROR_INVALID_SID`; the
/// system name is not looked at (`limit account-names`: the local machine
/// only).
#[unsafe(no_mangle)]
pub extern "system" fn LookupAccountSidW(
    _system: Ptr,
    sid_p: Ptr,
    name: Ptr,
    cch_name: Ptr,
    domain: Ptr,
    cch_domain: Ptr,
    use_p: Ptr,
) -> u32 {
    let sid_p = nt_types::wide(sid_p);
    let name = nt_types::wide(name);
    let cch_name = nt_types::wide(cch_name);
    let domain = nt_types::wide(domain);
    let cch_domain = nt_types::wide(cch_domain);
    let use_p = nt_types::wide(use_p);
    if sid_p == 0 || cch_name == 0 || cch_domain == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let Some(s) = read_sid(sid_p) else { return fail(ERROR_INVALID_SID) };
    let Some(a) = account_of_sid(&s) else { return fail(ERROR_NONE_MAPPED) };
    let (nn, dn) = (read_u32(cch_name) as usize, read_u32(cch_domain) as usize);
    if name == 0 || domain == 0 || nn <= a.name.len || dn <= a.domain.len {
        write_u32(cch_name, a.name.len as u32 + 1);
        write_u32(cch_domain, a.domain.len as u32 + 1);
        return fail(ERROR_INSUFFICIENT_BUFFER);
    }
    put_name(name, &a.name);
    put_name(domain, &a.domain);
    write_u32(cch_name, a.name.len as u32);
    write_u32(cch_domain, a.domain.len as u32);
    if use_p != 0 {
        write_u32(use_p, u32::from(a.use_));
    }
    TRUE
}

/// `BOOL LookupAccountNameW(LPCWSTR lpSystemName, LPCWSTR lpAccountName,
/// PSID Sid, LPDWORD cbSid, LPWSTR ReferencedDomainName, LPDWORD
/// cchReferencedDomainName, PSID_NAME_USE peUse)` (Learn). Observed (run
/// 50122810967): buffers too small fail with `ERROR_INSUFFICIENT_BUFFER`,
/// `*cbSid` the SID's size and the domain count its length with the NUL; a
/// success leaves `*cbSid` as it was and sets the domain count to its
/// length; a name not found is `ERROR_NONE_MAPPED` with both left as they
/// were. Inferred: a NULL name or count pointer is
/// `ERROR_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn LookupAccountNameW(
    _system: Ptr,
    name: Ptr,
    sid_out: Ptr,
    cb_sid: Ptr,
    domain: Ptr,
    cch_domain: Ptr,
    use_p: Ptr,
) -> u32 {
    let name = nt_types::wide(name);
    let sid_out = nt_types::wide(sid_out);
    let cb_sid = nt_types::wide(cb_sid);
    let domain = nt_types::wide(domain);
    let cch_domain = nt_types::wide(cch_domain);
    let use_p = nt_types::wide(use_p);
    if name == 0 || cb_sid == 0 || cch_domain == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let len = wcslen(name);
    if len > 2 * MAX_NAME {
        return fail(ERROR_NONE_MAPPED);
    }
    let mut units = [0u16; 2 * MAX_NAME];
    let src = GuestPtr::<u16>::new(name);
    for (i, u) in units[..len].iter_mut().enumerate() {
        *u = src.add(i).read();
    }
    let Some(a) = account_of_name(&units[..len]) else { return fail(ERROR_NONE_MAPPED) };
    let (sn, dn) = (read_u32(cb_sid) as usize, read_u32(cch_domain) as usize);
    if sid_out == 0 || domain == 0 || sn < a.sid.1 || dn <= a.domain.len {
        write_u32(cb_sid, a.sid.1 as u32);
        write_u32(cch_domain, a.domain.len as u32 + 1);
        return fail(ERROR_INSUFFICIENT_BUFFER);
    }
    let dst = GuestPtr::<u8>::new(sid_out);
    for (i, &b) in a.sid.0[..a.sid.1].iter().enumerate() {
        dst.add(i).write(b);
    }
    put_name(domain, &a.domain);
    write_u32(cch_domain, a.domain.len as u32);
    if use_p != 0 {
        write_u32(use_p, u32::from(a.use_));
    }
    TRUE
}

/// `BOOL ConvertSidToStringSidW(PSID Sid, LPWSTR *StringSid)` (Learn): the
/// string in a `LocalAlloc` block. Observed (run 50122810967): a NULL SID
/// is `ERROR_INVALID_PARAMETER`, a SID of revision 2 `ERROR_INVALID_SID`.
/// Inferred: a NULL out pointer is `ERROR_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn ConvertSidToStringSidW(sid_p: Ptr, out: Ptr) -> u32 {
    let sid_p = nt_types::wide(sid_p);
    let out = nt_types::wide(out);
    if sid_p == 0 || out == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    // The header first, then the sub-authorities it counts.
    let mut s = [0u8; sid::length(sid::MAX_SUB_AUTHORITIES)];
    let src = GuestPtr::<u8>::new(sid_p);
    for (i, b) in s[..8].iter_mut().enumerate() {
        *b = src.add(i).read();
    }
    if s[0] != sid::REVISION || s[1] > sid::MAX_SUB_AUTHORITIES {
        return fail(ERROR_INVALID_SID);
    }
    let n = sid::length(s[1]);
    for (i, b) in s[..n].iter_mut().enumerate().skip(8) {
        *b = src.add(i).read();
    }
    let mut count = 0usize;
    if rtl::sidstr::format(&s[..n], &mut |_| count += 1).is_err() {
        return fail(ERROR_INVALID_SID);
    }
    let Some(block) = LocalBlock::new(2 * (count as u64 + 1)) else { return fail(ERROR_NOT_ENOUGH_MEMORY) };
    let dst = GuestPtr::<u16>::new(block.addr());
    let mut at = 0;
    let _ = rtl::sidstr::format(&s[..n], &mut |u| {
        dst.add(at).write(u);
        at += 1;
    });
    dst.add(at).write(0);
    write_ptr(out, block.into_raw());
    TRUE
}

/// `BOOL ConvertStringSidToSidW(LPCWSTR StringSid, PSID *Sid)` (Learn):
/// the SID in a `LocalAlloc` block (`rtl::sidstr::parse`, the rules run
/// 50122810967 showed). Inferred: a NULL argument is
/// `ERROR_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn ConvertStringSidToSidW(s: Ptr, out: Ptr) -> u32 {
    let s = nt_types::wide(s);
    let out = nt_types::wide(out);
    if s == 0 || out == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let len = wcslen(s);
    if len > 2 * MAX_NAME {
        return fail(ERROR_INVALID_SID);
    }
    let mut units = [0u16; 2 * MAX_NAME];
    let src = GuestPtr::<u16>::new(s);
    for (i, u) in units[..len].iter_mut().enumerate() {
        *u = src.add(i).read();
    }
    let domain = machine_domain();
    let parsed = rtl::sidstr::parse(&units[..len], domain.as_ref().map(|d| &d.0[..d.1]));
    let (bytes, n) = match parsed {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    let Some(block) = LocalBlock::new(n as u64) else { return fail(ERROR_NOT_ENOUGH_MEMORY) };
    let dst = GuestPtr::<u8>::new(block.addr());
    for (i, &b) in bytes[..n].iter().enumerate() {
        dst.add(i).write(b);
    }
    write_ptr(out, block.into_raw());
    TRUE
}
