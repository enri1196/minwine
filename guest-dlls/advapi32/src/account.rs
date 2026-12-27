//! Account names and SID strings (M11, D951): `LookupAccountSid`,
//! `LookupAccountName`, `ConvertSidToStringSid` and `ConvertStringSidToSid`,
//! which minwine's icacls.exe and the PlayStation PC SDK's custom actions
//! call. On Windows they are advapi32's (the lookups through the LSA, the
//! strings sechost's). The ANSI forms (D1281) answer by the rules of the
//! UTF-16 ones, over the ANSI lengths.
//!
//! The well-known accounts are `rtl::account`'s table, the names and uses
//! native run 50122810967 gave. The machine's own accounts are minwine's
//! user, the machine's domain (the user's SID without its last
//! sub-authority) and its `None` group (RID 513), each in the domain named
//! after the computer, as that run showed them on a machine in no domain.
//! Other accounts of the machine are not known (`limit account-names`).

use rtl::sid;

use crate::descriptor::{SidBytes, sid_bytes, valid_sid};
use crate::error::{self, Win32, done};
use crate::imports as k;
use crate::ptr::{self, GuestPtr, Sid};
use crate::store::{self, Chars, Text, Units, collect_text};
use crate::trustee::current_user;

/// `DOMAIN_GROUP_RID_USERS`: the machine's `None` group.
const RID_NONE: u32 = 513;
/// The longest name read or written (`UNLEN`, and a computer name with
/// room to spare).
const MAX_NAME: usize = 256;

/// A name in UTF-16 units.
#[derive(Clone)]
pub(crate) struct Name {
    units: [u16; MAX_NAME],
    len: usize,
}

impl Name {
    /// The name with its NUL.
    fn chars(&self, ansi: bool) -> Result<Chars, Win32> {
        let (text, ()) = collect_text(|put| {
            self.as_slice().iter().for_each(|&u| put(u));
            Ok(())
        })?;
        Chars::new(text, ansi)
    }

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
    if k::GetComputerNameW(ptr::start_of_mut(&mut n.units), GuestPtr::of(&mut size)) == 0 {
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
pub(crate) fn machine_domain() -> Option<SidBytes> {
    let user = current_user()?;
    let (authority, subs, n) = sid::decode(sid_bytes(&user))?;
    (authority == [0, 0, 0, 0, 0, 5] && n >= 2 && subs[0] == 21).then(|| sid::encode(authority, &subs[..n - 1]))
}

/// An account found: its domain, name, use and SID.
pub(crate) struct Found {
    pub(crate) domain: Name,
    pub(crate) name: Name,
    pub(crate) use_: u8,
    pub(crate) sid: SidBytes,
}

/// The account of SID `s`: a well-known one, or one of the machine's.
pub(crate) fn account_of_sid(s: &SidBytes) -> Option<Found> {
    let bytes = sid_bytes(s);
    if let Some(a) = rtl::account::by_sid(bytes) {
        return Some(Found { domain: Name::from_str(a.domain), name: Name::from_str(a.name), use_: a.use_, sid: *s });
    }
    let domain = machine_domain()?;
    if current_user().is_some_and(|u| sid_bytes(&u) == bytes) {
        return Some(Found { domain: computer()?, name: user_name()?, use_: rtl::account::USE_USER, sid: *s });
    }
    if sid_bytes(&domain) == bytes {
        return Some(Found { domain: computer()?, name: computer()?, use_: rtl::account::USE_DOMAIN, sid: *s });
    }
    if rtl::sidstr::with_rid(sid_bytes(&domain), RID_NONE).is_some_and(|g| sid_bytes(&g) == bytes) {
        return Some(Found {
            domain: computer()?,
            name: Name::from_str("None"),
            use_: rtl::account::USE_GROUP,
            sid: *s,
        });
    }
    None
}

/// The name of SID `s` as a trustee's, with its NUL: `DOMAIN\name`, the name
/// alone of an account without a domain (`Everyone`), or the SID's string when
/// it has no name (D1281).
pub fn trustee_name(s: &SidBytes) -> Result<Units, Win32> {
    let account = account_of_sid(s);
    let made = collect_text(|put| match &account {
        Some(a) => {
            a.domain.as_slice().iter().for_each(|&u| put(u));
            if a.domain.len != 0 {
                put(b'\\'.into());
            }
            a.name.as_slice().iter().for_each(|&u| put(u));
            Ok(())
        }
        None => rtl::sidstr::format(sid_bytes(s), put).map_err(|_| error::NONE_MAPPED),
    });
    made.map(|(name, ())| name)
}

/// ASCII case ignored.
fn same(a: &[u16], b: &[u16]) -> bool {
    let fold = |c: u16| if (u16::from(b'a')..=u16::from(b'z')).contains(&c) { c - 32 } else { c };
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| fold(x) == fold(y))
}

/// The names the machine's own accounts have. The user's is an environment
/// variable, whose lock (the PEB's) others hold while they allocate: so what
/// works on a store takes the names before the store, which has the heap
/// ([`HeldHeap`](crate::exclusive::HeldHeap), D1421).
pub(crate) struct Names {
    computer: Option<Name>,
    user: Option<Name>,
}

impl Names {
    pub(crate) fn now() -> Names {
        Names { computer: computer(), user: user_name() }
    }

