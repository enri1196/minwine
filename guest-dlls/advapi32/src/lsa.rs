//! The LSA's policy functions (M11, D1308, D1421): lookups of names, SIDs and
//! privileges, the accounts and their rights, private data and the policy's
//! information. minwine has no LSA process: the functions keep the database
//! themselves, in the prefix's registry under `HKLM\SOFTWARE\minwine\LSA`,
//! and work on it with the lock of the stores.
//!
//! It starts without accounts (`limit lsa-accounts`), and a right given to
//! one is stored and read back but changes no token (`limit lsa-rights`).
//! Private data is encrypted by the prefix's own DPAPI, which is no
//! protection from someone who can read the prefix (D959, D1309).
//!
//! What a function gives is one `LocalAlloc` block, for `LsaFreeMemory`.
//!
//! Here are the handles; `lookup` has names, SIDs and privileges, `accounts`
//! the accounts, `data` the security descriptors and private data, and
//! `policy` the policy's information.

use alloc::boxed::Box;

use guest_common::handles::HandleTable;
use nt_types::abi::{ObjectAttributes, UnicodeString};
use nt_types::{NtStatus, Ptr};
use rtl::lsa as rules;

use crate::descriptor::{self, SidBytes};
use crate::error::Win32;
use crate::handle::{HKey, Id, LsaHandle};
use crate::imports::{self as k, LocalBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr, Sid};
use crate::store::{self, Pack, Text, Units};

mod accounts;
mod data;
mod lookup;
mod policy;

const INTERNAL_DB_CORRUPTION: NtStatus = NtStatus(0xC000_00E4);
/// `RPC_NT_SERVER_UNAVAILABLE`: another computer's LSA (native run
/// 52146788941, D1421).
const SERVER_UNAVAILABLE: NtStatus = NtStatus(0xC002_0017);

const ROOT: &str = "SOFTWARE\\minwine\\LSA";
const HKLM: HKey = HKey::LOCAL_MACHINE;

/// The `NTSTATUS` of a registry function's error.
fn status(e: Win32) -> NtStatus {
    match e {
        Win32::FILE_NOT_FOUND | Win32::PATH_NOT_FOUND => NtStatus::OBJECT_NAME_NOT_FOUND,
        Win32::ACCESS_DENIED => NtStatus::ACCESS_DENIED,
        Win32::NOT_ENOUGH_MEMORY => NtStatus::NO_MEMORY,
        Win32::INVALID_PARAMETER => NtStatus::INVALID_PARAMETER,
        _ => INTERNAL_DB_CORRUPTION,
    }
}

fn done(r: Result<(), NtStatus>) -> NtStatus {
    r.err().unwrap_or(NtStatus::SUCCESS)
}

fn either(r: Result<NtStatus, NtStatus>) -> NtStatus {
    r.unwrap_or_else(|e| e)
}

/// Store the block `pack` makes at `out`, which is not NULL.
fn give<T>(pack: &Pack, out: GuestPtr<GuestPtr<T>>) -> Result<(), NtStatus> {
    out.write(ptr::block_given(pack.give().map_err(status)?));
    Ok(())
}

fn not_null<T>(p: GuestPtr<T>) -> Result<(), NtStatus> {
    if p.is_null() { Err(NtStatus::INVALID_PARAMETER) } else { Ok(()) }
}

// ---------------------------------------------------------------------------
// Handles.

struct Object {
    id: Id,
    /// An account's SID, `None` for the policy.
    account: Option<SidBytes>,
    access: u32,
}

impl Object {
    /// Was it opened with `access`?
    fn allows(&self, access: u32) -> Result<(), NtStatus> {
        if self.access & access == access { Ok(()) } else { Err(NtStatus::ACCESS_DENIED) }
    }
}

/// Handles open at once (`limit lsa-handles`).
static OPEN: HandleTable<Box<Object, ProcessHeap>, 256, LsaHandle> = HandleTable::new();

/// A handle that was not given to the program yet: it is closed when dropped.
struct Opened(LsaHandle);

impl Opened {
    fn new(account: Option<SidBytes>, access: u32) -> Result<Opened, NtStatus> {
        let o = guest_common::try_box!(Object { id: Id::next(), account, access }, ProcessHeap::new());
        let o = o.map_err(|_| NtStatus::NO_MEMORY)?;
        OPEN.insert(o).map(Opened).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)
    }

    fn give(self, out: GuestPtr<LsaHandle>) {
        out.write(self.0);
        core::mem::forget(self);
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        drop(OPEN.remove(self.0));
    }
}

