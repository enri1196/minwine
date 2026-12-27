//! The accounts and their rights.

use alloc::vec::Vec;

use nt_types::NtStatus;
use nt_types::abi::UnicodeString;
use rtl::lsa::{self as rules, Rights};

use super::lookup::{part, sid_text};
use super::{HKLM, OPEN, Opened, ROOT, counted, done, either, give, not_null, sid, status, string};
use crate::descriptor::SidBytes;
use crate::error::Win32;
use crate::exclusive::Exclusive;
use crate::handle::LsaHandle;
use crate::imports::ProcessHeap;
use crate::ptr::{GuestPtr, GuestSlice, LuidAndAttributes, PrivilegeSet, Sid};
use crate::store::{self, Key, Pack, Part};

/// Run `f` with the path of an account's key.
pub fn at_account<T>(s: &SidBytes, f: impl FnOnce(&[Part]) -> T) -> Result<T, NtStatus> {
    let text = sid_text(s)?;
    Ok(f(&[Part::Text(ROOT), Part::Text("\\Accounts\\"), Part::Units(&text)]))
}

/// The accounts, locked: see [`Exclusive`] for what must not happen meanwhile.
pub struct Accounts(#[expect(dead_code, reason = "held until it drops")] Exclusive);

impl Accounts {
    pub fn lock() -> Result<Accounts, NtStatus> {
        Exclusive::lock().map(Accounts).map_err(status)
    }

    /// `None` for a SID with no account.
    fn rights(&self, s: &SidBytes) -> Result<Option<Rights>, NtStatus> {
        match at_account(s, |path| Key::open(HKLM, path, false))?.map_err(status) {
            Ok(k) => {
                let stored = k.binary("Rights").map_err(status)?;
                Ok(Some(stored.as_deref().and_then(Rights::from_bytes).unwrap_or_default()))
            }
            Err(NtStatus::OBJECT_NAME_NOT_FOUND) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn held(&self, s: &SidBytes) -> Result<Rights, NtStatus> {
        self.rights(s)?.ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)
    }

    fn set(&self, s: &SidBytes, r: Rights) -> Result<(), NtStatus> {
        at_account(s, |path| Key::create(HKLM, path)?.0.set("Rights", store::REG_BINARY, &r.to_bytes()))?
            .map_err(status)
    }

    /// Change the rights of an account that is there.
    fn change(&self, s: &SidBytes, f: impl FnOnce(Rights) -> Rights) -> Result<(), NtStatus> {
        self.set(s, f(self.held(s)?))
    }

    fn remove(&self, s: &SidBytes) -> Result<(), NtStatus> {
        at_account(s, |path| store::delete_tree(HKLM, path))?.map_err(status)
    }

    /// The SIDs of the accounts, in the registry's order.
    fn all(&self) -> Result<Vec<SidBytes, ProcessHeap>, NtStatus> {
        let mut v = Vec::new_in(ProcessHeap::new());
        let root = match Key::open(HKLM, &[Part::Text(ROOT), Part::Text("\\Accounts")], false).map_err(status) {
            Ok(k) => k,
            Err(NtStatus::OBJECT_NAME_NOT_FOUND) => return Ok(v),
            Err(e) => return Err(e),
        };
        for i in 0.. {
            let name = match root.child(i) {
                Ok(name) => name,
                Err(Win32::NO_MORE_ITEMS) => break,
                Err(e) => return Err(status(e)),
            };
            if let Ok(s) = rtl::sidstr::parse(&name, None) {
                v.try_reserve(1).map_err(|_| NtStatus::NO_MEMORY)?;
                v.push(s);
            }
        }
        Ok(v)
    }
}

/// The rights an array of `count` names gives.
fn named(list: GuestPtr<UnicodeString>, count: u32) -> Result<Rights, NtStatus> {
    /// More than there are, with room for repeats.
    const MAX: u32 = 1000;
    if count > MAX || (list.is_null() && count != 0) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let mut all = Rights::default();
    for name in GuestSlice::new(list, count as usize).iter() {
        let name = counted(name)?;
        all = all.union(Rights::named(&name).ok_or(NtStatus::NO_SUCH_PRIVILEGE)?);
    }
    Ok(all)
}

/// `NTSTATUS LsaAddAccountRights(LSA_HANDLE PolicyHandle, PSID AccountSid,
/// PLSA_UNICODE_STRING UserRights, ULONG CountOfRights)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LsaAddAccountRights(
    h: LsaHandle,
    account: GuestPtr<Sid>,
    list: GuestPtr<UnicodeString>,
    count: u32,
) -> NtStatus {
    done((|| {
        h.policy(rules::LOOKUP_NAMES)?;
        let s = sid(account)?;
        let new = named(list, count)?;
        let accounts = Accounts::lock()?;
        let old = accounts.rights(&s)?;
        if old.is_none() {
            h.policy(rules::CREATE_ACCOUNT)?;
        }
        if new.is_empty() { Ok(()) } else { accounts.set(&s, old.unwrap_or_default().union(new)) }
    })())
}

/// `NTSTATUS LsaRemoveAccountRights(LSA_HANDLE PolicyHandle, PSID
/// AccountSid, BOOLEAN AllRights, PLSA_UNICODE_STRING UserRights, ULONG
/// CountOfRights)` (Learn): an account left without rights is deleted.
#[unsafe(no_mangle)]
pub extern "system" fn LsaRemoveAccountRights(
    h: LsaHandle,
    account: GuestPtr<Sid>,
    all: u8,
    list: GuestPtr<UnicodeString>,
    count: u32,
) -> NtStatus {
    done((|| {
        h.policy(rules::LOOKUP_NAMES)?;
        let s = sid(account)?;
        if all == 0 && list.is_null() {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let gone = if all == 0 { named(list, count)? } else { Rights::default() };
        let accounts = Accounts::lock()?;
        let left = accounts.held(&s)?.without(gone);
        if all != 0 || left.is_empty() { accounts.remove(&s) } else { accounts.set(&s, left) }
    })())
}

/// `NTSTATUS LsaEnumerateAccountRights(LSA_HANDLE PolicyHandle, PSID
/// AccountSid, PLSA_UNICODE_STRING *UserRights, PULONG CountOfRights)`
/// (Learn): an account without rights is `STATUS_OBJECT_NAME_NOT_FOUND`.
#[unsafe(no_mangle)]
pub extern "system" fn LsaEnumerateAccountRights(
    h: LsaHandle,
    account: GuestPtr<Sid>,
    out: GuestPtr<GuestPtr<UnicodeString>>,
    count: GuestPtr<u32>,
) -> NtStatus {
    done((|| {
        h.policy(rules::LOOKUP_NAMES)?;
        let s = sid(account)?;
        not_null(out)?;
        not_null(count)?;
        let r = Accounts::lock()?.held(&s)?;
        if r.is_empty() {
            return Err(NtStatus::OBJECT_NAME_NOT_FOUND);
        }
        let mut p = Pack::new(false);
        r.names().for_each(|n| {
            p.counted_text(n);
        });
        give(&p, out)?;
        count.write(r.names().count() as u32);
        Ok(())
    })())
}

/// An array of `LSA_ENUMERATION_INFORMATION`.
fn give_sids(list: &[SidBytes], out: GuestPtr<GuestPtr<GuestPtr<Sid>>>, count: GuestPtr<u32>) -> Result<(), NtStatus> {
    let mut p = Pack::new(false);
    list.iter().for_each(|s| {
        p.data(&s.0[..s.1], 4);
    });
    give(&p, out)?;
    count.write(list.len() as u32);
    Ok(())
}

/// `NTSTATUS LsaEnumerateAccountsWithUserRight(LSA_HANDLE PolicyHandle,
/// PLSA_UNICODE_STRING UserRight, PVOID *Buffer, PULONG CountReturned)`
/// (Learn): NULL for every account.
#[unsafe(no_mangle)]
pub extern "system" fn LsaEnumerateAccountsWithUserRight(
    h: LsaHandle,
    right: GuestPtr<UnicodeString>,
    out: GuestPtr<GuestPtr<GuestPtr<Sid>>>,
    count: GuestPtr<u32>,
) -> NtStatus {
    done((|| {
        h.policy(rules::LOOKUP_NAMES | rules::VIEW_LOCAL_INFORMATION)?;
        not_null(out)?;
        not_null(count)?;
        let want = if right.is_null() {
            Rights::default()
        } else {
            Rights::named(&string(right)?).ok_or(NtStatus::NO_SUCH_PRIVILEGE)?
        };
        let accounts = Accounts::lock()?;
        let mut list = accounts.all()?;
        let mut failed = None;
        list.retain(|s| match accounts.rights(s) {
            Ok(r) => r.is_some_and(|r| r.has(want)),
            Err(e) => {
                failed = Some(e);
                false
            }
        });
        drop(accounts);
        match failed {
            Some(e) => Err(e),
            None if list.is_empty() => Err(NtStatus::NO_MORE_ENTRIES),
            None => give_sids(&list, out, count),
        }
    })())
}

/// `NTSTATUS LsaEnumerateAccounts(LSA_HANDLE PolicyHandle,
/// PLSA_ENUMERATION_HANDLE EnumerationContext, PVOID *Buffer, ULONG
/// PreferedMaximumLength, PULONG CountReturned)` (`ntlsa.h`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaEnumerateAccounts(
    h: LsaHandle,
    context: GuestPtr<u32>,
    out: GuestPtr<GuestPtr<GuestPtr<Sid>>>,
    preferred: u32,
    count: GuestPtr<u32>,
) -> NtStatus {
    either((|| {
        h.policy(rules::VIEW_LOCAL_INFORMATION)?;
        not_null(context)?;
        not_null(out)?;
        not_null(count)?;
        let list = Accounts::lock()?.all()?;
        let sizes = list.iter().map(|s| 8 + s.1);
        let (start, end, st) = part(context, sizes, list.len(), preferred)?;
        give_sids(&list[start..end], out, count)?;
        context.write(end as u32);
        Ok(st)
    })())
}

/// `NTSTATUS LsaCreateAccount(LSA_HANDLE PolicyHandle, PSID AccountSid,
/// ACCESS_MASK DesiredAccess, PLSA_HANDLE AccountHandle)` (`ntlsa.h`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaCreateAccount(
    h: LsaHandle,
    account: GuestPtr<Sid>,
    access: u32,
    out: GuestPtr<LsaHandle>,
) -> NtStatus {
    done((|| {
        h.policy(rules::CREATE_ACCOUNT)?;
        let s = sid(account)?;
        not_null(out)?;
        let accounts = Accounts::lock()?;
        if accounts.rights(&s)?.is_some() {
            return Err(NtStatus::OBJECT_NAME_COLLISION);
        }
        let h = Opened::new(Some(s), rtl::scm::granted(access, &rules::ACCOUNT_MAPPING))?;
        accounts.set(&s, Rights::default())?;
        drop(accounts);
        h.give(out);
        Ok(())
    })())
}