    /// The account named `name`, as [`account_of_name`] finds it. No lock is
    /// taken here.
    pub(crate) fn find(&self, name: &[u16]) -> Option<Found> {
        well_known(name).or_else(|| self.own(name))
    }

    /// The user (alone or after the computer's name) or the computer (the
    /// machine's domain).
    fn own(&self, name: &[u16]) -> Option<Found> {
        let computer = self.computer.as_ref()?;
        let (domain, account) = match name.iter().position(|&c| c == u16::from(b'\\')) {
            Some(i) => (Some(&name[..i]), &name[i + 1..]),
            None => (None, name),
        };
        if domain.is_some_and(|d| !same(d, computer.as_slice())) {
            return None;
        }
        let user = self.user.as_ref()?;
        let found = |name: &Name, use_, sid| Found { domain: computer.clone(), name: name.clone(), use_, sid };
        if same(account, user.as_slice()) {
            return Some(found(user, rtl::account::USE_USER, current_user()?));
        }
        if domain.is_none() && same(account, computer.as_slice()) {
            return Some(found(computer, rtl::account::USE_DOMAIN, machine_domain()?));
        }
        None
    }
}

fn well_known(name: &[u16]) -> Option<Found> {
    let (sid, a) = rtl::account::by_name(name)?;
    Some(Found { domain: Name::from_str(a.domain), name: Name::from_str(a.name), use_: a.use_, sid })
}

/// The account named `name`: a well-known one, or one of the machine's
/// [`Names`]. Observed: `.\user` finds nothing.
pub(crate) fn account_of_name(name: &[u16]) -> Option<Found> {
    well_known(name).or_else(|| Names::now().own(name))
}

/// A buffer of the program's for a text, and its size in characters.
struct Buffer<T> {
    at: GuestPtr<T>,
    size: GuestPtr<u32>,
}

impl<T> Buffer<T> {
    fn fits(&self, text: &Chars) -> bool {
        !self.at.is_null() && self.size.read() as usize >= text.len()
    }

    /// Store the size `text` needs.
    fn ask(&self, text: &Chars) {
        self.size.write(text.len() as u32);
    }

