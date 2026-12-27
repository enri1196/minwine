//! Active objects (D1320): those of a class that the running object table has,
//! under the item moniker "!" and the class id's text, the name that Windows
//! gives them.
//!
//! The table is this process's own (D319 has no servers in others), so an
//! object is active for the program that registers it.

use com::hr;
use guest_common::object::{Answer, Com, OK, code, received};
use guest_common::ptr::{GuestPtr, addr_of, write_ptr};
use nt_types::abi::IRunningObjectTableVtbl;
use nt_types::{Ptr, narrow, wide};

use crate::late::ole32;

const ACTIVEOBJECT_STRONG: u32 = 0;
const ACTIVEOBJECT_WEAK: u32 = 1;
const ROTFLAGS_REGISTRATIONKEEPSALIVE: u32 = 1;

fn called(r: Option<u32>) -> Answer {
    guest_common::object::check(r.ok_or(hr::E_UNEXPECTED)?)
}

fn table() -> Result<Com, u32> {
    received(|out| called(ole32::GetRunningObjectTable(0, narrow(out))))
}

/// The name of the class at `clsid`.
fn name(clsid: u64) -> Result<Com, u32> {
    let id = GuestPtr::<[u8; 16]>::new(clsid).read();
    let mut text = [0u16; 39];
    com::guid::format(&id).iter().zip(&mut text).for_each(|(&b, t)| *t = b);
    let mut bang = [u16::from(b'!'), 0];
    received(|out| {
        called(ole32::CreateItemMoniker(narrow(addr_of(&mut bang)), narrow(addr_of(&mut text)), narrow(out)))
    })
}

/// `HRESULT RegisterActiveObject(IUnknown *punk, REFCLSID rclsid, DWORD
/// dwFlags, DWORD *pdwRegister)`: `MK_S_MONIKERALREADYREGISTERED` for a class
/// that has an active object.
pub extern "system" fn RegisterActiveObject(object: Ptr, clsid: Ptr, flags: u32, out: Ptr) -> u32 {
    code((|| {
        if object == 0 || clsid == 0 || out == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let keep = match flags {
            ACTIVEOBJECT_STRONG => ROTFLAGS_REGISTRATIONKEEPSALIVE,
            ACTIVEOBJECT_WEAK => 0,
            _ => return Err(hr::E_INVALIDARG),
        };
        let (table, name) = (table()?, name(wide(clsid))?);
        guest_common::invoke!(
            table.addr(),
            IRunningObjectTableVtbl.register(keep, wide(object), name.addr(), wide(out))
        )
    })())
}

/// `HRESULT RevokeActiveObject(DWORD dwRegister, void *pvReserved)`
pub extern "system" fn RevokeActiveObject(register: u32, _reserved: Ptr) -> u32 {
    code(table().and_then(|t| guest_common::invoke!(t.addr(), IRunningObjectTableVtbl.revoke(register))))
}

/// `HRESULT GetActiveObject(REFCLSID rclsid, void *pvReserved, IUnknown
/// **ppunk)`: `MK_E_UNAVAILABLE` for a class without one (D1139).
pub extern "system" fn GetActiveObject(clsid: Ptr, _reserved: Ptr, out: Ptr) -> u32 {
    code((|| {
        if clsid == 0 || out == 0 {
            return Err(hr::E_INVALIDARG);
        }
        write_ptr(wide(out), 0);
        running(wide(clsid))?.give(wide(out));
        OK
    })())
}

/// The active object of the class at `clsid`.
pub fn running(clsid: u64) -> Result<Com, u32> {
    let (table, name) = (table()?, name(clsid)?);
    received(|o| {
        guest_common::invoke!(table.addr(), IRunningObjectTableVtbl.get_object(name.addr(), o)).and_then(|s| {
            // S_FALSE is the table's own word for "not running".
            if s == hr::S_OK { OK } else { Err(hr::MK_E_UNAVAILABLE) }
        })
    })
}
