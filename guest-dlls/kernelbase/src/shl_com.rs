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
/// `IUnknown` is where the table's first entry is (Learn), in an empty table too. Nothing is
/// checked but the place for the answer, which is written last: a call that faults leaves it
/// as it was (run B38).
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
    let wanted = iid.read_once();
    let mut entries = (0..).map(|i| table.add(i).read_once());
    let found = if IUnknown::is(&wanted) {
        entries.next()
    } else {
        entries.take_while(|entry| !entry.iid.is_null()).find(|entry| entry.iid.read() == wanted)
    };
    let Some(entry) = found else {
        out.write(GuestPtr::null());
        return HResult(E_NOINTERFACE);
    };
    let place = entry.offset.unsigned_abs() as usize;
    let object = if entry.offset < 0 { that.sub(place) } else { that.add(place) }.cast::<IUnknown>();
    // No object faults as in Windows; `add_ref` would pass over it.
    object.cast::<usize>().read_once();
    object.add_ref();
    out.write(object);
    HResult::OK
}
