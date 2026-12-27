//! Our gameux.dll (M11, D1209): `CLSID_GameExplorer`, the class a game of
//! Windows Vista's time asks at each start whether the user may play it
//! (`IGameExplorer::VerifyAccess`) and its setup registers it with.
//!
//! Windows 10 has had no Games Explorer since version 1803, and minwine has
//! no parental controls. What is left is what the callers rely on: every
//! file may be played, and a game that was registered can be updated and
//! removed ([`games`]). Nothing shows the list. Windows Server 2025 answers
//! S_OK to every call, a file that is not there and an unknown instance
//! included (native run 51756426351, D1264), so what cannot be done is
//! passed over here too.
//!
//! - [`class`]: the object, its two interfaces and its class object;
//! - [`games`]: the list of games, which one thread uses at a time (D1360), in
//!   the [`registry`]; [`definition`]: whether a file is a game's;
//! - [`text`], [`error`]: strings, and what the calls answer.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod class;
mod definition;
mod error;
mod games;
mod imports;
mod registry;
mod text;

use guest_common::com::IUnknown;
use guest_common::handle::{HModule, Handle};
use guest_common::ptr::GuestPtr;
use nt_types::abi::Guid;

use error::HResult;

guest_common::explicit_allocators_only!();
guest_common::dll_entry!();

/// `SECURITY_ATTRIBUTES`: none is ever given.
enum SecurityAttributes {}

/// `HRESULT DllGetClassObject(REFCLSID, REFIID, LPVOID *)`.
#[unsafe(no_mangle)]
pub extern "system" fn DllGetClassObject(
    clsid: GuestPtr<Guid>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> HResult {
    if out.is_null() || clsid.is_null() {
        return HResult::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    if clsid.read() != class::CLSID_GAMEEXPLORER {
        return HResult::CLASS_E_CLASSNOTAVAILABLE;
    }
    class::factory(iid, out)
}

/// `HRESULT DllCanUnloadNow(void)`: S_FALSE, always, as the objects are the
/// DLL's own memory.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HResult {
    HResult::S_FALSE
}