impl LsaHandle {
    /// Asks its object for what a call needs of it, all at once: at a second look
    /// another object can have the handle. No wait in `f`, and no memory.
    fn look<R>(self, f: impl FnOnce(&Object) -> Result<R, NtStatus>) -> Result<R, NtStatus> {
        f(OPEN.lock().get(self).ok_or(NtStatus::INVALID_HANDLE)?)
    }

    /// The account it names (`None`: the policy) when it has `access`.
    fn object(self, access: u32) -> Result<Option<SidBytes>, NtStatus> {
        self.look(|o| o.allows(access).map(|()| o.account))
    }

    fn policy(self, access: u32) -> Result<(), NtStatus> {
        // The kind before the access: an account's handle is none of these.
        self.look(|o| if o.account.is_some() { Err(NtStatus::INVALID_HANDLE) } else { o.allows(access) })
    }

    fn account(self, access: u32) -> Result<SidBytes, NtStatus> {
        self.look(|o| {
            let sid = o.account.ok_or(NtStatus::INVALID_HANDLE)?;
            o.allows(access).map(|()| sid)
        })
    }
}

/// The units a counted string names; an odd length, or NULL with a length,
/// is `STATUS_INVALID_PARAMETER` (native run 52144912557, D1421).
fn counted(s: UnicodeString) -> Result<Units, NtStatus> {
    if !s.length.is_multiple_of(2) || (s.buffer.is_null() && s.length != 0) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    Text::from(GuestPtr::<u16>::new(s.buffer.addr())).chars(usize::from(s.length / 2)).map_err(status)
}

fn string(p: GuestPtr<UnicodeString>) -> Result<Units, NtStatus> {
    not_null(p)?;
    counted(p.read_once())
}

fn sid(p: GuestPtr<Sid>) -> Result<SidBytes, NtStatus> {
    not_null(p)?;
    descriptor::sid(p).ok_or(NtStatus::INVALID_SID)
}

/// Is `system` this computer (NULL and an empty name are)?
fn local(system: GuestPtr<UnicodeString>) -> Result<(), NtStatus> {
    if system.is_null() {
        return Ok(());
    }
    let mut name = string(system)?;
    name.try_reserve(1).map_err(|_| NtStatus::NO_MEMORY)?;
    name.push(0);
    let is = store::this_computer(crate::ptr::start_of(&name).into()).map_err(status)?;
    if is { Ok(()) } else { Err(SERVER_UNAVAILABLE) }
}

/// `NTSTATUS LsaOpenPolicy(PLSA_UNICODE_STRING SystemName,
/// PLSA_OBJECT_ATTRIBUTES ObjectAttributes, ACCESS_MASK DesiredAccess,
/// PLSA_HANDLE PolicyHandle)` (Learn): the attributes are not used. Every
/// access asked for is granted: the user is the prefix's administrator.
#[unsafe(no_mangle)]
pub extern "system" fn LsaOpenPolicy(
    system: GuestPtr<UnicodeString>,
    _attributes: GuestPtr<ObjectAttributes>,
    access: u32,
    out: GuestPtr<LsaHandle>,
) -> NtStatus {
    done(not_null(out).and_then(|()| {
        local(system)?;
        Opened::new(None, rtl::scm::granted(access, &rules::POLICY_MAPPING))?.give(out);
        Ok(())
    }))
}

/// `NTSTATUS LsaOpenPolicySce(...)` (`ntlsa.h`): `LsaOpenPolicy` for the
/// security configuration engine. An administrator's program is told
/// `STATUS_PRIVILEGE_NOT_HELD` (native run 52146788941, D1421).
#[unsafe(no_mangle)]
pub extern "system" fn LsaOpenPolicySce(
    _system: GuestPtr<UnicodeString>,
    _attributes: GuestPtr<ObjectAttributes>,
    _access: u32,
    _out: GuestPtr<LsaHandle>,
) -> NtStatus {
    /// `STATUS_PRIVILEGE_NOT_HELD`.
    const PRIVILEGE_NOT_HELD: NtStatus = NtStatus(0xC000_0061);
    PRIVILEGE_NOT_HELD
}

/// `NTSTATUS LsaClose(LSA_HANDLE ObjectHandle)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LsaClose(h: LsaHandle) -> NtStatus {
    if OPEN.remove(h).is_some() { NtStatus::SUCCESS } else { NtStatus::INVALID_HANDLE }
}

/// `NTSTATUS LsaFreeMemory(PVOID Buffer)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LsaFreeMemory(p: Ptr) -> NtStatus {
    drop(LocalBlock::from_raw(nt_types::wide(p))); // raw-address: the same
    NtStatus::SUCCESS
}

/// `ULONG LsaNtStatusToWinError(NTSTATUS Status)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LsaNtStatusToWinError(status: NtStatus) -> Win32 {
    k::RtlNtStatusToDosError(status)
}
