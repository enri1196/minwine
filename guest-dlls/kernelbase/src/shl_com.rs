//! shlwapi's table of an object's interfaces, which an API set puts in
//! kernelbase (M11, D1324).

use guest_common::exports;
use guest_common::ptr::{self, GuestFn, GuestPtr};
use nt_types::{Ptr, narrow, wide};

const S_OK: u32 = 0;
const E_NOINTERFACE: u32 = 0x8000_4002;
const E_POINTER: u32 = 0x8000_4003;
/// `IID_IUnknown`: `{00000000-0000-0000-C000-000000000046}`.
const IID_IUNKNOWN: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];

exports! {
    /// `HRESULT QISearch(void *that, LPCQITAB pqit, REFIID riid, void **ppv)`:
    /// `IUnknown` is the table's first entry (Learn), and an empty table has no
    /// interface.
    fn QISearch(that: Ptr, table: Ptr, iid: Ptr, out: Ptr) -> u32 {
        if out == 0 {
            return E_POINTER;
        }
        ptr::write_ptr(out, 0);
        if that == 0 {
            return E_POINTER;
        }
        let wanted = GuestPtr::<[u8; 16]>::new(iid).read();
        // A `QITAB` is a pointer to an IID and a DWORD, in the room of two
        // pointers.
        let entries = GuestPtr::<[Ptr; 2]>::new(table);
        let found = (0..)
            .map(|i| entries.add(i).read())
            .take_while(|[id, _]| *id != 0)
            .find(|[id, _]| wanted == IID_IUNKNOWN || GuestPtr::<[u8; 16]>::new(wide(*id)).read() == wanted);
        let Some([_, offset]) = found else { return E_NOINTERFACE };
        let object = that.wrapping_add_signed(i64::from(offset as i32));
        // IUnknown::AddRef.
        let vtable = GuestPtr::<[Ptr; 3]>::new(ptr::read_ptr(object)).read();
        GuestFn::<extern "system" fn(Ptr) -> u32>::new(wide(vtable[1])).call((narrow(object),));
        ptr::write_ptr(out, object);
        S_OK
    }
}