/// `NTSTATUS LsaOpenAccount(LSA_HANDLE PolicyHandle, PSID AccountSid,
/// ACCESS_MASK DesiredAccess, PLSA_HANDLE AccountHandle)` (`ntlsa.h`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaOpenAccount(
    h: LsaHandle,
    account: GuestPtr<Sid>,
    access: u32,
    out: GuestPtr<LsaHandle>,
) -> NtStatus {
    done((|| {
        h.policy(0)?;
        let s = sid(account)?;
        not_null(out)?;
        Accounts::lock()?.held(&s)?;
        Opened::new(Some(s), rtl::scm::granted(access, &rules::ACCOUNT_MAPPING))?.give(out);
        Ok(())
    })())
}

/// `NTSTATUS LsaEnumeratePrivilegesOfAccount(LSA_HANDLE AccountHandle,
/// PPRIVILEGE_SET *Privileges)` (`ntlsa.h`). The attributes are 0: they are
/// not stored (`limit lsa-rights`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaEnumeratePrivilegesOfAccount(
    h: LsaHandle,
    out: GuestPtr<GuestPtr<PrivilegeSet>>,
) -> NtStatus {
    done((|| {
        let r = Accounts::lock()?.held(&h.account(rules::ACCOUNT_VIEW)?)?;
        not_null(out)?;
        let mut p = Pack::new(false);
        p.u32(r.luids().count() as u32).u32(0);
        r.luids().for_each(|l| {
            p.u32(l).u32(0).u32(0);
        });
        give(&p, out)
    })())
}