    /// Store `text` and its length without the NUL.
    fn put(&self, text: &Chars) {
        text.write(self.at);
        self.size.write(text.len() as u32 - 1);
    }
}

/// Observed (run 50122810967): buffers too small (or absent) fail with
/// `ERROR_INSUFFICIENT_BUFFER` and both counts set to the lengths with
/// their NULs; a success sets them to the lengths without; a SID with no
/// name is `ERROR_NONE_MAPPED`. A NULL or invalid SID is
/// `ERROR_INVALID_PARAMETER`; the counts are touched only for an account that
/// was found and `*peUse` only by a success, and a NULL one is an access
/// violation then (native run 52168810602, D1421). The system name is not
/// looked at (`limit account-names`: the local machine only).
fn lookup_sid<T>(
    sid: GuestPtr<Sid>,
    name: Buffer<T>,
    domain: Buffer<T>,
    use_: GuestPtr<u32>,
    ansi: bool,
) -> Result<(), Win32> {
    if sid.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let sid = valid_sid(sid).map_err(|_| Win32::INVALID_PARAMETER)?;
    let found = account_of_sid(&sid).ok_or(error::NONE_MAPPED)?;
    let (its_name, its_domain) = (found.name.chars(ansi)?, found.domain.chars(ansi)?);
    if !name.fits(&its_name) || !domain.fits(&its_domain) {
        name.ask(&its_name);
        domain.ask(&its_domain);
        return Err(Win32::INSUFFICIENT_BUFFER);
    }
    name.put(&its_name);
    domain.put(&its_domain);
    use_.write(found.use_.into());
    Ok(())
}

/// `BOOL LookupAccountSidW(LPCWSTR lpSystemName, PSID Sid, LPWSTR Name,
/// LPDWORD cchName, LPWSTR ReferencedDomainName, LPDWORD
/// cchReferencedDomainName, PSID_NAME_USE peUse)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LookupAccountSidW(
    _system: GuestPtr<u16>,
    sid: GuestPtr<Sid>,
    name: GuestPtr<u16>,
    name_size: GuestPtr<u32>,
    domain: GuestPtr<u16>,
    domain_size: GuestPtr<u32>,
    use_: GuestPtr<u32>,
) -> u32 {
    let (name, domain) = (Buffer { at: name, size: name_size }, Buffer { at: domain, size: domain_size });
    done(lookup_sid(sid, name, domain, use_, false))
}

#[unsafe(no_mangle)]
pub extern "system" fn LookupAccountSidA(
    _system: GuestPtr<u8>,
    sid: GuestPtr<Sid>,
    name: GuestPtr<u8>,
    name_size: GuestPtr<u32>,
    domain: GuestPtr<u8>,
    domain_size: GuestPtr<u32>,
    use_: GuestPtr<u32>,
) -> u32 {
    let (name, domain) = (Buffer { at: name, size: name_size }, Buffer { at: domain, size: domain_size });
    done(lookup_sid(sid, name, domain, use_, true))
}

/// The longest account name or SID string read.
const LONGEST: usize = 2 * MAX_NAME;

/// Observed (run 50122810967): buffers too small fail with
/// `ERROR_INSUFFICIENT_BUFFER`, `*cbSid` the SID's size and the domain count
/// its length with the NUL; a success leaves `*cbSid` as it was and sets the
/// domain count to its length; a name not found is `ERROR_NONE_MAPPED` with
/// both left as they were. A NULL or empty name is the domain `BUILTIN`, and the
/// other pointers are as [`lookup_sid`]'s (native run 52168810602, D1421).
fn lookup_name<T>(
    name: Text,
    sid: GuestPtr<Sid>,
    sid_size: GuestPtr<u32>,
    domain: Buffer<T>,
    use_: GuestPtr<u32>,
    ansi: bool,
) -> Result<(), Win32> {
    let name = name.copy(LONGEST, error::NONE_MAPPED)?.filter(|n| !n.is_empty());
    let builtin = b"BUILTIN".map(u16::from);
    let name = name.as_deref().unwrap_or(&builtin);
    let found = account_of_name(name).ok_or(error::NONE_MAPPED)?;
    let (its_sid, its_domain) = (sid_bytes(&found.sid), found.domain.chars(ansi)?);
    if sid.is_null() || (sid_size.read() as usize) < its_sid.len() || !domain.fits(&its_domain) {
        sid_size.write(its_sid.len() as u32);
        domain.ask(&its_domain);
        return Err(Win32::INSUFFICIENT_BUFFER);
    }
    ptr::write_bytes(sid.cast(), its_sid);
    domain.put(&its_domain);
    use_.write(found.use_.into());
    Ok(())
}

