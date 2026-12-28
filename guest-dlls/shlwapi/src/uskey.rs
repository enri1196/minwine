//! An open `HUSKEY`, as shlwapi's functions see it (D1467): kernelbase alone keeps what is
//! behind it, and tells its keys and its path (D1449).

use shell::uskey;

use crate::handle::{HKey, HUsKey, RegKey, Win32};
use crate::imports as k;
use crate::ptr::{GuestPtr, GuestSlice};
use crate::text::Text;

/// `HKEY keys[2]` of `minwine_uskey_read`: NULL for one that the handle lacks.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Pair {
    user: HKey,
    machine: HKey,
}

/// The keys that a handle has, as keys of the holder's own: no other thread's
/// `SHRegCloseUSKey` takes them away.
pub struct Keys {
    pub user: Option<RegKey>,
    pub machine: Option<RegKey>,
}

/// The keys of `key`, or `ERROR_INVALID_HANDLE` for one that is not open.
pub fn keys(key: HUsKey) -> Result<Keys, Win32> {
    let mut pair = Pair { user: HKey::NULL, machine: HKey::NULL };
    k::minwine_uskey_read(key, GuestPtr::of(&mut pair), GuestPtr::null(), GuestPtr::null()).ok()?;
    Ok(Keys { user: RegKey::new(pair.user), machine: RegKey::new(pair.machine) })
}

/// Its path below the roots, which stays the same as long as it is open.
pub fn path(key: HUsKey) -> Result<Text, Win32> {
    let mut need = 0u32;
    k::minwine_uskey_read(key, GuestPtr::null(), GuestPtr::null(), GuestPtr::of(&mut need)).ok()?;
    let mut answer = Win32::SUCCESS;
    let path = Text::filled(need as usize, |to: GuestSlice<u16>| {
        // The count has the NUL in it.
        let mut n = to.len() as u32;
        answer = k::minwine_uskey_read(key, GuestPtr::null(), to.ptr(), GuestPtr::of(&mut n));
        n.saturating_sub(1) as usize
    })?;
    answer.ok()?;
    Ok(path)
}

/// Give the handle the keys that a write to `flags`' roots made and it lacks, so that it
/// reads what was written (runs C43 and C45).
pub fn adopt(key: HUsKey, path: &Text, flags: u32) {
    const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
    let (Some(roots), Ok(has)) = (uskey::writes(flags), keys(key)) else { return };
    for (root, has) in roots.into_iter().zip([has.user, has.machine]) {
        let (Some((root, _)), None) = (root, has) else { continue };
        let root = HKey::from_wide(root);
        let opened = RegKey::opened(|out| k::RegOpenKeyExW(root, path.ptr(), 0, MAXIMUM_ALLOWED, out));
        // Another thread may have been first, or have closed the handle: then ours goes.
        if let Ok(opened) = opened
            && k::minwine_uskey_adopt(key, root, opened.get()) == Win32::SUCCESS
        {
            opened.into_handle();
        }
    }
}
