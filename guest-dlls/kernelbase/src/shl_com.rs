//! shlwapi's table of an object's interfaces, which an API set puts in
//! kernelbase (M11, D1324; typed D1450).

use guest_common::com::{Guid, IUnknown, Identified};
use shell::hr;

use crate::answer::*;
use crate::ptr::GuestPtr;

const E_NOINTERFACE: u32 = 0x8000_4002;

/// `QITAB`: an interface, and where in the object it is.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Interface {
    iid: GuestPtr<Guid>,
    offset: i32,
}

/// `HRESULT QISearch(void *that, LPCQITAB pqit, REFIID riid, void **ppv)`:
/// `IUnknown` is the table's first entry (Learn), and an empty table has no
/// interface.
#[unsafe(no_mangle)]
pub extern "system" fn QISearch(
    that: GuestPtr<u8>,
    table: GuestPtr<Interface>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> HResult {
    if out.is_null() {
        return HResult(hr::E_POINTER);
    }
    out.write(GuestPtr::null());
    if that.is_null() {
        return HResult(hr::E_POINTER);
    }
    let wanted = iid.read_once();
    let found = (0..)
        .map(|i| table.add(i).read_once())
        .take_while(|entry| !entry.iid.is_null())
        .find(|entry| IUnknown::is(&wanted) || entry.iid.read() == wanted);
    let Some(entry) = found else { return HResult(E_NOINTERFACE) };
    let place = entry.offset.unsigned_abs() as usize;
    let object = if entry.offset < 0 { that.sub(place) } else { that.add(place) }.cast::<IUnknown>();
    object.add_ref();
    out.write(object);
    HResult::OK
}