/// The privileges a program's `PRIVILEGE_SET` names.
fn privilege_set(set: GuestPtr<PrivilegeSet>) -> Result<Rights, NtStatus> {
    const MAX: u32 = 64;
    not_null(set)?;
    let count = set.read_once().count;
    if count > MAX {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let mut all = Rights::default();
    for p in GuestSlice::new(set.add(1).cast::<LuidAndAttributes>(), count as usize).iter() {
        all = all.union(Rights::luid(p.low, p.high).ok_or(NtStatus::NO_SUCH_PRIVILEGE)?);
    }
    Ok(all)
}

/// `NTSTATUS LsaAddPrivilegesToAccount(LSA_HANDLE AccountHandle,
/// PPRIVILEGE_SET Privileges)` (`ntlsa.h`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaAddPrivilegesToAccount(h: LsaHandle, set: GuestPtr<PrivilegeSet>) -> NtStatus {
    done((|| {
        let s = h.account(rules::ACCOUNT_ADJUST_PRIVILEGES)?;
        let new = privilege_set(set)?;
        Accounts::lock()?.change(&s, |r| r.union(new))
    })())
}

/// `NTSTATUS LsaRemovePrivilegesFromAccount(LSA_HANDLE AccountHandle,
/// BOOLEAN AllPrivileges, PPRIVILEGE_SET Privileges)` (`ntlsa.h`). The
/// account stays (native run 52146788941, D1421).
#[unsafe(no_mangle)]
pub extern "system" fn LsaRemovePrivilegesFromAccount(h: LsaHandle, all: u8, set: GuestPtr<PrivilegeSet>) -> NtStatus {
    done((|| {
        let s = h.account(rules::ACCOUNT_ADJUST_PRIVILEGES)?;
        let gone = if all != 0 { Rights { privileges: u64::MAX, access: 0 } } else { privilege_set(set)? };
        Accounts::lock()?.change(&s, |r| r.without(gone))
    })())
}

