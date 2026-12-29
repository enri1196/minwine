//! Our oleacc.dll (M11, D1624), Microsoft Active Accessibility. Windows Forms
//! asks it for the accessible object of each combo box, and does without one.
//!
//! The objects that Windows has for its standard windows are not there yet:
//! [`CreateStdAccessibleObject`] says so, to the caller and in the log.

#![no_std]
#![allow(non_snake_case)]

use guest_common::com::IUnknown;
use guest_common::ptr::GuestPtr;
use nt_types::abi::Guid;

guest_common::dll_entry!();

guest_common::handle_types! {
    /// `HWND`.
    Hwnd;
}

const E_NOTIMPL: u32 = 0x8000_4001;
const E_INVALIDARG: u32 = 0x8007_0057;

static LOGGED: guest_common::log::Once = guest_common::log::Once::new();

/// `HRESULT CreateStdAccessibleObject(HWND hwnd, LONG idObject, REFIID riid,
/// void **ppvObject)` (Learn): the interface `iid` of the object `id` of a
/// window.
#[unsafe(no_mangle)]
pub extern "system" fn CreateStdAccessibleObject(
    _window: Hwnd,
    _id: i32,
    iid: GuestPtr<Guid>,
    object: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if iid.is_null() || object.is_null() {
        return E_INVALIDARG;
    }
    object.write(GuestPtr::null());
    LOGGED.log(
        1,
        &[b"oleacc: limit oleacc-standard-objects: CreateStdAccessibleObject answers E_NOTIMPL: windows have no accessible objects (D1624)"],
    );
    E_NOTIMPL
}
