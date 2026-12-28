//! Active objects (D1320): those of a class that the running object table has,
//! under the item moniker "!" and the class id's text, the name that Windows
//! gives them.
//!
//! The table is this process's own (D319 has no servers in others), so an
//! object is active for the program that registers it.

use com::hr;
use guest_common::com::{Com, Guid, IMoniker, IRunningObjectTable, IUnknown, received};
use guest_common::object::{OK, check, code};
use guest_common::ptr::{GuestPtr, start_of};

use crate::base::touch;
use crate::late::ole32;

const ACTIVEOBJECT_STRONG: u32 = 0;
const ACTIVEOBJECT_WEAK: u32 = 1;
const ROTFLAGS_REGISTRATIONKEEPSALIVE: u32 = 1;

fn table() -> Result<Com<IRunningObjectTable>, u32> {
    received(|out| ole32::GetRunningObjectTable(0, out).unwrap_or(hr::E_UNEXPECTED))
}

/// The name of the class.
fn name(clsid: &Guid) -> Result<Com<IMoniker>, u32> {
    let mut text = [0u16; 39];
    com::guid::format(clsid).iter().zip(&mut text).for_each(|(&b, t)| *t = b);
    let bang = [u16::from(b'!'), 0];
    received(|out| ole32::CreateItemMoniker(start_of(&bang), start_of(&text), out).unwrap_or(hr::E_UNEXPECTED))
}

/// `HRESULT RegisterActiveObject(IUnknown *punk, REFCLSID rclsid, DWORD
/// dwFlags, DWORD *pdwRegister)`: `MK_S_MONIKERALREADYREGISTERED` for a class
/// that has an active object.
pub extern "system" fn RegisterActiveObject(
    object: GuestPtr<IUnknown>,
    clsid: GuestPtr<Guid>,
    flags: u32,
    out: GuestPtr<u32>,
) -> u32 {
    code((|| {
        if object.is_null() || clsid.is_null() || out.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let keep = match flags {
            ACTIVEOBJECT_STRONG => ROTFLAGS_REGISTRATIONKEEPSALIVE,
            ACTIVEOBJECT_WEAK => 0,
            _ => return Err(hr::E_INVALIDARG),
        };
        let clsid = clsid.read();
        // Before there is anything that nobody would release.
        touch(out);
        let (table, name) = (table()?, name(&clsid)?);
        check(table.ptr().register(keep, object, name.ptr(), out))
    })())
}

/// `HRESULT RevokeActiveObject(DWORD dwRegister, void *pvReserved)`
pub extern "system" fn RevokeActiveObject(register: u32, _reserved: GuestPtr<u8>) -> u32 {
    code(table().and_then(|t| check(t.ptr().revoke(register))))
}

/// `HRESULT GetActiveObject(REFCLSID rclsid, void *pvReserved, IUnknown
/// **ppunk)`: `MK_E_UNAVAILABLE` for a class without one (D1139).
pub extern "system" fn GetActiveObject(
    clsid: GuestPtr<Guid>,
    _reserved: GuestPtr<u8>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    code((|| {
        if clsid.is_null() || out.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        out.write(GuestPtr::null());
        running(&clsid.read())?.give(out);
        OK
    })())
}

/// The active object of the class.
pub fn running(clsid: &Guid) -> Result<Com<IUnknown>, u32> {
    let (table, name) = (table()?, name(clsid)?);
    received(|out| match table.ptr().get_object(name.ptr(), out) {
        // The table's own word for "not running".
        hr::S_FALSE => hr::MK_E_UNAVAILABLE,
        answer => answer,
    })
}
