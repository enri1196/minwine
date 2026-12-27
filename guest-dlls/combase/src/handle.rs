//! The handles that combase takes, hands out and owns (D1480, D1481).

use com::hr;
pub use guest_common::handle::{HModule, Handle};

use crate::base::Wide;
use crate::imports as k;
use crate::ptr::{FnPtr, GuestFn, GuestPtr, GuestSlice, Signature};

guest_common::handle_types! {
    /// An `HGLOBAL`: moveable global memory.
    HGlobal;
    /// An `HKEY`: an open key of the registry, or one of the predefined ones.
    HKey;
}

/// What `CoRegisterClassObject` gives for `CoRevokeClassObject`; 0 is none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct ClassCookie(pub u32);

/// An event, closed when it drops.
#[derive(Debug)]
pub struct Event(Handle);

impl Event {
    /// One whose signal wakes one wait; `None` without memory.
    pub fn new() -> Option<Event> {
        Event::create(false)
    }

    /// One that stays signalled once it is set, for a thing that happens once.
    pub fn lasting() -> Option<Event> {
        Event::create(true)
    }

    fn create(manual: bool) -> Option<Event> {
        let event = k::CreateEventW(GuestPtr::null(), u32::from(manual), 0, GuestPtr::null());
        (!event.is_null()).then(|| Event(event))
    }

    /// Hand the handle to someone who never closes it.
    pub fn into_raw(self) -> Handle {
        let event = self.0;
        core::mem::forget(self);
        event
    }

    pub fn handle(&self) -> Handle {
        self.0
    }

    pub fn set(&self) {
        k::SetEvent(self.0);
    }

    /// Wait up to `ms` milliseconds.
    pub fn wait(&self, ms: u32) {
        k::WaitForSingleObject(self.0, ms);
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        k::CloseHandle(self.0);
    }
}

// ------------------------------------------------------------ modules

/// `name` (NUL-terminated) of `module`, which the API contract says has the
/// signature `F`.
pub fn export<F: Signature>(module: HModule, name: &'static core::ffi::CStr) -> Option<GuestFn<F>> {
    FnPtr::new(k::GetProcAddress(module, GuestPtr::new(name.as_ptr() as u64))).get()
}

/// A DLL that this reference keeps loaded.
#[derive(Debug)]
pub struct Loaded(HModule);

impl Loaded {
    /// `LoadLibraryExW`, or its error as an `HRESULT`.
    pub fn load(path: &Wide) -> Result<Loaded, u32> {
        let module = k::LoadLibraryExW(path.ptr(), Handle::NULL, 0);
        if module.is_null() { Err(hr::from_win32(k::GetLastError())) } else { Ok(Loaded(module)) }
    }

    pub fn handle(&self) -> HModule {
        self.0
    }
}

impl Drop for Loaded {
    fn drop(&mut self) {
        k::FreeLibrary(self.0);
    }
}

// ------------------------------------------------------------ the registry

/// A key open for reading, closed when it drops.
#[derive(Debug)]
pub struct Key(HKey);

impl Key {
    /// `HKEY_CLASSES_ROOT\path`; `None` if there is none.
    pub fn class(path: impl Iterator<Item = u16> + Clone) -> Option<Key> {
        const HKEY_CLASSES_ROOT: HKey = HKey::from_wide(0xFFFF_FFFF_8000_0000);
        const KEY_READ: u32 = 0x2_0019;
        let path = Wide::of(path)?;
        let mut key = HKey::NULL;
        (k::RegOpenKeyExW(HKEY_CLASSES_ROOT, path.ptr(), 0, KEY_READ, GuestPtr::of(&mut key)) == 0).then(|| Key(key))
    }

    /// The string value `name` (NULL: the key's default value), its variables
    /// replaced if it is a `REG_EXPAND_SZ`.
    pub fn string(&self, name: GuestPtr<u16>) -> Option<Wide> {
        const REG_SZ: u32 = 1;
        const REG_EXPAND_SZ: u32 = 2;
        let mut buf = [0u16; 520];
        let mut size = (2 * buf.len() - 2) as u32;
        let mut kind = 0u32;
        let data = GuestPtr::of(&mut buf).cast::<u8>();
        let r =
            k::RegQueryValueExW(self.0, name, GuestPtr::null(), GuestPtr::of(&mut kind), data, GuestPtr::of(&mut size));
        if r != 0 || kind != REG_SZ && kind != REG_EXPAND_SZ {
            return None;
        }
        // The buffer's last unit is still 0.
        let text = Wide::of(text(&buf))?;
        if kind == REG_SZ {
            return Some(text);
        }
        let mut out = [0u16; 520];
        let n = k::ExpandEnvironmentStringsW(text.ptr(), GuestPtr::of(&mut out).cast(), out.len() as u32);
        if n == 0 || n as usize > out.len() { None } else { Wide::of(self::text(&out)) }
    }
}

/// The units of `buf` before its NUL.
fn text(buf: &[u16]) -> impl Iterator<Item = u16> + Clone + '_ {
    buf.iter().copied().take_while(|u| *u != 0)
}

impl Drop for Key {
    fn drop(&mut self) {
        k::RegCloseKey(self.0);
    }
}

/// The handles of a program's array, `n` of them, copied: the program can
/// change it while they are waited for.
pub fn handles<const N: usize>(from: GuestPtr<Handle>, n: usize) -> [Handle; N] {
    let mut all = [Handle::NULL; N];
    GuestSlice::new(from, n).read_into(&mut all[..n]);
    all
}