/// `NTSTATUS LsaGetSystemAccessAccount(LSA_HANDLE AccountHandle, PULONG
/// SystemAccess)` (`ntlsa.h`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaGetSystemAccessAccount(h: LsaHandle, out: GuestPtr<u32>) -> NtStatus {
    done((|| {
        let r = Accounts::lock()?.held(&h.account(rules::ACCOUNT_VIEW)?)?;
        not_null(out)?;
        out.write(r.access);
        Ok(())
    })())
}

/// `NTSTATUS LsaSetSystemAccessAccount(LSA_HANDLE AccountHandle, ULONG
/// SystemAccess)` (`ntlsa.h`): an undefined bit is
/// `STATUS_INVALID_PARAMETER` (native run 52146788941, D1421).
#[unsafe(no_mangle)]
pub extern "system" fn LsaSetSystemAccessAccount(h: LsaHandle, bits: u32) -> NtStatus {
    done((|| {
        let s = h.account(rules::ACCOUNT_ADJUST_SYSTEM_ACCESS)?;
        if !rules::valid_system_access(bits) {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        Accounts::lock()?.change(&s, |r| Rights { access: bits, ..r })
    })())
}

/// `NTSTATUS LsaDelete(LSA_HANDLE ObjectHandle)` (`ntlsa.h`): deletes an
/// account and closes the handle (native run 52144912557, D1421); the policy cannot be deleted.
#[unsafe(no_mangle)]
pub extern "system" fn LsaDelete(h: LsaHandle) -> NtStatus {
    done((|| {
        // The policy cannot be deleted (native run 52146788941, D1421).
        let (id, s) = h.look(|o| {
            let s = o.account.ok_or(NtStatus::INVALID_PARAMETER)?;
            o.allows(rtl::scm::DELETE).map(|()| (o.id, s))
        })?;
        Accounts::lock()?.remove(&s)?;
        // Another object may have the handle by now, and keeps it.
        let gone = OPEN.lock().take(|o| o.id == id);
        drop(gone);
        Ok(())
    })())
}
