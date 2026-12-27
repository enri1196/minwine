//! advapi32's handles, each as a type of its own, and the owners of what it
//! opens itself (D1421).

use core::sync::atomic::{AtomicU64, Ordering};

pub use guest_common::handle::{HKey, HModule, Handle};
use guest_common::win32::Win32;

use crate::imports as k;
use crate::ptr::GuestPtr;

guest_common::handle_types! {
    /// `HCRYPTPROV`: a context of the CryptoAPI, a number of its table.
    HCryptProv;
    /// `HCRYPTHASH`, a number of its table.
    HCryptHash;
    /// `HCRYPTKEY`: the address of the key, whose block the program never reads.
    HCryptKey;
    /// `BCRYPT_ALG_HANDLE`, here only pseudo-handles.
    HBcryptAlg;
    /// `BCRYPT_KEY_HANDLE`.
    HBcryptKey;
    /// A heap.
    HHeap;
    /// `HandleId` of the audit functions: the program's own number for a handle
    /// it opened, only passed on.
    HandleId;
    /// `SC_HANDLE`: the service manager or a service, a number of its table.
    ScHandle;
    /// `SC_LOCK`, a number of its table.
    ScLock;
    /// `SERVICE_STATUS_HANDLE`: a running service's, of which there is none.
    ServiceStatusHandle;
    /// The `HANDLE` of an event log, a backup of one or an event source, a number
    /// of its table and no kernel object's.
    EventLogHandle;
    /// `LSA_HANDLE`: the policy or an account, a number of its table.
    LsaHandle;
    /// `TRACE_GUID_REGISTRATION::RegHandle`: a provider's event class, only passed
    /// on.
    ClassHandle;
}

/// `CONTROLTRACE_ID`: a trace session's number, of 64 bits to a 32-bit program
/// too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct SessionId(pub u64);

impl SessionId {
    pub const NULL: SessionId = SessionId(0);
}

/// `PROCESSTRACE_HANDLE` and `TRACEGUIDREGISTRATIONHANDLE`: likewise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct TraceHandle(pub u64);

impl guest_common::handles::Key for TraceHandle {
    fn from_wide(h: u64) -> TraceHandle {
        TraceHandle(h)
    }

    fn wide(self) -> u64 {
        self.0
    }
}

/// The number of an object of our tables, which no other of its kind ever has. A
/// handle is an address, and a new object can have it as soon as the old one is
/// closed: a call that looks its handle up again compares this, and takes another
/// object for a closed handle (D1421).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Id(u64);

impl Id {
    /// The next number.
    pub fn next() -> Id {
        static LAST: AtomicU64 = AtomicU64::new(0);
        Id(LAST.fetch_add(1, Ordering::Relaxed))
    }
}

/// A kernel object's handle that this DLL opened, closed when dropped.
pub struct Owned(Handle);

impl Owned {
    /// What a function returned that sets the last error when it fails.
    pub fn new(h: Handle) -> Result<Owned, Win32> {
        /// `INVALID_HANDLE_VALUE`, how a file's fails.
        const INVALID: Handle = Handle::from_wide(u64::MAX);
        if h.is_null() || h == INVALID { Err(k::GetLastError()) } else { Ok(Owned(h)) }
    }

    pub fn handle(&self) -> Handle {
        self.0
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        k::CloseHandle(self.0);
    }
}

/// An open registry key, closed when dropped.
pub struct RegKey(HKey);

impl RegKey {
    /// The key at `path` (a string with a NUL) under `root`.
    pub fn open(root: HKey, path: GuestPtr<u16>, access: u32) -> Result<RegKey, Win32> {
        let mut key = HKey::NULL;
        k::RegOpenKeyExW(root, path, 0, access, GuestPtr::of(&mut key)).ok()?;
        Ok(RegKey(key))
    }

    /// The same, made when it is not there, and whether it was made.
    /// `options` are `REG_OPTION_*`.
    pub fn create(root: HKey, path: GuestPtr<u16>, options: u32, access: u32) -> Result<(RegKey, bool), Win32> {
        /// `REG_CREATED_NEW_KEY`.
        const CREATED: u32 = 1;
        let (mut key, mut disposition) = (HKey::NULL, 0);
        k::RegCreateKeyExW(
            root,
            path,
            0,
            GuestPtr::null(),
            options,
            access,
            GuestPtr::null(),
            GuestPtr::of(&mut key),
            GuestPtr::of(&mut disposition),
        )
        .ok()?;
        Ok((RegKey(key), disposition == CREATED))
    }

    pub fn handle(&self) -> HKey {
        self.0
    }
}

impl Drop for RegKey {
    fn drop(&mut self) {
        k::RegCloseKey(self.0);
    }
}