/// `BOOL LookupAccountNameW(LPCWSTR lpSystemName, LPCWSTR lpAccountName,
/// PSID Sid, LPDWORD cbSid, LPWSTR ReferencedDomainName, LPDWORD
/// cchReferencedDomainName, PSID_NAME_USE peUse)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LookupAccountNameW(
    _system: GuestPtr<u16>,
    name: GuestPtr<u16>,
    sid: GuestPtr<Sid>,
    sid_size: GuestPtr<u32>,
    domain: GuestPtr<u16>,
    domain_size: GuestPtr<u32>,
    use_: GuestPtr<u32>,
) -> u32 {
    done(lookup_name(name.into(), sid, sid_size, Buffer { at: domain, size: domain_size }, use_, false))
}

#[unsafe(no_mangle)]
pub extern "system" fn LookupAccountNameA(
    _system: GuestPtr<u8>,
    name: GuestPtr<u8>,
    sid: GuestPtr<Sid>,
    sid_size: GuestPtr<u32>,
    domain: GuestPtr<u8>,
    domain_size: GuestPtr<u32>,
    use_: GuestPtr<u32>,
) -> u32 {
    done(lookup_name(name.into(), sid, sid_size, Buffer { at: domain, size: domain_size }, use_, true))
}

/// The string in a `LocalAlloc` block. Observed (run 50122810967): a NULL SID
/// is `ERROR_INVALID_PARAMETER`, a SID of revision 2 `ERROR_INVALID_SID`. A NULL
/// out pointer is `ERROR_INVALID_PARAMETER` (native run 52166444813, D1421).
fn to_string<T>(sid: GuestPtr<Sid>, out: GuestPtr<GuestPtr<T>>, ansi: bool) -> Result<(), Win32> {
    if sid.is_null() || out.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let sid = valid_sid(sid)?;
    let (text, ()) = collect_text(|put| rtl::sidstr::format(sid_bytes(&sid), put).map_err(Win32))?;
    store::hand(out, Chars::new(text, ansi)?.local()?);
    Ok(())
}

/// `BOOL ConvertSidToStringSidW(PSID Sid, LPWSTR *StringSid)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn ConvertSidToStringSidW(sid: GuestPtr<Sid>, out: GuestPtr<GuestPtr<u16>>) -> u32 {
    done(to_string(sid, out, false))
}

#[unsafe(no_mangle)]
pub extern "system" fn ConvertSidToStringSidA(sid: GuestPtr<Sid>, out: GuestPtr<GuestPtr<u8>>) -> u32 {
    done(to_string(sid, out, true))
}

/// The SID in a `LocalAlloc` block (`rtl::sidstr::parse`, the rules run
/// 50122810967 showed). A NULL argument is `ERROR_INVALID_PARAMETER` (native
/// run 52166444813, D1421).
fn from_string(s: Text, out: GuestPtr<GuestPtr<Sid>>) -> Result<(), Win32> {
    if s.is_null() || out.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let s = s.copy(LONGEST, error::INVALID_SID)?.ok_or(Win32::INVALID_PARAMETER)?;
    let domain = machine_domain();
    let sid = rtl::sidstr::parse(&s, domain.as_ref().map(sid_bytes)).map_err(Win32)?;
    store::hand(out, store::local(sid_bytes(&sid))?);
    Ok(())
}

/// `BOOL ConvertStringSidToSidW(LPCWSTR StringSid, PSID *Sid)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn ConvertStringSidToSidW(s: GuestPtr<u16>, out: GuestPtr<GuestPtr<Sid>>) -> u32 {
    done(from_string(s.into(), out))
}

#[unsafe(no_mangle)]
pub extern "system" fn ConvertStringSidToSidA(s: GuestPtr<u8>, out: GuestPtr<GuestPtr<Sid>>) -> u32 {
    done(from_string(s.into(), out))
}
